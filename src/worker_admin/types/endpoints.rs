use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    config::NativeApi,
    db::{self, EndpointPlan, EndpointProvider, EndpointRegion},
};

// Issue #759 P1: the canonical ChatGPT subscription window envelope lives in a
// sibling file so `endpoints.rs` keeps its owned request/response types focused.
#[path = "subscription_windows.rs"]
mod subscription_windows;
pub use subscription_windows::*;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ModelCatalogQuery {
    /// Issue #1032: optionally scope the endpoint model catalog to one
    /// protocol. Omitted keeps the endpoint's own protocol semantics (an
    /// `auto` endpoint returns the deduplicated union of its catalogs).
    #[serde(default)]
    pub native_api: Option<NativeApi>,
}

#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct EndpointApiKeyRequest {
    pub key_label: String,
    pub api_key: String,
    pub enabled: Option<bool>,
    #[serde(default)]
    /// Stable key identity; when omitted or null the key is matched by key_label on update
    pub key_id: Option<Uuid>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct EndpointRequest {
    pub scope: String,
    pub owner_user_id: Option<i64>,
    pub name: String,
    #[serde(default)]
    pub provider: EndpointProvider,
    #[serde(default)]
    pub provider_region: Option<EndpointRegion>,
    /// Issue #599 R2a: requested upstream plan. Omitted keeps the stored
    /// credential state; `platform_api_key` is always accepted (and clears
    /// any stored OAuth token on update); `chatgpt_subscription` requires
    /// the R2b OAuth login flow and is rejected until it lands.
    #[serde(default)]
    pub plan: Option<EndpointPlan>,
    /// Issue #637: free-form service-tier override. `None`/blank inherits
    /// (no override); a model-route target override wins over this value.
    #[serde(default)]
    pub service_tier: Option<String>,
    pub base_url: String,
    /// Legacy single-key field. Every provider except OpenAI requires at
    /// least one API key; an OpenAI endpoint may be saved without any key so
    /// the ChatGPT device login can be completed first.
    pub api_key: String,
    /// Issue #589: optional OpenAI Admin API key, accepted only for the
    /// OpenAI provider. `None` (omitted) keeps the stored value on PATCH
    /// (`None` on create means unset); `Some("")`/whitespace clears it;
    /// `Some(key)` replaces it. A non-OpenAI provider rejects a non-empty
    /// value and always clears any stored key. Server-side only: responses
    /// expose just `has_admin_api_key`.
    #[serde(default)]
    pub admin_api_key: Option<String>,
    #[serde(default)]
    /// Per-key rows. Every provider except OpenAI requires at least one key
    /// row; an OpenAI endpoint may be saved with no key row at all, and an
    /// update that submits none keeps the stored keys.
    pub api_keys: Vec<EndpointApiKeyRequest>,
    #[serde(default)]
    pub key_lb_enabled: bool,
    pub protocol_mode: EndpointProtocolMode,
    pub native_api_override: Option<NativeApi>,
    pub enabled: Option<bool>,
    #[serde(default)]
    pub mcp_enabled: Option<bool>,
    /// Issue #368 Phase B: outbound proxy default (full URL with optional
    /// userinfo). `None` (omitted/null) means keep on PATCH / direct on
    /// create; `Some("")` (empty/whitespace) means clear to direct;
    /// `Some(url)` must use `http/https/socks5/socks5h`.
    #[serde(default)]
    pub proxy_url: Option<String>,
    /// Issue #368 Phase B: carry hint for the proxy secret. Accepted for
    /// forward-compat with the masked frontend input; the server ignores it
    /// for logic and uses the stored value when `proxy_url` is omitted.
    #[serde(default)]
    pub has_proxy_url: Option<bool>,
    /// Issue #392 Phase K: endpoint default windows (`[{start,end}]` `HH:MM`).
    /// `None` (omitted) keeps the stored value on PATCH; `Some([])`
    /// means all-day; `Some([...])` replaces after validation.
    #[serde(default)]
    pub active_windows: Option<Vec<db::ActiveWindow>>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum EndpointProtocolMode {
    Auto,
    Manual,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct EndpointSettingRequest {
    pub endpoint_id: Option<Uuid>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ConversationEndpointOverrideRequest {
    pub endpoint_id: Uuid,
    pub endpoint_key_id: Option<Uuid>,
}

#[derive(Debug, Clone, Copy, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SessionAffinityState {
    Unbound,
    Active,
    StaleEndpoint,
    StaleKey,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SessionAffinityStatus {
    pub state: SessionAffinityState,
    pub rule_id: Option<Uuid>,
    pub endpoint_id: Option<Uuid>,
    pub endpoint_name: Option<String>,
    pub key_id: Option<Uuid>,
    pub key_label: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SessionAffinityResetResponse {
    pub cleared: bool,
    pub cleared_count: u32,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SessionRouteOptionsResponse {
    pub conversation_id: Uuid,
    pub current_endpoint_id: Option<Uuid>,
    pub current_endpoint_key_id: Option<Uuid>,
    pub current_endpoint_key_label: Option<String>,
    pub override_endpoint_id: Option<Uuid>,
    pub override_endpoint_key_id: Option<Uuid>,
    pub override_endpoint_key_label: Option<String>,
    pub options: Vec<db::SessionRouteOption>,
    pub affinity: SessionAffinityStatus,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct TablePageQuery {
    pub first: Option<i64>,
    pub rows: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct EndpointPageResponse {
    pub total: i64,
    pub endpoints: Vec<db::ProviderEndpoint>,
    pub first: i64,
    pub rows: i64,
}

impl From<db::EndpointPage> for EndpointPageResponse {
    fn from(value: db::EndpointPage) -> Self {
        Self {
            total: value.total,
            endpoints: value.endpoints,
            first: value.first,
            rows: value.rows,
        }
    }
}

/// Issue #993 P1: the upstream model identifiers one endpoint advertises.
/// Sorted and de-duplicated. A discovery failure is a bounded admin error
/// and never blocks editing the target that points at the endpoint.
/// Issue #1004 P1: a ChatGPT subscription endpoint answers from the Codex
/// model table instead of an upstream discovery call.
#[derive(Debug, Serialize, ToSchema)]
pub struct EndpointModelsResponse {
    pub models: Vec<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct EndpointTestResponse {
    pub ok: bool,
    pub status: Option<u16>,
    #[schema(value_type = u64)]
    pub duration_ms: u128,
    pub model_count: Option<usize>,
    pub native_api: Option<String>,
    pub native_api_source: Option<String>,
    /// Issue #1004 P1: a ChatGPT subscription endpoint is probed with its
    /// device credential (token refresh plus the Codex usage GET), so the
    /// message reports a credential check and not a generation probe.
    pub message: String,
}

/// Issue #599 R2b: per-endpoint ChatGPT OAuth login state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum OAuthLoginStatus {
    Pending,
    Complete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum EndpointOAuthState {
    NotLoggedIn,
    Valid,
    Expired,
    Invalidated,
}

/// Issue #599 R2b: device-code login start. The admin UI shows `user_code` and
/// `verification_uri`, then polls the device poll route at `interval_seconds`
/// (plus a small safety margin).
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OAuthDeviceStartResponse {
    pub flow_id: Uuid,
    pub user_code: String,
    pub verification_uri: String,
    pub interval_seconds: u64,
    pub expires_in_seconds: u64,
}

/// Issue #599 R2b: reference to one pending per-endpoint login flow.
#[derive(Debug, Deserialize, ToSchema)]
pub struct OAuthFlowRequest {
    pub flow_id: Uuid,
}

/// Issue #599 R2b: login poll result. `pending` means ChatGPT has not accepted
/// the device code yet; `complete` carries the freshly stamped endpoint.
#[derive(Debug, Serialize, ToSchema)]
pub struct OAuthLoginResponse {
    pub flow_id: Uuid,
    pub status: OAuthLoginStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<db::ProviderEndpoint>,
}

/// Issue #599 R2b: browser login start. The operator opens `authorize_url` and
/// pastes the URL the browser lands on (the registered `redirect_uri`) back
/// into the complete route.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OAuthBrowserStartResponse {
    pub flow_id: Uuid,
    pub authorize_url: String,
    pub redirect_uri: String,
    pub expires_in_seconds: u64,
}

/// Issue #599 R2b: browser login completion. `redirect_url` is the full URL
/// (or bare query string) the browser landed on after ChatGPT redirected to
/// `redirect_uri`.
#[derive(Debug, Deserialize, ToSchema)]
pub struct OAuthBrowserCompleteRequest {
    pub flow_id: Uuid,
    pub redirect_url: String,
}

/// Issue #599 R2b: stored-token state for the login UI. `expires_at`/`expired`
/// drive the refresh-on-expiry display; no secret is ever echoed.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct EndpointOAuthStatusResponse {
    pub endpoint_id: Uuid,
    pub plan: EndpointPlan,
    pub has_oauth_token: bool,
    pub expires_at: Option<DateTime<Utc>>,
    pub expired: bool,
    pub state: EndpointOAuthState,
}

#[derive(Debug, Deserialize, Serialize, ToSchema)]
pub struct RealtimeClientSecretRequest {
    pub session: serde_json::Value,
    pub expires_after: Option<RealtimeClientSecretExpiresAfter>,
}

#[derive(Debug, Deserialize, Serialize, ToSchema)]
pub struct RealtimeClientSecretExpiresAfter {
    pub anchor: Option<String>,
    pub seconds: u32,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RealtimeClientSecretResponse {
    pub value: String,
    pub expires_at: u64,
    pub session: serde_json::Value,
}
