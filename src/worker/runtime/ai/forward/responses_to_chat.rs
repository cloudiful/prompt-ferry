use super::super::super::{context::RuntimeServices, error_handling::maybe_redact_text};
use super::super::{
    artifact::{
        PersistAssistantArtifactParams, persist_assistant_artifact, resolve_assistant_artifact,
    },
    glm_envelope::check_glm_envelope_error,
    request_support::ai_route_usage_log,
};
use super::ResponseForwardContext;
use super::non_stream::{map_body_read_error, read_response_limited, send_json_response};
use crate::{
    chat_replay::ResponsesArtifactCapture,
    db,
    openai_compat::{CompatError, responses_response_to_chat},
    usage::UsageCapture,
};

pub(super) async fn forward_non_stream_responses_to_chat_response(
    response: reqwest::Response,
    context: ResponseForwardContext<'_>,
    responses_capture: &mut ResponsesArtifactCapture,
) -> anyhow::Result<()> {
    let route_ctx = context.route_ctx;
    let request = context.request;
    let request_ctx = context.request_ctx;
    let upstream_redacted_request_json = context.upstream_redacted_request_json.clone();
    let upstream_restore_session = context.upstream_restore_session.clone();
    let redact_content = context.logging.redact_content;
    let content_logging_enabled = context.logging.content_logging_enabled;
    let raw_content_logging_enabled = context.logging.raw_content_logging_enabled;
    let services: &RuntimeServices = context.services;
    let status = response.status();
    let body = read_response_limited(
        response,
        services.response_limits.max_upstream_response_bytes,
    )
    .await
    .map_err(map_body_read_error)?;
    services.observe_payment_body(&body);
    responses_capture.observe_chunk(&body);
    responses_capture.finish();

    // Issue #241 P1: the centralized preflight only covers the
    // Passthrough branch (response_adapter == Passthrough) so the
    // envelope check stays out of translation paths where the
    // upstream restore/normalize layer must run first. The
    // ResponsesToChat branch (`POST /v1/chat/completions` + GLM
    // Responses native) was the live silent-empty-success path; the
    // translator would otherwise map a Zhipu envelope's missing
    // `output` to `[]` and synthesize a Chat 200 with null content.
    // Surface envelope failures as 502 glm_envelope_error before any
    // translation.
    if let Some(err) =
        check_glm_envelope_error(&body, route_ctx.route.provider, route_ctx.route.native_api)
    {
        return Box::pin(super::super::errors::respond_with_client_error(
            services,
            request,
            request_ctx,
            route_ctx,
            err,
        ))
        .await;
    }

    let translated = match responses_response_to_chat(&body) {
        Ok(translated) => translated,
        Err(err) => {
            return Box::pin(super::super::errors::respond_with_client_error(
                services,
                request,
                request_ctx,
                route_ctx,
                if route_ctx.route.contributor().is_some() {
                    super::contributed_error(reqwest::StatusCode::BAD_GATEWAY)
                } else {
                    CompatError::new(reqwest::StatusCode::BAD_GATEWAY, err.code, err.message)
                },
            ))
            .await;
        }
    };
    let restored_body = if let Some(session) = upstream_restore_session.clone() {
        super::super::upstream_restore::restore_ai_response_json_blocking(
            request.path.clone(),
            translated,
            session,
        )
        .await?
    } else {
        translated
    };

    let mut usage_capture = UsageCapture::new(false, request_ctx.request_model.clone());
    usage_capture
        .set_response_text_capture_limit(services.response_limits.max_response_text_capture_bytes);
    if route_ctx.route.native_api == crate::config::NativeApi::Embeddings {
        usage_capture.observe_embedding_body(&restored_body);
    } else {
        let _ = usage_capture.observe_chunk(&restored_body);
    }
    usage_capture.finish();
    let captured_artifact = responses_capture.artifact();
    let raw_body_truncated = body.len() > services.response_limits.max_raw_response_capture_bytes;
    let raw_body = &body[..body
        .len()
        .min(services.response_limits.max_raw_response_capture_bytes)];
    let (response_prompt, response_raw_body) = super::response_logging_payload_for_route(
        &route_ctx.route,
        &usage_capture.response_text,
        raw_body,
        content_logging_enabled,
        raw_content_logging_enabled,
        redact_content,
        request_ctx.user_id,
    );
    let artifact_response_text = if captured_artifact.is_none() {
        response_prompt.clone().or_else(|| {
            content_logging_enabled
                .then(|| {
                    maybe_redact_text(
                        &usage_capture.response_text,
                        redact_content,
                        request_ctx.user_id,
                    )
                })
                .filter(|text| !text.is_empty())
        })
    } else {
        None
    };
    Box::pin(services.payment_success()).await;
    send_json_response(
        services,
        &request.request_id,
        status.as_u16(),
        restored_body,
    )
    .await?;
    if let Some(feedback) = &context.attempt_feedback {
        feedback.completed_success();
    }

    let usage_event_id = Box::pin(
        services.record_usage_event(
            ai_route_usage_log(request_ctx, request, route_ctx)
                .with_upstream_redaction(
                    upstream_restore_session.is_some(),
                    upstream_redacted_request_json,
                    upstream_restore_session,
                )
                .with_state(
                    db::UsageEventKind::Request,
                    db::RequestRecordState::Completed,
                )
                .with_model(usage_capture.model.clone())
                .with_status(
                    Some(status.as_u16() as i32),
                    Some(true),
                    Some(request_ctx.elapsed_ms()),
                    None,
                )
                .with_usage(usage_capture.usage.clone())
                .with_response(
                    usage_capture.response_id.clone(),
                    usage_capture.provider_conversation_key.clone().or_else(|| {
                        request_ctx
                            .request_prompt_log
                            .request_conversation_key
                            .clone()
                    }),
                    response_prompt.clone(),
                    response_raw_body,
                )
                .with_response_capture_truncated(
                    usage_capture.response_text_truncated || raw_body_truncated,
                ),
        ),
    )
    .await;
    persist_assistant_artifact(PersistAssistantArtifactParams {
        admin_state: services.admin_state(),
        usage_event_id,
        artifact: resolve_assistant_artifact(
            captured_artifact,
            None,
            artifact_response_text.as_deref(),
        ),
        artifact_capture_expected: true,
        conversation_id: request_ctx.request_prompt_log.conversation_id,
        created_at: request_ctx.created_at,
        request,
        route: &route_ctx.route,
        provider_response_id: usage_capture.response_id.as_deref(),
    })
    .await;
    Ok(())
}
