use super::super::super::{context::RuntimeServices, error_handling::maybe_redact_text};
use super::super::{
    artifact::{
        PersistAssistantArtifactParams, persist_assistant_artifact, resolve_assistant_artifact,
    },
    errors::respond_with_client_error,
    request_attempts::{UpstreamAttemptFailure, UpstreamFailurePhase},
    request_support::ai_route_usage_log,
};
use crate::{
    anthropic_compat::anthropic_response_to_responses,
    chat_replay::{AssistantArtifactCapture, ResponsesArtifactCapture},
    db,
    openai_compat::{CompatError, chat_response_to_responses},
    protocol::{BridgeMessage, ResponseChunk, ResponseEnd, ResponseStart},
    usage::UsageCapture,
};
use anyhow::{Context, anyhow};
use futures::StreamExt;

use super::super::glm_envelope::check_glm_envelope_error;
use super::super::upstream_restore::restore_ai_response_json_blocking;
use super::ResponseForwardContext;

pub(crate) fn forwarded_response_headers(
    headers: &reqwest::header::HeaderMap,
) -> Vec<(String, String)> {
    headers
        .iter()
        .filter(|(name, _)| {
            let name = name.as_str();
            name == "request-id"
                || name == "x-request-id"
                || name == "retry-after"
                || name.starts_with("anthropic-ratelimit-")
                || name.starts_with("x-ratelimit-")
        })
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|value| (name.as_str().to_string(), value.to_string()))
        })
        .collect()
}

pub(in crate::worker::runtime::ai) async fn send_json_response(
    services: &RuntimeServices,
    request_id: &str,
    status: u16,
    body: Vec<u8>,
) -> anyhow::Result<()> {
    send_json_response_with_headers(services, request_id, status, body, Vec::new()).await
}

pub(super) async fn send_json_response_with_headers(
    services: &RuntimeServices,
    request_id: &str,
    status: u16,
    body: Vec<u8>,
    headers: Vec<(String, String)>,
) -> anyhow::Result<()> {
    services
        .out_tx
        .send(BridgeMessage::ResponseStart(ResponseStart {
            request_id: request_id.to_string(),
            status,
            content_type: Some("application/json".to_string()),
            headers,
        }))
        .await
        .context("relay response channel closed")?;
    services
        .out_tx
        .send(BridgeMessage::ResponseChunk(ResponseChunk {
            request_id: request_id.to_string(),
            data: body,
        }))
        .await
        .context("relay response channel closed")?;
    services
        .out_tx
        .send(BridgeMessage::ResponseEnd(ResponseEnd {
            request_id: request_id.to_string(),
        }))
        .await
        .context("relay response channel closed")?;
    Ok(())
}

pub(super) async fn forward_non_stream_chat_response(
    response: reqwest::Response,
    context: ResponseForwardContext<'_>,
    mut assistant_capture: Option<&mut AssistantArtifactCapture>,
) -> anyhow::Result<()> {
    let route_ctx = context.route_ctx;
    let request = context.request;
    let request_ctx = context.request_ctx;
    let upstream_redacted_request_json = context.upstream_redacted_request_json.clone();
    let upstream_restore_session = context.upstream_restore_session.clone();
    let redact_content = context.logging.redact_content;
    let content_logging_enabled = context.logging.content_logging_enabled;
    let raw_content_logging_enabled = context.logging.raw_content_logging_enabled;
    let services = context.services;
    let status = response.status();
    let response_headers = forwarded_response_headers(response.headers());
    let body = read_response_limited(
        response,
        services.response_limits.max_upstream_response_bytes,
    )
    .await
    .map_err(map_body_read_error)?;
    services.observe_payment_body(&body);
    if let Some(capture) = assistant_capture.as_mut() {
        capture.observe_chunk(&body);
        capture.finish();
    }
    // Issue #241: GLM Chat responses that arrive as a 2xx envelope
    // failure (the same `code/success` shape the Responses arm
    // guards against) must surface the upstream reason instead of
    // being translated as a malformed OpenAI Chat payload.
    if let Some(err) =
        check_glm_envelope_error(&body, route_ctx.route.provider, route_ctx.route.native_api)
    {
        return Box::pin(respond_with_client_error(
            services,
            request,
            request_ctx,
            route_ctx,
            err,
        ))
        .await;
    }
    let transformed = match chat_response_to_responses(&body) {
        Ok(transformed) => transformed,
        Err(err) => {
            if route_ctx.route.contributor().is_some() {
                return Box::pin(respond_with_client_error(
                    services,
                    request,
                    request_ctx,
                    route_ctx,
                    super::contributed_error(reqwest::StatusCode::BAD_GATEWAY),
                ))
                .await;
            }
            let provider_response_id = serde_json::from_slice::<serde_json::Value>(&body)
                .ok()
                .and_then(|value| {
                    value
                        .get("id")
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_string)
                });
            tracing::error!(
                request_id = %request.request_id,
                model = request_ctx.request_model.as_deref().unwrap_or("unknown"),
                tool_error = %err.message,
                provider_response_id = provider_response_id.as_deref().unwrap_or(""),
                streaming = false,
                "failed adapting invalid upstream tool call arguments"
            );
            return Box::pin(respond_with_client_error(
                services,
                request,
                request_ctx,
                route_ctx,
                CompatError::new(reqwest::StatusCode::BAD_GATEWAY, err.code, err.message),
            ))
            .await;
        }
    };
    let restored_body = if let Some(session) = upstream_restore_session.clone() {
        // Issue #502 Task 4 (P3): forward the actual request path instead of
        // the `/v1/responses` literal so compact restores stay honest.
        restore_ai_response_json_blocking(request.path.clone(), transformed, session).await?
    } else {
        transformed
    };
    let mut capture = UsageCapture::new(false, request_ctx.request_model.clone());
    capture
        .set_response_text_capture_limit(services.response_limits.max_response_text_capture_bytes);
    if route_ctx.route.native_api == crate::config::NativeApi::Embeddings {
        capture.observe_embedding_body(&restored_body);
    } else {
        let _ = capture.observe_chunk(&restored_body);
    }
    capture.finish();
    let captured_artifact = assistant_capture
        .as_ref()
        .and_then(|capture| capture.artifact());
    let raw_body_truncated = body.len() > services.response_limits.max_raw_response_capture_bytes;
    let raw_body = &body[..body
        .len()
        .min(services.response_limits.max_raw_response_capture_bytes)];
    let (response_prompt, response_raw_body) = super::response_logging_payload_for_route(
        &route_ctx.route,
        &capture.response_text,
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
                    maybe_redact_text(&capture.response_text, redact_content, request_ctx.user_id)
                })
                .filter(|text| !text.is_empty())
        })
    } else {
        None
    };
    Box::pin(services.payment_success()).await;
    send_json_response_with_headers(
        services,
        &request.request_id,
        status.as_u16(),
        restored_body,
        response_headers,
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
                .with_model(capture.model.clone())
                .with_status(
                    Some(status.as_u16() as i32),
                    Some(true),
                    Some(request_ctx.elapsed_ms()),
                    None,
                )
                .with_usage(capture.usage.clone())
                .with_response(
                    capture.response_id.clone(),
                    capture.provider_conversation_key.clone().or_else(|| {
                        request_ctx
                            .request_prompt_log
                            .request_conversation_key
                            .clone()
                    }),
                    response_prompt.clone(),
                    response_raw_body,
                )
                .with_response_capture_truncated(
                    capture.response_text_truncated || raw_body_truncated,
                ),
        ),
    )
    .await;
    let artifact_capture_expected = assistant_capture.is_some();
    persist_assistant_artifact(PersistAssistantArtifactParams {
        admin_state: services.admin_state(),
        usage_event_id,
        artifact: resolve_assistant_artifact(
            captured_artifact,
            None,
            artifact_response_text.as_deref(),
        ),
        artifact_capture_expected,
        conversation_id: request_ctx.request_prompt_log.conversation_id,
        created_at: request_ctx.created_at,
        request,
        route: &route_ctx.route,
        provider_response_id: capture.response_id.as_deref(),
    })
    .await;
    Ok(())
}

pub(super) async fn forward_non_stream_responses_response(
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
    let services = context.services;
    let status = response.status();
    let response_headers = forwarded_response_headers(response.headers());
    let body = read_response_limited(
        response,
        services.response_limits.max_upstream_response_bytes,
    )
    .await
    .map_err(map_body_read_error)?;
    services.observe_payment_body(&body);
    responses_capture.observe_chunk(&body);
    responses_capture.finish();
    // Issue #241: a 2xx body shaped like the Zhipu business envelope
    // (`success == false` or non-0/200 `code`) is an upstream
    // failure even though the HTTP status is success. Surface it
    // through the standard compat-error path so the operator sees
    // the envelope `msg` instead of a silent empty success.
    if let Some(err) =
        check_glm_envelope_error(&body, route_ctx.route.provider, route_ctx.route.native_api)
    {
        return Box::pin(respond_with_client_error(
            services,
            request,
            request_ctx,
            route_ctx,
            err,
        ))
        .await;
    }
    let restored_body = if let Some(session) = upstream_restore_session.clone() {
        restore_ai_response_json_blocking(request.path.clone(), body.to_vec(), session).await?
    } else {
        body.to_vec()
    };
    let restored_body = crate::openai_compat::normalize_responses_reasoning_body(restored_body);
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
    send_json_response_with_headers(
        services,
        &request.request_id,
        status.as_u16(),
        restored_body,
        response_headers,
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

pub(super) async fn forward_non_stream_anthropic_response(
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
    let services = context.services;
    let status = response.status();
    let response_headers = forwarded_response_headers(response.headers());
    let body = read_response_limited(
        response,
        services.response_limits.max_upstream_response_bytes,
    )
    .await
    .map_err(map_body_read_error)?;
    services.observe_payment_body(&body);
    let transformed = anthropic_response_to_responses(&body).map_err(|err| {
        if route_ctx.route.contributor().is_some() {
            anyhow::anyhow!("failed translating anthropic response")
        } else {
            anyhow::anyhow!("failed translating anthropic response: {}", err.message)
        }
    })?;
    let restored_body = if let Some(session) = upstream_restore_session.clone() {
        restore_ai_response_json_blocking(request.path.clone(), transformed, session).await?
    } else {
        transformed
    };
    responses_capture.observe_chunk(&restored_body);
    responses_capture.finish();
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
    send_json_response_with_headers(
        services,
        &request.request_id,
        status.as_u16(),
        restored_body.clone(),
        response_headers,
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

pub(in crate::worker::runtime::ai) enum UpstreamBodyReadError {
    Transport(reqwest::Error),
    TooLarge,
}

pub(super) fn map_body_read_error(err: UpstreamBodyReadError) -> anyhow::Error {
    match err {
        UpstreamBodyReadError::Transport(err) => {
            let retryable = UpstreamFailurePhase::BufferedResponseBody.is_transient(&err);
            UpstreamAttemptFailure {
                phase: UpstreamFailurePhase::BufferedResponseBody,
                error: anyhow!(err).context("failed reading upstream response"),
                retryable,
            }
            .into()
        }
        UpstreamBodyReadError::TooLarge => anyhow!("upstream_response_too_large"),
    }
}

pub(in crate::worker::runtime::ai) async fn read_response_limited(
    response: reqwest::Response,
    max_bytes: usize,
) -> Result<Vec<u8>, UpstreamBodyReadError> {
    let mut stream = response.bytes_stream();
    let mut body = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(UpstreamBodyReadError::Transport)?;
        if body
            .len()
            .checked_add(chunk.len())
            .is_none_or(|bytes| bytes > max_bytes)
        {
            return Err(UpstreamBodyReadError::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}
