//! Mapping helpers between the unified model route DTOs and the
//! PostgreSQL row models.

use crate::db::ModelEndpointRule as PgModelEndpointRule;

use super::{UnifiedModelRoute, UnifiedModelRouteTarget};

pub(super) fn from_postgres(rule: PgModelEndpointRule) -> UnifiedModelRoute {
    UnifiedModelRoute {
        rule_id: rule.rule_id,
        scope: rule.scope,
        owner_user_id: rule.owner_user_id,
        model_pattern: rule.model_pattern,
        routing_strategy: rule.routing_strategy,
        capability_overrides: rule.capability_overrides,
        enabled: rule.enabled,
        targets: rule.targets.into_iter().map(from_postgres_target).collect(),
    }
}

pub(super) fn from_postgres_target(target: crate::db::ModelRouteTarget) -> UnifiedModelRouteTarget {
    // Issue #368 Phase C (P2): carry the saved-override indicator; the
    // secret itself stays redacted.
    let has_proxy_url_override = target.has_proxy_url_override
        || target
            .proxy_url_override
            .as_deref()
            .is_some_and(|raw| !raw.trim().is_empty());
    UnifiedModelRouteTarget {
        target_id: target.target_id,
        rule_id: target.rule_id,
        endpoint_id: target.endpoint_id,
        endpoint_name: target.endpoint_name,
        endpoint_enabled: target.endpoint_enabled,
        position: target.position,
        enabled: target.enabled,
        upstream_model: target.upstream_model,
        native_api: target.native_api,
        has_proxy_url_override,
        active_windows: target.active_windows,
        dev_system_normalize: target.dev_system_normalize,
        // Issue #566: carry the thinking adaptation switch.
        thinking_downgrade_enabled: target.thinking_downgrade_enabled,
        thinking_effort_override: target.thinking_effort_override,
        compact_mode: target.compact_mode,
        // Issue #637: free-form target override surfaced unchanged.
        service_tier: target.service_tier,
        // Issue #1032: nullable dimension override surfaced unchanged.
        embedding_dimensions_override: target.embedding_dimensions_override,
        // Manual new-session preference surfaced unchanged.
        prefer_new_sessions: target.prefer_new_sessions,
    }
}
