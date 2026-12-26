//! Mapping helpers between the unified DTO types and the
//! PostgreSQL row models.

use crate::{
    config::NativeApi,
    db::{EndpointApiKey as PgEndpointApiKey, ProviderEndpoint as PgProviderEndpoint},
};

use super::{UnifiedEndpointApiKey, UnifiedProviderEndpoint};

pub(super) fn from_postgres(endpoint: PgProviderEndpoint) -> UnifiedProviderEndpoint {
    // Issue #368 Phase C (P2): carry the saved-proxy indicator; the secret
    // itself stays redacted (unified never holds `proxy_url`).
    let has_proxy_url = endpoint.has_proxy_url
        || endpoint
            .proxy_url
            .as_deref()
            .is_some_and(|raw| !raw.trim().is_empty());
    UnifiedProviderEndpoint {
        endpoint_id: endpoint.endpoint_id,
        scope: endpoint.scope,
        owner_user_id: endpoint.owner_user_id,
        name: endpoint.name,
        provider: endpoint.provider,
        provider_region: endpoint.provider_region,
        // Issue #599 R2a: carried through (row SELECTs default both);
        // the repository enriches them from token presence afterwards.
        plan: endpoint.plan,
        service_tier: endpoint.service_tier,
        base_url: endpoint.base_url,
        native_api: parse_native_api(&endpoint.native_api),
        native_api_source: endpoint.native_api_source,
        key_lb_enabled: endpoint.key_lb_enabled,
        enabled: endpoint.enabled,
        mcp_enabled: endpoint.mcp_enabled,
        has_proxy_url,
        // Issue #599 R2a: carried through (the repository stamps the derived
        // values from token presence after mapping).
        has_oauth_token: endpoint.has_oauth_token,
        // Issue #589: carried through; the repository stamps it from the
        // dedicated Admin API key query.
        has_admin_api_key: endpoint.has_admin_api_key,
        // Issue #392 Phase K: carry schedule through unified shape.
        active_windows: endpoint.active_windows,
        created_at: endpoint.created_at,
        updated_at: endpoint.updated_at,
        api_keys: endpoint
            .api_keys
            .into_iter()
            .map(from_postgres_api_key)
            .collect(),
    }
}

fn from_postgres_api_key(key: PgEndpointApiKey) -> UnifiedEndpointApiKey {
    UnifiedEndpointApiKey {
        key_id: key.key_id,
        endpoint_id: key.endpoint_id,
        key_label: key.key_label,
        position: key.position,
        enabled: key.enabled,
        created_at: key.created_at,
        updated_at: key.updated_at,
    }
}

pub(super) fn parse_native_api(value: &str) -> NativeApi {
    serde_json::from_value(serde_json::Value::String(value.to_string())).unwrap_or(NativeApi::Auto)
}

pub(super) fn unified_to_pg(endpoint: UnifiedProviderEndpoint) -> crate::db::ProviderEndpoint {
    let created_at = endpoint.created_at;
    let updated_at = endpoint.updated_at;
    crate::db::ProviderEndpoint {
        endpoint_id: endpoint.endpoint_id,
        scope: endpoint.scope,
        owner_user_id: endpoint.owner_user_id,
        name: endpoint.name,
        provider: endpoint.provider,
        provider_region: endpoint.provider_region,
        // Issue #599 R2a: carry the derived plan so list/get responses share
        // one shape with the single-endpoint shape.
        plan: endpoint.plan,
        service_tier: endpoint.service_tier,
        base_url: endpoint.base_url,
        native_api: endpoint.native_api.as_str().to_string(),
        native_api_source: endpoint.native_api_source,
        api_key: String::new(),
        // Issue #368 Phase A: Unified is the redacted admin shape; the
        // proxy secret never leaves the store via this path (mirrors
        // `api_key` redaction). Decrypted reads use dedicated helpers.
        proxy_url: None,
        // Issue #368 Phase C (P2): carry the saved-proxy indicator so the
        // page response matches the single-endpoint shape.
        has_proxy_url: endpoint.has_proxy_url,
        // Issue #599 R2a: carry the saved-token indicator the same way; the
        // secrets themselves never travel this path.
        has_oauth_token: endpoint.has_oauth_token,
        // Issue #589: carry the saved-Admin-API-Key indicator; the secret
        // itself never travels this path.
        has_admin_api_key: endpoint.has_admin_api_key,
        // Issue #392 Phase K: carry schedule through unified shape.
        active_windows: endpoint.active_windows,
        key_lb_enabled: endpoint.key_lb_enabled,
        enabled: endpoint.enabled,
        mcp_enabled: endpoint.mcp_enabled,
        created_at,
        updated_at,
        api_keys: endpoint
            .api_keys
            .into_iter()
            .map(|key| crate::db::EndpointApiKey {
                contributor_user_id: None,
                credential_revision: None,
                key_id: key.key_id,
                endpoint_id: key.endpoint_id,
                key_label: key.key_label,
                api_key: String::new(),
                position: key.position,
                enabled: key.enabled,
                created_at: key.created_at,
                updated_at: key.updated_at,
            })
            .collect(),
    }
}
