use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use utoipa::ToSchema;

use super::RouteCapabilities;
use crate::config::NativeApi;
use crate::db::RouteSelectionReason;
use crate::db::types::EndpointApiKey;
use crate::db::types::endpoints::{EndpointProvider, normalize_service_tier};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CompactMode {
    #[default]
    Passthrough,
    SelfSummarize,
    Off,
}

impl CompactMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Passthrough => "passthrough",
            Self::SelfSummarize => "self_summarize",
            Self::Off => "off",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim() {
            "self_summarize" => Self::SelfSummarize,
            "off" => Self::Off,
            _ => Self::Passthrough,
        }
    }

    pub fn is_self_summarize(self) -> bool {
        matches!(self, Self::SelfSummarize)
    }
}

/// Issue #502 Task 5: validate a per-target compact mode. Unknown/empty
/// values fall back to `passthrough` (no new default semantics); the
/// trimmed canonical value is returned for storage.
pub fn normalize_compact_mode(raw: Option<&str>) -> CompactMode {
    let Some(value) = raw.map(str::trim).filter(|v| !v.is_empty()) else {
        return CompactMode::Passthrough;
    };
    CompactMode::parse(value)
}

/// Issue #502 Task 5: resolve the effective compact mode for a target.
/// `None`/empty inherits `passthrough`; explicit values parse leniently.
pub fn resolve_target_compact_mode(raw: Option<&str>) -> CompactMode {
    normalize_compact_mode(raw)
}

/// Issue #637: resolve the effective free-form service-tier override for a
/// route target. A non-empty target override wins; otherwise a non-empty
/// endpoint override is inherited; both blank means no override, so the
/// caller's provider field/default stays intact.
pub fn resolve_service_tier(endpoint: Option<&str>, target: Option<&str>) -> Option<String> {
    normalize_service_tier(target).or_else(|| normalize_service_tier(endpoint))
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ModelRouteRoutingStrategy {
    #[default]
    ResponsesSessionAffinity,
}

impl ModelRouteRoutingStrategy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ResponsesSessionAffinity => "responses_session_affinity",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, ToSchema)]
pub struct StreamDeltaBatchingSettings {
    pub enabled: bool,
    pub flush_window_ms: u64,
    pub max_buffer_chars: usize,
    pub max_buffer_bytes: usize,
    pub flush_on_line_break: bool,
    pub flush_on_sentence_end: bool,
}

impl Default for StreamDeltaBatchingSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            flush_window_ms: 50,
            max_buffer_chars: 160,
            max_buffer_bytes: 1024,
            flush_on_line_break: true,
            flush_on_sentence_end: false,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct RouteConfig {
    pub route_id: uuid::Uuid,
    pub user_id: i64,
    pub model_route_rule_id: Option<uuid::Uuid>,
    pub base_url: String,
    pub api_key: String,
    pub endpoint_key_id: Option<uuid::Uuid>,
    pub endpoint_key_label: Option<String>,
    pub api_keys: Vec<EndpointApiKey>,
    pub key_lb_enabled: bool,
    pub native_api: NativeApi,
    pub upstream_model: Option<String>,
    pub route_selection_reason: RouteSelectionReason,
    pub provider: EndpointProvider,
    /// Issue #637: resolved free-form service-tier override for this route
    /// (model-route target override wins over the endpoint value); `None`
    /// means inherit (leave the caller/provider field untouched).
    pub service_tier: Option<String>,
    // Issue #368 Phase A+D: resolved outbound proxy for this route
    // (`proxy_url_override` ?? endpoint `proxy_url`). `None` means direct.
    // Pooled client selection lives in `worker::runtime::ai::proxy`.
    pub proxy_url: Option<String>,
    // Issue #392 Phase K: developer->system normalization switch for
    // Chat->Chat passthrough. `false` (default) leaves `developer`
    // untouched; `true` rewrites to `system`. Always sent (no omit).
    pub dev_system_normalize: bool,
    // Issue #566: per-target thinking adaptation switch (pre-flight
    // downgrade + reasoning-echo fingerprint retry). `false` (default)
    // keeps the pre-#556 byte-identical passthrough; `true` enables the
    // #562 behavior. Always sent (no omit).
    pub thinking_downgrade_enabled: bool,
    // Issue #464: resolved per-target thinking effort override; None means
    // inherit (follow the caller). `Some(effort)` force-replaces
    // `reasoning_effort` (Chat), `reasoning.effort` (Responses), and
    // `output_config.effort` (Anthropic Messages).
    pub thinking_effort_override: Option<String>,
    // Issue #502 Task 5: resolved per-target compact mode; defaults to
    // `passthrough` (no new default semantics). `self_summarize` triggers
    // ferry-side handoff summarization for non-Responses targets.
    pub compact_mode: CompactMode,
    // Issue #1004 P1: non-secret subscription eligibility. `true` when the
    // endpoint stores a ChatGPT OAuth token, so the route authenticates with
    // the subscription credential instead of a platform API key. The flag is
    // hydrated from the token-id existence query; the token value itself is
    // resolved only in the authentication path.
    pub has_oauth_token: bool,
    /// Issue #1032: resolved per-target embedding dimension override.
    /// `None` inherits the caller's dimensions; `Some(dimensions)` forces
    /// the dimension count for the target. It is an override, never a cap.
    pub embedding_dimensions_override: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ActiveWindow {
    pub start: String,
    pub end: String,
    /// Issue #430: per-window weekdays, 1=Mon..7=Sun. None/empty means every day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<Vec<u8>>, example = json!([1, 2, 3, 4, 5]))]
    pub days: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ModelRouteTarget {
    pub target_id: uuid::Uuid,
    pub rule_id: uuid::Uuid,
    pub endpoint_id: uuid::Uuid,
    pub endpoint_name: Option<String>,
    pub endpoint_enabled: bool,
    pub position: i32,
    pub enabled: bool,
    pub upstream_model: Option<String>,
    /// Issue #409 Phase 1: per-target port type. `None` (omitted/null)
    /// means `Auto` (follow the caller); an explicit value wins over the
    /// upstream endpoint `native_api`.
    #[serde(default = "crate::db::types::config::default_target_native_api")]
    pub native_api: NativeApi,
    // Issue #368 Phase A: per-target proxy override (PG plaintext).
    // `None` falls back to the endpoint default; never echoed without
    // the Phase B `has_*` contract, so skip serializing for now.
    #[serde(skip_serializing)]
    pub proxy_url_override: Option<String>,
    /// Issue #368 Phase C (P2): response-side saved-override indicator.
    /// `true` when an override is stored; the secret itself is never echoed.
    #[serde(default)]
    pub has_proxy_url_override: bool,
    /// Issue #378 Phase I: per-target effective windows (`HH:MM` pairs).
    /// Empty means all-day.
    #[serde(default)]
    pub active_windows: Vec<ActiveWindow>,
    /// Issue #392 Phase K: developer->system normalization switch.
    /// `false` (default) skips `normalize_chat_request_for_native`;
    /// `true` rewrites `developer` to `system`. Always sent (no omit).
    #[serde(default)]
    pub dev_system_normalize: bool,
    /// Issue #566: per-target thinking adaptation switch (pre-flight
    /// downgrade + reasoning-echo fingerprint retry). `false` (default)
    /// keeps the pre-#556 byte-identical passthrough; `true` enables the
    /// #562 behavior. Always sent (no omit).
    #[serde(default)]
    pub thinking_downgrade_enabled: bool,
    /// Issue #464: per-target thinking effort override. `None` (null/empty)
    /// means inherit (follow the caller); `Some(effort)` force-replaces
    /// `reasoning_effort` (Chat), `reasoning.effort` (Responses), and
    /// `output_config.effort` (Anthropic Messages).
    /// Validated against `none/minimal/low/medium/high/xhigh/max`.
    #[serde(default)]
    pub thinking_effort_override: Option<String>,
    /// Issue #502 Task 5: per-target compact mode. Defaults to
    /// `passthrough`; `self_summarize` enables ferry-side handoff
    /// summarization for non-Responses targets. Always sent (no omit).
    #[serde(default)]
    pub compact_mode: CompactMode,
    /// Issue #637: per-target free-form service-tier override. `None`/blank
    /// inherits the endpoint value (or leaves the caller/provider default
    /// intact when the endpoint is blank too).
    #[serde(default)]
    pub service_tier: Option<String>,
    /// Issue #1032: per-target embedding dimension override. `None`
    /// (null/omitted) inherits the caller's dimensions; `Some(dimensions)`
    /// forces the dimension count for the target. It is an override, never
    /// a cap, and must be a positive i32.
    #[serde(default)]
    #[schema(minimum = 1)]
    pub embedding_dimensions_override: Option<i32>,
    /// This target is the route's manual new-session preference.
    /// At most one target per rule carries it; an unavailable preferred
    /// target falls back to automatic selection without moving an existing
    /// session. Always sent (no omit); `false` is the default.
    #[serde(default)]
    pub prefer_new_sessions: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ModelEndpointRule {
    pub capability_overrides: Option<RouteCapabilities>,
    pub rule_id: uuid::Uuid,
    pub scope: String,
    pub owner_user_id: Option<i64>,
    pub model_pattern: String,
    pub routing_strategy: ModelRouteRoutingStrategy,
    pub enabled: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub targets: Vec<ModelRouteTarget>,
}

#[derive(Debug, Clone, FromRow)]
pub struct ModelEndpointRuleRow {
    pub rule_id: uuid::Uuid,
    pub scope: String,
    pub owner_user_id: Option<i64>,
    pub model_pattern: String,
    pub routing_strategy: String,
    pub enabled: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ModelRouteTargetCreate {
    pub endpoint_id: uuid::Uuid,
    pub enabled: bool,
    pub upstream_model: Option<String>,
    // Issue #409 Phase 1: per-target native API override, default `Auto`
    // (follow the caller). `NativeApi::default` is `Responses`, so an
    // explicit serde default keeps create payloads backward compatible.
    #[serde(default = "crate::db::types::config::default_target_native_api")]
    pub native_api: NativeApi,
    // Issue #368 Phase A: plaintext override for the PG write path
    // (SQLite encrypts via the 0018 envelope). `None`/empty means inherit.
    #[serde(default)]
    pub proxy_url_override: Option<String>,
    // Issue #378 Phase I: effective windows. `None` (omitted) means keep
    // on PATCH / inherit on create; `Some([])` means all-day; `Some([...])`
    // replaces after validation (sorted normalize).
    #[serde(default)]
    pub active_windows: Option<Vec<ActiveWindow>>,
    // Issue #392 Phase K: developer->system normalization switch.
    // Always sent (no omit semantics); `false` (default) skips
    // normalization. Carried as plain bool so PATCH never inherits.
    #[serde(default)]
    pub dev_system_normalize: bool,
    // Issue #566: per-target thinking adaptation switch. Always sent (no
    // omit semantics); `false` (default) keeps the pre-#556 passthrough
    // and `true` enables the #562 downgrade + fingerprint retry. Carried
    // as plain bool so PATCH never inherits.
    #[serde(default)]
    pub thinking_downgrade_enabled: bool,
    /// Issue #464: per-target thinking effort override. `None` (null/empty)
    /// means inherit (follow the caller); `Some(effort)` force-replaces
    /// `reasoning_effort` (Chat), `reasoning.effort` (Responses), and
    /// `output_config.effort` (Anthropic Messages).
    /// Validated against `none/minimal/low/medium/high/xhigh/max`.
    #[serde(default)]
    pub thinking_effort_override: Option<String>,
    /// Issue #502 Task 5: per-target compact mode. Defaults to
    /// `passthrough`; `self_summarize` enables ferry-side handoff
    /// summarization for non-Responses targets. Always sent (no omit).
    #[serde(default)]
    pub compact_mode: CompactMode,
    /// Issue #637: per-target free-form service-tier override. `None`/blank
    /// means inherit the endpoint value.
    #[serde(default)]
    pub service_tier: Option<String>,
    /// Issue #1032: per-target embedding dimension override. `None`/null
    /// means inherit the caller's dimensions; `Some(dimensions)` forces the
    /// dimension count for the target. It is an override, never a cap, and
    /// must be a positive i32.
    #[serde(default)]
    #[schema(minimum = 1)]
    pub embedding_dimensions_override: Option<i32>,
    /// Mark this target as the route's manual preference for
    /// future unbound sessions. At most one target per rule may carry it.
    #[serde(default)]
    pub prefer_new_sessions: bool,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ModelEndpointRuleCreate {
    #[serde(default)]
    pub capability_overrides: serde_json::Map<String, serde_json::Value>,
    pub scope: String,
    pub owner_user_id: Option<i64>,
    pub model_pattern: String,
    pub routing_strategy: ModelRouteRoutingStrategy,
    pub enabled: bool,
    pub targets: Vec<ModelRouteTargetCreate>,
}

#[derive(Debug, Clone)]
pub struct ModelRouteCandidate {
    pub capability_overrides: Option<RouteCapabilities>,
    pub rule_id: uuid::Uuid,
    pub scope: String,
    pub owner_user_id: Option<i64>,
    pub model_pattern: String,
    pub routing_strategy: ModelRouteRoutingStrategy,
    pub updated_at: DateTime<Utc>,
    pub targets: Vec<ModelRouteCandidateTarget>,
}

#[derive(Debug, Clone)]
pub struct ModelRouteCandidateTarget {
    pub target_id: uuid::Uuid,
    pub endpoint_id: uuid::Uuid,
    pub endpoint_name: String,
    pub base_url: String,
    pub api_key: String,
    pub api_keys: Vec<EndpointApiKey>,
    pub key_lb_enabled: bool,
    pub native_api: NativeApi,
    // Issue #409 Phase 1: raw per-target override before endpoint fallback.
    // `native_api` above is the resolved value (`target` when explicit,
    // else endpoint); this preserves the stored target choice for display
    // and for `Auto`-fallback auditing.
    pub target_native_api: NativeApi,
    pub position: i32,
    pub enabled: bool,
    pub upstream_model: Option<String>,
    pub provider: EndpointProvider,
    /// Issue #637: resolved free-form service-tier override
    /// (target override wins over the endpoint value). `None` means inherit.
    pub service_tier: Option<String>,
    // Issue #368 Phase A+D: endpoint default plus per-target override.
    // Resolution (`override ?? endpoint`) via `resolve_proxy_url`; both are
    // carried here so the selector can pick without extra lookups.
    pub proxy_url: Option<String>,
    pub proxy_url_override: Option<String>,
    // Issue #378 Phase I: normalized `active_windows` JSON (`None`/empty
    // means all-day). Carried as the stored string so routing can filter
    // by worker-local time without reparsing request shapes.
    pub active_windows: Option<String>,
    // Issue #392 Phase K: endpoint default windows for inheritance.
    // Effective windows resolve as target-nonempty else endpoint else
    // all-day. Carried as the stored string (`None`/empty means all-day).
    pub endpoint_active_windows: Option<String>,
    // Issue #392 Phase K: developer->system normalization switch.
    // `false` (default) skips Chat passthrough normalization.
    pub dev_system_normalize: bool,
    /// Issue #566: per-target thinking adaptation switch (pre-flight
    /// downgrade + reasoning-echo fingerprint retry). `false` (default)
    /// keeps the pre-#556 byte-identical passthrough.
    pub thinking_downgrade_enabled: bool,
    /// Issue #464: per-target thinking effort override. `None` (null/empty)
    /// means inherit (follow the caller); `Some(effort)` force-replaces
    /// `reasoning_effort` (Chat), `reasoning.effort` (Responses), and
    /// `output_config.effort` (Anthropic Messages).
    /// Validated against `none/minimal/low/medium/high/xhigh/max`.
    pub thinking_effort_override: Option<String>,
    /// Issue #502 Task 5: resolved per-target compact mode; defaults to
    /// `passthrough`.
    pub compact_mode: CompactMode,
    // Issue #1004 P1: non-secret subscription eligibility. `true` when the
    // endpoint stores a ChatGPT OAuth token, so the target routes through the
    // subscription credential instead of a platform API key. The token value
    // itself never travels with the target.
    pub has_oauth_token: bool,
    /// Issue #1032: per-target embedding dimension override. `None` inherits
    /// the caller's dimensions; `Some(dimensions)` forces the dimension
    /// count for the target. It is an override, never a cap.
    pub embedding_dimensions_override: Option<i32>,
    /// This target is the route's manual new-session preference.
    /// Consulted only when constructing an initial session binding; an
    /// unavailable preferred target falls back to automatic selection.
    pub prefer_new_sessions: bool,
}

#[derive(Debug, Clone)]
pub struct RouteTestEndpoint {
    pub endpoint_id: uuid::Uuid,
    pub name: String,
}

// Issue #409 Phase 1: resolve the effective target protocol.
// An explicit target value wins; `Auto` falls back to the endpoint
// `native_api` (which itself may be `Auto` and is later resolved per
// caller via `resolve_auto_protocol`).
pub fn resolve_target_native_api(target: NativeApi, endpoint: NativeApi) -> NativeApi {
    if target != NativeApi::Auto {
        target
    } else {
        endpoint
    }
}

// Issue #368 Phase D: resolved outbound proxy for LLM upstream.
// `proxy_url_override` (per-target) wins over the endpoint default;
// empty/whitespace means direct. Both inputs are trimmed.
pub fn resolve_proxy_url(
    endpoint_proxy: Option<&str>,
    proxy_override: Option<&str>,
) -> Option<String> {
    proxy_override
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| {
            endpoint_proxy
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        })
}

/// Issue #464: validate a thinking effort override. `None`/empty/whitespace
/// means inherit. Returns the trimmed effort or a static error for the
/// allowlist.
pub fn normalize_thinking_effort_override(
    raw: Option<&str>,
) -> Result<Option<String>, &'static str> {
    let Some(value) = raw.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    match value {
        "none" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max" => {
            Ok(Some(value.to_string()))
        }
        _ => Err("thinking_effort must be one of none, minimal, low, medium, high, xhigh, max"),
    }
}

/// Issue #1032: validate the per-target embedding dimension override.
/// `None` means inherit (follow the caller's dimensions). A value must be a
/// positive i32; it is an override, never a cap, so it is never clamped and
/// never replaced by a default.
pub fn normalize_embedding_dimensions_override(
    raw: Option<i32>,
) -> Result<Option<i32>, &'static str> {
    match raw {
        None => Ok(None),
        Some(value) if value >= 1 => Ok(Some(value)),
        Some(_) => Err("embedding_dimensions_override must be a positive integer"),
    }
}

/// Issue #368 Phase D: validate a non-empty outbound proxy URL.
/// Accepts only `http/https/socks5/socks5h` with a non-empty host.
/// Errors never echo userinfo.
pub fn validate_outbound_proxy_url(trimmed: &str) -> Result<String, &'static str> {
    let parsed = reqwest::Url::parse(trimmed)
        .map_err(|_| "proxy_url scheme must be one of http, https, socks5, socks5h")?;
    match parsed.scheme().to_ascii_lowercase().as_str() {
        "http" | "https" | "socks5" | "socks5h" => {}
        _ => return Err("proxy_url scheme must be one of http, https, socks5, socks5h"),
    }
    if parsed.host_str().is_none_or(|host| host.trim().is_empty()) {
        return Err("proxy_url must include a host");
    }
    Ok(trimmed.to_string())
}

/// Issue #368 Phase D: scrub userinfo before logging.
/// URLs without credentials are returned unchanged so clean URLs are
/// never mangled; unparseable input maps to a static placeholder.
pub fn redact_proxy_url_for_log(url: &str) -> String {
    let Ok(mut parsed) = reqwest::Url::parse(url) else {
        return "[invalid-proxy-url]".to_string();
    };
    if parsed.username().is_empty() && parsed.password().is_none() {
        return url.to_string();
    }
    let _ = parsed.set_username("");
    let _ = parsed.set_password(None);
    parsed.to_string()
}

/// Issue #368 Phase D: lowercased host for the `(proxy, host)` pool key.
pub fn proxy_base_host(base_url: &str) -> String {
    if let Ok(parsed) = reqwest::Url::parse(base_url)
        && let Some(host) = parsed.host_str()
    {
        return host.to_ascii_lowercase();
    }
    base_url.trim().to_ascii_lowercase()
}

/// Issue #368 Phase D: pool key for `(proxy_url, base_host)`.
/// Empty/whitespace proxy means direct (`None`).
pub fn proxy_pool_key(proxy_url: &str, base_url: &str) -> Option<(String, String)> {
    let trimmed = proxy_url.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some((trimmed.to_string(), proxy_base_host(base_url)))
}

#[derive(Debug, Clone, FromRow)]
pub struct SnapshotKey {
    pub key_hash: String,
    pub key_prefix: String,
    pub user_id: i64,
    pub route_id: uuid::Uuid,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ModelRoutePage {
    pub total: i64,
    pub routes: Vec<ModelEndpointRule>,
    pub first: i64,
    pub rows: i64,
}

#[cfg(test)]
mod compact_mode_tests {
    use super::{
        CompactMode, normalize_compact_mode, resolve_service_tier, resolve_target_compact_mode,
    };

    #[test]
    fn defaults_to_passthrough_and_round_trips() {
        assert_eq!(CompactMode::default(), CompactMode::Passthrough);
        assert_eq!(CompactMode::Passthrough.as_str(), "passthrough");
        assert_eq!(CompactMode::SelfSummarize.as_str(), "self_summarize");
        assert_eq!(CompactMode::Off.as_str(), "off");
        assert_eq!(
            CompactMode::parse("self_summarize"),
            CompactMode::SelfSummarize
        );
        assert_eq!(CompactMode::parse("off"), CompactMode::Off);
        assert_eq!(CompactMode::parse("passthrough"), CompactMode::Passthrough);
    }

    #[test]
    fn resolve_target_compact_mode_missing_or_unknown_means_passthrough() {
        for raw in [None, Some(""), Some("   "), Some("bogus")] {
            assert_eq!(resolve_target_compact_mode(raw), CompactMode::Passthrough);
            assert_eq!(normalize_compact_mode(raw), CompactMode::Passthrough);
        }
        assert_eq!(
            resolve_target_compact_mode(Some(" self_summarize ")),
            CompactMode::SelfSummarize
        );
        assert!(CompactMode::SelfSummarize.is_self_summarize());
        assert!(!CompactMode::Passthrough.is_self_summarize());
        assert!(!CompactMode::Off.is_self_summarize());
    }

    #[test]
    fn resolve_service_tier_prefers_target_then_endpoint_then_none() {
        // Issue #637: target override > endpoint override > inherit; blank
        // and whitespace act as unset at every level.
        assert_eq!(
            resolve_service_tier(Some("standard"), Some("priority")),
            Some("priority".to_string())
        );
        assert_eq!(
            resolve_service_tier(Some("priority"), None),
            Some("priority".to_string())
        );
        assert_eq!(
            resolve_service_tier(Some("priority"), Some("   ")),
            Some("priority".to_string())
        );
        assert_eq!(
            resolve_service_tier(None, Some(" fast ")),
            Some("fast".to_string())
        );
        assert_eq!(resolve_service_tier(None, None), None);
        assert_eq!(resolve_service_tier(Some(""), Some("  ")), None);
    }
}
