use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::time::Duration;

use chrono::{DateTime, Utc};
use reqwest::{Client, NoProxy, Proxy, redirect};
use serde_json::Value;
use tokio::sync::Mutex;
use tracing::warn;

use super::metadata::{Directory, parse_catalog_body, parse_persisted_catalog};
use crate::{
    db::{ConfigRepository, validate_outbound_proxy_url},
    worker_admin_types::{
        ModelCatalogSettings, OpenRouterCatalogError, OpenRouterCatalogResponse,
        OpenRouterCatalogStatus,
    },
};

const PRIMARY_CATALOG_URL: &str = "https://openrouter.ai/api/v1/models";
const EMBEDDINGS_CATALOG_URL: &str = "https://openrouter.ai/api/v1/embeddings/models";
const OPENROUTER_PROXY_ENV: &str = "PROMPT_FERRY_OPENROUTER_PROXY";
const CATALOG_REFRESH_SECONDS: i64 = 21_600;
const RETRY_BASE_SECONDS: i64 = 60;
const RETRY_MAX_SECONDS: i64 = 3_600;
const MANUAL_COOLDOWN_SECONDS: i64 = 30;
const FETCH_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_CATALOG_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SourceId {
    Models,
    Embeddings,
}

impl SourceId {
    const ALL: [Self; 2] = [Self::Models, Self::Embeddings];

    fn index(self) -> usize {
        match self {
            Self::Models => 0,
            Self::Embeddings => 1,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Models => "models",
            Self::Embeddings => "embeddings",
        }
    }

    fn url(self) -> &'static str {
        match self {
            Self::Models => PRIMARY_CATALOG_URL,
            Self::Embeddings => EMBEDDINGS_CATALOG_URL,
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        match key {
            "models" => Some(Self::Models),
            "embeddings" => Some(Self::Embeddings),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct FetchFailure {
    category: &'static str,
    status: Option<u16>,
}

impl FetchFailure {
    fn new(category: &'static str) -> Self {
        Self {
            category,
            status: None,
        }
    }
}

#[derive(Clone, Debug)]
struct SourceFailure {
    category: &'static str,
    status: Option<u16>,
    occurred_at: DateTime<Utc>,
}

#[derive(Default)]
struct SourceState {
    rows: Option<Vec<Value>>,
    fetched_at: Option<DateTime<Utc>>,
    failure: Option<SourceFailure>,
    next_retry_at: Option<DateTime<Utc>>,
    failure_count: u32,
}

impl SourceState {
    fn attempted_since(&self, since: DateTime<Utc>) -> bool {
        self.fetched_at
            .into_iter()
            .chain(self.failure.as_ref().map(|failure| failure.occurred_at))
            .any(|attempted_at| attempted_at >= since)
    }
}

enum CatalogProxy {
    Direct,
    Proxy {
        url: String,
        no_proxy: Option<String>,
    },
}

struct CatalogState {
    sources: [SourceState; 2],
    directory: Option<Arc<Directory>>,
    manual_until: Option<DateTime<Utc>>,
}

impl Default for CatalogState {
    fn default() -> Self {
        Self {
            sources: std::array::from_fn(|_| SourceState::default()),
            directory: None,
            manual_until: None,
        }
    }
}

impl CatalogState {
    fn rebuild_directory(&mut self) {
        self.directory = Directory::combined(
            self.sources[SourceId::Models.index()].rows.as_deref(),
            self.sources[SourceId::Embeddings.index()].rows.as_deref(),
        );
    }
}

pub(crate) struct OpenRouterCatalog {
    repo: ConfigRepository,
    state: Mutex<CatalogState>,
    hydrate_lock: Mutex<()>,
    hydrated: AtomicBool,
    refresh_lock: Mutex<()>,
    auto_scheduled: Arc<AtomicBool>,
    active_fetches: AtomicUsize,
}

struct ActiveFetch<'a>(&'a AtomicUsize);

impl<'a> ActiveFetch<'a> {
    fn new(counter: &'a AtomicUsize) -> Self {
        counter.fetch_add(1, Ordering::AcqRel);
        Self(counter)
    }
}

impl Drop for ActiveFetch<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

struct ScheduledGuard(Arc<AtomicBool>);

impl Drop for ScheduledGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

pub(crate) enum ManualRefreshOutcome {
    Refreshed,
    Disabled,
    RateLimited { retry_at: DateTime<Utc> },
}

pub(crate) enum OpenRouterRefreshOutcome {
    Updated(OpenRouterCatalogResponse),
    RateLimited { retry_at: DateTime<Utc> },
}

impl OpenRouterCatalog {
    pub(crate) fn new(repo: ConfigRepository) -> Self {
        Self {
            repo,
            state: Mutex::new(CatalogState::default()),
            hydrate_lock: Mutex::new(()),
            hydrated: AtomicBool::new(false),
            refresh_lock: Mutex::new(()),
            auto_scheduled: Arc::new(AtomicBool::new(false)),
            active_fetches: AtomicUsize::new(0),
        }
    }

    async fn ensure_hydrated(&self) {
        if self.hydrated.load(Ordering::Acquire) {
            return;
        }
        let _guard = self.hydrate_lock.lock().await;
        if self.hydrated.load(Ordering::Acquire) {
            return;
        }
        match self.repo.load_openrouter_catalog_sources().await {
            Ok(snapshots) => {
                let mut state = self.state.lock().await;
                for snapshot in snapshots {
                    let Some(source) = SourceId::from_key(&snapshot.source) else {
                        continue;
                    };
                    let Some(rows) = parse_persisted_catalog(&snapshot.catalog) else {
                        warn!(
                            category = "persistence",
                            source = snapshot.source,
                            "ignored invalid persisted OpenRouter catalog source"
                        );
                        continue;
                    };
                    let entry = &mut state.sources[source.index()];
                    if entry.rows.is_none() && entry.fetched_at.is_none() {
                        entry.rows = Some(rows);
                        entry.fetched_at = Some(snapshot.fetched_at);
                    }
                }
                state.rebuild_directory();
            }
            Err(_) => {
                warn!(
                    category = "persistence",
                    "failed to load persisted OpenRouter catalog"
                );
            }
        }
        self.hydrated.store(true, Ordering::Release);
    }

    async fn snapshot_directory(self: &Arc<Self>) -> Option<Arc<Directory>> {
        self.ensure_hydrated().await;
        let (directory, due) = {
            let state = self.state.lock().await;
            let due = due_sources(&state, Utc::now());
            (state.directory.clone(), due[0] || due[1])
        };
        if due {
            self.schedule_automatic();
        }
        directory
    }

    pub(super) async fn directory_for_metadata(self: &Arc<Self>) -> Option<Arc<Directory>> {
        self.snapshot_directory().await
    }

    fn schedule_automatic(self: &Arc<Self>) {
        if self
            .auto_scheduled
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        let guard = ScheduledGuard(self.auto_scheduled.clone());
        let service = Arc::clone(self);
        tokio::spawn(async move {
            let _guard = guard;
            let Ok(_refresh_lock) = service.refresh_lock.try_lock() else {
                return;
            };
            let due = {
                let state = service.state.lock().await;
                due_sources(&state, Utc::now())
            };
            if due[0] || due[1] {
                service.fetch_sources(due).await;
            }
        });
    }

    async fn config_enabled(&self) -> bool {
        match self
            .repo
            .get_json_setting::<ModelCatalogSettings>(ModelCatalogSettings::KEY)
            .await
        {
            Ok(Some(config)) => config.validate().is_ok() && config.automatic,
            Ok(None) => true,
            Err(_) => false,
        }
    }

    pub(crate) async fn refresh_if_enabled(&self) {
        if !self.config_enabled().await {
            return;
        }
        self.ensure_hydrated().await;
        let _refresh_lock = self.refresh_lock.lock().await;
        let due = {
            let state = self.state.lock().await;
            due_sources(&state, Utc::now())
        };
        if due[0] || due[1] {
            self.fetch_sources(due).await;
        }
    }

    async fn fetch_sources(&self, selected: [bool; 2]) {
        let _active = ActiveFetch::new(&self.active_fetches);
        let get_env = |name: &str| {
            std::env::var(name)
                .ok()
                .filter(|value| !value.trim().is_empty())
        };
        match build_catalog_client(&get_env) {
            Ok(client) => {
                let models = async {
                    if selected[SourceId::Models.index()] {
                        self.refresh_source(&client, SourceId::Models).await;
                    }
                };
                let embeddings = async {
                    if selected[SourceId::Embeddings.index()] {
                        self.refresh_source(&client, SourceId::Embeddings).await;
                    }
                };
                tokio::join!(models, embeddings);
            }
            Err(failure) => {
                for source in SourceId::ALL
                    .into_iter()
                    .filter(|source| selected[source.index()])
                {
                    self.record_source_outcome(source, Err(failure)).await;
                }
            }
        }
    }

    async fn refresh_source(&self, client: &Client, source: SourceId) {
        let outcome = fetch_source(client, source).await;
        self.record_source_outcome(source, outcome).await;
    }

    async fn record_source_outcome(
        &self,
        source: SourceId,
        outcome: Result<Vec<Value>, FetchFailure>,
    ) {
        let now = Utc::now();
        let (failure, save) = {
            let mut state = self.state.lock().await;
            let entry = &mut state.sources[source.index()];
            let result = match outcome {
                Ok(rows) => {
                    entry.rows = Some(rows.clone());
                    entry.fetched_at = Some(now);
                    entry.failure = None;
                    entry.next_retry_at = None;
                    entry.failure_count = 0;
                    (None, Some(Value::Array(rows)))
                }
                Err(failure) => {
                    entry.failure_count = entry.failure_count.saturating_add(1);
                    entry.failure = Some(SourceFailure {
                        category: failure.category,
                        status: failure.status,
                        occurred_at: now,
                    });
                    entry.next_retry_at = Some(
                        now + chrono::Duration::seconds(retry_delay_seconds(entry.failure_count)),
                    );
                    (Some(failure), None)
                }
            };
            state.rebuild_directory();
            result
        };

        if let Some(failure) = failure {
            warn!(
                category = failure.category,
                status = failure.status,
                source = source.key(),
                "OpenRouter catalog refresh failed"
            );
        }
        if let Some(catalog) = save
            && self
                .repo
                .save_openrouter_catalog_source(source.key(), &catalog, now)
                .await
                .is_err()
        {
            warn!(
                category = "persistence",
                source = source.key(),
                "failed to persist OpenRouter catalog source"
            );
        }
    }

    pub(crate) async fn manual_refresh(&self) -> ManualRefreshOutcome {
        self.ensure_hydrated().await;
        let started = Utc::now();
        {
            let mut state = self.state.lock().await;
            if let Some(until) = state.manual_until
                && started < until
            {
                return ManualRefreshOutcome::RateLimited { retry_at: until };
            }
            state.manual_until = Some(started + chrono::Duration::seconds(MANUAL_COOLDOWN_SECONDS));
        }
        let _refresh_lock = self.refresh_lock.lock().await;
        if !self.config_enabled().await {
            return ManualRefreshOutcome::Disabled;
        }
        let pending = {
            let state = self.state.lock().await;
            std::array::from_fn(|index| !state.sources[index].attempted_since(started))
        };
        if pending[0] || pending[1] {
            self.fetch_sources(pending).await;
        }
        ManualRefreshOutcome::Refreshed
    }

    fn is_refreshing(&self) -> bool {
        self.auto_scheduled.load(Ordering::Acquire)
            || self.active_fetches.load(Ordering::Acquire) > 0
    }

    async fn automatic_response(self: &Arc<Self>) -> OpenRouterCatalogResponse {
        let _ = self.snapshot_directory().await;
        let state = self.state.lock().await;
        response_from_state(
            &state,
            state.directory.as_ref(),
            self.is_refreshing(),
            Utc::now(),
        )
    }
}

fn disabled_response() -> OpenRouterCatalogResponse {
    OpenRouterCatalogResponse {
        automatic: false,
        available: false,
        models: Vec::new(),
        status: OpenRouterCatalogStatus::Disabled,
        updated_at: None,
        error: None,
        retry_at: None,
    }
}

fn response_from_state(
    state: &CatalogState,
    directory: Option<&Arc<Directory>>,
    refreshing: bool,
    now: DateTime<Utc>,
) -> OpenRouterCatalogResponse {
    let available = directory.is_some();
    let models = directory.map_or_else(Vec::new, |directory| directory.catalog_models());
    let updated_at = state
        .sources
        .iter()
        .filter(|source| source.rows.is_some())
        .filter_map(|source| source.fetched_at)
        .max();
    let mut latest_failure: Option<(SourceId, &SourceFailure)> = None;
    for source in SourceId::ALL {
        if let Some(failure) = &state.sources[source.index()].failure
            && latest_failure.is_none_or(|(_, current)| failure.occurred_at >= current.occurred_at)
        {
            latest_failure = Some((source, failure));
        }
    }
    let error = latest_failure.map(|(source, failure)| OpenRouterCatalogError {
        category: failure.category.to_owned(),
        status: failure.status,
        source: source.key().to_owned(),
    });
    let manual_retry = state.manual_until.filter(|until| *until > now);
    let automatic_retry = state
        .sources
        .iter()
        .filter_map(|source| source.next_retry_at.filter(|until| *until > now))
        .min();
    let retry_at = manual_retry.or(automatic_retry);
    let status = if refreshing {
        OpenRouterCatalogStatus::Refreshing
    } else if error.is_some() {
        if available {
            OpenRouterCatalogStatus::Stale
        } else {
            OpenRouterCatalogStatus::Unavailable
        }
    } else if available {
        OpenRouterCatalogStatus::Ready
    } else {
        OpenRouterCatalogStatus::Unavailable
    };
    OpenRouterCatalogResponse {
        automatic: true,
        available,
        models,
        status,
        updated_at,
        error,
        retry_at,
    }
}

fn source_due(source: &SourceState, now: DateTime<Utc>) -> bool {
    if let Some(next_retry_at) = source.next_retry_at
        && now < next_retry_at
    {
        return false;
    }
    if source.failure.is_some() {
        return source
            .next_retry_at
            .is_none_or(|next_retry_at| now >= next_retry_at);
    }
    source.fetched_at.is_none_or(|fetched_at| {
        now.signed_duration_since(fetched_at) >= chrono::Duration::seconds(CATALOG_REFRESH_SECONDS)
    })
}

fn due_sources(state: &CatalogState, now: DateTime<Utc>) -> [bool; 2] {
    std::array::from_fn(|index| source_due(&state.sources[index], now))
}

fn retry_delay_seconds(failure_count: u32) -> i64 {
    let exponent = failure_count.saturating_sub(1).min(6);
    RETRY_BASE_SECONDS
        .saturating_mul(1_i64 << exponent)
        .min(RETRY_MAX_SECONDS)
}

fn no_proxy_raw(get_env: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    get_env("NO_PROXY").or_else(|| get_env("no_proxy"))
}

fn host_should_bypass(host: &str, no_proxy: &str) -> bool {
    let host = host.trim().to_ascii_lowercase();
    for entry in no_proxy.split(',') {
        let entry = entry.trim().to_ascii_lowercase();
        if entry.is_empty() {
            continue;
        }
        if entry == "*" {
            return true;
        }
        let entry = entry.split(':').next().unwrap_or("").trim();
        if entry.is_empty() {
            continue;
        }
        if host == *entry {
            return true;
        }
        let suffix = entry.strip_prefix('.').unwrap_or(entry);
        if host.ends_with(suffix)
            && host.len() > suffix.len()
            && host.as_bytes()[host.len() - suffix.len() - 1] == b'.'
        {
            return true;
        }
    }
    false
}

fn resolve_catalog_proxy(
    get_env: &dyn Fn(&str) -> Option<String>,
) -> Result<CatalogProxy, FetchFailure> {
    if let Some(raw) = get_env(OPENROUTER_PROXY_ENV) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return validate_outbound_proxy_url(trimmed)
                .map(|url| CatalogProxy::Proxy {
                    url,
                    no_proxy: None,
                })
                .map_err(|_| FetchFailure::new("proxy"));
        }
    }
    let no_proxy = no_proxy_raw(get_env);
    if let Some(raw) = no_proxy.as_deref()
        && host_should_bypass("openrouter.ai", raw)
    {
        return Ok(CatalogProxy::Direct);
    }
    match select_system_proxy(get_env) {
        Some(raw) => validate_outbound_proxy_url(raw.trim())
            .map(|url| CatalogProxy::Proxy { url, no_proxy })
            .map_err(|_| FetchFailure::new("proxy")),
        None => Ok(CatalogProxy::Direct),
    }
}

fn select_system_proxy(get_env: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    for name in [
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
    ] {
        if let Some(value) = get_env(name) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

fn build_catalog_client(get_env: &dyn Fn(&str) -> Option<String>) -> Result<Client, FetchFailure> {
    let builder = Client::builder()
        .redirect(redirect::Policy::none())
        .timeout(FETCH_TIMEOUT);
    match resolve_catalog_proxy(get_env)? {
        CatalogProxy::Direct => builder
            .no_proxy()
            .build()
            .map_err(|_| FetchFailure::new("client")),
        CatalogProxy::Proxy { url, no_proxy } => {
            let mut proxy = Proxy::all(&url).map_err(|_| FetchFailure::new("proxy"))?;
            if let Some(raw) = no_proxy {
                proxy = proxy.no_proxy(NoProxy::from_string(raw.trim()));
            }
            builder
                .proxy(proxy)
                .build()
                .map_err(|_| FetchFailure::new("client"))
        }
    }
}

fn classify_request_error(error: &reqwest::Error) -> FetchFailure {
    let category = if error.is_timeout() {
        "timeout"
    } else if error.is_connect() {
        "connect"
    } else if error.is_redirect() {
        "redirect"
    } else if error.is_body() || error.is_decode() {
        "invalid_response"
    } else {
        "network"
    };
    FetchFailure::new(category)
}

async fn fetch_source(client: &Client, source: SourceId) -> Result<Vec<Value>, FetchFailure> {
    let mut response = client
        .get(source.url())
        .send()
        .await
        .map_err(|error| classify_request_error(&error))?;
    let status = response.status();
    if !status.is_success() {
        return Err(FetchFailure {
            category: "http_status",
            status: Some(status.as_u16()),
        });
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| classify_request_error(&error))?
    {
        if bytes.len() + chunk.len() > MAX_CATALOG_BYTES {
            return Err(FetchFailure::new("body_too_large"));
        }
        bytes.extend_from_slice(&chunk);
    }
    parse_catalog_body(&bytes).ok_or_else(|| FetchFailure::new("invalid_response"))
}

pub(crate) async fn openrouter_catalog(
    repo: &ConfigRepository,
    catalog: &Arc<OpenRouterCatalog>,
) -> anyhow::Result<OpenRouterCatalogResponse> {
    let config = repo
        .get_json_setting::<ModelCatalogSettings>(ModelCatalogSettings::KEY)
        .await?
        .unwrap_or_default();
    config.validate().map_err(anyhow::Error::msg)?;
    if !config.automatic {
        return Ok(disabled_response());
    }
    Ok(catalog.automatic_response().await)
}

pub(crate) async fn openrouter_refresh(
    repo: &ConfigRepository,
    catalog: &Arc<OpenRouterCatalog>,
) -> anyhow::Result<OpenRouterRefreshOutcome> {
    let config = repo
        .get_json_setting::<ModelCatalogSettings>(ModelCatalogSettings::KEY)
        .await?
        .unwrap_or_default();
    config.validate().map_err(anyhow::Error::msg)?;
    if !config.automatic {
        return Ok(OpenRouterRefreshOutcome::Updated(disabled_response()));
    }
    match catalog.manual_refresh().await {
        ManualRefreshOutcome::Refreshed => Ok(OpenRouterRefreshOutcome::Updated(
            catalog.automatic_response().await,
        )),
        ManualRefreshOutcome::Disabled => {
            Ok(OpenRouterRefreshOutcome::Updated(disabled_response()))
        }
        ManualRefreshOutcome::RateLimited { retry_at } => {
            Ok(OpenRouterRefreshOutcome::RateLimited { retry_at })
        }
    }
}
