use super::super::{
    admin_proxy::process_admin_request,
    context::{FailurePayload, RouteExecutionContext, RuntimeServices, is_bridge_send_error},
    error_handling::safe_error,
    request_assembly::BufferedBridgeRequest,
    routing::RouteAffinityError,
};
use super::{
    errors::{respond_with_affinity_error, respond_with_client_error, respond_with_local_error},
    images,
    models::{ModelsRequestContext, process_models_request},
    request_attempts::{
        ForwardOutcome, RouteForwardRequest, forward_route_request_with_probe, route_error,
    },
    request_init::initialize_request,
    request_routes::{RouteResolution, resolve_route},
    request_support::mark_function_call_outputs_received,
};
use crate::{
    config::{NativeApi, WorkerConfig},
    db,
    openai_compat::CompatError,
};
use http::StatusCode;

pub(in crate::worker::runtime) async fn process_request(
    mut request: BufferedBridgeRequest,
    config: &WorkerConfig,
    services: &RuntimeServices,
    caller_route: Option<&str>,
) -> anyhow::Result<()> {
    match images::admit_bridge_request(&request) {
        Ok(Some((path, body))) => {
            request.path = path;
            request.method = http::Method::POST.as_str().to_string();
            request.body = body;
        }
        Ok(None) => {}
        Err(rejection) => {
            return images::respond_bridge_rejection(services, &request.request_id, rejection)
                .await;
        }
    }
    if !request.path.starts_with("/v1/") {
        return process_admin_request(request, services).await;
    }

    let initialized = initialize_request(&request, services).await?;
    let content_logging_enabled = initialized.content_logging_enabled;
    let raw_content_logging_enabled = initialized.raw_content_logging_enabled;
    let method = initialized.method;
    let redact_content = initialized.redact_content;
    let mut request_ctx = initialized.request_ctx;
    request.user_id = request_ctx.user_id;
    let _request_lease = services.runtime_state.spawn_request_lease_guard(
        services.admin_state(),
        request_ctx.request_id,
        request_ctx.created_at,
    );
    let mut json_transcription = false;
    if images::is_images_request(&request.path) && method != http::Method::POST {
        return Box::pin(respond_with_local_error(
            services,
            &request,
            &request_ctx,
            FailurePayload {
                status: StatusCode::METHOD_NOT_ALLOWED,
                error_code: "method_not_allowed".to_string(),
                error_message: "POST /v1/images/generations is required".to_string(),
                upstream_error_body: None,
                response_body: None,
            },
        ))
        .await;
    }
    if crate::audio_transcriptions::is_path(&request.path) {
        match crate::audio_transcriptions::parse(&request.headers, &request.body) {
            Ok(parsed) => {
                json_transcription = parsed.json_response;
                request_ctx.request_model = Some(parsed.model.to_string());
            }
            Err(err) => {
                return Box::pin(respond_with_local_error(
                    services,
                    &request,
                    &request_ctx,
                    FailurePayload {
                        status: err.status,
                        error_code: err.code.to_string(),
                        error_message: err.message,
                        upstream_error_body: None,
                        response_body: None,
                    },
                ))
                .await;
            }
        }
    }
    Box::pin(services.record_usage_event(request_ctx.ai_usage_log(&request, None))).await;
    if request.path == "/v1/responses" {
        mark_function_call_outputs_received(
            services.admin_state(),
            request_ctx.request_prompt_log.parent_event_id,
            request_ctx.created_at,
            &request.body,
        )
        .await;
    }
    if let Some(state) = services.admin_state()
        && request.path == "/v1/models"
    {
        let anthropic = request
            .headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("anthropic-version"));
        return Box::pin(process_models_request(ModelsRequestContext {
            state,
            client: &services.client,
            out_tx: &services.out_tx,
            request: &request,
            request_id: request_ctx.request_id,
            started: request_ctx.started,
            created_at: request_ctx.created_at,
            user_id: request.user_id.unwrap_or_default(),
            owner_worker_id: services.runtime_state.worker_instance_id(),
            anthropic,
            request_headers: &request.headers,
            node_attribution: services.node_attribution(),
        }))
        .await;
    }

    if request_ctx
        .request_model
        .as_deref()
        .is_none_or(|model| model.trim().is_empty())
    {
        return Box::pin(respond_with_local_error(
            services,
            &request,
            &request_ctx,
            FailurePayload {
                status: StatusCode::BAD_REQUEST,
                error_code: "missing_model".into(),
                error_message: "A public model is required".into(),
                upstream_error_body: None,
                response_body: None,
            },
        ))
        .await;
    }
    use super::super::billing::PaymentRejection;

    let files = Box::pin(super::files::Policy::inspect(
        &request,
        &request_ctx,
        caller_route,
        services,
    ))
    .await;
    let (mut route, mut quota_probe, invalid_override) = match Box::pin(resolve_route(
        &request,
        config,
        services,
        &request_ctx,
        &files,
    ))
    .await
    {
        Ok(RouteResolution::Ready {
            route,
            quota_probe,
            invalid_override,
        }) => (*route, quota_probe, invalid_override),
        Err(err) => {
            if let Some(PaymentRejection(rejection)) = err.downcast_ref::<PaymentRejection>() {
                return Box::pin(respond_with_local_error(
                    services,
                    &request,
                    &request_ctx,
                    rejection.clone(),
                ))
                .await;
            }
            if err
                .downcast_ref::<super::super::routing::QuotaUnavailableError>()
                .is_some()
            {
                return Box::pin(respond_with_local_error(
                    services,
                    &request,
                    &request_ctx,
                    FailurePayload {
                        status: StatusCode::TOO_MANY_REQUESTS,
                        error_code: super::super::routing::QuotaUnavailableError::CODE.to_string(),
                        error_message: super::super::routing::QuotaUnavailableError::MESSAGE
                            .to_string(),
                        upstream_error_body: None,
                        response_body: None,
                    },
                ))
                .await;
            }
            if let Some(affinity_error) = err.downcast_ref::<RouteAffinityError>() {
                return Box::pin(respond_with_affinity_error(
                    services,
                    &request,
                    &request_ctx,
                    affinity_error.clone(),
                ))
                .await;
            }
            return Err(err);
        }
    };

    let mut quota_failovers = 0;
    let mut attempt_offset = 0;
    let mut reasoning_retried = false;
    let err = loop {
        let contributor = route.contributor();
        if let Err(PaymentRejection(rejection)) =
            Box::pin(services.authorize_payment(&request_ctx, contributor, json_transcription))
                .await
        {
            return Box::pin(respond_with_local_error(
                services,
                &request,
                &request_ctx,
                rejection,
            ))
            .await;
        }
        if let Err(err) = resolve_auto_protocol(&mut route, &request.path) {
            let route_ctx = RouteExecutionContext::new(&route);
            return Box::pin(respond_with_client_error(
                services,
                &request,
                &request_ctx,
                &route_ctx,
                err,
            ))
            .await;
        }

        if !files.allows(&route) {
            return Box::pin(respond_with_client_error(
                services,
                &request,
                &request_ctx,
                &RouteExecutionContext::new(&route),
                super::files::denied(),
            ))
            .await;
        }
        if invalid_override && quota_failovers == 0 {
            super::super::routing::clear_invalid_conversation_endpoint_key_override(
                services,
                &request_ctx.request_prompt_log,
                true,
            )
            .await;
        }
        services.billing.bind_attempt(contributor)?;
        super::super::routing::reserve_route(services, &request, &route);
        let outcome = Box::pin(forward_route_request_with_probe(
            RouteForwardRequest {
                files: &files,
                services,
                request: &request,
                request_ctx: &mut request_ctx,
                route: &route,
                method: &method,
                reasoning_retried: &mut reasoning_retried,
                redact_content,
                content_logging_enabled,
                raw_content_logging_enabled,
            },
            quota_probe,
            quota_failovers,
            attempt_offset,
        ))
        .await;
        let outcome = match outcome {
            Ok(outcome) => outcome,
            Err(err) => {
                if let Some(PaymentRejection(rejection)) = err.downcast_ref::<PaymentRejection>() {
                    return Box::pin(respond_with_local_error(
                        services,
                        &request,
                        &request_ctx,
                        rejection.clone(),
                    ))
                    .await;
                }
                return Err(route_error(&route, err));
            }
        };
        let route_ctx = RouteExecutionContext::new(&route);
        match outcome {
            ForwardOutcome::Retry(next, probe, attempts) => {
                attempt_offset = attempts;
                quota_failovers += 1;
                route = *next;
                quota_probe = probe;
            }
            ForwardOutcome::Handled => return Ok(()),
            ForwardOutcome::CompatError(err) => {
                return Box::pin(respond_with_client_error(
                    services,
                    &request,
                    &request_ctx,
                    &route_ctx,
                    err,
                ))
                .await;
            }
            ForwardOutcome::TransportError {
                error,
                terminal_recorded,
            } => {
                if terminal_recorded {
                    return Ok(());
                }
                if error.to_string().contains("upstream_response_too_large") {
                    return Box::pin(respond_with_local_error(
                        services,
                        &request,
                        &request_ctx,
                        FailurePayload {
                            status: reqwest::StatusCode::BAD_GATEWAY,
                            error_code: "upstream_response_too_large".to_string(),
                            error_message: "upstream response exceeded the configured size limit"
                                .to_string(),
                            upstream_error_body: None,
                            response_body: None,
                        },
                    ))
                    .await;
                }
                break route_error(&route, error);
            }
        }
    };
    let route_ctx = RouteExecutionContext::new(&route);
    let error_code = if is_bridge_send_error(&err) {
        "relay_bridge_error"
    } else {
        "upstream_error"
    };
    Box::pin(
        services.record_usage_event(
            request_ctx
                .ai_usage_log(&request, Some(route.user_id))
                .with_upstream_redaction(
                    request_ctx.request_prompt_log.upstream_redaction_enabled,
                    request_ctx
                        .request_prompt_log
                        .upstream_redacted_request_json
                        .clone(),
                    request_ctx
                        .request_prompt_log
                        .upstream_restore_session
                        .clone(),
                )
                .with_state(db::UsageEventKind::Request, db::RequestRecordState::Failed)
                .with_route(route_ctx.endpoint_id, route_ctx.model_route_rule_id)
                .with_endpoint_key(
                    route_ctx.route.endpoint_key_id,
                    route_ctx.route.endpoint_key_label.clone(),
                )
                .with_status(None, Some(false), Some(request_ctx.elapsed_ms()), None)
                .with_error(
                    Some(error_code.to_string()),
                    Some(safe_error(&err, redact_content, request_ctx.user_id)),
                    None,
                ),
        ),
    )
    .await;
    Err(err)
}

pub(super) fn resolve_auto_protocol(
    route: &mut db::RouteConfig,
    request_path: &str,
) -> Result<(), CompatError> {
    if route.native_api != NativeApi::Auto {
        return Ok(());
    }
    route.native_api = match request_path {
        "/v1/chat/completions" => NativeApi::Chat,
        "/v1/embeddings" => NativeApi::Embeddings,
        "/v1/audio/transcriptions" => NativeApi::Chat,
        "/v1/responses" | "/v1/responses/compact" | "/v1/images/generations" => {
            NativeApi::Responses
        }
        "/v1/messages" => NativeApi::AnthropicMessages,
        _ => {
            return Err(CompatError::new(
                StatusCode::BAD_REQUEST,
                "unsupported_auto_protocol",
                "automatic endpoints support only /v1/chat/completions, /v1/embeddings, /v1/audio/transcriptions, /v1/responses, /v1/responses/compact, /v1/images/generations, and /v1/messages",
            ));
        }
    };
    Ok(())
}

#[cfg(test)]
mod auto_protocol_tests {
    use super::resolve_auto_protocol;
    use crate::{config::NativeApi, db};

    fn route(native_api: NativeApi) -> db::RouteConfig {
        db::RouteConfig {
            embedding_dimensions_override: None,
            route_id: uuid::Uuid::nil(),
            user_id: 1,
            model_route_rule_id: None,
            base_url: "https://example.test".to_string(),
            api_key: "key".to_string(),
            endpoint_key_id: None,
            endpoint_key_label: None,
            api_keys: Vec::new(),
            key_lb_enabled: false,
            native_api,
            upstream_model: None,
            route_selection_reason: db::RouteSelectionReason::Default,
            provider: db::EndpointProvider::Generic,
            service_tier: None,
            proxy_url: None,
            dev_system_normalize: false,
            thinking_effort_override: None,
            compact_mode: crate::db::CompactMode::Passthrough,
            thinking_downgrade_enabled: false,
            has_oauth_token: false,
        }
    }

    #[test]
    fn resolves_auto_from_request_path() {
        let mut chat_route = route(NativeApi::Auto);
        resolve_auto_protocol(&mut chat_route, "/v1/chat/completions").unwrap();
        assert_eq!(chat_route.native_api, NativeApi::Chat);

        let mut responses_route = route(NativeApi::Auto);
        resolve_auto_protocol(&mut responses_route, "/v1/responses").unwrap();
        assert_eq!(responses_route.native_api, NativeApi::Responses);

        let mut anthropic_route = route(NativeApi::Auto);
        resolve_auto_protocol(&mut anthropic_route, "/v1/messages").unwrap();
        assert_eq!(anthropic_route.native_api, NativeApi::AnthropicMessages);
    }

    #[test]
    fn rejects_unsupported_auto_path() {
        let mut route = route(NativeApi::Auto);
        let error = resolve_auto_protocol(&mut route, "/v1/unknown").unwrap_err();
        assert_eq!(error.code, "unsupported_auto_protocol");
        assert_eq!(route.native_api, NativeApi::Auto);
    }

    #[test]
    fn resolves_auto_embeddings_from_request_path() {
        // Issue #1032: an Auto endpoint serves embeddings by request path.
        let mut route = route(NativeApi::Auto);
        resolve_auto_protocol(&mut route, "/v1/embeddings").unwrap();
        assert_eq!(route.native_api, NativeApi::Embeddings);
    }

    #[test]
    fn an_explicit_embeddings_target_is_not_re_resolved() {
        let mut route = route(NativeApi::Embeddings);
        resolve_auto_protocol(&mut route, "/v1/embeddings").unwrap();
        assert_eq!(route.native_api, NativeApi::Embeddings);
    }

    #[test]
    fn rejects_auto_for_realtime() {
        let mut route = route(NativeApi::Auto);
        let error = resolve_auto_protocol(&mut route, "/v1/realtime").unwrap_err();
        assert_eq!(error.code, "unsupported_auto_protocol");
        assert_eq!(route.native_api, NativeApi::Auto);
    }

    #[test]
    fn leaves_fixed_protocols_unchanged() {
        let mut route = route(NativeApi::Responses);
        resolve_auto_protocol(&mut route, "/v1/chat/completions").unwrap();
        assert_eq!(route.native_api, NativeApi::Responses);
    }

    #[test]
    fn resolves_auto_compact_to_responses() {
        let mut route = route(NativeApi::Auto);
        resolve_auto_protocol(&mut route, "/v1/responses/compact").unwrap();
        assert_eq!(route.native_api, NativeApi::Responses);
    }

    #[test]
    fn leaves_fixed_protocols_unchanged_for_compact() {
        let mut route = route(NativeApi::Chat);
        resolve_auto_protocol(&mut route, "/v1/responses/compact").unwrap();
        assert_eq!(route.native_api, NativeApi::Chat);
    }
}
