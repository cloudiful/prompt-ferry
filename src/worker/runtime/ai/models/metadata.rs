use crate::{
    db::{ConfigRepository, OPENROUTER_MODEL_OFF, RouteCapabilities},
    worker_admin_types::{
        ModelCatalogOverride, ModelCatalogSettings, OpenRouterCatalogModel,
        OpenRouterCatalogResponse, catalog_modality, catalog_price,
    },
};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

const CATALOG_REFRESH_SECS: u64 = 21_600;
const CATALOG_RETRY_SECS: u64 = 300;
const PRIMARY_CATALOG_URL: &str = "https://openrouter.ai/api/v1/models";
const EMBEDDINGS_CATALOG_URL: &str = "https://openrouter.ai/api/v1/embeddings/models";

#[derive(Default)]
struct SourceCache {
    rows: Option<Vec<Value>>,
    due_at: Option<Instant>,
}

impl SourceCache {
    fn due(&self, now: Instant) -> bool {
        self.due_at.is_none_or(|due| now >= due)
    }

    fn record(&mut self, result: Option<Vec<Value>>, now: Instant) {
        match result {
            Some(rows) => {
                self.rows = Some(rows);
                self.due_at = Some(now + Duration::from_secs(CATALOG_REFRESH_SECS));
            }
            None => self.due_at = Some(now + Duration::from_secs(CATALOG_RETRY_SECS)),
        }
    }
}

#[derive(Default)]
struct Cache {
    primary: SourceCache,
    embeddings: SourceCache,
    directory: Option<Arc<Directory>>,
}

#[derive(Default)]
struct Directory {
    full: HashMap<String, Value>,
    short: HashMap<String, Option<String>>,
    folded_full: HashMap<String, Option<String>>,
    folded_short: HashMap<String, Option<String>>,
}

enum Lookup<'a> {
    Found(&'a Value),
    Missing,
    Multiple,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ReferenceLookup {
    Matched(String),
    Missing,
    Ambiguous,
    Disabled,
    CatalogUnavailable,
}

#[derive(Debug, Clone, Copy)]
pub(super) enum ReferenceMode<'a> {
    Auto,
    Off,
    Manual(&'a str),
}

pub(super) fn reference_mode(fields: Option<&RouteCapabilities>) -> ReferenceMode<'_> {
    reference_mode_value(fields.and_then(|f| f.openrouter_model.as_deref()))
}

pub(super) fn reference_mode_value(value: Option<&str>) -> ReferenceMode<'_> {
    match value {
        None => ReferenceMode::Auto,
        Some(OPENROUTER_MODEL_OFF) => ReferenceMode::Off,
        Some(id) => ReferenceMode::Manual(id),
    }
}

impl Directory {
    fn parse_rows(bytes: &[u8]) -> Option<Vec<Value>> {
        let mut body: Value = serde_json::from_slice(bytes).ok()?;
        let rows = body.get_mut("data")?.as_array_mut()?;
        if rows.is_empty() || rows.len() > 8192 {
            return None;
        }
        let mut seen = HashSet::new();
        let mut parsed = Vec::with_capacity(rows.len());
        for row in rows.drain(..) {
            let id = row.get("id")?.as_str()?;
            if id.is_empty() || id.len() > 512 || !seen.insert(id.to_owned()) {
                return None;
            }
            parsed.push(row);
        }
        Some(parsed)
    }

    fn index_entry(map: &mut HashMap<String, Option<String>>, key: String, id: &str) {
        map.entry(key)
            .and_modify(|value| *value = None)
            .or_insert_with(|| Some(id.to_owned()));
    }

    fn extend(&mut self, rows: &[Value]) {
        for row in rows {
            if self.full.len() >= 8192 {
                break;
            }
            let Some(id) = row.get("id").and_then(Value::as_str) else {
                continue;
            };
            let id = id.to_owned();
            if self.full.contains_key(&id) {
                continue;
            }
            let segment = id.split_once('/').map_or(id.as_str(), |(_, s)| s);
            Self::index_entry(&mut self.short, segment.to_owned(), &id);
            Self::index_entry(&mut self.folded_short, segment.to_ascii_lowercase(), &id);
            Self::index_entry(&mut self.folded_full, id.to_ascii_lowercase(), &id);
            self.full.insert(id, row.clone());
        }
    }

    fn combined(primary: Option<&[Value]>, embeddings: Option<&[Value]>) -> Option<Arc<Self>> {
        let mut directory = Self::default();
        if let Some(rows) = primary {
            directory.extend(rows);
        }
        if let Some(rows) = embeddings {
            directory.extend(rows);
        }
        (!directory.full.is_empty()).then(|| Arc::new(directory))
    }

    fn find_exact(&self, id: &str) -> Option<&Value> {
        self.full.get(id)
    }

    fn resolve_folded(&self, map: &HashMap<String, Option<String>>, key: &str) -> Lookup<'_> {
        match map.get(key) {
            Some(Some(id)) => self.full.get(id).map_or(Lookup::Missing, Lookup::Found),
            Some(None) => Lookup::Multiple,
            None => Lookup::Missing,
        }
    }

    fn resolve(&self, input: &str) -> Lookup<'_> {
        if input.contains('/') {
            if let Some(row) = self.full.get(input) {
                return Lookup::Found(row);
            }
            return self.resolve_folded(&self.folded_full, &input.to_ascii_lowercase());
        }
        if let Some(entry) = self.short.get(input) {
            return match entry {
                Some(id) => self.full.get(id).map_or(Lookup::Missing, Lookup::Found),
                None => Lookup::Multiple,
            };
        }
        self.resolve_folded(&self.folded_short, &input.to_ascii_lowercase())
    }

    async fn fetch_body(client: &reqwest::Client, url: &str) -> Option<Vec<u8>> {
        let mut response = client.get(url).send().await.ok()?;
        if !response.status().is_success() {
            return None;
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.ok()? {
            if bytes.len() + chunk.len() > 8 * 1024 * 1024 {
                return None;
            }
            bytes.extend_from_slice(&chunk);
        }
        Some(bytes)
    }

    fn client() -> Option<reqwest::Client> {
        reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(3))
            .build()
            .ok()
    }

    async fn fetch_catalog(client: Option<&reqwest::Client>, url: &str) -> Option<Vec<Value>> {
        let bytes = Self::fetch_body(client?, url).await?;
        Self::parse_rows(&bytes)
    }

    async fn cached() -> Option<Arc<Self>> {
        static CACHE: Mutex<Option<Cache>> = Mutex::const_new(None);
        let mut guard = CACHE.lock().await;
        let now = Instant::now();
        let cache = guard.get_or_insert_with(Cache::default);
        let refresh_primary = cache.primary.due(now);
        let refresh_embeddings = cache.embeddings.due(now);
        if !refresh_primary && !refresh_embeddings {
            return cache.directory.clone();
        }
        let client = Self::client();
        if refresh_primary && refresh_embeddings {
            let (primary, embeddings) = tokio::join!(
                Self::fetch_catalog(client.as_ref(), PRIMARY_CATALOG_URL),
                Self::fetch_catalog(client.as_ref(), EMBEDDINGS_CATALOG_URL),
            );
            let now = Instant::now();
            cache.primary.record(primary, now);
            cache.embeddings.record(embeddings, now);
        } else if refresh_primary {
            let primary = Self::fetch_catalog(client.as_ref(), PRIMARY_CATALOG_URL).await;
            cache.primary.record(primary, Instant::now());
        } else {
            let embeddings = Self::fetch_catalog(client.as_ref(), EMBEDDINGS_CATALOG_URL).await;
            cache.embeddings.record(embeddings, Instant::now());
        }
        let directory = Self::combined(
            cache.primary.rows.as_deref(),
            cache.embeddings.rows.as_deref(),
        );
        cache.directory = directory.clone();
        directory
    }

    fn catalog_models(&self) -> Vec<OpenRouterCatalogModel> {
        let mut models = self
            .full
            .values()
            .filter_map(|row| {
                let id = row["id"].as_str()?.to_owned();
                let fields = RouteCapabilities::extract(row);
                Some(OpenRouterCatalogModel {
                    name: fields.name.unwrap_or_else(|| id.clone()),
                    context_length: fields.context_length,
                    id,
                })
            })
            .collect::<Vec<_>>();
        models.sort_by(|a, b| a.id.cmp(&b.id));
        models
    }
}

pub(super) fn safe_field(field: &str, s: &str) -> bool {
    if field == "supported_parameters" {
        matches!(
            s,
            "tools"
                | "tool_choice"
                | "reasoning"
                | "include_reasoning"
                | "temperature"
                | "top_p"
                | "top_k"
                | "max_tokens"
                | "frequency_penalty"
                | "presence_penalty"
                | "repetition_penalty"
                | "min_p"
                | "top_a"
                | "seed"
                | "stop"
                | "logit_bias"
                | "logprobs"
                | "top_logprobs"
                | "response_format"
                | "structured_outputs"
                | "parallel_tool_calls"
                | "verbosity"
        )
    } else {
        catalog_modality(s, field == "input_modalities")
    }
}

pub(super) fn price(v: &Value) -> Option<(&str, &str)> {
    let p = &v["pricing"];
    let a = p["prompt"].as_str()?;
    let b = p["completion"].as_str()?;
    (catalog_price(a) && catalog_price(b)).then_some((a, b))
}

pub(crate) struct Metadata {
    automatic: bool,
    directory: Option<Arc<Directory>>,
    overrides: HashMap<String, RouteCapabilities>,
}

impl Metadata {
    pub(crate) async fn load(repo: &ConfigRepository) -> Option<Self> {
        let config = repo
            .get_json_setting::<ModelCatalogSettings>(ModelCatalogSettings::KEY)
            .await
            .ok()?
            .unwrap_or_default();
        config.validate().ok()?;
        Some(Self::new(config).await)
    }

    async fn new(config: ModelCatalogSettings) -> Self {
        let automatic = config.automatic;
        Self {
            automatic,
            directory: if automatic {
                Directory::cached().await
            } else {
                None
            },
            overrides: config
                .overrides
                .into_iter()
                .map(|v| (v.id.clone(), v.into()))
                .collect(),
        }
    }

    pub(crate) fn automatic_enabled(&self) -> bool {
        self.automatic
    }

    pub(crate) fn has_directory(&self) -> bool {
        self.directory.is_some()
    }

    pub(super) fn apply(&self, id: &str, v: &mut Value) {
        if id.contains('*') {
            return;
        }
        let entry = self.overrides.get(id);
        let public = if self.automatic {
            self.directory
                .as_ref()
                .and_then(|d| match d.resolve(id) {
                    Lookup::Found(row) => Some(row),
                    Lookup::Missing | Lookup::Multiple => None,
                })
                .unwrap_or(&Value::Null)
        } else {
            &Value::Null
        };
        apply_fields(id, v, entry, public);
    }

    pub(super) fn apply_legacy(&self, id: &str, v: &mut Value) {
        if id.contains('*') {
            return;
        }
        apply_fields(id, v, self.overrides.get(id), &Value::Null);
    }

    pub(super) fn apply_reference(&self, id: &str, reference_id: &str, v: &mut Value) -> bool {
        if id.contains('*') || !self.automatic {
            return false;
        }
        let Some(directory) = &self.directory else {
            return false;
        };
        let Some(row) = directory.find_exact(reference_id) else {
            return false;
        };
        let mut reference = RouteCapabilities::extract(row);
        reference.name = None;
        let supported = safe_list(row, "supported_parameters");
        if let Some(list) = supported {
            v["supported_parameters"] = list;
        }
        apply_fields(id, v, Some(&reference), &Value::Null);
        true
    }

    pub(crate) fn resolve_auto(&self, input: &str) -> ReferenceLookup {
        if !self.automatic {
            return ReferenceLookup::Disabled;
        }
        let Some(directory) = &self.directory else {
            return ReferenceLookup::CatalogUnavailable;
        };
        match directory.resolve(input) {
            Lookup::Found(row) => {
                ReferenceLookup::Matched(row["id"].as_str().unwrap_or(input).to_owned())
            }
            Lookup::Missing => ReferenceLookup::Missing,
            Lookup::Multiple => ReferenceLookup::Ambiguous,
        }
    }

    pub(crate) fn resolve_reference(&self, reference_id: &str) -> ReferenceLookup {
        if !self.automatic {
            return ReferenceLookup::Disabled;
        }
        let Some(directory) = &self.directory else {
            return ReferenceLookup::CatalogUnavailable;
        };
        match directory.find_exact(reference_id) {
            Some(row) => {
                ReferenceLookup::Matched(row["id"].as_str().unwrap_or(reference_id).to_owned())
            }
            None => ReferenceLookup::Missing,
        }
    }
}

pub(crate) async fn openrouter_catalog(
    repo: &ConfigRepository,
) -> anyhow::Result<OpenRouterCatalogResponse> {
    let config = repo
        .get_json_setting::<ModelCatalogSettings>(ModelCatalogSettings::KEY)
        .await?
        .unwrap_or_default();
    config.validate().map_err(anyhow::Error::msg)?;
    if !config.automatic {
        return Ok(OpenRouterCatalogResponse {
            automatic: false,
            available: false,
            models: Vec::new(),
        });
    }
    let Some(directory) = Directory::cached().await else {
        return Ok(OpenRouterCatalogResponse {
            automatic: true,
            available: false,
            models: Vec::new(),
        });
    };
    Ok(OpenRouterCatalogResponse {
        automatic: true,
        available: true,
        models: directory.catalog_models(),
    })
}

impl From<ModelCatalogOverride> for RouteCapabilities {
    fn from(v: ModelCatalogOverride) -> Self {
        Self {
            name: v.name,
            context_length: v.context_length,
            max_completion_tokens: v.max_completion_tokens,
            input_modalities: v.input_modalities,
            output_modalities: v.output_modalities,
            tools: v.tools,
            reasoning: v.reasoning,
            prompt: v.prompt,
            completion: v.completion,
            openrouter_model: None,
        }
    }
}

pub(super) fn apply_fields(
    id: &str,
    v: &mut Value,
    entry: Option<&RouteCapabilities>,
    public: &Value,
) {
    let name = entry
        .and_then(|e| e.name.as_deref())
        .or_else(|| {
            v["name"]
                .as_str()
                .filter(|s| !s.trim().is_empty() && *s != id)
        })
        .or_else(|| {
            public["name"]
                .as_str()
                .filter(|s| !s.trim().is_empty() && s.len() <= 256 && !s.contains(char::is_control))
        })
        .unwrap_or(id);
    v["name"] = name.to_owned().into();
    let positive = |x: &Value| x.as_u64().filter(|n| *n > 0);
    let context = entry
        .and_then(|e| e.context_length)
        .map(u64::from)
        .or_else(|| positive(&v["context_length"]))
        .or_else(|| positive(&v["top_provider"]["context_length"]))
        .or_else(|| positive(&public["context_length"]))
        .or_else(|| positive(&public["top_provider"]["context_length"]));
    if let Some(n) = context {
        v["context_length"] = n.into();
        if entry.is_some_and(|e| e.context_length.is_some()) {
            if !v["top_provider"].is_object() {
                v["top_provider"] = json!({});
            }
            v["top_provider"]["context_length"] = n.into();
        }
    }
    if let Some(n) = entry
        .and_then(|e| e.max_completion_tokens)
        .map(u64::from)
        .or_else(|| positive(&v["top_provider"]["max_completion_tokens"]))
        .or_else(|| positive(&public["top_provider"]["max_completion_tokens"]))
    {
        if !v["top_provider"].is_object() {
            v["top_provider"] = json!({});
        }
        v["top_provider"]["max_completion_tokens"] = n.into();
    }
    for (field, manual) in [
        (
            "input_modalities",
            entry.and_then(|e| e.input_modalities.as_ref()),
        ),
        (
            "output_modalities",
            entry.and_then(|e| e.output_modalities.as_ref()),
        ),
    ] {
        if manual.is_none() && v["architecture"][field].is_array() {
            continue;
        }
        if let Some(list) = manual
            .map(|l| json!(l))
            .or_else(|| safe_list(&public["architecture"], field))
        {
            if !v["architecture"].is_object() {
                v["architecture"] = json!({});
            }
            v["architecture"][field] = list;
        }
    }
    let field = "supported_parameters";
    if !v[field].is_array()
        && let Some(list) = safe_list(public, field)
    {
        v[field] = list;
    }
    for (parameter, flag, related) in [
        (
            "tools",
            entry.and_then(|e| e.tools),
            &["tool_choice", "parallel_tool_calls"][..],
        ),
        (
            "reasoning",
            entry.and_then(|e| e.reasoning),
            &["include_reasoning", "reasoning_effort"][..],
        ),
    ] {
        if let Some(enabled) = flag {
            if !v[field].is_array() {
                v[field] = json!([]);
            }
            if let Some(params) = v[field].as_array_mut() {
                params.retain(|p| {
                    p != parameter
                        && (enabled || !related.contains(&p.as_str().unwrap_or_default()))
                });
                if enabled {
                    params.push(parameter.into());
                }
            }
        }
    }
    for (field, manual) in [
        ("prompt", entry.and_then(|e| e.prompt.as_deref())),
        ("completion", entry.and_then(|e| e.completion.as_deref())),
    ] {
        let Some(amount) = manual
            .or_else(|| amount(v, field))
            .or_else(|| amount(public, field))
            .map(str::to_owned)
        else {
            continue;
        };
        if !v["pricing"].is_object() {
            v["pricing"] = json!({});
        }
        v["pricing"][field] = amount.into();
    }
}

pub(super) fn amount<'a>(v: &'a Value, field: &str) -> Option<&'a str> {
    v["pricing"][field].as_str().filter(|s| catalog_price(s))
}

fn safe_list(v: &Value, field: &str) -> Option<Value> {
    Some(Value::Array(
        v[field]
            .as_array()?
            .iter()
            .filter(|x| x.as_str().is_some_and(|s| safe_field(field, s)))
            .cloned()
            .collect(),
    ))
}
