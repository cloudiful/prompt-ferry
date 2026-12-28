//! Issue #599 R2c: the ChatGPT (Codex) private-interface mapping layer.
//!
//! Everything that knows about `chatgpt.com` private endpoints lives here: the
//! Codex backend URL, the ChatGPT auth headers, the Codex model table, the
//! display-only quota windows, and the OAuth token refresh used by the request
//! path. Interface drift therefore stays a single-file change.
//!
//! The runtime request path (`worker::runtime::ai`) reaches these helpers
//! through `worker_admin::chatgpt_backend`, the same way it already uses
//! `worker_admin::token_plan_cache`; no secret is ever logged or echoed.
//! Access-token claim decoding lives in the adjacent `codex_claims` module,
//! and the R2f.1 request-context headers in `codex_request_headers`.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, Weak};
use std::time::Duration;

use chrono::{DateTime, Utc};
use reqwest::{Client, RequestBuilder};
use serde_json::Value;
use uuid::Uuid;

use super::chatgpt_quota_windows;
use super::codex_claims;
use super::oauth_client::{
    CHATGPT_ISSUER, ChatgptOAuthError, OAuthTokenResponse, refresh_chatgpt_tokens,
};
use crate::db::{ConfigRepository, EndpointOAuthToken, EndpointOAuthTokenSet};

/// Codex backend root (the `/codex/responses` path is appended by the mapper).
pub const CHATGPT_BACKEND_BASE_URL: &str = "https://chatgpt.com/backend-api";
/// Deployment override for the Codex backend root (integration tests and
/// air-gapped fronting). Read per call so tests can point it at a double.
pub const CHATGPT_BACKEND_URL_ENV: &str = "PROMPT_FERRY_CHATGPT_BACKEND_URL";
/// Codex backend Responses path (streaming turns).
pub const CHATGPT_CODEX_RESPONSES_PATH: &str = "/codex/responses";
/// Codex backend unary history-compaction path.
pub const CHATGPT_CODEX_COMPACT_PATH: &str = "/codex/responses/compact";
/// OAuth issuer override (login + token refresh), shared with R2b.
const CHATGPT_ISSUER_ENV: &str = "PROMPT_FERRY_CHATGPT_OAUTH_ISSUER";
/// Client marker mirrored from the R2b login flow (Codex/opencode contract).
const CHATGPT_ORIGINATOR: &str = "opencode";
/// Quota endpoint candidates, in preference order. `wham/usage` is what the
/// current Codex CLI calls; `codex/usage` is the older compatibility path.
const CHATGPT_USAGE_PATHS: [&str; 2] = ["/wham/usage", "/codex/usage"];
const DEFAULT_TOKEN_TTL_SECONDS: i64 = 3600;
const MIN_TOKEN_TTL_SECONDS: i64 = 60;
const MAX_TOKEN_TTL_SECONDS: i64 = 60 * 60 * 24 * 30;
const MESSAGE_LIMIT: usize = 240;

static REFRESH_LOCKS: LazyLock<Mutex<HashMap<Uuid, Weak<tokio::sync::Mutex<()>>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Default Codex backend model, used only when the request carries no model
/// name at all. Unknown names pass through untouched so the subscription
/// backend returns the true model error instead of a misleading rewrite.
pub const DEFAULT_CODEX_MODEL: &str = "gpt-6-sol";
/// Codex backend model ids accepted by the ChatGPT subscription backend.
static CODEX_MODELS: [&str; 15] = [
    "gpt-6-astra",
    "gpt-6-sol",
    "gpt-6-luna",
    "gpt-5.6-sol",
    "gpt-5.6-terra",
    "gpt-5.6-luna",
    "gpt-5.2",
    "gpt-5.2-codex",
    "gpt-5.1",
    "gpt-5.1-codex",
    "gpt-5.1-codex-max",
    "gpt-5.1-codex-mini",
    "gpt-5-codex",
    "gpt-5",
    "codex-mini-latest",
];
/// Reasoning-effort suffixes appended to a Codex model id by Codex-style
/// clients; they are folded into the base model (reasoning effort itself stays
/// in the request body).
const REASONING_EFFORT_SUFFIXES: [&str; 6] =
    ["-none", "-minimal", "-low", "-medium", "-high", "-xhigh"];

/// Codex backend root for this deployment.
pub fn chatgpt_backend_base_url() -> String {
    std::env::var(CHATGPT_BACKEND_URL_ENV)
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| CHATGPT_BACKEND_BASE_URL.to_string())
}

/// Map a prepared Responses-native upstream path onto the Codex backend.
/// `None` means the path has no Codex backend equivalent (the caller must
/// report a clear protocol error instead of forwarding it).
pub fn chatgpt_codex_path(native_path: &str) -> Option<&'static str> {
    match native_path {
        "/v1/responses" => Some(CHATGPT_CODEX_RESPONSES_PATH),
        "/v1/responses/compact" => Some(CHATGPT_CODEX_COMPACT_PATH),
        _ => None,
    }
}

/// Full Codex backend URL for a prepared Responses-native path.
pub fn chatgpt_codex_url(native_path: &str) -> Option<String> {
    chatgpt_codex_path(native_path).map(|path| format!("{}{path}", chatgpt_backend_base_url()))
}

/// Normalize a caller model onto a Codex backend model id.
///
/// Known Codex ids (and their `-low`/`-high`-style reasoning-effort variants)
/// pass through with the suffix folded into the base id; anything else passes
/// through unchanged so the subscription backend returns the true model error
/// instead of a misleading rewrite. A leading `provider/` segment is dropped
/// first, and an empty model falls back to [`DEFAULT_CODEX_MODEL`].
pub fn normalize_codex_model(requested: &str) -> Cow<'_, str> {
    let name = requested.trim();
    let name = name.rsplit('/').next().unwrap_or(name).trim();
    if name.is_empty() {
        return Cow::Borrowed(DEFAULT_CODEX_MODEL);
    }
    if let Some(known) = known_codex_model(name) {
        return Cow::Borrowed(known);
    }
    for suffix in REASONING_EFFORT_SUFFIXES {
        if let Some(base) = name.strip_suffix(suffix)
            && let Some(known) = known_codex_model(base)
        {
            return Cow::Borrowed(known);
        }
    }
    Cow::Borrowed(name)
}

fn known_codex_model(name: &str) -> Option<&'static str> {
    CODEX_MODELS
        .iter()
        .find(|model| model.eq_ignore_ascii_case(name))
        .copied()
}

/// The Codex model table the subscription backend serves.
///
/// Issue #1004 P1: a ChatGPT subscription endpoint has no model listing
/// endpoint, so the admin model discovery answers from this table instead of
/// calling the Platform `/v1/models` route. The list is the known Codex
/// vocabulary, not a live account-specific discovery.
pub fn codex_models() -> &'static [&'static str] {
    &CODEX_MODELS
}

/// Responses parameters the ChatGPT (Codex) subscription backend rejects.
///
/// Its accepted body is the Codex CLI's own request shape — `model`,
/// `instructions`, `input`, `tools`, `tool_choice`, `parallel_tool_calls`,
/// `reasoning`, `store`, `stream`, `stream_options`, `include`,
/// `service_tier`, `prompt_cache_key`, `text`, `client_metadata`,
/// `access_programs`. An output cap has no equivalent there, so a
/// caller-supplied one is dropped instead of forwarded: `/codex/responses`
/// answers `400 {"detail":"Unsupported parameter: max_output_tokens"}`.
const CODEX_UNSUPPORTED_PARAMS: [&str; 1] = ["max_output_tokens"];

/// Rewrite a Responses request body for the Codex backend: normalize `model`,
/// force the stateless `store: false` flag, and drop the Responses parameters
/// the subscription backend rejects. Borrows the original bytes when nothing
/// changes (prefix-cache stable), so an already-normalized body is forwarded
/// byte-for-byte.
pub fn normalize_codex_request_body<'a>(body: &'a [u8]) -> Cow<'a, [u8]> {
    let Ok(mut value) = serde_json::from_slice::<Value>(body) else {
        return Cow::Borrowed(body);
    };
    let Some(object) = value.as_object_mut() else {
        return Cow::Borrowed(body);
    };
    let mut changed = false;
    if let Some(model) = object.get("model").and_then(Value::as_str) {
        let normalized = normalize_codex_model(model).into_owned();
        if normalized != model {
            object.insert("model".to_string(), Value::String(normalized));
            changed = true;
        }
    }
    if object.get("store") != Some(&Value::Bool(false)) {
        object.insert("store".to_string(), Value::Bool(false));
        changed = true;
    }
    for parameter in CODEX_UNSUPPORTED_PARAMS {
        if object.remove(parameter).is_some() {
            changed = true;
        }
    }
    if changed {
        Cow::Owned(serde_json::to_vec(&value).unwrap_or_else(|_| body.to_vec()))
    } else {
        Cow::Borrowed(body)
    }
}

/// ChatGPT account id carried by the access-token JWT (`chatgpt_account_id`,
/// top level or under the `https://api.openai.com/auth` claim). `None` when
/// the token is opaque or malformed; the request is still attempted.
pub fn codex_account_id_from_access_token(access_token: &str) -> Option<String> {
    codex_claims::account_id_from_access_token(access_token)
}

/// ChatGPT subscription credential resolved for one request. `refreshed`
/// tracks whether the access token already came from a refresh, so the 401
/// retry never refreshes twice for the same turn.
#[derive(Clone)]
pub struct CodexAuth {
    pub access_token: String,
    pub account_id: Option<String>,
    pub refreshed: bool,
}

impl CodexAuth {
    pub fn new(access_token: String, refreshed: bool) -> Self {
        Self {
            account_id: codex_account_id_from_access_token(&access_token),
            access_token,
            refreshed,
        }
    }
}

impl std::fmt::Debug for CodexAuth {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CodexAuth")
            .field("access_token", &"<redacted>")
            .field("account_id", &self.account_id)
            .field("refreshed", &self.refreshed)
            .finish()
    }
}

/// ChatGPT auth headers for backend requests: bearer access token, the
/// account binding header (when the token claims it), and the client marker.
pub fn with_codex_headers(
    builder: RequestBuilder,
    access_token: &str,
    account_id: Option<&str>,
) -> RequestBuilder {
    let builder = builder
        .bearer_auth(access_token)
        .header("originator", CHATGPT_ORIGINATOR)
        .header(
            reqwest::header::USER_AGENT,
            format!("prompt-ferry/{}", env!("CARGO_PKG_VERSION")),
        );
    match account_id.filter(|value| !value.is_empty()) {
        Some(account_id) => builder.header("chatgpt-account-id", account_id),
        None => builder,
    }
}

/// Request-path Codex headers beyond auth (issue #599 R2f.1). The presence
/// rules and the residency claim live in the adjacent `codex_request_headers`
/// module so this mapping layer stays bounded; the public path is kept here for
/// the runtime request builder.
pub use super::codex_request_headers::with_codex_request_headers;

/// One display-only ChatGPT rate-limit window (percent based).
#[derive(Debug, Clone, PartialEq)]
pub struct ChatgptQuotaWindow {
    pub used_percent: Option<f64>,
    pub limit_window_seconds: Option<i64>,
    pub reset_after_seconds: Option<i64>,
    pub reset_at: Option<DateTime<Utc>>,
}

/// Display-only ChatGPT subscription quota snapshot. Never feeds routing:
/// the token-plan weight cache and quota failover are untouched.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatgptQuota {
    pub plan_type: Option<String>,
    pub limit_reached: Option<bool>,
    pub primary: Option<ChatgptQuotaWindow>,
    pub secondary: Option<ChatgptQuotaWindow>,
    pub has_credits: Option<bool>,
    pub unlimited_credits: Option<bool>,
    pub credits_balance: Option<String>,
}

#[derive(Debug)]
pub enum ChatgptBackendError {
    /// No stored token for the endpoint (or a repository failure).
    NotConfigured(String),
    InvalidGrant(String),
    /// The ChatGPT quota operation exceeded its HTTP request timeout.
    Timeout,
    /// The ChatGPT backend rejected or could not serve the request.
    Upstream {
        status: Option<u16>,
        message: String,
    },
}

impl std::fmt::Display for ChatgptBackendError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotConfigured(message) | Self::InvalidGrant(message) => {
                formatter.write_str(message)
            }
            Self::Timeout => formatter.write_str("ChatGPT quota request timed out"),
            Self::Upstream { status, message } => match status {
                Some(status) => write!(formatter, "{message} (HTTP {status})"),
                None => formatter.write_str(message),
            },
        }
    }
}

impl std::error::Error for ChatgptBackendError {}

impl From<ChatgptOAuthError> for ChatgptBackendError {
    fn from(error: ChatgptOAuthError) -> Self {
        match error {
            ChatgptOAuthError::InvalidGrant(message) => Self::InvalidGrant(message),
            ChatgptOAuthError::RateLimited(message) => Self::Upstream {
                status: Some(429),
                message: truncate(&message),
            },
            ChatgptOAuthError::Upstream { status, message } => Self::Upstream {
                status,
                message: truncate(&message),
            },
            other => Self::Upstream {
                status: None,
                message: truncate(&other.to_string()),
            },
        }
    }
}

/// ChatGPT OAuth issuer for this deployment (login + token refresh).
pub fn chatgpt_oauth_issuer() -> String {
    std::env::var(CHATGPT_ISSUER_ENV)
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| CHATGPT_ISSUER.to_string())
}

/// Access-token expiry for a `expires_in` value, using the same clamp as the
/// R2b login persistence (60s ..= 30d, default 1h).
pub fn token_expiry(expires_in_seconds: Option<u64>) -> DateTime<Utc> {
    let ttl_seconds = expires_in_seconds
        .and_then(|seconds| i64::try_from(seconds).ok())
        .unwrap_or(DEFAULT_TOKEN_TTL_SECONDS)
        .clamp(MIN_TOKEN_TTL_SECONDS, MAX_TOKEN_TTL_SECONDS);
    Utc::now() + chrono::Duration::seconds(ttl_seconds)
}

pub fn access_token_expired(expires_at: Option<DateTime<Utc>>) -> bool {
    expires_at.is_some_and(|expires_at| expires_at <= Utc::now())
}

/// Fetch the display-only subscription quota. Prefers `wham/usage` and falls
/// back to the older `codex/usage` path when the endpoint moved.
pub async fn fetch_chatgpt_quota(
    client: &Client,
    access_token: &str,
    account_id: Option<&str>,
) -> Result<ChatgptQuota, ChatgptBackendError> {
    fetch_chatgpt_quota_at(
        client,
        &chatgpt_backend_base_url(),
        access_token,
        account_id,
    )
    .await
}

async fn fetch_chatgpt_quota_at(
    client: &Client,
    base: &str,
    access_token: &str,
    account_id: Option<&str>,
) -> Result<ChatgptQuota, ChatgptBackendError> {
    let mut last_status = None;
    for path in CHATGPT_USAGE_PATHS {
        let response = with_codex_headers(
            client
                .get(format!("{base}{path}"))
                .timeout(QUOTA_REQUEST_TIMEOUT),
            access_token,
            account_id,
        )
        .send()
        .await
        .map_err(|error| {
            if error.is_timeout() {
                ChatgptBackendError::Timeout
            } else {
                ChatgptBackendError::Upstream {
                    status: error.status().map(|status| status.as_u16()),
                    message: truncate(&error.to_string()),
                }
            }
        })?;
        let status = response.status();
        let body = response.text().await.map_err(|error| {
            if error.is_timeout() {
                ChatgptBackendError::Timeout
            } else {
                ChatgptBackendError::Upstream {
                    status: Some(status.as_u16()),
                    message: "ChatGPT usage response body could not be read".to_string(),
                }
            }
        })?;
        if status.is_success() {
            let value = serde_json::from_str::<Value>(&body).map_err(|_| {
                ChatgptBackendError::Upstream {
                    status: Some(status.as_u16()),
                    message: "ChatGPT usage response was not valid JSON".to_string(),
                }
            })?;
            if !value.is_object() {
                return Err(ChatgptBackendError::Upstream {
                    status: Some(status.as_u16()),
                    message: "ChatGPT usage response was not a JSON object".to_string(),
                });
            }
            return Ok(parse_chatgpt_quota(&value));
        }
        if matches!(status.as_u16(), 404 | 405) {
            last_status = Some(status);
            continue;
        }
        return Err(ChatgptBackendError::Upstream {
            status: Some(status.as_u16()),
            message: if body.trim().is_empty() {
                format!("ChatGPT usage request failed with HTTP {status}")
            } else {
                truncate(body.trim())
            },
        });
    }
    Err(ChatgptBackendError::Upstream {
        status: last_status.map(|status| status.as_u16()),
        message: "ChatGPT usage endpoint is not available".to_string(),
    })
}

/// Parse the `wham/usage` / `codex/usage` payload. Missing sections degrade to
/// `None` instead of failing the display.
pub fn parse_chatgpt_quota(value: &Value) -> ChatgptQuota {
    let rate_limit = value.get("rate_limit");
    let credits = value.get("credits");
    ChatgptQuota {
        plan_type: string_field(value, "plan_type"),
        limit_reached: rate_limit
            .and_then(|rate_limit| rate_limit.get("limit_reached"))
            .and_then(Value::as_bool),
        primary: rate_limit
            .and_then(|rate_limit| rate_limit.get("primary_window"))
            .and_then(chatgpt_quota_windows::parse_window),
        secondary: rate_limit
            .and_then(|rate_limit| rate_limit.get("secondary_window"))
            .and_then(chatgpt_quota_windows::parse_window),
        has_credits: credits
            .and_then(|credits| credits.get("has_credits"))
            .and_then(Value::as_bool),
        unlimited_credits: credits
            .and_then(|credits| credits.get("unlimited"))
            .and_then(Value::as_bool),
        credits_balance: credits
            .and_then(|credits| credits.get("balance"))
            .and_then(Value::as_str)
            .map(str::to_string),
    }
}

fn string_field(value: &Value, field: &str) -> Option<String> {
    value
        .get(field)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// Resolve a usable ChatGPT access token for one endpoint.
///
/// Issue #1004 P1: the admin credential probe and the quota service share
/// this path, so an expired token is refreshed (and the rotated credential
/// persisted) exactly once per probe. The token itself never leaves the
/// request path: it is only used as a bearer credential.
pub async fn resolve_subscription_access_token(
    repository: &ConfigRepository,
    client: &Client,
    endpoint_id: Uuid,
    stored: &EndpointOAuthToken,
) -> Result<(String, Option<String>), ChatgptBackendError> {
    if stored.invalidated_at.is_some() {
        return Err(invalidated_login_error());
    }
    if stored.contributed || stored.endpoint_id != endpoint_id {
        return Err(invalidated_login_error());
    }
    let access_token = if access_token_expired(stored.expires_at) {
        refresh_expired_endpoint_token(repository, client, Credential::Endpoint(endpoint_id))
            .await?
            .access_token
    } else {
        stored.access_token.clone()
    };
    let account_id = codex_account_id_from_access_token(&access_token);
    Ok((access_token, account_id))
}

pub(super) async fn fetch_probe_quota(
    repository: &ConfigRepository,
    client: &Client,
    endpoint: &crate::db::UnifiedProviderEndpoint,
    target_id: Option<Uuid>,
) -> Result<ChatgptQuota, ChatgptBackendError> {
    let credential = Credential::Probe {
        endpoint_id: endpoint.endpoint_id,
        updated_at: endpoint.updated_at,
        target_id,
    };
    let stored = credential.load(repository).await?;
    if stored.invalidated_at.is_some() {
        return Err(invalidated_login_error());
    }
    fetch_credential_quota(repository, client, credential, &stored).await
}

pub async fn fetch_stored_endpoint_quota(
    repository: &ConfigRepository,
    client: &Client,
    endpoint_id: Uuid,
    stored: &EndpointOAuthToken,
) -> Result<ChatgptQuota, ChatgptBackendError> {
    if stored.invalidated_at.is_some() {
        return Err(invalidated_login_error());
    }
    fetch_credential_quota(
        repository,
        client,
        Credential::Endpoint(endpoint_id),
        stored,
    )
    .await
}

pub(crate) async fn fetch_credential_quota(
    repository: &ConfigRepository,
    client: &Client,
    credential: Credential,
    stored: &EndpointOAuthToken,
) -> Result<ChatgptQuota, ChatgptBackendError> {
    if stored.endpoint_id != credential.id()
        || stored.contributed != matches!(credential, Credential::Contribution { .. })
    {
        return Err(invalidated_login_error());
    }
    let (mut access_token, mut account_id, refreshed) = if access_token_expired(stored.expires_at) {
        let tokens = refresh_expired_endpoint_token(repository, client, credential).await?;
        let account_id = codex_account_id_from_access_token(&tokens.access_token);
        (tokens.access_token, account_id, true)
    } else {
        let account_id = codex_account_id_from_access_token(&stored.access_token);
        (stored.access_token.clone(), account_id, false)
    };
    let fetch = async |token: &str, account: Option<&str>| {
        if !credential.available(repository).await {
            return Err(invalidated_login_error());
        }
        if stored.contributed {
            fetch_chatgpt_quota_at(client, CHATGPT_BACKEND_BASE_URL, token, account).await
        } else {
            fetch_chatgpt_quota(client, token, account).await
        }
    };
    match fetch(&access_token, account_id.as_deref()).await {
        Ok(quota) => Ok(quota),
        Err(ChatgptBackendError::Upstream {
            status: Some(401), ..
        }) if !refreshed => {
            let tokens =
                refresh_rejected_endpoint_token(repository, client, credential, &access_token)
                    .await?;
            access_token = tokens.access_token;
            account_id = codex_account_id_from_access_token(&access_token);
            fetch(&access_token, account_id.as_deref()).await
        }
        Err(error) => Err(error),
    }
}

fn endpoint_refresh_lock(endpoint_id: Uuid) -> Arc<tokio::sync::Mutex<()>> {
    let mut locks = REFRESH_LOCKS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    locks.retain(|_, lock| lock.strong_count() > 0);
    if let Some(lock) = locks.get(&endpoint_id).and_then(Weak::upgrade) {
        return lock;
    }
    let lock = Arc::new(tokio::sync::Mutex::new(()));
    locks.insert(endpoint_id, Arc::downgrade(&lock));
    lock
}

fn invalidated_login_error() -> ChatgptBackendError {
    ChatgptBackendError::InvalidGrant(
        "ChatGPT subscription session has ended; complete the OAuth login again".to_string(),
    )
}

fn current_token_response(token: EndpointOAuthToken) -> OAuthTokenResponse {
    OAuthTokenResponse {
        access_token: token.access_token,
        refresh_token: Some(token.refresh_token),
        expires_in_seconds: None,
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Credential {
    Endpoint(Uuid),
    Probe {
        endpoint_id: Uuid,
        updated_at: DateTime<Utc>,
        target_id: Option<Uuid>,
    },
    Contribution {
        user: Option<i64>,
        endpoint_id: Uuid,
        account_id: Uuid,
        owner_user_id: i64,
        revision: Uuid,
    },
    LegacyContribution {
        endpoint_id: Uuid,
        account_id: Uuid,
        owner_user_id: i64,
    },
}

impl Credential {
    fn id(self) -> Uuid {
        match self {
            Self::Endpoint(id)
            | Self::Probe {
                endpoint_id: id, ..
            } => id,
            Self::Contribution { account_id, .. } => account_id,
            Self::LegacyContribution { endpoint_id, .. } => endpoint_id,
        }
    }

    pub(crate) async fn available(self, repository: &ConfigRepository) -> bool {
        match self {
            Self::Endpoint(_) | Self::Probe { .. } => true,
            Self::Contribution {
                user,
                endpoint_id,
                account_id,
                owner_user_id,
                revision,
            } => repository
                .contribution_available(user, endpoint_id, account_id, owner_user_id, revision)
                .await
                .unwrap_or(false),
            Self::LegacyContribution {
                endpoint_id,
                account_id,
                owner_user_id,
                ..
            } => repository
                .legacy_contribution_available(endpoint_id, account_id, owner_user_id)
                .await
                .unwrap_or(false),
        }
    }

    pub(crate) async fn load(
        self,
        repository: &ConfigRepository,
    ) -> Result<EndpointOAuthToken, ChatgptBackendError> {
        let unavailable = || {
            ChatgptBackendError::NotConfigured(
                "ChatGPT subscription credential unavailable".to_string(),
            )
        };
        if !self.available(repository).await {
            return Err(unavailable());
        }
        match self {
            Self::Endpoint(id) => repository.get_endpoint_oauth_token(id).await,
            Self::Probe {
                endpoint_id,
                updated_at,
                target_id,
            } => {
                repository
                    .read_endpoint_oauth_token(endpoint_id, Some((updated_at, target_id)))
                    .await
            }
            Self::Contribution {
                account_id,
                revision,
                ..
            } => repository.public_oauth_token_at(account_id, revision).await,
            Self::LegacyContribution {
                endpoint_id,
                account_id,
                owner_user_id,
                ..
            } => {
                repository
                    .legacy_oauth_token_at(endpoint_id, account_id, owner_user_id)
                    .await
            }
        }
        .map_err(|_| unavailable())?
        .filter(|token| {
            token.endpoint_id == self.id()
                && token.contributed == matches!(self, Self::Contribution { .. })
        })
        .ok_or_else(unavailable)
    }
}

async fn current_replacement_token(
    repository: &ConfigRepository,
    credential: Credential,
    previous: &EndpointOAuthToken,
) -> Result<Option<OAuthTokenResponse>, ChatgptBackendError> {
    let current = credential.load(repository).await?;
    if current.invalidated_at.is_some() {
        return Err(invalidated_login_error());
    }
    if current.access_token != previous.access_token
        || current.refresh_token != previous.refresh_token
    {
        Ok(Some(current_token_response(current)))
    } else {
        Ok(None)
    }
}

/// Refresh the stored OAuth token for an endpoint and persist the rotated
/// credential.
pub async fn refresh_stored_endpoint_token(
    repository: &ConfigRepository,
    client: &Client,
    endpoint_id: Uuid,
) -> Result<OAuthTokenResponse, ChatgptBackendError> {
    refresh_endpoint_token(
        repository,
        client,
        Credential::Endpoint(endpoint_id),
        RefreshMode::Force,
    )
    .await
}

pub(crate) async fn refresh_expired_endpoint_token(
    repository: &ConfigRepository,
    client: &Client,
    credential: Credential,
) -> Result<OAuthTokenResponse, ChatgptBackendError> {
    refresh_endpoint_token(repository, client, credential, RefreshMode::IfExpired).await
}

pub(crate) async fn refresh_rejected_endpoint_token(
    repository: &ConfigRepository,
    client: &Client,
    credential: Credential,
    rejected_access_token: &str,
) -> Result<OAuthTokenResponse, ChatgptBackendError> {
    refresh_endpoint_token(
        repository,
        client,
        credential,
        RefreshMode::Rejected(rejected_access_token),
    )
    .await
}

enum RefreshMode<'a> {
    Force,
    IfExpired,
    Rejected(&'a str),
}

async fn refresh_endpoint_token(
    repository: &ConfigRepository,
    client: &Client,
    credential: Credential,
    mode: RefreshMode<'_>,
) -> Result<OAuthTokenResponse, ChatgptBackendError> {
    let endpoint_id = credential.id();
    let revision = match credential {
        Credential::Endpoint(_)
        | Credential::Probe { .. }
        | Credential::LegacyContribution { .. } => None,
        Credential::Contribution { revision, .. } => Some(revision),
    };
    let refresh_lock = endpoint_refresh_lock(endpoint_id);
    let _refresh_guard = refresh_lock.lock().await;
    let stored = credential.load(repository).await?;
    if stored.invalidated_at.is_some() {
        return Err(invalidated_login_error());
    }
    let reuse_current = match mode {
        RefreshMode::Force => false,
        RefreshMode::IfExpired => !access_token_expired(stored.expires_at),
        RefreshMode::Rejected(rejected_access_token) => {
            stored.access_token != rejected_access_token && !access_token_expired(stored.expires_at)
        }
    };
    if reuse_current {
        return Ok(current_token_response(stored));
    }
    let issuer = if stored.contributed {
        CHATGPT_ISSUER.to_owned()
    } else {
        chatgpt_oauth_issuer()
    };
    if !credential.available(repository).await {
        return Err(invalidated_login_error());
    }
    let refreshed = refresh_chatgpt_tokens(client, &issuer, &stored.refresh_token).await;
    if !credential.available(repository).await {
        return Err(invalidated_login_error());
    }
    let tokens = match refreshed {
        Ok(tokens) => tokens,
        Err(ChatgptOAuthError::InvalidGrant(message)) => {
            let invalidated = repository
                .invalidate_endpoint_oauth_token_if_current(
                    endpoint_id,
                    revision,
                    &stored,
                    Utc::now(),
                )
                .await
                .map_err(|error| {
                    ChatgptBackendError::NotConfigured(truncate(&format!(
                        "failed to record the invalidated ChatGPT OAuth token: {error}"
                    )))
                })?;
            if !invalidated
                && let Some(current) =
                    current_replacement_token(repository, credential, &stored).await?
            {
                return Ok(current);
            }
            return Err(ChatgptBackendError::InvalidGrant(truncate(&message)));
        }
        Err(error) => return Err(error.into()),
    };
    // A refresh response may omit a rotated refresh token; keep the stored one.
    let refresh_token = tokens
        .refresh_token
        .clone()
        .unwrap_or_else(|| stored.refresh_token.clone());
    let persisted = repository
        .replace_endpoint_oauth_token_if_current(
            endpoint_id,
            revision,
            &stored,
            EndpointOAuthTokenSet {
                access_token: tokens.access_token.clone(),
                refresh_token,
                expires_at: Some(token_expiry(tokens.expires_in_seconds)),
            },
        )
        .await
        .map_err(|error| {
            ChatgptBackendError::NotConfigured(truncate(&format!(
                "failed to persist the refreshed ChatGPT OAuth token: {error}"
            )))
        })?;
    if persisted {
        return Ok(tokens);
    }
    current_replacement_token(repository, credential, &stored)
        .await?
        .ok_or_else(|| {
            ChatgptBackendError::NotConfigured(truncate(
                "the ChatGPT OAuth token changed concurrently without a usable credential",
            ))
        })
}

/// Bounded per-request timeout for the quota fetch (display-only path).
pub const QUOTA_REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

fn truncate(message: &str) -> String {
    if message.chars().count() <= MESSAGE_LIMIT {
        return message.to_string();
    }
    let mut truncated = String::new();
    for character in message.chars().take(MESSAGE_LIMIT - 3) {
        truncated.push(character);
    }
    truncated.push_str("...");
    truncated
}

#[cfg(test)]
mod tests;
