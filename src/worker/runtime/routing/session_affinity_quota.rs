use crate::{
    db,
    response_affinity::ResponseAffinityBinding,
    routing::{
        candidate_target_for_binding, credential_binding, normalize_upstream_model,
        select_bound_credential,
    },
    worker::runtime::prompt_log::RequestPromptLog,
    worker::runtime::request_assembly::BufferedBridgeRequest,
    worker_admin::token_plan_cache::TokenPlanQuotaCache,
};

use super::{key_pool, quota_selection::request_model, session_affinity::SessionAffinitySelection};

/// Outcome of resolving a session-affinity binding against the current
/// candidate and quota snapshot.
pub(super) enum BindingSelection<'a> {
    /// The bound endpoint/key is usable as-is.
    Selected(SessionAffinitySelection<'a>),
    /// The bound key still exists but its quota window is exhausted; the
    /// caller redraws from the unified pool with that unit removed.
    QuotaExhausted,
    /// The bound endpoint or key is gone/disabled; strict affinity applies.
    Unavailable,
}

pub(super) fn selection_for_binding<'a>(
    candidate: &'a db::ModelRouteCandidate,
    binding: &ResponseAffinityBinding,
    request: &BufferedBridgeRequest,
    quota_cache: Option<&TokenPlanQuotaCache>,
) -> BindingSelection<'a> {
    let Some(target) = candidate_target_for_binding(candidate, binding).filter(|target| {
        target.enabled
            && crate::db::effective_stored_is_active_at(
                target.active_windows.as_deref(),
                target.endpoint_active_windows.as_deref(),
                crate::db::worker_local_minutes_now(),
            )
    }) else {
        return BindingSelection::Unavailable;
    };
    let Some(key_selection) = select_bound_credential(target, binding) else {
        return BindingSelection::Unavailable;
    };
    let model = request_model(request);
    let context = super::quota_eligibility::QuotaContext {
        user_id: request.user_id,
        model: model.as_deref(),
        path: &request.path,
    }
    .effective(target.upstream_model.as_deref());
    if key_pool::assess_target_credential(quota_cache, target, key_selection.key_id, context)
        .weight()
        .is_none()
    {
        return BindingSelection::QuotaExhausted;
    }
    BindingSelection::Selected(SessionAffinitySelection {
        target,
        key_selection,
        route_selection_reason: db::RouteSelectionReason::SessionAffinity,
        quota_probe: None,
    })
}

fn previous_response_chain(request_prompt_log: &RequestPromptLog) -> bool {
    request_prompt_log
        .request_previous_response_id
        .as_deref()
        .map(str::trim)
        .is_some_and(|value| !value.is_empty())
}

/// Unit id of the currently bound selection so the redraw can exclude it.
/// Keys use their key id; a target-level secret unit uses the target id.
///
/// Legacy bindings predate `endpoint_key_id` and carry only the endpoint plus
/// a key fingerprint. Resolve the fingerprint back to the current key row so
/// the exclusion matches the pool unit id (`key_id`) instead of falling back
/// to the incomparable `target_id`.
fn bound_unit_id(
    candidate: &db::ModelRouteCandidate,
    binding: &ResponseAffinityBinding,
) -> Option<uuid::Uuid> {
    if let Some(key_id) = binding.endpoint_key_id {
        return Some(key_id);
    }
    candidate_target_for_binding(candidate, binding)
        .and_then(|target| select_bound_credential(target, binding))
        .and_then(|selection| selection.key_id)
}

/// Redraw after the bound key's quota is exhausted. The bound unit is
/// removed from the pool and a fresh weighted unit is drawn. A
/// `previous_response_id` continuation keeps the upstream node pinned: the
/// pool is narrowed to the bound endpoint and no cross-endpoint migration
/// is allowed.
pub(super) fn quota_failover_selection<'a>(
    candidate: &'a db::ModelRouteCandidate,
    binding: &ResponseAffinityBinding,
    request: &BufferedBridgeRequest,
    request_prompt_log: &RequestPromptLog,
    quota_cache: &TokenPlanQuotaCache,
    stable_key: &str,
    _estimated_tokens: u64,
) -> Option<(SessionAffinitySelection<'a>, ResponseAffinityBinding)> {
    let model = request_model(request);
    let context = super::quota_eligibility::QuotaContext {
        user_id: request.user_id,
        model: model.as_deref(),
        path: &request.path,
    };
    if request_prompt_log
        .conversation_override_endpoint_key_id
        .is_some()
    {
        return None;
    }
    let exclude = bound_unit_id(candidate, binding);
    let chained = previous_response_chain(request_prompt_log);
    let mut pool = key_pool::candidate_units(candidate, Some(quota_cache), context, exclude, true);
    if chained {
        // A continuation keeps the upstream node pinned. A binding with a
        // target identity pins the exact endpoint and model; a legacy
        // binding pins the endpoint only.
        match binding.target.as_ref() {
            Some(identity) => pool.units.retain(|unit| {
                unit.target.endpoint_id == binding.endpoint_id
                    && normalize_upstream_model(unit.target.upstream_model.as_deref())
                        == identity.upstream_model
            }),
            None => pool
                .units
                .retain(|unit| unit.target.endpoint_id == binding.endpoint_id),
        }
    }
    if let Some(endpoint) = request_prompt_log.conversation_override_endpoint_id {
        pool.units
            .retain(|unit| unit.target.endpoint_id == endpoint);
    }
    key_pool::prefer_owned(&mut pool.units, request.user_id);
    let unit = key_pool::draw(&pool.units, stable_key)?;
    Some((
        SessionAffinitySelection {
            target: unit.target,
            key_selection: unit.key.clone(),
            route_selection_reason: db::RouteSelectionReason::QuotaFailover,
            quota_probe: None,
        },
        credential_binding(unit.target, &unit.key),
    ))
}

pub(super) fn log_quota_failover(
    rule_id: uuid::Uuid,
    from: &ResponseAffinityBinding,
    to: &ResponseAffinityBinding,
    request_prompt_log: &RequestPromptLog,
) {
    tracing::warn!(
        event = "quota_failover",
        model_route_rule_id = %rule_id,
        from_endpoint_id = %from.endpoint_id,
        from_endpoint_key_id = from.endpoint_key_id.map(|id| id.to_string()).unwrap_or_default(),
        to_endpoint_id = %to.endpoint_id,
        to_endpoint_key_id = to.endpoint_key_id.map(|id| id.to_string()).unwrap_or_default(),
        endpoint_changed = from.endpoint_id != to.endpoint_id,
        previous_response_chain = previous_response_chain(request_prompt_log),
        "session affinity migrated after bound key quota exhaustion"
    );
}
