use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    db,
    worker_admin_state::{AdminState, ApiError},
};
use axum::http::StatusCode;

use super::SessionUser;

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct McpServerPageResponse {
    pub servers: Vec<McpServer>,
    pub total: i64,
    pub first: i64,
    pub rows: i64,
}

/// Admin-API representation of an MCP server. Direct stdio environment values
/// are deliberately omitted; a null value means the saved value is retained
/// when the server is edited without replacing it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct McpServer {
    pub server_id: Uuid,
    pub source_endpoint_id: Option<Uuid>,
    pub scope: String,
    pub owner_user_id: Option<i64>,
    pub name: String,
    #[schema(example = "passthrough_preferred")]
    pub aggregate_naming_mode: String,
    pub transport: String,
    /// Provider preset id; `null` means the untyped legacy generic behavior.
    pub provider_kind: Option<String>,
    pub url: Option<String>,
    pub command: Option<String>,
    pub args: Value,
    pub env_json: Value,
    #[schema(value_type = Vec<db::McpBearerToken>)]
    pub bearer_tokens: Vec<db::McpBearerToken>,
    pub http_headers_json: Value,
    pub auth_mode: String,
    pub basic_username: Option<String>,
    pub has_basic_password: bool,
    /// Issue #375 Phase F: response-side saved-proxy indicator.
    /// `true` when a per-row proxy URL is stored; the secret itself is never
    /// echoed.
    pub has_proxy_url: bool,
    pub tool_filter_mode: String,
    pub allowed_tools: Value,
    pub disabled_tools: Value,
    pub disabled_resources: Value,
    pub enabled: bool,
    pub timeout_ms: i32,
    pub lifecycle_policy: String,
    pub lifecycle_manual_protocol_version: Option<String>,
    pub lifecycle_learned_mode: Option<String>,
    pub lifecycle_learned_protocol_version: Option<String>,
    pub lifecycle_learned_for_updated_at: Option<chrono::DateTime<chrono::Utc>>,
    pub lifecycle_learned_at: Option<chrono::DateTime<chrono::Utc>>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
    pub catalog_status: McpCatalogStatus,
}

impl From<&db::McpServer> for McpServer {
    fn from(server: &db::McpServer) -> Self {
        Self {
            server_id: server.server_id,
            source_endpoint_id: server.source_endpoint_id,
            scope: server.scope.clone(),
            owner_user_id: server.owner_user_id,
            name: server.name.clone(),
            aggregate_naming_mode: server.aggregate_naming_mode.clone(),
            transport: server.transport.clone(),
            provider_kind: server.provider_kind.clone(),
            url: server.url.clone(),
            command: server.command.clone(),
            args: server.args.clone(),
            env_json: public_env_json(&server.env_json),
            bearer_tokens: server.bearer_tokens(),
            http_headers_json: server.http_headers_json.clone(),
            auth_mode: server.effective_auth_mode().to_string(),
            basic_username: server.basic_username.clone(),
            has_basic_password: server.has_basic_password(),
            // Issue #375 Phase F: carry the saved-proxy indicator; the
            // secret itself stays redacted (`skip_serializing` on the db
            // shape). Derive from the stored value.
            has_proxy_url: server.has_proxy_url
                || server
                    .proxy_url
                    .as_deref()
                    .is_some_and(|raw| !raw.trim().is_empty()),
            tool_filter_mode: server.tool_filter_mode.clone(),
            allowed_tools: server.allowed_tools.clone(),
            disabled_tools: server.disabled_tools.clone(),
            disabled_resources: server.disabled_resources.clone(),
            enabled: server.enabled,
            timeout_ms: db::MCP_TIMEOUT_MS,
            lifecycle_policy: server.lifecycle_policy.clone(),
            lifecycle_manual_protocol_version: server.lifecycle_manual_protocol_version.clone(),
            lifecycle_learned_mode: server.lifecycle_learned_mode.clone(),
            lifecycle_learned_protocol_version: server.lifecycle_learned_protocol_version.clone(),
            lifecycle_learned_for_updated_at: server.lifecycle_learned_for_updated_at,
            lifecycle_learned_at: server.lifecycle_learned_at,
            created_at: server.created_at,
            updated_at: server.updated_at,
            catalog_status: McpCatalogStatus::unknown(),
        }
    }
}

impl McpServer {
    pub fn redact_sensitive_config(&mut self) {
        self.source_endpoint_id = None;
        self.url = None;
        self.command = None;
        self.args = serde_json::json!([]);
        self.env_json = serde_json::json!({});
        self.bearer_tokens.clear();
        self.http_headers_json = serde_json::json!({});
        self.basic_username = None;
        self.has_basic_password = false;
        self.has_proxy_url = false;
        self.tool_filter_mode = "blacklist".to_string();
        self.allowed_tools = serde_json::json!([]);
        self.disabled_tools = serde_json::json!([]);
        self.disabled_resources = serde_json::json!([]);
        self.lifecycle_manual_protocol_version = None;
        self.lifecycle_learned_mode = None;
        self.lifecycle_learned_protocol_version = None;
        self.lifecycle_learned_for_updated_at = None;
        self.lifecycle_learned_at = None;
    }
}

fn public_env_json(value: &Value) -> Value {
    let Some(object) = value.as_object() else {
        return Value::Object(Default::default());
    };
    Value::Object(
        object
            .iter()
            .map(|(name, value)| {
                let public_value = value
                    .as_str()
                    .and_then(db::mcp_env_reference_name)
                    .map(|_| value.clone())
                    .unwrap_or(Value::Null);
                (name.clone(), public_value)
            })
            .collect(),
    )
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct McpServerRequest {
    pub scope: Option<String>,
    pub owner_user_id: Option<i64>,
    pub source_endpoint_id: Option<Uuid>,
    pub name: String,
    pub aggregate_naming_mode: Option<String>,
    pub transport: String,
    /// Provider preset id. `null`/omitted keeps the existing (or untyped
    /// legacy) value; `"generic"` explicitly clears a preset binding.
    pub provider_kind: Option<String>,
    pub url: Option<String>,
    pub command: Option<String>,
    pub args: Option<serde_json::Value>,
    pub env_json: Option<serde_json::Value>,
    pub bearer_tokens: Option<Vec<db::McpBearerToken>>,
    pub http_headers_json: Option<serde_json::Value>,
    pub auth_mode: Option<String>,
    pub basic_username: Option<String>,
    pub basic_password: Option<String>,
    /// Issue #375 Phase F: per-row outbound proxy (full URL with optional
    /// userinfo). `None` (omitted/null) means keep on PATCH / inherit on
    /// create; `Some("")` (empty/whitespace) means clear to inherit;
    /// `Some(url)` must use `http/https/socks5/socks5h`.
    #[serde(default)]
    pub proxy_url: Option<String>,
    /// Issue #375 Phase F: carry hint for the proxy secret. Accepted for
    /// forward-compat with the masked frontend input; the server ignores it
    /// for logic and uses the stored value when `proxy_url` is omitted.
    #[serde(default)]
    pub has_proxy_url: Option<bool>,
    pub tool_filter_mode: Option<String>,
    pub allowed_tools: Option<serde_json::Value>,
    pub disabled_tools: Option<serde_json::Value>,
    pub disabled_resources: Option<serde_json::Value>,
    pub enabled: Option<bool>,
    pub timeout_ms: Option<i32>,
    pub lifecycle_policy: Option<String>,
    pub lifecycle_manual_protocol_version: Option<String>,
}

impl McpServerRequest {
    fn resolved_provider_kind(&self, existing: Option<&db::McpServer>) -> Option<String> {
        if self.transport == "builtin_minimax" {
            Some(db::MCP_PROVIDER_MINIMAX.to_string())
        } else if self.transport == "builtin_deepseek" {
            Some(db::MCP_PROVIDER_DEEPSEEK.to_string())
        } else if self.transport != "http" {
            None
        } else {
            match self.provider_kind.as_deref().map(str::trim) {
                None => existing.and_then(|server| {
                    let kind = server.effective_provider_kind();
                    (kind != db::MCP_PROVIDER_GENERIC).then(|| kind.to_string())
                }),
                Some("") | Some(db::MCP_PROVIDER_GENERIC) => None,
                Some(value) => Some(value.to_string()),
            }
        }
    }

    pub async fn validate_for_create(
        &self,
        state: &AdminState,
        user: &SessionUser,
    ) -> Result<(), ApiError> {
        self.validate(state, None, None, user).await
    }

    pub async fn validate_for_update(
        &self,
        state: &AdminState,
        existing_server_id: Uuid,
        existing_source_endpoint_id: Option<Uuid>,
        user: &SessionUser,
    ) -> Result<(), ApiError> {
        self.validate(
            state,
            Some(existing_server_id),
            existing_source_endpoint_id,
            user,
        )
        .await
    }

    pub fn into_input(
        self,
        user: &SessionUser,
        existing_server: Option<&db::McpServer>,
    ) -> db::McpServerInput {
        let provider_kind = self.resolved_provider_kind(existing_server);
        let (scope, owner_user_id) = if user.is_admin {
            (
                self.scope.unwrap_or_else(|| "admin".to_string()),
                self.owner_user_id,
            )
        } else {
            ("user".to_string(), Some(user.user_id))
        };
        let env_json = merge_env_json(
            self.env_json.unwrap_or_else(|| serde_json::json!({})),
            existing_server.map(|server| &server.env_json),
        );
        // Only `builtin_minimax` rows are tied to a source endpoint. For
        // http/stdio updates, omitting `source_endpoint_id` must clear the
        // existing binding so the managed row can be reconfigured without
        // dragging the previous endpoint linkage along.
        let source_endpoint_id = if is_builtin_transport(&self.transport) {
            self.source_endpoint_id
                .or_else(|| existing_server.and_then(|server| server.source_endpoint_id))
        } else {
            None
        };
        let old_provider_kind = existing_server
            .map(|server| server.effective_provider_kind())
            .unwrap_or(db::MCP_PROVIDER_GENERIC);
        let new_provider_kind = provider_kind.as_deref().unwrap_or(db::MCP_PROVIDER_GENERIC);
        let provider_identity_changed = old_provider_kind != new_provider_kind;
        let hosted_preset = hosted_bearer_preset(&self.transport, provider_kind.as_deref());
        // Explicit auth mode so bearer/basic remain unambiguous. Preserve
        // legacy bearer configs: if the request omits auth_mode, keep the
        // existing effective mode or infer from provided credentials.
        let mut auth_mode =
            self.auth_mode
                .as_deref()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| {
                    if let Some(existing) = existing_server {
                        existing.effective_auth_mode().to_string()
                    } else if hosted_preset.is_some() {
                        db::MCP_AUTH_MODE_BEARER.to_string()
                    } else {
                        let has_bearer = self.bearer_tokens.as_ref().is_some_and(|tokens| {
                            tokens.iter().any(|t| !t.token.trim().is_empty())
                        });
                        let has_basic = self
                            .basic_username
                            .as_deref()
                            .is_some_and(|v| !v.trim().is_empty())
                            || self
                                .basic_password
                                .as_deref()
                                .is_some_and(|v| !v.trim().is_empty());
                        if has_bearer {
                            db::MCP_AUTH_MODE_BEARER.to_string()
                        } else if has_basic {
                            db::MCP_AUTH_MODE_BASIC.to_string()
                        } else {
                            db::MCP_AUTH_MODE_NONE.to_string()
                        }
                    }
                });
        // Non-http transports never carry HTTP auth.
        if self.transport != "http" || !db::is_valid_auth_mode(&auth_mode) {
            auth_mode = db::MCP_AUTH_MODE_NONE.to_string();
        }
        if hosted_preset.is_some() && auth_mode != db::MCP_AUTH_MODE_OAUTH {
            auth_mode = db::MCP_AUTH_MODE_BEARER.to_string();
        }
        let inherited_credentials = existing_server.filter(|_| !provider_identity_changed);
        let bearer_tokens_json = self
            .bearer_tokens
            .map(|tokens| {
                serde_json::Value::Array(
                    tokens
                        .into_iter()
                        .map(|mut value| {
                            value.token = value.token.trim().to_string();
                            value
                        })
                        .filter(|value| !value.token.is_empty())
                        .map(|value| {
                            serde_json::json!({
                                "token": value.token,
                                "enabled": value.enabled,
                            })
                        })
                        .collect(),
                )
            })
            .or_else(|| inherited_credentials.map(|server| server.bearer_tokens_json.clone()))
            .unwrap_or_else(|| serde_json::json!([]));
        // Basic credentials: keep existing when the request omits them so a
        // bearer<->basic switch does not wipe the other credential set.
        let basic_username = match self.basic_username {
            Some(value) => {
                let trimmed = value.trim().to_string();
                if trimmed.is_empty() {
                    inherited_credentials
                        .and_then(|s| s.basic_username.clone())
                        .map(Some)
                        .unwrap_or(None)
                } else {
                    Some(trimmed)
                }
            }
            None => inherited_credentials.and_then(|s| s.basic_username.clone()),
        };
        let basic_password = match self.basic_password {
            Some(value) => {
                let trimmed = value.trim().to_string();
                if trimmed.is_empty() {
                    // Empty string means keep existing when updating, or no
                    // password when creating.
                    inherited_credentials.and_then(|s| s.basic_password.clone())
                } else {
                    Some(trimmed)
                }
            }
            None => inherited_credentials.and_then(|s| s.basic_password.clone()),
        };
        // When auth_mode is not basic, do not clear stored basic credentials
        // so they remain for a later switch. Same for bearer when not selected.
        let (basic_username, basic_password) = if auth_mode == db::MCP_AUTH_MODE_BASIC {
            (basic_username, basic_password)
        } else {
            // Preserve existing basic credentials even when not active.
            (
                inherited_credentials
                    .and_then(|s| s.basic_username.clone())
                    .or(basic_username),
                inherited_credentials
                    .and_then(|s| s.basic_password.clone())
                    .or(basic_password),
            )
        };
        let hosted_url = hosted_preset.and_then(|info| {
            if info.id == db::MCP_PROVIDER_PARALLEL {
                let preserve_legacy = existing_server.is_some_and(|server| {
                    server.effective_provider_kind() == db::MCP_PROVIDER_PARALLEL
                        && db::is_mcp_parallel_legacy_url(server.url.as_deref())
                });
                let requested_upgrade = db::is_mcp_parallel_full_url(self.url.as_deref());
                Some(if preserve_legacy && !requested_upgrade {
                    db::MCP_PROVIDER_PARALLEL_LEGACY_URL
                } else {
                    db::MCP_PROVIDER_PARALLEL_FULL_URL
                })
            } else if auth_mode == db::MCP_AUTH_MODE_OAUTH {
                info.oauth_url.or(info.default_url)
            } else {
                info.default_url
            }
        });
        let http_headers_json =
            if hosted_preset.is_some_and(|info| info.id == db::MCP_PROVIDER_PARALLEL) {
                serde_json::json!({})
            } else {
                self.http_headers_json
                    .unwrap_or_else(|| serde_json::json!({}))
            };
        let timeout_ms = db::MCP_TIMEOUT_MS;
        db::McpServerInput {
            scope,
            owner_user_id,
            source_endpoint_id,
            name: self.name,
            aggregate_naming_mode: self
                .aggregate_naming_mode
                .unwrap_or_else(|| "passthrough_preferred".to_string()),
            transport: self.transport,
            provider_kind,
            url: match hosted_preset {
                Some(_) => hosted_url.map(str::to_string),
                None => self.url,
            },
            command: self.command,
            args: self.args.unwrap_or_else(|| serde_json::json!([])),
            env_json,
            bearer_tokens_json,
            http_headers_json,
            auth_mode,
            basic_username,
            basic_password,
            // Issue #375 Phase F: per-row proxy PATCH carry. `None`
            // (omitted/null) keeps the stored value; empty/whitespace
            // clears to inherit; non-empty was validated in `validate`
            // (scheme whitelist reused from #368). `has_proxy_url` is
            // accepted for forward-compat and ignored for logic.
            proxy_url: match self.proxy_url.as_deref() {
                None => existing_server
                    .and_then(|server| server.proxy_url.clone())
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty()),
                Some(raw) if raw.trim().is_empty() => None,
                Some(raw) => Some(raw.trim().to_string()),
            },
            tool_filter_mode: self
                .tool_filter_mode
                .unwrap_or_else(|| "blacklist".to_string()),
            allowed_tools: self.allowed_tools.unwrap_or_else(|| serde_json::json!([])),
            disabled_tools: self.disabled_tools.unwrap_or_else(|| serde_json::json!([])),
            disabled_resources: self
                .disabled_resources
                .unwrap_or_else(|| serde_json::json!([])),
            enabled: self.enabled.unwrap_or(true),
            timeout_ms,
            lifecycle_policy: self.lifecycle_policy.unwrap_or_else(|| {
                existing_server
                    .map(|server| server.lifecycle_policy.clone())
                    .unwrap_or_else(|| "auto".to_string())
            }),
            lifecycle_manual_protocol_version: match self.lifecycle_manual_protocol_version {
                Some(value) => {
                    let value = value.trim().to_string();
                    if value.is_empty() { None } else { Some(value) }
                }
                None => existing_server
                    .and_then(|server| server.lifecycle_manual_protocol_version.clone()),
            },
        }
    }

    async fn validate(
        &self,
        state: &AdminState,
        existing_server_id: Option<Uuid>,
        existing_source_endpoint_id: Option<Uuid>,
        user: &SessionUser,
    ) -> Result<(), ApiError> {
        if !matches!(
            self.transport.as_str(),
            "http" | "stdio" | "builtin_minimax" | "builtin_deepseek"
        ) {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "invalid_transport",
                "transport must be http, stdio, builtin_minimax, or builtin_deepseek",
            ));
        }
        let existing_server_for_identity = match existing_server_id {
            Some(id) => state
                .config_repository
                .get_mcp_server(id)
                .await
                .map_err(|err| ApiError::internal(state, err))?,
            None => None,
        };
        let existing_parallel_legacy =
            existing_server_for_identity.as_ref().is_some_and(|server| {
                server.effective_provider_kind() == db::MCP_PROVIDER_PARALLEL
                    && db::is_mcp_parallel_legacy_url(server.url.as_deref())
            });
        if let Some(existing) = existing_server_for_identity.as_ref()
            && (is_builtin_transport(&existing.transport) || is_builtin_transport(&self.transport))
        {
            if self.transport != existing.transport {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "invalid_transport",
                    "managed MCP transport cannot be changed",
                ));
            }
            if let Some(source_endpoint_id) = self.source_endpoint_id
                && Some(source_endpoint_id) != existing.source_endpoint_id
            {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "invalid_source_endpoint",
                    "managed MCP source endpoint cannot be rebound",
                ));
            }
        }
        // Personal OAuth is only valid for one personal, owner-managed HTTPS
        // HTTP server. Admin-scope rows, stdio/builtin transports, provider
        // presets and proxies are rejected explicitly instead of silently
        // falling back to another auth mode.
        let explicit_auth_mode = self
            .auth_mode
            .as_deref()
            .map(str::trim)
            .filter(|mode| !mode.is_empty());
        let other_existing_mode = match (explicit_auth_mode, existing_server_id) {
            (None, Some(id)) => state
                .config_repository
                .get_mcp_server(id)
                .await
                .map_err(|err| ApiError::internal(state, err))?
                .map(|server| server.effective_auth_mode().to_string()),
            _ => None,
        };
        let effective_auth_mode = explicit_auth_mode
            .map(str::to_string)
            .or(other_existing_mode);
        if effective_auth_mode.as_deref() == Some(db::MCP_AUTH_MODE_OAUTH) {
            let (scope, owner_user_id) = if user.is_admin {
                let scope = self
                    .scope
                    .as_deref()
                    .map(str::trim)
                    .filter(|scope| !scope.is_empty())
                    .unwrap_or("admin")
                    .to_string();
                (scope, self.owner_user_id)
            } else {
                ("user".to_string(), Some(user.user_id))
            };
            let personal = scope == "user" && owner_user_id == Some(user.user_id);
            let shared = scope == "admin" && owner_user_id.is_none() && user.is_admin;
            if !personal && !shared {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "invalid_auth_mode",
                    "MCP OAuth requires a user-scoped server owned by the caller or an admin-scoped server without an owner",
                ));
            }
            if self.transport != "http" {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "invalid_auth_mode",
                    "personal MCP OAuth supports only the http transport",
                ));
            }
            if self
                .proxy_url
                .as_deref()
                .is_some_and(|proxy| !proxy.trim().is_empty())
            {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "invalid_auth_mode",
                    "personal MCP OAuth does not support a per-server proxy",
                ));
            }
            let resolved_provider_kind =
                self.resolved_provider_kind(existing_server_for_identity.as_ref());
            if let Some(provider_kind) = resolved_provider_kind.as_deref() {
                let info = db::mcp_provider_info(Some(provider_kind)).ok_or_else(|| {
                    ApiError::new(
                        StatusCode::BAD_REQUEST,
                        "invalid_provider_kind",
                        "unknown MCP provider preset",
                    )
                })?;
                let oauth_url = info.oauth_url.ok_or_else(|| {
                    ApiError::new(
                        StatusCode::BAD_REQUEST,
                        "invalid_auth_mode",
                        format!("{} preset does not support personal MCP OAuth", info.id),
                    )
                })?;
                if let Some(url) = self
                    .url
                    .as_deref()
                    .map(str::trim)
                    .filter(|url| !url.is_empty())
                {
                    if info.id == db::MCP_PROVIDER_PARALLEL {
                        if !db::is_mcp_parallel_endpoint(Some(url)) {
                            return Err(ApiError::new(
                                StatusCode::BAD_REQUEST,
                                "invalid_provider_url",
                                format!(
                                    "parallel preset OAuth uses the official endpoint {oauth_url} or its preserved legacy endpoint {}",
                                    db::MCP_PROVIDER_PARALLEL_LEGACY_URL
                                ),
                            ));
                        }
                        if db::is_mcp_parallel_legacy_url(Some(url)) && !existing_parallel_legacy {
                            return Err(ApiError::new(
                                StatusCode::BAD_REQUEST,
                                "invalid_provider_url",
                                format!(
                                    "parallel preset uses the full endpoint {oauth_url}; the legacy endpoint is only preserved for existing installations"
                                ),
                            ));
                        }
                    } else if !urls_equivalent(url, oauth_url) {
                        return Err(ApiError::new(
                            StatusCode::BAD_REQUEST,
                            "invalid_provider_url",
                            format!(
                                "{} preset personal OAuth uses the official endpoint {oauth_url}",
                                info.id
                            ),
                        ));
                    }
                }
            } else {
                let url = self
                    .url
                    .as_deref()
                    .map(str::trim)
                    .filter(|url| !url.is_empty())
                    .ok_or_else(|| {
                        ApiError::new(
                            StatusCode::BAD_REQUEST,
                            "invalid_auth_mode",
                            "personal MCP OAuth requires an HTTPS server URL",
                        )
                    })?;
                let https = reqwest::Url::parse(url)
                    .map(|url| url.scheme() == "https")
                    .unwrap_or(false);
                if !https {
                    return Err(ApiError::new(
                        StatusCode::BAD_REQUEST,
                        "invalid_auth_mode",
                        "personal MCP OAuth requires an HTTPS server URL",
                    ));
                }
            }
        }
        // Issue #375 Phase F: per-row proxy scheme whitelist (reuse #368).
        // Empty/omitted means inherit/clear; non-empty must be
        // http/https/socks5/socks5h with a host. Errors never echo userinfo.
        if let Some(raw) = self.proxy_url.as_deref() {
            let trimmed = raw.trim();
            if !trimmed.is_empty()
                && let Err(message) = db::validate_outbound_proxy_url(trimmed)
            {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "invalid_proxy_url",
                    message,
                ));
            }
        }
        // Provider preset validation (issue #296 Phase 1). `generic` is the
        // implicit untyped value and also an explicit "clear preset" signal,
        // so it carries no transport constraint. Hosted presets require the
        // standard http transport; the managed MiniMax projection stays on
        // builtin_minimax and keeps its source_endpoint_id binding. Unknown
        // ids are rejected instead of being stored.
        if let Some(provider_kind) = self.provider_kind.as_deref().map(str::trim)
            && !provider_kind.is_empty()
            && provider_kind != db::MCP_PROVIDER_GENERIC
        {
            if !db::is_known_mcp_provider(provider_kind) {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "invalid_provider_kind",
                    "provider_kind must be one of generic, minimax, deepseek, context7, firecrawl, parallel",
                ));
            }
            if provider_kind == db::MCP_PROVIDER_MINIMAX {
                if self.transport != "builtin_minimax" {
                    return Err(ApiError::new(
                        StatusCode::BAD_REQUEST,
                        "invalid_provider_kind",
                        "provider_kind minimax requires the builtin_minimax transport",
                    ));
                }
            } else if provider_kind == db::MCP_PROVIDER_DEEPSEEK {
                if self.transport != "builtin_deepseek" {
                    return Err(ApiError::new(
                        StatusCode::BAD_REQUEST,
                        "invalid_provider_kind",
                        "provider_kind deepseek requires the builtin_deepseek transport",
                    ));
                }
            } else if self.transport != "http" {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "invalid_provider_kind",
                    "provider_kind presets require the http transport",
                ));
            }
        }
        // Hosted preset consistency (issue #296 Phase 2): explicit or
        // inherited Context7/Firecrawl rows must use the official endpoint and
        // bearer auth. Custom/self-hosted endpoints must select generic mode
        // explicitly so a row never mixes a preset id with a contradictory URL
        // or auth style. When the client omits provider_kind on update, the
        // inherited preset still drives the check.
        if self.transport == "http" {
            let provider_kind = match self.provider_kind.as_deref().map(str::trim) {
                Some("") | Some(db::MCP_PROVIDER_GENERIC) => None,
                Some(value) if !value.is_empty() => Some(value.to_string()),
                _ => match existing_server_id {
                    Some(id) => state
                        .config_repository
                        .get_mcp_server(id)
                        .await
                        .map_err(|err| ApiError::internal(state, err))?
                        .map(|server| server.effective_provider_kind().to_string()),
                    None => None,
                },
            };
            if let Some(info) = hosted_bearer_preset("http", provider_kind.as_deref()) {
                let effective_auth = self
                    .auth_mode
                    .as_deref()
                    .map(str::trim)
                    .filter(|mode| !mode.is_empty())
                    .map(str::to_string)
                    .or_else(|| {
                        existing_server_id.and_then(|id| {
                            existing_server_for_identity
                                .as_ref()
                                .filter(|server| server.server_id == id)
                                .map(|server| server.effective_auth_mode().to_string())
                        })
                    })
                    .unwrap_or_else(|| db::MCP_AUTH_MODE_BEARER.to_string());
                if info.id == db::MCP_PROVIDER_PARALLEL
                    && !parallel_allows_headers(self.http_headers_json.as_ref())
                {
                    return Err(ApiError::new(
                        StatusCode::BAD_REQUEST,
                        "invalid_http_headers",
                        "parallel preset does not allow custom HTTP headers",
                    ));
                }
                if info.id == db::MCP_PROVIDER_PARALLEL
                    && let Some(url) = self
                        .url
                        .as_deref()
                        .map(str::trim)
                        .filter(|url| !url.is_empty())
                {
                    if !db::is_mcp_parallel_endpoint(Some(url)) {
                        return Err(ApiError::new(
                            StatusCode::BAD_REQUEST,
                            "invalid_provider_url",
                            format!(
                                "parallel preset uses the official endpoint {} or its preserved legacy endpoint {}",
                                db::MCP_PROVIDER_PARALLEL_FULL_URL,
                                db::MCP_PROVIDER_PARALLEL_LEGACY_URL
                            ),
                        ));
                    }
                    if db::is_mcp_parallel_legacy_url(Some(url)) && !existing_parallel_legacy {
                        return Err(ApiError::new(
                            StatusCode::BAD_REQUEST,
                            "invalid_provider_url",
                            format!(
                                "parallel preset uses the full endpoint {}; the legacy endpoint is only preserved for existing installations",
                                db::MCP_PROVIDER_PARALLEL_FULL_URL
                            ),
                        ));
                    }
                }
                if effective_auth == db::MCP_AUTH_MODE_OAUTH {
                    let oauth_url = info.oauth_url.ok_or_else(|| {
                        ApiError::new(
                            StatusCode::BAD_REQUEST,
                            "invalid_provider_auth",
                            format!("{} preset only supports bearer auth", info.id),
                        )
                    })?;
                    if info.id != db::MCP_PROVIDER_PARALLEL
                        && let Some(url) = self
                            .url
                            .as_deref()
                            .map(str::trim)
                            .filter(|url| !url.is_empty())
                        && !urls_equivalent(url, oauth_url)
                    {
                        return Err(ApiError::new(
                            StatusCode::BAD_REQUEST,
                            "invalid_provider_url",
                            format!(
                                "{} preset personal OAuth uses the official endpoint {oauth_url}",
                                info.id
                            ),
                        ));
                    }
                } else if effective_auth == db::MCP_AUTH_MODE_BEARER {
                    let default_url = info.default_url.unwrap_or_default();
                    if info.id != db::MCP_PROVIDER_PARALLEL
                        && let Some(url) = self
                            .url
                            .as_deref()
                            .map(str::trim)
                            .filter(|url| !url.is_empty())
                        && !urls_equivalent(url, default_url)
                    {
                        return Err(ApiError::new(
                            StatusCode::BAD_REQUEST,
                            "invalid_provider_url",
                            format!(
                                "{} preset uses the official endpoint {default_url}; choose generic for a custom URL",
                                info.id
                            ),
                        ));
                    }
                    let has_usable_request_token =
                        self.bearer_tokens.as_ref().is_some_and(|tokens| {
                            tokens
                                .iter()
                                .any(|token| token.enabled && !token.token.trim().is_empty())
                        });
                    if !has_usable_request_token {
                        if self.bearer_tokens.is_some() {
                            return Err(ApiError::new(
                                StatusCode::BAD_REQUEST,
                                "invalid_bearer_tokens",
                                format!("{} preset requires a bearer token", info.id),
                            ));
                        }
                        let has_existing = existing_server_for_identity
                            .as_ref()
                            .filter(|server| server.effective_provider_kind() == info.id)
                            .is_some_and(|server| {
                                server
                                    .bearer_tokens()
                                    .iter()
                                    .any(|token| token.enabled && !token.token.trim().is_empty())
                            });
                        if !has_existing {
                            return Err(ApiError::new(
                                StatusCode::BAD_REQUEST,
                                "invalid_bearer_tokens",
                                format!("{} preset requires a bearer token", info.id),
                            ));
                        }
                    }
                } else {
                    return Err(ApiError::new(
                        StatusCode::BAD_REQUEST,
                        "invalid_provider_auth",
                        format!(
                            "{} preset only supports bearer or personal OAuth auth",
                            info.id
                        ),
                    ));
                }
            }
        }
        // For builtin_minimax the request may legitimately omit
        // `source_endpoint_id` and inherit the existing binding. The
        // effective value drives both the source-presence check and the
        // MiniMax endpoint validation below, so http/stdio updates that
        // clear the binding do not leak the old endpoint here.
        let builtin_transport = is_builtin_transport(&self.transport);
        let effective_source_endpoint_id = if builtin_transport {
            self.source_endpoint_id.or(existing_source_endpoint_id)
        } else {
            None
        };
        if builtin_transport && effective_source_endpoint_id.is_none() {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "invalid_source_endpoint",
                format!("{} requires a source endpoint", self.transport),
            ));
        }
        if builtin_transport && let Some(endpoint_id) = effective_source_endpoint_id {
            if self.transport == "builtin_deepseek"
                && existing_source_endpoint_id.is_some_and(|existing| existing != endpoint_id)
            {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "invalid_source_endpoint",
                    "DeepSeek source endpoint cannot be rebound",
                ));
            }
            let endpoint = state
                .config_repository
                .get_endpoint(endpoint_id)
                .await
                .map_err(|err| ApiError::internal(state, err))?;
            let Some(endpoint) = endpoint else {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "invalid_source_endpoint",
                    format!("{} source endpoint not found", self.transport),
                ));
            };
            if self.transport == "builtin_minimax" {
                if endpoint.provider != db::EndpointProvider::Minimax {
                    return Err(ApiError::new(
                        StatusCode::BAD_REQUEST,
                        "invalid_source_endpoint",
                        "MiniMax source endpoint is required",
                    ));
                }
                if endpoint.scope != scope_for_request(self, user)
                    || endpoint.owner_user_id != owner_for_request(self, user)
                {
                    return Err(ApiError::new(
                        StatusCode::BAD_REQUEST,
                        "invalid_source_endpoint",
                        "MiniMax source endpoint scope does not match the MCP server",
                    ));
                }
            } else if self.transport == "builtin_deepseek" {
                if endpoint.provider != db::EndpointProvider::DeepSeek {
                    return Err(ApiError::new(
                        StatusCode::BAD_REQUEST,
                        "invalid_source_endpoint",
                        "DeepSeek source endpoint is required",
                    ));
                }
                if endpoint.scope != scope_for_request(self, user)
                    || endpoint.owner_user_id != owner_for_request(self, user)
                {
                    return Err(ApiError::new(
                        StatusCode::BAD_REQUEST,
                        "invalid_source_endpoint",
                        "DeepSeek source endpoint scope does not match the MCP server",
                    ));
                }
                if !endpoint.mcp_enabled {
                    return Err(ApiError::new(
                        StatusCode::BAD_REQUEST,
                        "invalid_source_endpoint",
                        "DeepSeek source endpoint MCP exposure is not enabled",
                    ));
                }
            }
        } else if self.source_endpoint_id.is_some() {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "invalid_source_endpoint",
                "source_endpoint_id is only valid for builtin transports",
            ));
        }
        if self.transport == "stdio" {
            if self
                .command
                .as_deref()
                .unwrap_or_default()
                .trim()
                .is_empty()
            {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "invalid_command",
                    "stdio command is required",
                ));
            }
            if self.args.as_ref().is_some_and(|args| {
                !args.is_array()
                    || args
                        .as_array()
                        .is_some_and(|values| values.iter().any(|value| !value.is_string()))
            }) {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "invalid_args",
                    "stdio args must be a JSON array of strings",
                ));
            }
            if self
                .env_json
                .as_ref()
                .is_some_and(|env| !valid_stdio_env(env, true))
            {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "invalid_env",
                    "stdio env must be an object with string values or worker references",
                ));
            }
        }
        let name = self.name.trim();
        if name.is_empty() {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "invalid_name",
                "mcp server name is required",
            ));
        }
        let scope = if user.is_admin {
            self.scope.as_deref().unwrap_or("admin")
        } else {
            "user"
        };
        if !matches!(scope, "admin" | "user") {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "invalid_scope",
                "scope must be admin or user",
            ));
        }
        if let Some(tool_filter_mode) = self.tool_filter_mode.as_deref()
            && !matches!(tool_filter_mode, "blacklist" | "whitelist")
        {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "invalid_tool_filter_mode",
                "tool_filter_mode must be blacklist or whitelist",
            ));
        }
        if let Some(lifecycle_policy) = self.lifecycle_policy.as_deref()
            && !matches!(lifecycle_policy, "auto" | "legacy_initialize")
        {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "invalid_lifecycle_policy",
                "lifecycle_policy must be auto or legacy_initialize",
            ));
        }
        if let Some(version) = self.lifecycle_manual_protocol_version.as_deref()
            && !version.trim().is_empty()
            && !is_valid_protocol_version(version.trim())
        {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "invalid_lifecycle_protocol_version",
                "lifecycle_manual_protocol_version must be a protocol version date such as 2025-06-18",
            ));
        }
        if let Some(aggregate_naming_mode) = self.aggregate_naming_mode.as_deref()
            && !matches!(
                aggregate_naming_mode,
                "qualified_only" | "passthrough_preferred"
            )
        {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "invalid_aggregate_naming_mode",
                "aggregate_naming_mode must be qualified_only or passthrough_preferred",
            ));
        }
        if let Some(auth_mode) = self.auth_mode.as_deref() {
            let trimmed = auth_mode.trim();
            if !trimmed.is_empty() && !db::is_valid_auth_mode(trimmed) {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "invalid_auth_mode",
                    "auth_mode must be none, bearer, or basic",
                ));
            }
            if self.transport != "http" && !trimmed.is_empty() && trimmed != db::MCP_AUTH_MODE_NONE
            {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "invalid_auth_mode",
                    "only http transport supports bearer or basic auth",
                ));
            }
        }
        if let Some(tokens) = &self.bearer_tokens {
            if tokens.iter().any(|value| value.token.trim().is_empty()) {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "invalid_bearer_tokens",
                    "bearer_tokens must not contain empty values",
                ));
            }
            if !tokens.is_empty() && !tokens.iter().any(|value| value.enabled) {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "invalid_bearer_tokens",
                    "at least one bearer token must be enabled",
                ));
            }
        }
        if let Some(http_headers) = &self.http_headers_json
            && let Some(name) = db::reserved_http_header(http_headers)
        {
            let message = format!("http_headers_json must not override reserved header `{name}`");
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "invalid_http_headers",
                &message,
            ));
        }
        // HTTP auth mode validation
        if self.transport == "http" {
            let requested_auth = self.auth_mode.as_deref().map(|v| v.trim()).unwrap_or("");
            if requested_auth == db::MCP_AUTH_MODE_BEARER {
                let has_request_tokens = self
                    .bearer_tokens
                    .as_ref()
                    .is_some_and(|tokens| tokens.iter().any(|t| !t.token.trim().is_empty()));
                if !has_request_tokens {
                    // Need existing tokens when updating
                    let has_existing = if let Some(id) = existing_server_id {
                        state
                            .config_repository
                            .get_mcp_server(id)
                            .await
                            .map_err(|err| ApiError::internal(state, err))?
                            .is_some_and(|server| !server.bearer_tokens().is_empty())
                    } else {
                        false
                    };
                    if !has_existing {
                        return Err(ApiError::new(
                            StatusCode::BAD_REQUEST,
                            "invalid_bearer_tokens",
                            "bearer auth requires at least one bearer token",
                        ));
                    }
                }
            }
            if requested_auth == db::MCP_AUTH_MODE_BASIC {
                let username = self.basic_username.as_deref().unwrap_or("").trim();
                let password = self.basic_password.as_deref().unwrap_or("").trim();
                if username.is_empty() {
                    // Allow keeping existing username on update
                    let has_existing = if let Some(id) = existing_server_id {
                        state
                            .config_repository
                            .get_mcp_server(id)
                            .await
                            .map_err(|err| ApiError::internal(state, err))?
                            .and_then(|s| s.basic_username)
                            .is_some_and(|v| !v.trim().is_empty())
                    } else {
                        false
                    };
                    if !has_existing {
                        return Err(ApiError::new(
                            StatusCode::BAD_REQUEST,
                            "invalid_basic_auth",
                            "basic auth requires a username",
                        ));
                    }
                }
                if password.is_empty() {
                    let has_existing = if let Some(id) = existing_server_id {
                        state
                            .config_repository
                            .get_mcp_server(id)
                            .await
                            .map_err(|err| ApiError::internal(state, err))?
                            .and_then(|s| s.basic_password)
                            .is_some_and(|v| !v.trim().is_empty())
                    } else {
                        false
                    };
                    if !has_existing {
                        return Err(ApiError::new(
                            StatusCode::BAD_REQUEST,
                            "invalid_basic_auth",
                            "basic auth requires a password",
                        ));
                    }
                }
            }
        } else {
            // Non-http transports must not carry HTTP auth material
            if self
                .basic_username
                .as_deref()
                .is_some_and(|v| !v.trim().is_empty())
                || self
                    .basic_password
                    .as_deref()
                    .is_some_and(|v| !v.trim().is_empty())
            {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "invalid_auth_mode",
                    "only http transport supports basic auth",
                ));
            }
        }
        let owner_user_id = if user.is_admin {
            self.owner_user_id
        } else {
            Some(user.user_id)
        };
        if scope == "admin" && owner_user_id.is_some() {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "invalid_owner",
                "admin mcp server cannot have owner",
            ));
        }
        if scope == "user" && owner_user_id.is_none() {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "invalid_owner",
                "user mcp server requires owner",
            ));
        }
        if let Some(owner_user_id) = owner_user_id {
            let owner = state
                .user_store
                .get_active_user(owner_user_id)
                .await
                .map_err(|err| ApiError::internal(state, err))?;
            if owner.is_none() {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "invalid_owner",
                    "owner user not found or inactive",
                ));
            }
        }
        let duplicate = state
            .config_repository
            .get_mcp_server_by_name(name)
            .await
            .map_err(|err| ApiError::internal(state, err))?;
        if duplicate.is_some_and(|server| Some(server.server_id) != existing_server_id) {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "duplicate_mcp_server",
                "mcp server name already exists",
            ));
        }
        Ok(())
    }
}

fn is_builtin_transport(transport: &str) -> bool {
    matches!(transport, "builtin_minimax" | "builtin_deepseek")
}

fn scope_for_request(request: &McpServerRequest, user: &SessionUser) -> String {
    if user.is_admin {
        request.scope.as_deref().unwrap_or("admin").to_string()
    } else {
        "user".to_string()
    }
}

fn owner_for_request(request: &McpServerRequest, user: &SessionUser) -> Option<i64> {
    if user.is_admin {
        request.owner_user_id
    } else {
        Some(user.user_id)
    }
}

/// Registry metadata for a hosted HTTP preset that authenticates with a bearer
/// token. `None` for generic rows, the managed MiniMax projection, stdio, and
/// unknown values, so those paths keep their existing behavior.
fn hosted_bearer_preset(
    transport: &str,
    provider_kind: Option<&str>,
) -> Option<&'static db::McpProviderInfo> {
    if transport != "http" {
        return None;
    }
    let info = db::mcp_provider_info(provider_kind)?;
    (info.default_url.is_some() && info.auth == db::McpProviderAuth::Bearer).then_some(info)
}

fn parallel_allows_headers(headers: Option<&Value>) -> bool {
    headers.is_none_or(|headers| {
        headers
            .as_object()
            .is_some_and(|headers| headers.is_empty())
    })
}

/// Preset URLs are canonical, so a single trailing slash is tolerated while
/// any other difference means the row is a custom endpoint (generic mode).
fn urls_equivalent(left: &str, right: &str) -> bool {
    left.trim().trim_end_matches('/') == right.trim().trim_end_matches('/')
}

fn valid_stdio_env(value: &Value, allow_preserve_null: bool) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    object.iter().all(|(name, value)| {
        let valid_name = !name.is_empty()
            && name.bytes().enumerate().all(|(index, byte)| match index {
                0 => byte == b'_' || byte.is_ascii_uppercase() || byte.is_ascii_lowercase(),
                _ => {
                    byte == b'_'
                        || byte.is_ascii_uppercase()
                        || byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                }
            });
        let valid_value = value.as_str().is_some_and(|value| {
            !value.starts_with("{env:") || db::mcp_env_reference_name(value).is_some()
        });
        valid_name && (valid_value || (allow_preserve_null && value.is_null()))
    })
}

fn merge_env_json(submitted: Value, existing: Option<&Value>) -> Value {
    let Some(submitted_object) = submitted.as_object() else {
        return submitted;
    };
    let existing_object = existing.and_then(Value::as_object);
    Value::Object(
        submitted_object
            .iter()
            .filter_map(|(name, value)| {
                if value.is_null() {
                    existing_object
                        .and_then(|object| object.get(name))
                        .cloned()
                        .map(|value| (name.clone(), value))
                } else {
                    Some((name.clone(), value.clone()))
                }
            })
            .collect(),
    )
}

/// A plausible MCP protocol-version date (`YYYY-MM-DD`). Month and day ranges
/// are validated so an operator typo is rejected at save time instead of being
/// silently ignored at connect time.
fn is_valid_protocol_version(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !value[0..4].chars().all(|c| c.is_ascii_digit())
        || !value[5..7].chars().all(|c| c.is_ascii_digit())
        || !value[8..10].chars().all(|c| c.is_ascii_digit())
    {
        return false;
    }
    let month = value[5..7].parse::<u32>().unwrap_or(0);
    let day = value[8..10].parse::<u32>().unwrap_or(0);
    (1..=12).contains(&month) && (1..=31).contains(&day)
}

#[cfg(test)]
mod tests {
    use super::{
        McpServerRequest, SessionUser, is_valid_protocol_version, merge_env_json, public_env_json,
    };
    use crate::db::McpServer;
    use uuid::Uuid;

    fn admin_user() -> SessionUser {
        SessionUser {
            auth_version: uuid::Uuid::nil(),
            issued_at: 0,
            user_id: 1,
            login_name: "admin".to_string(),
            display_name: "Admin".to_string(),
            is_admin: true,
        }
    }

    fn existing_with_source(endpoint_id: Uuid) -> McpServer {
        McpServer {
            server_id: Uuid::new_v4(),
            source_endpoint_id: Some(endpoint_id),
            scope: "admin".to_string(),
            owner_user_id: None,
            name: "managed".to_string(),
            aggregate_naming_mode: "passthrough_preferred".to_string(),
            transport: "builtin_minimax".to_string(),
            provider_kind: Some(crate::db::MCP_PROVIDER_MINIMAX.to_string()),
            url: None,
            command: None,
            args: serde_json::json!([]),
            env_json: serde_json::json!({}),
            bearer_tokens_json: serde_json::json!([]),
            http_headers_json: serde_json::json!({}),
            auth_mode: crate::db::MCP_AUTH_MODE_NONE.to_string(),
            basic_username: None,
            basic_password: None,
            proxy_url: None,
            has_proxy_url: false,
            tool_filter_mode: "blacklist".to_string(),
            allowed_tools: serde_json::json!([]),
            disabled_tools: serde_json::json!([]),
            disabled_resources: serde_json::json!([]),
            enabled: true,
            timeout_ms: 30_000,
            lifecycle_policy: "auto".to_string(),
            lifecycle_manual_protocol_version: None,
            lifecycle_learned_mode: None,
            lifecycle_learned_protocol_version: None,
            lifecycle_learned_for_updated_at: None,
            lifecycle_learned_at: None,
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
        }
    }

    fn request_for_transport(transport: &str) -> McpServerRequest {
        McpServerRequest {
            scope: Some("admin".to_string()),
            owner_user_id: None,
            source_endpoint_id: None,
            name: "reconfigured".to_string(),
            aggregate_naming_mode: None,
            transport: transport.to_string(),
            provider_kind: None,
            url: if transport == "http" {
                Some("http://127.0.0.1:3000/mcp".to_string())
            } else {
                None
            },
            command: if transport == "stdio" {
                Some("mcpd".to_string())
            } else {
                None
            },
            args: None,
            env_json: None,
            bearer_tokens: None,
            http_headers_json: None,
            auth_mode: None,
            basic_username: None,
            basic_password: None,
            proxy_url: None,
            has_proxy_url: None,
            tool_filter_mode: None,
            allowed_tools: None,
            disabled_tools: None,
            disabled_resources: None,
            enabled: None,
            timeout_ms: None,
            lifecycle_policy: None,
            lifecycle_manual_protocol_version: None,
        }
    }

    #[test]
    fn protocol_version_validation_accepts_known_dates() {
        assert!(is_valid_protocol_version("2026-07-28"));
        assert!(is_valid_protocol_version("2025-06-18"));
        assert!(is_valid_protocol_version("2024-10-07"));
    }

    #[test]
    fn protocol_version_validation_rejects_garbage() {
        assert!(!is_valid_protocol_version("2025-13-01"));
        assert!(!is_valid_protocol_version("2025-06-32"));
        assert!(!is_valid_protocol_version("06-18"));
        assert!(!is_valid_protocol_version("latest"));
        assert!(!is_valid_protocol_version(""));
    }

    #[test]
    fn public_environment_values_are_hidden_but_worker_references_remain() {
        let public = public_env_json(&serde_json::json!({
            "MINIMAX_API_KEY": "secret",
            "MINIMAX_API_HOST": "{env:MINIMAX_API_HOST}",
        }));

        assert_eq!(
            public,
            serde_json::json!({
                "MINIMAX_API_KEY": null,
                "MINIMAX_API_HOST": "{env:MINIMAX_API_HOST}"
            })
        );
    }

    #[test]
    fn null_environment_values_preserve_existing_values_on_update() {
        let merged = merge_env_json(
            serde_json::json!({ "MINIMAX_API_KEY": null, "NEW_VALUE": "new" }),
            Some(&serde_json::json!({ "MINIMAX_API_KEY": "secret" })),
        );

        assert_eq!(
            merged,
            serde_json::json!({
                "MINIMAX_API_KEY": "secret",
                "NEW_VALUE": "new"
            })
        );
    }

    #[test]
    fn managed_binding_preserved_for_builtin_minimax_update() {
        let endpoint_id = Uuid::new_v4();
        let existing = existing_with_source(endpoint_id);
        let request = McpServerRequest {
            source_endpoint_id: None,
            ..request_for_transport("builtin_minimax")
        };

        let input = request.into_input(&admin_user(), Some(&existing));
        assert_eq!(input.source_endpoint_id, Some(endpoint_id));
    }

    #[test]
    fn managed_binding_cleared_for_http_update() {
        let endpoint_id = Uuid::new_v4();
        let existing = existing_with_source(endpoint_id);
        let request = McpServerRequest {
            source_endpoint_id: None,
            ..request_for_transport("http")
        };

        let input = request.into_input(&admin_user(), Some(&existing));
        assert_eq!(input.source_endpoint_id, None);
    }

    #[test]
    fn managed_binding_cleared_for_stdio_update() {
        let endpoint_id = Uuid::new_v4();
        let existing = existing_with_source(endpoint_id);
        let request = McpServerRequest {
            source_endpoint_id: None,
            ..request_for_transport("stdio")
        };

        let input = request.into_input(&admin_user(), Some(&existing));
        assert_eq!(input.source_endpoint_id, None);
    }

    #[test]
    fn managed_minimax_rows_always_carry_the_minimax_preset() {
        let endpoint_id = Uuid::new_v4();
        let existing = existing_with_source(endpoint_id);
        let request = McpServerRequest {
            source_endpoint_id: None,
            provider_kind: Some("context7".to_string()),
            ..request_for_transport("builtin_minimax")
        };

        let input = request.into_input(&admin_user(), Some(&existing));
        assert_eq!(
            input.provider_kind.as_deref(),
            Some(crate::db::MCP_PROVIDER_MINIMAX),
            "explicit preset must not relabel a managed minimax row"
        );
    }

    #[test]
    fn response_provider_kind_preserves_stored_value() {
        let managed = existing_with_source(Uuid::new_v4());
        let response: super::McpServer = (&managed).into();
        assert_eq!(response.provider_kind.as_deref(), Some("minimax"));

        let mut legacy = existing_with_source(Uuid::new_v4());
        legacy.transport = "http".to_string();
        legacy.provider_kind = None;
        let response: super::McpServer = (&legacy).into();
        assert_eq!(
            response.provider_kind, None,
            "legacy rows keep the untyped null value"
        );
    }

    #[test]
    fn provider_kind_omitted_keeps_existing_value() {
        let mut existing = existing_with_source(Uuid::new_v4());
        existing.transport = "http".to_string();
        existing.provider_kind = Some("firecrawl".to_string());

        let input = McpServerRequest {
            ..request_for_transport("http")
        }
        .into_input(&admin_user(), Some(&existing));
        assert_eq!(input.provider_kind.as_deref(), Some("firecrawl"));

        let created = McpServerRequest {
            ..request_for_transport("http")
        }
        .into_input(&admin_user(), None);
        assert_eq!(created.provider_kind, None);
    }

    #[test]
    fn provider_kind_empty_or_generic_clears_preset() {
        let mut existing = existing_with_source(Uuid::new_v4());
        existing.transport = "http".to_string();
        existing.provider_kind = Some("context7".to_string());

        for cleared in ["", "generic", "  "] {
            let input = McpServerRequest {
                provider_kind: Some(cleared.to_string()),
                ..request_for_transport("http")
            }
            .into_input(&admin_user(), Some(&existing));
            assert_eq!(input.provider_kind, None, "value {cleared:?} must clear");
        }
    }

    #[test]
    fn provider_kind_is_dropped_when_transport_switches_to_stdio() {
        let mut existing = existing_with_source(Uuid::new_v4());
        existing.transport = "http".to_string();
        existing.provider_kind = Some("firecrawl".to_string());

        let input = McpServerRequest {
            command: Some("mcpd".to_string()),
            ..request_for_transport("stdio")
        }
        .into_input(&admin_user(), Some(&existing));
        assert_eq!(input.provider_kind, None);
    }

    #[test]
    fn provider_kind_explicit_preset_is_applied_verbatim() {
        let input = McpServerRequest {
            provider_kind: Some("  context7  ".to_string()),
            ..request_for_transport("http")
        }
        .into_input(&admin_user(), None);
        assert_eq!(input.provider_kind.as_deref(), Some("context7"));
    }

    #[test]
    fn hosted_preset_matches_only_bearer_http_presets() {
        assert!(super::hosted_bearer_preset("http", Some("context7")).is_some());
        assert!(super::hosted_bearer_preset("http", Some("firecrawl")).is_some());
        assert!(super::hosted_bearer_preset("http", Some("generic")).is_none());
        assert!(super::hosted_bearer_preset("http", Some("minimax")).is_none());
        assert!(super::hosted_bearer_preset("http", None).is_none());
        assert!(super::hosted_bearer_preset("stdio", Some("context7")).is_none());
        assert!(super::hosted_bearer_preset("builtin_minimax", Some("minimax")).is_none());
    }

    #[test]
    fn preset_url_equivalence_tolerates_trailing_slash_only() {
        assert!(super::urls_equivalent(
            "https://mcp.context7.com/mcp/",
            "https://mcp.context7.com/mcp"
        ));
        assert!(!super::urls_equivalent(
            "https://self-hosted.example.com/mcp",
            "https://mcp.context7.com/mcp"
        ));
    }

    #[test]
    fn preset_into_input_derives_default_url_and_bearer_auth() {
        for (value, preset_url) in [
            ("context7", "https://mcp.context7.com/mcp"),
            ("firecrawl", "https://mcp.firecrawl.dev/v2/mcp"),
        ] {
            let input = McpServerRequest {
                provider_kind: Some(value.to_string()),
                url: None,
                auth_mode: None,
                bearer_tokens: Some(vec![crate::db::McpBearerToken {
                    token: "preset-token".to_string(),
                    enabled: true,
                }]),
                ..request_for_transport("http")
            }
            .into_input(&admin_user(), None);

            assert_eq!(input.provider_kind.as_deref(), Some(value));
            assert_eq!(
                input.url.as_deref(),
                Some(preset_url),
                "{value} must persist the official endpoint"
            );
            assert_eq!(input.auth_mode, crate::db::MCP_AUTH_MODE_BEARER);
        }
    }

    #[test]
    fn preset_into_input_keeps_preset_when_request_omits_provider_kind() {
        let mut existing = existing_with_source(Uuid::new_v4());
        existing.transport = "http".to_string();
        existing.provider_kind = Some("context7".to_string());
        existing.url = Some("https://mcp.context7.com/mcp".to_string());
        existing.auth_mode = crate::db::MCP_AUTH_MODE_BEARER.to_string();
        existing.bearer_tokens_json = serde_json::json!(["stored-token"]);

        let input = McpServerRequest {
            url: Some("https://legacy.example.com/mcp".to_string()),
            auth_mode: None,
            ..request_for_transport("http")
        }
        .into_input(&admin_user(), Some(&existing));

        assert_eq!(input.provider_kind.as_deref(), Some("context7"));
        assert_eq!(input.url.as_deref(), Some("https://mcp.context7.com/mcp"));
        assert_eq!(input.auth_mode, crate::db::MCP_AUTH_MODE_BEARER);
        assert_eq!(
            input.bearer_tokens_json,
            serde_json::json!(["stored-token"])
        );
    }

    #[test]
    fn generic_custom_url_into_input_is_untouched() {
        let input = McpServerRequest {
            provider_kind: Some("generic".to_string()),
            url: Some("https://self-hosted.example.com/mcp".to_string()),
            ..request_for_transport("http")
        }
        .into_input(&admin_user(), None);

        assert_eq!(input.provider_kind, None);
        assert_eq!(
            input.url.as_deref(),
            Some("https://self-hosted.example.com/mcp")
        );
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct McpTestResponse {
    pub ok: bool,
    pub message: String,
    #[schema(value_type = u64)]
    pub duration_ms: u128,
    pub tool_count: usize,
    pub resource_count: usize,
    pub prompt_count: usize,
    pub tools: Vec<McpCatalogItem>,
    pub resources: Vec<McpCatalogItem>,
    pub prompts: Vec<McpCatalogItem>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct McpCatalogStatus {
    pub status: String,
    pub freshness: String,
    pub fetched_at: Option<chrono::DateTime<chrono::Utc>>,
    pub tool_count: usize,
    pub resource_count: usize,
    pub prompt_count: usize,
    pub last_failure: Option<String>,
    pub backoff_active: bool,
    pub omitted: bool,
}

impl McpCatalogStatus {
    pub fn unknown() -> Self {
        Self {
            status: "unknown".to_string(),
            freshness: "missing".to_string(),
            fetched_at: None,
            tool_count: 0,
            resource_count: 0,
            prompt_count: 0,
            last_failure: None,
            backoff_active: false,
            omitted: false,
        }
    }

    pub fn disabled() -> Self {
        Self {
            status: "disabled".to_string(),
            freshness: "missing".to_string(),
            fetched_at: None,
            tool_count: 0,
            resource_count: 0,
            prompt_count: 0,
            last_failure: None,
            backoff_active: false,
            omitted: false,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct McpCatalogResponse {
    pub tools: Vec<McpCatalogItem>,
    pub resources: Vec<McpCatalogItem>,
    pub prompts: Vec<McpCatalogItem>,
    pub catalog_status: McpCatalogStatus,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct McpCatalogItem {
    pub name: String,
    pub aggregate_names: Vec<String>,
    pub title: Option<String>,
    pub description: Option<String>,
}
