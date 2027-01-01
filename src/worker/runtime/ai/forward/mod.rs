mod contributed;
mod images;
mod invalid_continuation;
pub(super) mod non_stream;
mod replay;
mod response_kind;
mod responses_to_chat;

use super::super::{
    ERROR_BODY_SAMPLE_BYTES, RequestExecutionContext,
    context::{RouteExecutionContext, RuntimeServices},
    error_handling::{format_response_raw_body, http_error_message, maybe_redact_text},
    request_assembly::BufferedBridgeRequest,
};
use super::{
    errors::respond_with_client_error,
    glm_envelope::{
        EnvelopePreflightOutcome, consume_envelope_preflight, envelope_preflight_eligible,
    },
    quota_feedback::{parse_retry_after, schedule_quota_refresh},
    request_support::ai_route_usage_log,
    streaming::forward_streaming_response,
    upstream::read_response_sample,
};
use crate::{
    chat_replay::{AssistantArtifactCapture, ResponsesArtifactCapture},
    db,
    openai_compat::normalize_response_error,
    upstream_adapter::ResponseAdapter,
    upstream_error::{
        UpstreamFailureCause, classify_upstream_failure, map_upstream_invalid_request,
    },
};
use http::header;
use invalid_continuation::apply_hint;
use non_stream::{
    forward_non_stream_anthropic_response, forward_non_stream_chat_response,
    forward_non_stream_responses_response, send_json_response_with_headers,
};
use responses_to_chat::forward_non_stream_responses_to_chat_response;
use tracing::warn;

pub(super) use non_stream::forwarded_response_headers;
pub(super) use replay::ReasoningRetry;

#[derive(Clone, Copy)]
pub(super) struct ResponseLoggingContext {
    pub(super) redact_content: bool,
    pub(super) content_logging_enabled: bool,
    pub(super) raw_content_logging_enabled: bool,
}

pub(super) struct ResponseForwardContext<'a> {
    pub(super) route_ctx: &'a RouteExecutionContext,
    pub(super) request: &'a BufferedBridgeRequest,
    pub(super) request_ctx: &'a RequestExecutionContext,
    pub(super) upstream_redacted_request_json: Option<serde_json::Value>,
    pub(super) upstream_restore_session: Option<crate::redact_upstream::UpstreamRedactionSession>,
    pub(super) logging: ResponseLoggingContext,
    pub(super) response_adapter: ResponseAdapter,
    pub(super) attempt_feedback: Option<super::quota_feedback::AttemptFeedback>,
    pub(super) services: &'a RuntimeServices,
    /// When true, an upstream quota-exhaustion response that has not yet sent
    /// `ResponseStart` is handed back to the retry loop instead of being
    /// written to the client so the caller can re-select another key on the
    /// same endpoint. Streaming responses are only eligible here; once
    /// `forward_streaming_response` has committed `ResponseStart`, read errors
    /// stay committed and never re-enter the failover branch.
    pub(super) quota_failover_enabled: bool,
}

impl ResponseForwardContext<'_> {
    pub(super) fn cloned(&self) -> Self {
        Self {
            route_ctx: self.route_ctx,
            request: self.request,
            request_ctx: self.request_ctx,
            upstream_redacted_request_json: self.upstream_redacted_request_json.clone(),
            upstream_restore_session: self.upstream_restore_session.clone(),
            logging: self.logging,
            response_adapter: self.response_adapter,
            attempt_feedback: self.attempt_feedback.clone(),
            services: self.services,
            quota_failover_enabled: self.quota_failover_enabled,
        }
    }
}

/// An upstream quota-exhaustion response buffered by
/// `forward_upstream_response` so the retry loop can attempt another key
/// before the error is surfaced. Only reachable before `ResponseStart`, so a
/// streaming upstream error is failover-eligible too.
#[derive(Debug)]
pub(super) struct QuotaFailoverSignal {
    pub(super) status: http::StatusCode,
    pub(super) body: Vec<u8>,
    pub(super) response_headers: Vec<(String, String)>,
}

impl std::fmt::Display for QuotaFailoverSignal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "upstream quota exhaustion")
    }
}

impl std::error::Error for QuotaFailoverSignal {}

/// An upstream thinking-mode rejection of a request whose parent tool-call
/// turn has no reasoning to pass back (issue #556). Buffered by
/// `forward_upstream_response` before `ResponseStart` so the retry loop can
/// resend the same request once with thinking off; when no retry is possible
/// the buffered response is surfaced exactly like any other upstream error.
#[derive(Debug)]
pub(super) struct ThinkingEchoRetrySignal {
    pub(super) status: http::StatusCode,
    pub(super) body: Vec<u8>,
    pub(super) response_headers: Vec<(String, String)>,
}

impl std::fmt::Display for ThinkingEchoRetrySignal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "upstream thinking reasoning echo rejection")
    }
}

impl std::error::Error for ThinkingEchoRetrySignal {}

/// Substring the upstream uses to reject a thinking request that failed to
/// pass the parent turn's reasoning back. Matched case-sensitively.
pub(super) const THINKING_ECHO_FINGERPRINT: &str = "must be passed back";

/// Whether a non-success upstream response is the thinking-mode
/// reasoning-echo rejection: HTTP 400 plus the fingerprint body.
pub(super) fn is_thinking_echo_rejection(status: u16, body: &str) -> bool {
    status == 400 && body.contains(THINKING_ECHO_FINGERPRINT)
}

pub(super) async fn forward_upstream_response(
    response: reqwest::Response,
    context: ResponseForwardContext<'_>,
    replay_body: Option<&[u8]>,
) -> anyhow::Result<()> {
    let mut response = response;
    let route_ctx = context.route_ctx;
    let request = context.request;
    let request_ctx = context.request_ctx;
    let response_adapter = context.response_adapter;
    let services = context.services;
    let route = &route_ctx.route;
    let transcription = crate::audio_transcriptions::is_path(&request.path);
    let status = response.status();
    let upstream_content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let contributed = route.contributor().is_some();
    let upstream_response_headers = if contributed {
        Vec::new()
    } else {
        forwarded_response_headers(response.headers())
    };
    let status_is_429 = status == http::StatusCode::TOO_MANY_REQUESTS;
    // Retained before the response is consumed for classification: Retry-After
    // is the only header that survives the read.
    let retry_after = parse_retry_after(response.headers());
    // Issue #599 R2f.3: the header is authoritative when it names an event
    // stream; every other response is classified from its actual body prefix
    // after the success check below.
    let header_is_sse = upstream_content_type
        .as_deref()
        .is_some_and(|value| value.contains("text/event-stream"));
    let media_type_is_sse = is_event_stream_media_type(upstream_content_type.as_deref());
    if transcription && media_type_is_sse {
        return Box::pin(respond_with_client_error(
            services,
            request,
            request_ctx,
            route_ctx,
            crate::openai_compat::CompatError::new(
                http::StatusCode::BAD_GATEWAY,
                "transcription_stream_unsupported",
                "the transcription upstream returned an unsupported event stream",
            ),
        ))
        .await;
    }

    if !status.is_success() {
        let body = read_response_sample(response, ERROR_BODY_SAMPLE_BYTES).await;
        let body_text = String::from_utf8_lossy(&body).to_string();
        let cause = classify_upstream_failure(status.as_u16(), &body_text);
        let quota_exhausted = cause == Some(UpstreamFailureCause::Exhausted);
        // Every 429 backs the route off, whatever its cause, and a 429 whose
        // body could not be read degrades to a generic rate limit. An
        // unrelated non-429 failure keeps its existing handling and starts no
        // backoff.
        if (status_is_429 || quota_exhausted)
            && let Some(feedback) = &context.attempt_feedback
        {
            let cause = cause.unwrap_or(UpstreamFailureCause::RateLimited);
            feedback.record_failure(if status_is_429 { retry_after } else { None }, cause);
        }
        if quota_exhausted
            && route.contributor().is_none()
            && let Some(state) = services.admin_state()
        {
            state.token_plan_quota.invalidate(route.route_id).await;
        }
        if status_is_429 || quota_exhausted {
            schedule_quota_refresh(services, route);
        }
        // This branch runs before any `ResponseStart` is emitted, so a quota
        // exhaustion is failover-eligible for streaming requests too: the
        // upstream SSE content type does not mean the client already received
        // a committed stream.
        let status = if contributed && quota_exhausted {
            http::StatusCode::TOO_MANY_REQUESTS
        } else {
            status
        };
        if !quota_exhausted
            && let Some(error) = replay::recovery(status, &body, contributed, replay_body)?
        {
            if !contributed {
                services.observe_payment_body(&body);
            }
            return Box::pin(respond_with_client_error(
                services,
                request,
                request_ctx,
                route_ctx,
                error,
            ))
            .await;
        }
        let body = if contributed { Vec::new() } else { body };
        if quota_exhausted && context.quota_failover_enabled {
            return Err(anyhow::Error::new(QuotaFailoverSignal {
                status,
                body,
                response_headers: upstream_response_headers,
            }));
        }
        // Issue #556: hand the thinking-echo rejection to the retry loop so it
        // can resend this turn once with thinking off. The buffered read above
        // runs before any `ResponseStart`, so a streaming request is eligible
        // too. Issue #566: the retry is opt-in per target, so a target with
        // the switch off surfaces the rejection unchanged.
        if is_thinking_echo_rejection(status.as_u16(), &body_text)
            && route.thinking_downgrade_enabled
            && !crate::upstream_adapter::is_images_path(&request.path)
        {
            return Err(anyhow::Error::new(ThinkingEchoRetrySignal {
                status,
                body,
                response_headers: upstream_response_headers,
            }));
        }
        return Box::pin(respond_upstream_error(
            &context,
            status,
            body,
            upstream_response_headers,
        ))
        .await;
    }

    let images = crate::upstream_adapter::is_images_path(&request.path);
    if images && !contributed {
        return Box::pin(images::forward_images_response(response, context)).await;
    }

    // Issue #599 R2f.3: a Responses upstream can stream `data:`/`event:`
    // framing under a missing or generic content type. Inspect a bounded body
    // prefix before choosing the forwarder and replay every peeked byte ahead
    // of the untouched remainder, so no byte is lost and nothing is buffered
    // beyond the bound.
    let resolved_kind = if transcription {
        response_kind::ResponseKind::Json
    } else if header_is_sse {
        response_kind::ResponseKind::EventStream
    } else {
        let sniffed = response_kind::sniff_response(response).await?;
        response = sniffed.response;
        sniffed.kind
    };
    let is_sse = resolved_kind.is_event_stream();
    let upstream_content_type = if contributed {
        let Some((filtered, content_type)) =
            contributed::filter_response(response, is_sse, &context).await?
        else {
            return Box::pin(respond_with_client_error(
                services,
                request,
                request_ctx,
                route_ctx,
                contributed_error(http::StatusCode::BAD_GATEWAY),
            ))
            .await;
        };
        response = filtered;
        if images {
            return Box::pin(images::forward_images_response(response, context)).await;
        }
        Some(content_type.to_owned())
    } else {
        upstream_content_type
    };
    // Relay the framing the body actually uses: an event stream that arrived
    // under a missing/generic header must reach the client as SSE.
    let forwarded_content_type = if is_sse && !header_is_sse {
        Some("text/event-stream".to_string())
    } else {
        upstream_content_type.clone()
    };
    let mut assistant_capture = (route.native_api == crate::config::NativeApi::Chat
        && !transcription)
        .then(|| AssistantArtifactCapture::new(is_sse, request_ctx.user_id));
    let mut responses_capture =
        should_capture_responses_artifact(&request.path, response_adapter, route.native_api).then(
            || {
                ResponsesArtifactCapture::new(
                    is_sse || response_adapter == ResponseAdapter::AnthropicMessagesToResponses,
                    request_ctx.user_id,
                )
            },
        );

    if response_adapter == ResponseAdapter::ChatToResponses && !is_sse {
        return Box::pin(forward_non_stream_chat_response(
            response,
            context.cloned(),
            assistant_capture.as_mut(),
        ))
        .await;
    }

    // Issue #241 P1: centralized envelope preflight for the Passthrough
    // + non-SSE + GLM Chat/Responses + JSON path. Guarding only the
    // ChatToResponses and Responses non-stream forwarders was not
    // enough: a 2xx envelope on `POST /v1/chat/completions` + GLM Chat
    // native (live Codex streaming) fell through to
    // `forward_streaming_response` with the envelope bytes and HTTP 200,
    // recorded as an empty success. The preflight buffers the small JSON
    // body here and either fails loudly or rebuilds the response for the
    // existing branches.
    if envelope_preflight_eligible(
        route_ctx.route.provider,
        route_ctx.route.native_api,
        upstream_content_type.as_deref(),
        // The GLM envelope is a JSON body; gate the buffering check on the
        // header framing so a request whose body is a JSON envelope (classified
        // as JSON by the prefix sniff) still gets its envelope checked.
        header_is_sse,
        response_adapter,
    ) {
        match consume_envelope_preflight(
            response,
            route_ctx.route.provider,
            route_ctx.route.native_api,
            services.response_limits.max_upstream_response_bytes,
        )
        .await?
        {
            EnvelopePreflightOutcome::Fail(err) => {
                return Box::pin(respond_with_client_error(
                    services,
                    request,
                    request_ctx,
                    route_ctx,
                    err,
                ))
                .await;
            }
            EnvelopePreflightOutcome::Pass(rebuilt) => {
                // `consume_envelope_preflight` has already passed the
                // envelope check; hand the rebuilt response to the
                // existing branches (`forward_streaming_response` or
                // `forward_buffered_non_sse_response`).
                response = rebuilt;
            }
        }
    }

    if let Some(capture) = responses_capture.as_mut()
        && response_adapter == ResponseAdapter::AnthropicMessagesToResponses
        && !is_sse
    {
        return Box::pin(forward_non_stream_anthropic_response(
            response,
            context.cloned(),
            capture,
        ))
        .await;
    }

    if let Some(capture) = responses_capture.as_mut()
        && response_adapter == ResponseAdapter::ResponsesToChat
        && !is_sse
    {
        return Box::pin(forward_non_stream_responses_to_chat_response(
            response,
            context.cloned(),
            capture,
        ))
        .await;
    }

    if let Some(capture) = responses_capture.as_mut()
        && !is_sse
    {
        return Box::pin(forward_non_stream_responses_response(
            response,
            context.cloned(),
            capture,
        ))
        .await;
    }

    Box::pin(forward_streaming_response(
        response,
        context.cloned(),
        assistant_capture.as_mut(),
        responses_capture.as_mut(),
        forwarded_content_type,
        is_sse,
    ))
    .await
}

/// Render a buffered non-success upstream response (or a quota-exhaustion
/// signal that could not be failed over) to the client and record the
/// failed usage event.
pub(super) async fn respond_upstream_error(
    context: &ResponseForwardContext<'_>,
    status: http::StatusCode,
    body: Vec<u8>,
    upstream_response_headers: Vec<(String, String)>,
) -> anyhow::Result<()> {
    let route_ctx = context.route_ctx;
    let request = context.request;
    let request_ctx = context.request_ctx;
    let services = context.services;
    let redact_content = context.logging.redact_content;
    let route = &route_ctx.route;
    let body_text = String::from_utf8_lossy(&body).to_string();
    let client_status = client_status_for_upstream_error(status, &body_text);
    if route.contributor().is_some() {
        return Box::pin(respond_with_client_error(
            services,
            request,
            request_ctx,
            route_ctx,
            contributed_error(client_status),
        ))
        .await;
    }
    services.observe_payment_body(&body);
    Box::pin(services.finish_payment()).await;
    let error_body = (!body_text.trim().is_empty())
        .then(|| maybe_redact_text(&body_text, redact_content, request_ctx.user_id));
    let mut normalized_error = if request.path == "/v1/messages" {
        anthropic_error_body(&body_text, client_status)
    } else {
        normalize_response_error(&body_text)
    };
    if let Some(mapped) = map_upstream_invalid_request(&body_text) {
        apply_hint(&mut normalized_error, &mapped);
        warn!(
            event = "upstream_invalid_continuation",
            status = status.as_u16(),
            code = mapped.code,
            endpoint_id = %route.route_id,
            "mapped upstream invalid_request to retryable continuation"
        );
    }
    let normalized_bytes = serde_json::to_vec(&normalized_error).unwrap_or_else(|_| body.clone());
    send_json_response_with_headers(
        services,
        &request.request_id,
        client_status.as_u16(),
        normalized_bytes,
        upstream_response_headers,
    )
    .await?;
    Box::pin(
        services.record_usage_event(
            ai_route_usage_log(request_ctx, request, route_ctx)
                .with_upstream_redaction(
                    context.upstream_restore_session.is_some(),
                    context.upstream_redacted_request_json.clone(),
                    context.upstream_restore_session.clone(),
                )
                .with_state(db::UsageEventKind::Request, db::RequestRecordState::Failed)
                .with_status(
                    Some(client_status.as_u16() as i32),
                    Some(false),
                    Some(request_ctx.elapsed_ms()),
                    None,
                )
                .with_error(
                    Some("http_error".to_string()),
                    Some(http_error_message(status.as_u16(), error_body.as_deref())),
                    error_body.clone(),
                ),
        ),
    )
    .await;
    warn!(
        endpoint_id = %route.route_id,
        base_url = %route.base_url,
        native_api = %route.native_api.as_str(),
        path = %request.path,
        status = status.as_u16(),
        "upstream returned non-success status"
    );
    Ok(())
}

pub(super) fn contributed_error(status: http::StatusCode) -> crate::openai_compat::CompatError {
    crate::openai_compat::CompatError::new(status, "upstream_error", "upstream request failed")
}

fn should_capture_responses_artifact(
    request_path: &str,
    response_adapter: ResponseAdapter,
    native_api: crate::config::NativeApi,
) -> bool {
    (request_path == "/v1/responses"
        || request_path == "/v1/responses/compact"
        || response_adapter != ResponseAdapter::Passthrough)
        && matches!(
            response_adapter,
            ResponseAdapter::Passthrough
                | ResponseAdapter::ResponsesToChat
                | ResponseAdapter::AnthropicMessagesToResponses
        )
        && matches!(
            native_api,
            crate::config::NativeApi::Responses | crate::config::NativeApi::AnthropicMessages
        )
}

fn anthropic_error_body(body_text: &str, status: http::StatusCode) -> serde_json::Value {
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(body_text)
        && value.get("type").and_then(serde_json::Value::as_str) == Some("error")
        && value
            .get("error")
            .and_then(serde_json::Value::as_object)
            .is_some()
    {
        return value;
    }
    serde_json::json!({
        "type": "error",
        "error": {
            "type": anthropic_error_type(status),
            "message": if body_text.trim().is_empty() {
                "upstream returned an error"
            } else {
                body_text.trim()
            },
        },
    })
}

fn anthropic_error_type(status: http::StatusCode) -> &'static str {
    match status {
        http::StatusCode::UNAUTHORIZED | http::StatusCode::FORBIDDEN => "authentication_error",
        http::StatusCode::TOO_MANY_REQUESTS => "rate_limit_error",
        status if status.is_server_error() => "api_error",
        _ => "invalid_request_error",
    }
}

fn client_status_for_upstream_error(
    upstream_status: http::StatusCode,
    body: &str,
) -> http::StatusCode {
    // Only a confirmed exhaustion is rewritten for the client; throttling and
    // an unavailable upstream keep the status the upstream actually sent.
    if !upstream_status.is_success()
        && classify_upstream_failure(upstream_status.as_u16(), body)
            == Some(UpstreamFailureCause::Exhausted)
    {
        http::StatusCode::TOO_MANY_REQUESTS
    } else {
        upstream_status
    }
}

pub(super) fn response_logging_payload(
    response_text: &str,
    body: &[u8],
    content_logging_enabled: bool,
    raw_content_logging_enabled: bool,
    redact_content: bool,
    user_id: Option<i64>,
) -> (Option<String>, Option<String>) {
    (
        logged_response_prompt(
            response_text,
            content_logging_enabled,
            raw_content_logging_enabled,
            redact_content,
            user_id,
        ),
        logged_response_raw_body(body, raw_content_logging_enabled),
    )
}

/// Issue #1032: route-aware response logging payload.
///
/// An embeddings response carries vectors, and a vector must reach only the
/// caller. Whatever the configured logging mode, neither the normalized
/// response text nor the raw body of an embeddings response enters a request
/// record or the raw payload store.
pub(super) fn response_logging_payload_for_route(
    route: &crate::db::RouteConfig,
    response_text: &str,
    body: &[u8],
    content_logging_enabled: bool,
    raw_content_logging_enabled: bool,
    redact_content: bool,
    user_id: Option<i64>,
) -> (Option<String>, Option<String>) {
    if route.native_api == crate::config::NativeApi::Embeddings {
        return (None, None);
    }
    response_logging_payload(
        response_text,
        body,
        content_logging_enabled,
        raw_content_logging_enabled,
        redact_content,
        user_id,
    )
}

fn logged_response_prompt(
    response_text: &str,
    content_logging_enabled: bool,
    raw_content_logging_enabled: bool,
    redact_content: bool,
    user_id: Option<i64>,
) -> Option<String> {
    if !content_logging_enabled || raw_content_logging_enabled {
        return None;
    }

    let text = maybe_redact_text(response_text, redact_content, user_id);
    (!text.is_empty()).then_some(text)
}

pub(super) fn logged_response_raw_body(
    body: &[u8],
    raw_content_logging_enabled: bool,
) -> Option<String> {
    raw_content_logging_enabled
        .then(|| format_response_raw_body(body))
        .flatten()
        .filter(|text| !text.trim().is_empty())
}

fn is_event_stream_media_type(content_type: Option<&str>) -> bool {
    content_type
        .and_then(|value| value.split(';').next())
        .is_some_and(|media_type| media_type.trim().eq_ignore_ascii_case("text/event-stream"))
}

#[cfg(test)]
mod status_tests {
    use super::{client_status_for_upstream_error, is_thinking_echo_rejection};
    use http::StatusCode;

    #[test]
    fn maps_explicit_quota_exhaustion_to_too_many_requests() {
        let status = client_status_for_upstream_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            r#"{"error":{"message":"Token Plan usage limit exhausted"}}"#,
        );

        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    }

    #[test]
    fn preserves_ordinary_upstream_server_errors() {
        let status = client_status_for_upstream_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            r#"{"error":{"message":"temporary provider failure"}}"#,
        );

        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[test]
    fn never_rewrites_a_status_for_a_bare_quota_word() {
        // Only a confirmed exhaustion is reported as a quota to the client; a
        // body that merely mentions quota, credits or billing keeps the
        // upstream's own status, whatever it is.
        for body in [
            r#"{"error":{"message":"quota information unavailable"}}"#,
            r#"{"error":{"message":"billing details changed"}}"#,
            r#"{"error":{"message":"Token Plan request rate limit"}}"#,
            r#"{"error":{"message":"Service Unavailable"}}"#,
            // A longer provider code is a different code, not 2056.
            r#"{"error":{"code":20560,"message":"unrelated failure"}}"#,
            r#"{"error":{"code":20670,"message":"unrelated failure"}}"#,
            // A key that merely ends in "code" is a different key.
            r#"{"zipcode":2056,"message":"unrelated failure"}"#,
            r#"{"error":{"discount_code":2067}}"#,
            "code: 2056abc",
        ] {
            assert_eq!(
                client_status_for_upstream_error(StatusCode::BAD_REQUEST, body),
                StatusCode::BAD_REQUEST,
                "{body}"
            );
        }
        assert_eq!(
            client_status_for_upstream_error(
                StatusCode::BAD_REQUEST,
                r#"{"error":{"message":"Insufficient Balance"}}"#
            ),
            StatusCode::TOO_MANY_REQUESTS
        );
    }

    #[test]
    fn detects_the_thinking_echo_rejection_fingerprint() {
        let body = r#"{"error":{"message":"reasoning_content in the thinking mode must be passed back to the model."}}"#;
        assert!(is_thinking_echo_rejection(400, body));
        // Only HTTP 400 with the exact case-sensitive substring.
        assert!(!is_thinking_echo_rejection(500, body));
        assert!(!is_thinking_echo_rejection(422, body));
        assert!(!is_thinking_echo_rejection(
            400,
            r#"{"error":{"message":"no tool output found"}}"#
        ));
        assert!(!is_thinking_echo_rejection(
            400,
            r#"{"error":{"message":"Must be passed back"}}"#
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::{response_logging_payload, response_logging_payload_for_route};
    use crate::redact_test_support::secret_redaction;

    fn route(native_api: crate::config::NativeApi) -> crate::db::RouteConfig {
        crate::db::RouteConfig {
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
            route_selection_reason: crate::db::RouteSelectionReason::Default,
            provider: crate::db::EndpointProvider::Generic,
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
    fn embedding_vectors_never_reach_the_response_log_or_the_raw_payload() {
        // Issue #1032: even with normalized and raw capture on, an embeddings
        // response records neither the response text nor the raw body.
        let embeddings = route(crate::config::NativeApi::Embeddings);
        let (prompt, raw) = response_logging_payload_for_route(
            &embeddings,
            "0.1,0.2,0.3",
            br#"{"data":[{"embedding":[0.1,0.2,0.3]}]}"#,
            true,
            true,
            false,
            Some(1),
        );
        assert!(prompt.is_none(), "no normalized response text");
        assert!(raw.is_none(), "no raw response body");

        // A chat route keeps the existing logging behavior.
        let chat = route(crate::config::NativeApi::Chat);
        let (_prompt, raw) = response_logging_payload_for_route(
            &chat,
            "hello",
            br#"{"ok":true}"#,
            true,
            true,
            false,
            Some(1),
        );
        assert!(raw.is_some(), "a chat route keeps its raw body");
    }

    #[test]
    fn normalized_and_raw_logs_only_plain_raw_response() {
        let _guard = secret_redaction();

        let (response_prompt, response_raw_body) = response_logging_payload(
            "API_TOKEN=sk_live_1234567890ABCDEFghij",
            br#"{"secret":"sk_live_1234567890ABCDEFghij"}"#,
            true,
            true,
            true,
            None,
        );

        assert!(response_prompt.is_none());
        let response_raw_body = response_raw_body.expect("raw response body");
        assert!(response_raw_body.contains("sk_live_1234567890ABCDEFghij"));
        assert!(!response_raw_body.contains("[[RDX:"));
    }

    #[test]
    fn normalized_only_keeps_redacted_response_prompt() {
        let _guard = secret_redaction();

        let (response_prompt, response_raw_body) = response_logging_payload(
            "API_TOKEN=sk_live_1234567890ABCDEFghij",
            br#"{"secret":"sk_live_1234567890ABCDEFghij"}"#,
            true,
            false,
            true,
            None,
        );

        let response_prompt = response_prompt.expect("normalized response prompt");
        assert!(!response_prompt.contains("sk_live_1234567890ABCDEFghij"));
        assert!(response_prompt.contains("[[RDX:"));
        assert!(response_raw_body.is_none());
    }

    #[test]
    fn logging_off_skips_both_response_fields() {
        let (response_prompt, response_raw_body) =
            response_logging_payload("done", br#"{"ok":true}"#, false, false, false, None);

        assert!(response_prompt.is_none());
        assert!(response_raw_body.is_none());
    }
}
