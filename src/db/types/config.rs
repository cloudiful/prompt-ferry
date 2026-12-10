use std::fmt;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::config::{NativeApi, NativeApiSource};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndpointProvider {
    Generic,
    Minimax,
    CommandCode,
    OpencodeGo,
    // Matches the admin API contract (`openrouter`, not `open_router`).
    #[serde(rename = "openrouter")]
    OpenRouter,
    // Issue #230: GLM is a non-MiniMax provider (Zhipu Coding Plan); same
    // single-token `glm` shape used by the admin API contract and the
    // 0015 standalone rebuild migration.
    #[serde(rename = "glm")]
    Glm,
    // Issue #287: DeepSeek mirrors the admin API single-token `deepseek`
    // (the snake_case default would be `deep_seek`); the 0016 standalone
    // rebuild migration widens the provider CHECK to match.
    #[serde(rename = "deepseek")]
    DeepSeek,
    // Issue #589: OpenAI mirrors the admin API single-token `openai` (the
    // snake_case default would be `open_ai`); the 0032 standalone rebuild
    // migration widens the provider CHECK to match.
    #[serde(rename = "openai")]
    OpenAi,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndpointRegion {
    Cn,
    Global,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteScope {
    Admin,
    User,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoutingStrategy {
    ResponsesSessionAffinity,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndpointApiKeyConfig {
    pub key_id: Uuid,
    pub endpoint_id: Uuid,
    pub key_label: String,
    pub api_key: String,
    pub position: i32,
    pub enabled: bool,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

impl fmt::Debug for EndpointApiKeyConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("EndpointApiKeyConfig")
            .field("key_id", &self.key_id)
            .field("key_label", &self.key_label)
            .field("api_key", &redacted_secret(&self.api_key))
            .field("position", &self.position)
            .field("enabled", &self.enabled)
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .finish()
    }
}

/// Issue #599 R2a: per-endpoint ChatGPT subscription OAuth token. Plaintext
/// only in memory; SQLite persists the 0033 envelope triplets
/// (`*_ciphertext BLOB / *_nonce BLOB / *_key_version INTEGER`, NULL means
/// cleared). The refresh token lives only in these server-side columns, never
/// in logs or responses.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndpointOAuthTokenConfig {
    pub endpoint_id: Uuid,
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at: Option<chrono::DateTime<chrono::Utc>>,
}

impl fmt::Debug for EndpointOAuthTokenConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("EndpointOAuthTokenConfig")
            .field("endpoint_id", &self.endpoint_id)
            .field("access_token", &redacted_secret(&self.access_token))
            .field("refresh_token", &redacted_secret(&self.refresh_token))
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderEndpointConfig {
    pub endpoint_id: Uuid,
    pub name: String,
    pub provider: EndpointProvider,
    pub provider_region: Option<EndpointRegion>,
    /// Issue #637: free-form service-tier override (TEXT NULL). `None`/blank
    /// means inherit (no override).
    #[serde(default)]
    pub service_tier: Option<String>,
    pub base_url: String,
    pub native_api: NativeApi,
    pub native_api_source: NativeApiSource,
    pub key_lb_enabled: bool,
    pub enabled: bool,
    pub mcp_enabled: bool,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
    pub api_key: String,
    pub api_keys: Vec<EndpointApiKeyConfig>,
    // Issue #368 Phase A: outbound proxy default (full URL with optional
    // userinfo). `None` means direct. Plaintext only in memory; SQLite
    // persists the 0018 envelope.
    #[serde(default, skip_serializing)]
    pub proxy_url: Option<String>,
    // Issue #392 Phase K: endpoint default windows as normalized JSON array
    // (`None`/empty means all-day). Plaintext (not a secret); SQLite
    // persists the 0021 `active_windows` column. Effective windows resolve
    // as target-nonempty else endpoint else all-day.
    #[serde(default)]
    pub active_windows: Option<String>,
}

impl fmt::Debug for ProviderEndpointConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ProviderEndpointConfig")
            .field("endpoint_id", &self.endpoint_id)
            .field("name", &self.name)
            .field("provider", &self.provider)
            .field("provider_region", &self.provider_region)
            .field("service_tier", &self.service_tier)
            .field("base_url", &self.base_url)
            .field("native_api", &self.native_api)
            .field("native_api_source", &self.native_api_source)
            .field("key_lb_enabled", &self.key_lb_enabled)
            .field("enabled", &self.enabled)
            .field("mcp_enabled", &self.mcp_enabled)
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .field("api_key", &redacted_secret(&self.api_key))
            .field("api_keys", &self.api_keys)
            .field(
                "proxy_url",
                &redacted_optional_secret(self.proxy_url.as_deref()),
            )
            .field("active_windows", &self.active_windows)
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelRouteTargetConfig {
    pub target_id: Uuid,
    pub endpoint_id: Uuid,
    pub position: i32,
    pub enabled: bool,
    pub upstream_model: Option<String>,
    // Issue #409 Phase 1: per-target native API override. `Auto` (default)
    // follows the caller via `resolve_auto_protocol`; an explicit value
    // wins over the endpoint `native_api`.
    #[serde(default = "default_target_native_api")]
    pub native_api: NativeApi,
    // Issue #368 Phase A: per-target proxy override (full URL with optional
    // userinfo). `None` inherits the endpoint default. Plaintext only in
    // memory; SQLite persists the 0018 envelope.
    #[serde(default, skip_serializing)]
    pub proxy_url_override: Option<String>,
    // Issue #378 Phase I: effective windows as normalized JSON array
    // (`None`/empty means all-day). Plaintext (not a secret); SQLite
    // persists the 0020 `active_windows` column.
    #[serde(default)]
    pub active_windows: Option<String>,
    // Issue #392 Phase K: developer->system normalization switch.
    // `false` (default) skips Chat passthrough normalization. SQLite
    // persists the 0022 `dev_system_normalize` INTEGER column.
    #[serde(default)]
    pub dev_system_normalize: bool,
    // Issue #566: per-target thinking adaptation switch (pre-flight
    // downgrade + reasoning-echo fingerprint retry). `false` (default)
    // keeps the pre-#556 byte-identical passthrough. SQLite persists the
    // 0030 `thinking_downgrade_enabled` INTEGER column.
    #[serde(default)]
    pub thinking_downgrade_enabled: bool,
    // Issue #464: per-target thinking effort override. `None` (null/empty)
    // means inherit (follow the caller); `Some(effort)` is one of
    // none/minimal/low/medium/high/xhigh/max and force-replaces the
    // caller value. SQLite persists the 0026 `thinking_effort_override`
    // TEXT column. Always sent as string|null (no omit).
    #[serde(default)]
    pub thinking_effort_override: Option<String>,
    // Issue #502 Task 5: per-target compact mode. Defaults to
    // `passthrough`; `self_summarize` enables ferry-side handoff
    // summarization for non-Responses targets. SQLite persists the 0028
    // `compact_mode` TEXT column. Always sent (no omit).
    #[serde(default = "default_target_compact_mode")]
    pub compact_mode: String,
    /// Issue #637: per-target free-form service-tier override. `None`/blank
    /// inherits the endpoint value. SQLite persists the 0034 `service_tier`
    /// TEXT column (NULL means inherit).
    #[serde(default)]
    pub service_tier: Option<String>,
    /// Issue #1032: per-target embedding dimension override. `None`/null
    /// inherits the caller's dimensions; `Some(dimensions)` forces the
    /// dimension count for the target. It is an override, never a cap, and
    /// must be a positive i32. SQLite persists the 0037
    /// `embedding_dimensions_override` INTEGER column.
    #[serde(default)]
    pub embedding_dimensions_override: Option<i32>,
    /// Manual preference for future unbound sessions. At most one
    /// target per route may carry it; SQLite persists the 0039
    /// `prefer_new_sessions` INTEGER column.
    #[serde(default)]
    pub prefer_new_sessions: bool,
}

impl fmt::Debug for ModelRouteTargetConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ModelRouteTargetConfig")
            .field("target_id", &self.target_id)
            .field("endpoint_id", &self.endpoint_id)
            .field("position", &self.position)
            .field("enabled", &self.enabled)
            .field("upstream_model", &self.upstream_model)
            .field("native_api", &self.native_api)
            .field(
                "proxy_url_override",
                &redacted_optional_secret(self.proxy_url_override.as_deref()),
            )
            .field("active_windows", &self.active_windows)
            .field("dev_system_normalize", &self.dev_system_normalize)
            .field(
                "thinking_downgrade_enabled",
                &self.thinking_downgrade_enabled,
            )
            .field("thinking_effort_override", &self.thinking_effort_override)
            .field("compact_mode", &self.compact_mode)
            .field("service_tier", &self.service_tier)
            .field("prefer_new_sessions", &self.prefer_new_sessions)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelRouteConfig {
    pub rule_id: Uuid,
    pub scope: RouteScope,
    pub owner_user_id: Option<i64>,
    pub model_pattern: String,
    pub routing_strategy: RoutingStrategy,
    pub enabled: bool,
    pub targets: Vec<ModelRouteTargetConfig>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientKeyConfig {
    pub key_id: Uuid,
    pub user_id: i64,
    pub key_prefix: String,
    pub label: String,
    pub secret: String,
    pub enabled: bool,
}

impl fmt::Debug for ClientKeyConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ClientKeyConfig")
            .field("key_id", &self.key_id)
            .field("user_id", &self.user_id)
            .field("key_prefix", &self.key_prefix)
            .field("label", &self.label)
            .field("secret", &redacted_secret(&self.secret))
            .field("enabled", &self.enabled)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingConfig {
    pub key: String,
    pub version: i64,
    pub value: serde_json::Value,
}

fn redacted_secret(value: &str) -> String {
    format!("[REDACTED; {} bytes]", value.len())
}

/// Issue #409 Phase 1: new targets default to `Auto` (follow the caller).
/// `NativeApi::default` is `Responses`, so an explicit serde default is
/// required for both the standalone config and the admin create payload.
pub fn default_target_native_api() -> NativeApi {
    NativeApi::Auto
}

/// Issue #502 Task 5: new targets default to `passthrough` compact mode
/// (no new default semantics).
pub fn default_target_compact_mode() -> String {
    "passthrough".to_string()
}

fn redacted_optional_secret(value: Option<&str>) -> Option<String> {
    value.map(redacted_secret)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_config() -> (
        Vec<ProviderEndpointConfig>,
        Vec<ModelRouteConfig>,
        Vec<ClientKeyConfig>,
        Vec<SettingConfig>,
    ) {
        let endpoint_id = Uuid::new_v4();
        let key_id = Uuid::new_v4();
        (
            vec![ProviderEndpointConfig {
                endpoint_id,
                name: "upstream".to_string(),
                provider: EndpointProvider::Generic,
                provider_region: Some(EndpointRegion::Global),
                service_tier: None,
                base_url: "https://api.example.test".to_string(),
                native_api: NativeApi::Responses,
                native_api_source: NativeApiSource::Manual,
                key_lb_enabled: true,
                enabled: true,
                mcp_enabled: false,
                created_at: chrono::Utc::now(),
                updated_at: chrono::Utc::now(),
                api_key: "endpoint-secret".to_string(),
                api_keys: vec![EndpointApiKeyConfig {
                    key_id,
                    endpoint_id,
                    key_label: "primary".to_string(),
                    api_key: "endpoint-key-secret".to_string(),
                    position: 0,
                    enabled: true,
                    created_at: chrono::Utc::now(),
                    updated_at: chrono::Utc::now(),
                }],
                proxy_url: None,
                active_windows: None,
            }],
            vec![ModelRouteConfig {
                rule_id: Uuid::new_v4(),
                scope: RouteScope::Admin,
                owner_user_id: None,
                model_pattern: "gpt-*".to_string(),
                routing_strategy: RoutingStrategy::ResponsesSessionAffinity,
                enabled: true,
                targets: vec![ModelRouteTargetConfig {
                    embedding_dimensions_override: None,
                    target_id: Uuid::new_v4(),
                    endpoint_id,
                    position: 0,
                    enabled: true,
                    upstream_model: Some("provider-model".to_string()),
                    native_api: NativeApi::Auto,
                    proxy_url_override: None,
                    active_windows: None,
                    dev_system_normalize: false,
                    thinking_effort_override: None,
                    compact_mode: "passthrough".to_string(),
                    thinking_downgrade_enabled: false,
                    service_tier: None,
                    prefer_new_sessions: false,
                }],
            }],
            vec![ClientKeyConfig {
                key_id: Uuid::new_v4(),
                user_id: 7,
                key_prefix: "pfy_test".to_string(),
                label: "test client".to_string(),
                secret: "client-secret".to_string(),
                enabled: true,
            }],
            vec![SettingConfig {
                key: "redaction_config".to_string(),
                version: 1,
                value: serde_json::json!({"enabled": true}),
            }],
        )
    }

    #[test]
    fn endpoint_oauth_token_debug_redacts_both_secrets() {
        // Issue #599 R2a: refresh tokens must never reach logs.
        let record = EndpointOAuthTokenConfig {
            endpoint_id: Uuid::new_v4(),
            access_token: "access-secret-value".to_string(),
            refresh_token: "refresh-secret-value".to_string(),
            expires_at: None,
        };
        let rendered = format!("{record:?}");
        assert!(
            !rendered.contains("access-secret-value"),
            "access token must not leak into Debug: {rendered}"
        );
        assert!(
            !rendered.contains("refresh-secret-value"),
            "refresh token must not leak into Debug: {rendered}"
        );
    }

    #[test]
    fn public_debug_output_redacts_all_standalone_secrets() {
        let config = sample_config();
        let output = format!("{config:?}");
        for secret in [
            "CA PEM",
            "CERT PEM",
            "CLIENT KEY",
            "BRIDGE KEY",
            "endpoint-secret",
            "endpoint-key-secret",
            "client-secret",
        ] {
            assert!(!output.contains(secret), "debug output leaked {secret:?}");
        }
        assert!(output.contains("[REDACTED;"));
    }
}
