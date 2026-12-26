use std::fmt;

use anyhow::Result;
use http::StatusCode;

use crate::{
    db,
    response_affinity::{ResponseAffinityBinding, ResponseAffinityStore, log_unavailable},
    routing::{credential_binding, healed_credential_binding},
    worker::runtime::context::AffinityFailureAudit,
    worker_admin::token_plan_cache::{TokenPlanQuotaCache, estimate_input_tokens},
};

use super::super::{
    RequestExecutionContext, context::RuntimeServices, prompt_log::RequestPromptLog,
    request_assembly::BufferedBridgeRequest,
};
use super::quota_selection::{refresh_candidate_quota, request_model};
use super::quota_unavailable::QuotaUnavailableError;
use super::selection::endpoint_key_stickiness_value;
use super::session_affinity_quota::{
    BindingSelection, log_quota_failover, quota_failover_selection, selection_for_binding,
};
use super::session_quota_selection::NewSessionPreferencePermission;
use super::{
    quota_eligibility::QuotaContext,
    quota_probe::{self, ProbeClaim, QuotaProbePermit},
};

#[derive(Debug, Clone)]
pub(in crate::worker::runtime) struct RouteAffinityError {
    pub(in crate::worker::runtime) status: StatusCode,
    pub(in crate::worker::runtime) code: &'static str,
    pub(in crate::worker::runtime) message: &'static str,
    pub(in crate::worker::runtime) audit: AffinityFailureAudit,
}

impl RouteAffinityError {
    fn identity_required() -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            code: "responses_session_identity_required",
            message: "session affinity requires a stable session identity",
            audit: AffinityFailureAudit::default(),
        }
    }

    fn backend_unavailable() -> Self {
        Self {
            status: StatusCode::SERVICE_UNAVAILABLE,
            code: "responses_session_affinity_unavailable",
            message: "session affinity backend is unavailable",
            audit: AffinityFailureAudit::default(),
        }
    }

    pub(super) fn target_unavailable(audit: AffinityFailureAudit) -> Self {
        Self {
            status: StatusCode::SERVICE_UNAVAILABLE,
            code: "responses_session_affinity_target_unavailable",
            message: "the bound session endpoint or API key is unavailable",
            audit,
        }
    }

    fn conflict(audit: AffinityFailureAudit) -> Self {
        Self {
            status: StatusCode::CONFLICT,
            code: "responses_session_affinity_conflict",
            message: "the requested endpoint or API key conflicts with the bound session",
            audit,
        }
    }
}

impl fmt::Display for RouteAffinityError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.message)
    }
}

impl std::error::Error for RouteAffinityError {}

pub(super) struct SessionAffinitySelection<'a> {
    pub(super) target: &'a db::ModelRouteCandidateTarget,
    pub(super) key_selection: db::EndpointApiKeySelection,
    pub(super) route_selection_reason: db::RouteSelectionReason,
    pub(super) quota_probe: Option<QuotaProbePermit>,
}

pub(super) async fn select<'a>(
    services: &RuntimeServices,
    request_ctx: &RequestExecutionContext,
    candidate: &'a db::ModelRouteCandidate,
    request: &BufferedBridgeRequest,
    user_id: i64,
) -> Result<SessionAffinitySelection<'a>> {
    let request_prompt_log = &request_ctx.request_prompt_log;
    let Some(stable_identity) = endpoint_key_stickiness_value(request, request_prompt_log) else {
        return Err(anyhow::Error::new(RouteAffinityError::identity_required()));
    };

    let Some(admin_state) = services.admin_state() else {
        return Err(anyhow::Error::new(RouteAffinityError::backend_unavailable()));
    };

    let store = admin_state.replay_cache.response_affinity();
    let cache_key = ResponseAffinityStore::cache_key(user_id, candidate.rule_id, &stable_identity);
    let mut binding = match store.get(&cache_key).await {
        Ok(binding) => binding,
        Err(err) => {
            log_unavailable(&err);
            return Err(anyhow::Error::new(RouteAffinityError::backend_unavailable()));
        }
    };
    // The new-session preference only steers a session without a binding.
    // Once a binding has been observed for this session, the selection
    // follows the automatic rules, whether the binding is kept, healed or
    // rebuilt.
    let mut observed_existing_binding = binding.is_some();
    let quota_cache = &admin_state.token_plan_quota;
    refresh_candidate_quota(services, candidate, request.user_id).await;
    let model = request_model(request);
    let estimated = estimate_input_tokens(&request.body);
    let admit = async |selection: &SessionAffinitySelection<'_>| -> Result<()> {
        let contributor = super::selected_contributor(
            selection.target.endpoint_id,
            &selection.target.api_keys,
            selection.key_selection.key_id,
        );
        services
            .authorize_payment(request_ctx, contributor, false)
            .await
            .map_err(anyhow::Error::new)
    };

    let mut stale = None;
    for _ in 0..2 {
        if let Some(current_binding) = binding.clone() {
            let audit = binding_audit(
                candidate.rule_id,
                Some(&current_binding),
                request_prompt_log,
            );
            if override_conflicts_with_binding(&current_binding, request_prompt_log) {
                return Err(anyhow::Error::new(RouteAffinityError::conflict(audit)));
            }
            let binding_selection = match selection_for_binding(
                candidate,
                &current_binding,
                request,
                Some(quota_cache),
            ) {
                BindingSelection::Selected(mut selection) => {
                    let prefer_owned = request_prompt_log
                        .conversation_override_endpoint_id
                        .is_none()
                        && request_prompt_log
                            .conversation_override_endpoint_key_id
                            .is_none()
                        && request_prompt_log.request_previous_response_id.is_none()
                        && !super::key_pool::is_owned(
                            &selection.target.api_keys,
                            selection.key_selection.key_id,
                            request.user_id,
                        )
                        && super::key_pool::owned_selection(
                            candidate,
                            Some(quota_cache),
                            QuotaContext {
                                user_id: request.user_id,
                                model: model.as_deref(),
                                path: &request.path,
                            },
                            &stable_identity,
                        )
                        .is_some();
                    if !prefer_owned && claim_selection_probe(quota_cache, &mut selection) {
                        BindingSelection::Selected(selection)
                    } else {
                        BindingSelection::QuotaExhausted
                    }
                }
                other => other,
            };
            match binding_selection {
                BindingSelection::Selected(selection) => {
                    Box::pin(admit(&selection)).await?;
                    heal_stale_binding(&store, &cache_key, &current_binding, &selection).await;
                    return Ok(selection);
                }
                BindingSelection::QuotaExhausted => {
                    let Some((selection, replacement)) = quota_failover_with_probe(
                        candidate,
                        &current_binding,
                        request,
                        request_prompt_log,
                        quota_cache,
                        &stable_identity,
                        estimated,
                    ) else {
                        return Err(anyhow::Error::new(QuotaUnavailableError));
                    };
                    Box::pin(admit(&selection)).await?;
                    match store
                        .replace_if_current(&cache_key, &current_binding, &replacement)
                        .await
                    {
                        Ok(true) => {
                            log_quota_failover(
                                candidate.rule_id,
                                &current_binding,
                                &replacement,
                                request_prompt_log,
                            );
                            return Ok(selection);
                        }
                        Ok(false) => {
                            // A concurrent worker rebound the session first;
                            // reload and re-evaluate on the next pass.
                            binding = match store.get(&cache_key).await {
                                Ok(binding) => binding,
                                Err(err) => {
                                    log_unavailable(&err);
                                    return Err(anyhow::Error::new(
                                        RouteAffinityError::backend_unavailable(),
                                    ));
                                }
                            };
                        }
                        Err(err) => {
                            log_unavailable(&err);
                            return Err(anyhow::Error::new(
                                RouteAffinityError::backend_unavailable(),
                            ));
                        }
                    }
                }
                BindingSelection::Unavailable => {
                    if request_prompt_log
                        .request_previous_response_id
                        .as_deref()
                        .is_some_and(|id| !id.trim().is_empty())
                    {
                        return Err(anyhow::Error::new(RouteAffinityError::target_unavailable(
                            audit,
                        )));
                    }
                    // 仅 StaleEndpoint/StaleKey 走自动重绑；QuotaExhausted 已在上一个分支处理，conflict 已提前 return。
                    let binding_state =
                        crate::routing::bound_binding_state(candidate, &current_binding);
                    if !matches!(binding_state, crate::routing::BoundBindingState::Active) {
                        stale = Some(current_binding);
                        binding = None;
                        continue;
                    }
                    return Err(anyhow::Error::new(RouteAffinityError::target_unavailable(
                        audit,
                    )));
                }
            }
            continue;
        }

        let (selection, candidate_binding) = select_new_binding(
            candidate,
            request_prompt_log,
            &stable_identity,
            &AffinityFailureAudit::default(),
            quota_cache,
            QuotaContext {
                user_id: request.user_id,
                model: model.as_deref(),
                path: &request.path,
            },
            NewSessionPreferencePermission::for_attempt(observed_existing_binding),
        )?;
        Box::pin(admit(&selection)).await?;
        if let Some(previous) = stale.take() {
            match store
                .replace_if_current(&cache_key, &previous, &candidate_binding)
                .await
            {
                Ok(true) => return Ok(selection),
                Ok(false) => {
                    return Err(anyhow::Error::new(RouteAffinityError::conflict(
                        binding_audit(candidate.rule_id, Some(&previous), request_prompt_log),
                    )));
                }
                Err(err) => {
                    log_unavailable(&err);
                    return Err(anyhow::Error::new(RouteAffinityError::backend_unavailable()));
                }
            }
        }
        let created = match store.get_or_create(&cache_key, &candidate_binding).await {
            Ok(binding) => binding,
            Err(err) => {
                log_unavailable(&err);
                return Err(anyhow::Error::new(RouteAffinityError::backend_unavailable()));
            }
        };
        if created == candidate_binding {
            return Ok(selection);
        }
        // A concurrent worker bound the session first; the loaded binding is
        // an observed binding, so a rebuild of it never uses the preference.
        observed_existing_binding = true;
        binding = Some(created);
    }

    Err(anyhow::Error::new(RouteAffinityError::target_unavailable(
        binding_audit(candidate.rule_id, binding.as_ref(), request_prompt_log),
    )))
}

fn claim_selection_probe(
    quota_cache: &TokenPlanQuotaCache,
    selection: &mut SessionAffinitySelection<'_>,
) -> bool {
    match quota_probe::claim(
        Some(quota_cache),
        super::quota_identity(
            selection.target.endpoint_id,
            &selection.target.api_keys,
            selection.key_selection.key_id,
        ),
        selection.key_selection.key_id,
    ) {
        ProbeClaim::NotRequired => true,
        ProbeClaim::Reserved(permit) => {
            selection.quota_probe = Some(permit);
            true
        }
        ProbeClaim::LostRace => false,
    }
}

fn quota_failover_with_probe<'a>(
    candidate: &'a db::ModelRouteCandidate,
    binding: &ResponseAffinityBinding,
    request: &BufferedBridgeRequest,
    request_prompt_log: &RequestPromptLog,
    quota_cache: &TokenPlanQuotaCache,
    stable_identity: &str,
    estimated: u64,
) -> Option<(SessionAffinitySelection<'a>, ResponseAffinityBinding)> {
    for _ in 0..quota_probe::candidate_claim_limit(candidate) {
        let (mut selection, replacement) = quota_failover_selection(
            candidate,
            binding,
            request,
            request_prompt_log,
            quota_cache,
            stable_identity,
            estimated,
        )?;
        if claim_selection_probe(quota_cache, &mut selection) {
            return Some((selection, replacement));
        }
    }
    None
}

fn binding_audit(
    rule_id: uuid::Uuid,
    binding: Option<&ResponseAffinityBinding>,
    request_prompt_log: &RequestPromptLog,
) -> AffinityFailureAudit {
    AffinityFailureAudit {
        model_route_rule_id: Some(rule_id),
        endpoint_id: binding.map(|entry| entry.endpoint_id),
        endpoint_key_id: binding.and_then(|entry| entry.endpoint_key_id),
        requested_endpoint_id: request_prompt_log.conversation_override_endpoint_id,
        requested_key_id: request_prompt_log.conversation_override_endpoint_key_id,
    }
}

async fn heal_stale_binding(
    store: &ResponseAffinityStore,
    cache_key: &str,
    binding: &ResponseAffinityBinding,
    selection: &SessionAffinitySelection<'_>,
) {
    let replacement =
        healed_credential_binding(selection.target, &selection.key_selection, binding);
    if replacement == *binding {
        return;
    }
    if let Err(err) = store
        .replace_if_current(cache_key, binding, &replacement)
        .await
    {
        log_unavailable(&err);
    }
}

fn select_new_binding<'a>(
    candidate: &'a db::ModelRouteCandidate,
    request_prompt_log: &RequestPromptLog,
    stable_identity: &str,
    audit: &AffinityFailureAudit,
    quota_cache: &TokenPlanQuotaCache,
    context: QuotaContext<'_>,
    permission: NewSessionPreferencePermission,
) -> Result<(SessionAffinitySelection<'a>, ResponseAffinityBinding)> {
    for _ in 0..quota_probe::candidate_claim_limit(candidate) {
        let selected = super::session_quota_selection::select(
            candidate,
            request_prompt_log,
            stable_identity,
            quota_cache,
            context,
            audit,
            permission,
        )?;
        if selected.invalid_override {
            return Err(anyhow::Error::new(RouteAffinityError::conflict(
                audit.clone(),
            )));
        }
        let mut selection = SessionAffinitySelection {
            target: selected.target,
            key_selection: selected.key,
            route_selection_reason: selected.reason,
            quota_probe: None,
        };
        if !claim_selection_probe(quota_cache, &mut selection) {
            continue;
        }
        let binding = credential_binding(selection.target, &selection.key_selection);
        return Ok((selection, binding));
    }
    Err(anyhow::Error::new(QuotaUnavailableError))
}

fn override_conflicts_with_binding(
    binding: &ResponseAffinityBinding,
    request_prompt_log: &RequestPromptLog,
) -> bool {
    request_prompt_log
        .conversation_override_endpoint_id
        .is_some_and(|endpoint_id| endpoint_id != binding.endpoint_id)
        || request_prompt_log
            .conversation_override_endpoint_key_id
            .is_some_and(|key_id| binding.endpoint_key_id != Some(key_id))
}
