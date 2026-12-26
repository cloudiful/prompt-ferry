use super::super::{
    context::{BridgeSender, RouteExecutionContext},
    error_handling::{PassthroughSseFilter, ResponsesSseTerminal, safe_error},
};
use super::{
    artifact::{
        PersistAssistantArtifactParams, persist_assistant_artifact, resolve_assistant_artifact,
    },
    errors::respond_with_client_error,
    request_support::ai_route_usage_log,
};
use crate::{
    chat_replay::{AssistantArtifactCapture, ResponsesArtifactCapture},
    db,
    openai_compat::{
        AnthropicResponseStreamAdapter, ChatResponseStreamAdapter, CompatError,
        ResponsesChatResponseStreamAdapter,
    },
    protocol::{BridgeMessage, ResponseChunk, ResponseEnd, ResponseError, ResponseStart},
    upstream_adapter::ResponseAdapter,
    usage::UsageCapture,
    worker::stream_delta_batcher::StreamDeltaBatcher,
};
use anyhow::anyhow;
use futures::StreamExt;
use std::time::Instant;
use tokio::time;
use tracing::{debug, error, info, warn};

use super::forward::ResponseForwardContext;
use super::forward::forwarded_response_headers;
use super::request_attempts::{UpstreamAttemptFailure, UpstreamFailurePhase};
use super::responses_summary_stream::ResponsesReasoningSummarySseFilter;
use super::stream_restore::SseRestoreFilter;
use super::streaming_terminal::{failure_details, finish_failure};
use super::streaming_usage::{observe_usage_chunk, record_first_output};
use super::upstream_restore::restore_ai_response_json_blocking;

struct UpstreamStreamDiag {
    request_id: String,
    path: String,
    endpoint_id: uuid::Uuid,
    base_url: String,
    native_api: &'static str,
    response_adapter: &'static str,
    upstream_content_type: String,
    upstream_chunks: usize,
    upstream_bytes: usize,
    emitted_chunks: usize,
    emitted_bytes: usize,
    terminal_reason: Option<&'static str>,
    terminal_error: Option<String>,
    /// When the diag was created, the fallback duration source.
    started: Instant,
    /// Total request duration in milliseconds; falls back to the diag's own
    /// elapsed time when a caller never records the request-relative value.
    duration_ms: Option<i64>,
    /// Time to first output token, absent for buffered non-streaming paths.
    ttft_ms: Option<i64>,
    finished: bool,
}

impl UpstreamStreamDiag {
    fn new(
        request_id: String,
        path: String,
        route_ctx: &RouteExecutionContext,
        response_adapter: ResponseAdapter,
        upstream_content_type: Option<&str>,
    ) -> Self {
        Self {
            request_id,
            path,
            endpoint_id: route_ctx.endpoint_id.unwrap_or(uuid::Uuid::nil()),
            base_url: route_ctx.route.base_url.clone(),
            native_api: route_ctx.route.native_api.as_str(),
            response_adapter: response_adapter_name(response_adapter),
            upstream_content_type: upstream_content_type.unwrap_or("").to_string(),
            upstream_chunks: 0,
            upstream_bytes: 0,
            emitted_chunks: 0,
            emitted_bytes: 0,
            terminal_reason: None,
            terminal_error: None,
            started: Instant::now(),
            duration_ms: None,
            ttft_ms: None,
            finished: false,
        }
    }

    fn record_upstream_chunk(&mut self, len: usize) {
        self.upstream_chunks += 1;
        self.upstream_bytes += len;
    }

    fn record_emitted_chunk(&mut self, len: usize) {
        self.emitted_chunks += 1;
        self.emitted_bytes += len;
    }

    /// Record the request-relative duration and the time to first token.
    fn record_timings(&mut self, duration_ms: i64, ttft_ms: Option<i64>) {
        self.duration_ms = Some(duration_ms);
        self.ttft_ms = ttft_ms;
    }

    fn mark_terminal(&mut self, reason: &'static str, error: Option<String>) {
        self.terminal_reason = Some(reason);
        self.terminal_error = error;
    }

    fn finish(&mut self) {
        if self.finished {
            return;
        }
        let reason = self.terminal_reason.unwrap_or("completed");
        let duration_ms = self.duration_ms.unwrap_or_else(|| {
            i64::try_from(self.started.elapsed().as_millis()).unwrap_or(i64::MAX)
        });
        if reason == "completed" {
            info!(
                category = "stream_diag",
                request_id = %self.request_id,
                path = %self.path,
                endpoint_id = %self.endpoint_id,
                base_url = %self.base_url,
                native_api = self.native_api,
                response_adapter = self.response_adapter,
                upstream_content_type = %self.upstream_content_type,
                upstream_chunks = self.upstream_chunks,
                upstream_bytes = self.upstream_bytes,
                emitted_chunks = self.emitted_chunks,
                emitted_bytes = self.emitted_bytes,
                duration_ms,
                ttft_ms = ?self.ttft_ms,
                terminal_reason = reason,
                terminal_error = self.terminal_error.as_deref().unwrap_or(""),
                "worker upstream stream finished"
            );
        } else {
            warn!(
                category = "stream_diag",
                request_id = %self.request_id,
                path = %self.path,
                endpoint_id = %self.endpoint_id,
                base_url = %self.base_url,
                native_api = self.native_api,
                response_adapter = self.response_adapter,
                upstream_content_type = %self.upstream_content_type,
                upstream_chunks = self.upstream_chunks,
                upstream_bytes = self.upstream_bytes,
                emitted_chunks = self.emitted_chunks,
                emitted_bytes = self.emitted_bytes,
                duration_ms,
                ttft_ms = ?self.ttft_ms,
                terminal_reason = reason,
                terminal_error = self.terminal_error.as_deref().unwrap_or(""),
                "worker upstream stream finished"
            );
        }
        self.finished = true;
    }
}

impl Drop for UpstreamStreamDiag {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        let duration_ms = self.duration_ms.unwrap_or_else(|| {
            i64::try_from(self.started.elapsed().as_millis()).unwrap_or(i64::MAX)
        });
        warn!(
            category = "stream_diag",
            request_id = %self.request_id,
            path = %self.path,
            endpoint_id = %self.endpoint_id,
            base_url = %self.base_url,
            native_api = self.native_api,
            response_adapter = self.response_adapter,
            upstream_content_type = %self.upstream_content_type,
            upstream_chunks = self.upstream_chunks,
            upstream_bytes = self.upstream_bytes,
            emitted_chunks = self.emitted_chunks,
            emitted_bytes = self.emitted_bytes,
            duration_ms,
            ttft_ms = ?self.ttft_ms,
            terminal_reason = self.terminal_reason.unwrap_or("dropped"),
            terminal_error = self.terminal_error.as_deref().unwrap_or(""),
            "worker upstream stream dropped before finish logging"
        );
    }
}

fn response_adapter_name(adapter: ResponseAdapter) -> &'static str {
    match adapter {
        ResponseAdapter::Passthrough => "passthrough",
        ResponseAdapter::ChatToResponses => "chat_to_responses",
        ResponseAdapter::ResponsesToChat => "responses_to_chat",
        ResponseAdapter::AnthropicMessagesToResponses => "anthropic_messages_to_responses",
        ResponseAdapter::ImagesGeneration => "images_generation",
        ResponseAdapter::SelfSummarizeLocal => "self_summarize_local",
    }
}

fn augment_responses_summary_chunks(
    chunks: Vec<Vec<u8>>,
    filter: &mut Option<ResponsesReasoningSummarySseFilter>,
) -> anyhow::Result<Vec<Vec<u8>>> {
    let Some(filter) = filter.as_mut() else {
        return Ok(chunks);
    };
    chunks
        .into_iter()
        .try_fold(Vec::new(), |mut output, chunk| {
            output.extend(filter.push_chunk(chunk)?);
            Ok(output)
        })
}

async fn send_stream_message(
    out_tx: &BridgeSender,
    message: BridgeMessage,
    stream_diag: &mut UpstreamStreamDiag,
) -> anyhow::Result<()> {
    out_tx.send(message).await.map_err(|err| {
        let reason = err.diagnostic_reason();
        let error_message = err.to_string();
        stream_diag.mark_terminal(reason, Some(error_message));
        stream_diag.finish();
        anyhow::Error::new(err).context("failed sending response to relay")
    })
}

async fn emit_output_chunks(
    request_id: &str,
    output_chunks: Vec<Vec<u8>>,
    out_tx: &BridgeSender,
    stream_diag: &mut UpstreamStreamDiag,
) -> anyhow::Result<()> {
    for output_chunk in output_chunks {
        stream_diag.record_emitted_chunk(output_chunk.len());
        send_stream_message(
            out_tx,
            BridgeMessage::ResponseChunk(ResponseChunk {
                request_id: request_id.to_string(),
                data: output_chunk,
            }),
            stream_diag,
        )
        .await?;
    }
    Ok(())
}

pub(super) async fn forward_streaming_response(
    response: reqwest::Response,
    context: ResponseForwardContext<'_>,
    mut assistant_capture: Option<&mut AssistantArtifactCapture>,
    mut responses_capture: Option<&mut ResponsesArtifactCapture>,
    upstream_content_type: Option<String>,
    is_sse: bool,
) -> anyhow::Result<()> {
    let route_ctx = context.route_ctx;
    let request = context.request;
    let request_ctx = context.request_ctx;
    let upstream_redacted_request_json = context.upstream_redacted_request_json.clone();
    let upstream_restore_session = context.upstream_restore_session.clone();
    let redact_content = context.logging.redact_content;
    let content_logging_enabled = context.logging.content_logging_enabled;
    let raw_content_logging_enabled = context.logging.raw_content_logging_enabled;
    let response_adapter = context.response_adapter;
    let services = context.services;
    let emits_sse = response_adapter != ResponseAdapter::Passthrough || is_sse;
    // Issue #1032: an embeddings response is not streamed by us (a client
    // `stream: true` is refused before forwarding), so its complete body is
    // buffered by the existing non-SSE forwarder and the accounting runs over
    // that borrowed body.
    let embedding_route = route_ctx.route.native_api == crate::config::NativeApi::Embeddings;
    if !emits_sse
        && (upstream_restore_session.is_some() || embedding_route || services.payment_held())
    {
        debug!(
            request_id = %request.request_id,
            path = %request.path,
            response_adapter = response_adapter_name(response_adapter),
            is_sse,
            "using buffered non-SSE restore path"
        );
        return Box::pin(forward_buffered_non_sse_response(
            response,
            context.cloned(),
            assistant_capture,
            responses_capture,
            upstream_content_type,
        ))
        .await;
    }
    let status = response.status();
    let response_headers = forwarded_response_headers(response.headers());
    let capture_is_sse = matches!(
        response_adapter,
        ResponseAdapter::ChatToResponses
            | ResponseAdapter::ResponsesToChat
            | ResponseAdapter::AnthropicMessagesToResponses
    ) || is_sse;
    let mut capture = UsageCapture::new(capture_is_sse, request_ctx.request_model.clone());
    if route_ctx.route.native_api == crate::config::NativeApi::Embeddings {
        capture.set_embedding_response();
    }
    capture
        .set_response_text_capture_limit(services.response_limits.max_response_text_capture_bytes);
    let response_content_type = if matches!(
        response_adapter,
        ResponseAdapter::ChatToResponses
            | ResponseAdapter::ResponsesToChat
            | ResponseAdapter::AnthropicMessagesToResponses
    ) {
        Some("text/event-stream".to_string())
    } else {
        upstream_content_type
    };
    let mut stream_diag = UpstreamStreamDiag::new(
        request.request_id.clone(),
        request.path.clone(),
        route_ctx,
        response_adapter,
        response_content_type.as_deref(),
    );
    send_stream_message(
        &services.out_tx,
        BridgeMessage::ResponseStart(ResponseStart {
            request_id: request.request_id.clone(),
            status: status.as_u16(),
            content_type: response_content_type,
            headers: response_headers,
        }),
        &mut stream_diag,
    )
    .await?;
    let stream_adapter_error =
        |provider_response_id: Option<&str>, provider_model: Option<&str>, err: CompatError| {
            if route_ctx.route.contributor().is_some() {
                return super::forward::contributed_error(err.status);
            }
            error!(
                request_id = %request.request_id,
                model = request_ctx
                    .request_model
                    .as_deref()
                    .or(provider_model)
                    .unwrap_or("unknown"),
                tool_error = %err.message,
                provider_response_id = provider_response_id.unwrap_or(""),
                streaming = true,
                "failed adapting invalid upstream tool call arguments"
            );
            err
        };

    let mut stream = response.bytes_stream();
    let mut raw_response_body = Vec::new();
    let mut upstream_response_bytes = 0usize;
    let mut raw_response_capture_truncated = false;
    let mut ttft_ms = None;
    let mut chat_stream_adapter =
        (response_adapter == ResponseAdapter::ChatToResponses).then(ChatResponseStreamAdapter::new);
    let mut responses_to_chat_stream_adapter = (response_adapter
        == ResponseAdapter::ResponsesToChat)
        .then(ResponsesChatResponseStreamAdapter::new);
    let mut anthropic_stream_adapter = (response_adapter
        == ResponseAdapter::AnthropicMessagesToResponses)
        .then(AnthropicResponseStreamAdapter::new);
    // Issue #502 Task 4 (P3): compact SSE responses engage the same
    // Responses-specific filter chain (encrypted echo + reasoning summary +
    // restore) as `/v1/responses` so native passthrough stays byte-identical.
    let responses_passthrough = (request.path == "/v1/responses"
        || request.path == "/v1/responses/compact")
        && response_adapter == ResponseAdapter::Passthrough
        && is_sse;
    let mut passthrough_sse_filter = (response_adapter == ResponseAdapter::Passthrough && is_sse)
        .then(|| {
            if responses_passthrough {
                PassthroughSseFilter::new_responses()
            } else {
                PassthroughSseFilter::new()
            }
        });
    let announce_minimax_reasoning = responses_passthrough
        && super::upstream::should_announce_minimax_reasoning(
            route_ctx.route.provider,
            route_ctx.route.native_api,
        );
    let mut responses_summary_filter = responses_passthrough.then(|| {
        ResponsesReasoningSummarySseFilter::new(announce_minimax_reasoning)
            .with_client(&request.path, request.request_user_agent.as_deref())
    });
    let mut sse_restore_filter = upstream_restore_session.as_ref().map(|session| {
        if responses_passthrough {
            SseRestoreFilter::new_responses(session)
        } else {
            SseRestoreFilter::new(session)
        }
    });
    let stream_delta_batching = services
        .admin_state()
        .map(|state| match state.stream_delta_batching.try_read() {
            Ok(v) => v.clone(),
            Err(_) => {
                tracing::warn!(
                    category = "stream_diag",
                    "stream_delta_batching lock contended; falling back to disabled"
                );
                Default::default()
            }
        })
        .unwrap_or_default();
    let mut stream_delta_batcher = StreamDeltaBatcher::new(stream_delta_batching);
    loop {
        let deadline = stream_delta_batcher.deadline();
        tokio::select! {
            biased;
            _ = async {
                if let Some(deadline) = deadline {
                    time::sleep_until(deadline).await;
                }
            }, if deadline.is_some() => {
                emit_output_chunks(&request.request_id,
                    stream_delta_batcher.flush_due()?,
                    &services.out_tx,
                    &mut stream_diag,
                ).await?;
            }
            maybe_chunk = stream.next() => {
                let Some(chunk) = maybe_chunk else {
                    break;
                };
                let chunk = match chunk {
                    Ok(chunk) => chunk,
                    Err(err) => {
                        Box::pin(services.finish_payment()).await;
                        let error = anyhow!(err).context("failed reading upstream response");
                        let safe_err = safe_error(&error, redact_content, request_ctx.user_id);
                        let (response_prompt, response_raw_body) =
                            super::forward::response_logging_payload_for_route(
                                &route_ctx.route,
                                &capture.response_text,
                                &raw_response_body,
                                content_logging_enabled,
                                raw_content_logging_enabled,
                                redact_content,
                                request_ctx.user_id,
                            );
                        Box::pin(services.record_usage_event(
                            ai_route_usage_log(request_ctx, request, route_ctx)
                                .with_upstream_redaction(
                                    upstream_restore_session.is_some(),
                                    upstream_redacted_request_json.clone(),
                                    upstream_restore_session.clone(),
                                )
                                .with_state(db::UsageEventKind::Request, db::RequestRecordState::Failed)
                                .with_model(capture.model.clone())
                                .with_status(
                                    Some(status.as_u16() as i32),
                                    Some(false),
                                    Some(request_ctx.elapsed_ms()),
                                    ttft_ms,
                                )
                                .with_usage(capture.usage.clone())
                                .with_response(
                                    capture.response_id.clone(),
                                    capture
                                        .provider_conversation_key
                                        .clone()
                                        .or_else(|| {
                                            request_ctx
                                                .request_prompt_log
                                                .request_conversation_key
                                                .clone()
                                        }),
                                    response_prompt,
                                    response_raw_body,
                                )
                                .with_response_capture_truncated(
                                    capture.response_text_truncated || raw_response_capture_truncated,
                                )
                                .with_error(
                                    Some("upstream_stream_error".to_string()),
                                    Some(safe_err.clone()),
                                    None,
                                ),
                        ))
                        .await;
                        let _ = services
                            .out_tx
                            .send(BridgeMessage::ResponseError(ResponseError {
                                request_id: request.request_id.clone(),
                                status: http::StatusCode::BAD_GATEWAY.as_u16(),
                                code: "upstream_stream_error".to_string(),
                                message: safe_err.clone(),
                            }))
                            .await;
                        stream_diag.record_timings(request_ctx.elapsed_ms(), ttft_ms);
                        stream_diag.mark_terminal("upstream_read_error", Some(safe_err));
                        stream_diag.finish();
                        return Err(UpstreamAttemptFailure {
                            phase: UpstreamFailurePhase::CommittedStream,
                            error,
                            retryable: false,
                        }
                        .into());
                    }
                };
                upstream_response_bytes = upstream_response_bytes
                    .checked_add(chunk.len())
                    .ok_or_else(|| anyhow!("upstream_response_too_large"))?;
                if upstream_response_bytes > services.response_limits.max_upstream_response_bytes {
                    return Err(anyhow!("upstream_response_too_large"));
                }
                stream_diag.record_upstream_chunk(chunk.len());
                // Issue #657 Phase P1: the instant the first meaningful output
                // block arrives is persisted on the running record right away,
                // so the request list can leave the waiting state before the
                // request terminates. Only the chunk that starts the output
                // reports a value, and the write never overwrites one.
                let first_output = observe_usage_chunk(
                    &mut capture, &mut ttft_ms, &chunk, request_ctx.elapsed_ms(),
                );
                services.observe_payment(&capture);
                if let Some(first_output_ms) = first_output {
                    record_first_output(services, request_ctx, first_output_ms).await;
                }
                if raw_content_logging_enabled {
                    append_limited_capture(
                        &mut raw_response_body,
                        &chunk,
                        services.response_limits.max_raw_response_capture_bytes,
                        &mut raw_response_capture_truncated,
                    );
                }
                if let Some(capture) = assistant_capture.as_mut() {
                    capture.observe_chunk(&chunk);
                }
                if let Some(capture) = responses_capture.as_mut() {
                    capture.observe_chunk(&chunk);
                }
                let output_chunks: Vec<Vec<u8>> = if let Some(adapter) = responses_to_chat_stream_adapter.as_mut() {
                    match adapter.push_chunk(&chunk) {
                        Ok(output_chunks) => output_chunks,
                        Err(err) => {
                            let err = stream_adapter_error(
                                adapter.provider_response_id(),
                                adapter.model_name(),
                                err,
                            );
                            stream_diag.record_timings(request_ctx.elapsed_ms(), ttft_ms);
                            stream_diag
                                .mark_terminal("stream_adapter_error", Some(err.message.clone()));
                            stream_diag.finish();
                            return Box::pin(respond_with_client_error(
                                services,
                                request,
                                request_ctx,
                                route_ctx,
                                err,
                            ))
                            .await;
                        }
                    }
                } else if let Some(adapter) = chat_stream_adapter.as_mut() {
                    match adapter.push_chunk(&chunk) {
                        Ok(output_chunks) => output_chunks,
                        Err(err) => {
                            let err = stream_adapter_error(
                                adapter.provider_response_id(),
                                adapter.model_name(),
                                err,
                            );
                            stream_diag.record_timings(request_ctx.elapsed_ms(), ttft_ms);
                            stream_diag
                                .mark_terminal("stream_adapter_error", Some(err.message.clone()));
                            stream_diag.finish();
                            return Box::pin(respond_with_client_error(
                                services,
                                request,
                                request_ctx,
                                route_ctx,
                                err,
                            ))
                            .await;
                        }
                    }
                } else if let Some(adapter) = anthropic_stream_adapter.as_mut() {
                    match adapter.push_chunk(&chunk) {
                        Ok(output_chunks) => output_chunks,
                        Err(err) => {
                            let err = stream_adapter_error(
                                adapter.provider_response_id(),
                                adapter.model_name(),
                                err,
                            );
                            stream_diag.record_timings(request_ctx.elapsed_ms(), ttft_ms);
                            stream_diag
                                .mark_terminal("stream_adapter_error", Some(err.message.clone()));
                            stream_diag.finish();
                            return Box::pin(respond_with_client_error(
                                services,
                                request,
                                request_ctx,
                                route_ctx,
                                err,
                            ))
                            .await;
                        }
                    }
                } else if let Some(filter) = passthrough_sse_filter.as_mut() {
                    match filter.push_chunk(&chunk) {
                        Ok(output_chunks) => output_chunks,
                        Err(err) => match err {},
                    }
                } else {
                    vec![chunk.to_vec()]
                };
                 let output_chunks = match sse_restore_filter.as_mut() {
                     Some(filter) => filter.push_chunks(output_chunks)?,
                     None => output_chunks,
                 };
                 let output_chunks = augment_responses_summary_chunks(
                     output_chunks,
                     &mut responses_summary_filter,
                 )?;
                let mut ready = Vec::new();
                for output_chunk in output_chunks {
                    ready.extend(stream_delta_batcher.push_chunk(output_chunk)?);
                }
                let validated = !responses_passthrough || matches!(
                    sse_restore_filter.as_ref().and_then(SseRestoreFilter::responses_terminal)
                        .or_else(|| passthrough_sse_filter.as_ref().and_then(PassthroughSseFilter::responses_terminal)),
                    Some(ResponsesSseTerminal::Completed)
                );
                if validated && !ready.is_empty() && capture.terminal_success == Some(true) {
                    Box::pin(services.payment_success()).await;
                }
                emit_output_chunks(&request.request_id, ready, &services.out_tx, &mut stream_diag).await?;
                if passthrough_sse_filter
                    .as_ref()
                    .is_some_and(PassthroughSseFilter::is_done)
                    || sse_restore_filter
                        .as_ref()
                        .is_some_and(SseRestoreFilter::is_done)
                {
                    break;
                }
            }
        }
    }

    let mut buffered_output = Vec::new();
    if let Some(adapter) = responses_to_chat_stream_adapter.as_mut() {
        let output_chunks = match adapter.finish() {
            Ok(output_chunks) => output_chunks,
            Err(err) => {
                let err =
                    stream_adapter_error(adapter.provider_response_id(), adapter.model_name(), err);
                return Box::pin(respond_with_client_error(
                    services,
                    request,
                    request_ctx,
                    route_ctx,
                    err,
                ))
                .await;
            }
        };
        let output_chunks = match sse_restore_filter.as_mut() {
            Some(filter) => filter.push_chunks(output_chunks)?,
            None => output_chunks,
        };
        for output_chunk in output_chunks {
            buffered_output.extend(stream_delta_batcher.push_chunk(output_chunk)?);
        }
    }

    if let Some(adapter) = chat_stream_adapter.as_mut() {
        let output_chunks = match adapter.finish() {
            Ok(output_chunks) => output_chunks,
            Err(err) => {
                let err =
                    stream_adapter_error(adapter.provider_response_id(), adapter.model_name(), err);
                return Box::pin(respond_with_client_error(
                    services,
                    request,
                    request_ctx,
                    route_ctx,
                    err,
                ))
                .await;
            }
        };
        let output_chunks = match sse_restore_filter.as_mut() {
            Some(filter) => filter.push_chunks(output_chunks)?,
            None => output_chunks,
        };
        for output_chunk in output_chunks {
            buffered_output.extend(stream_delta_batcher.push_chunk(output_chunk)?);
        }
    }

    if let Some(adapter) = anthropic_stream_adapter.as_mut() {
        let output_chunks = match adapter.finish() {
            Ok(output_chunks) => output_chunks,
            Err(err) => {
                let err =
                    stream_adapter_error(adapter.provider_response_id(), adapter.model_name(), err);
                return Box::pin(respond_with_client_error(
                    services,
                    request,
                    request_ctx,
                    route_ctx,
                    err,
                ))
                .await;
            }
        };
        let output_chunks = match sse_restore_filter.as_mut() {
            Some(filter) => filter.push_chunks(output_chunks)?,
            None => output_chunks,
        };
        for output_chunk in output_chunks {
            buffered_output.extend(stream_delta_batcher.push_chunk(output_chunk)?);
        }
    } else if let Some(filter) = passthrough_sse_filter.as_mut() {
        let output_chunks = match filter.finish() {
            Ok(output_chunks) => output_chunks,
            Err(err) => match err {},
        };
        let output_chunks = match sse_restore_filter.as_mut() {
            Some(filter) => filter.push_chunks(output_chunks)?,
            None => output_chunks,
        };
        let output_chunks =
            augment_responses_summary_chunks(output_chunks, &mut responses_summary_filter)?;
        for output_chunk in output_chunks {
            buffered_output.extend(stream_delta_batcher.push_chunk(output_chunk)?);
        }
    }
    let (responses_stream_terminal, responses_error_body) =
        if let Some(filter) = sse_restore_filter.as_mut() {
            let output_chunks =
                augment_responses_summary_chunks(filter.finish()?, &mut responses_summary_filter)?;
            for output_chunk in output_chunks {
                buffered_output.extend(stream_delta_batcher.push_chunk(output_chunk)?);
            }
            (
                filter.responses_terminal(),
                filter.responses_error_body().map(str::to_owned),
            )
        } else {
            (
                passthrough_sse_filter
                    .as_ref()
                    .and_then(PassthroughSseFilter::responses_terminal),
                passthrough_sse_filter
                    .as_ref()
                    .and_then(PassthroughSseFilter::responses_error_body)
                    .map(str::to_owned),
            )
        };
    buffered_output.extend(stream_delta_batcher.finish()?);
    if responses_passthrough
        && !matches!(
            responses_stream_terminal,
            Some(ResponsesSseTerminal::Completed)
        )
    {
        emit_output_chunks(
            &request.request_id,
            buffered_output,
            &services.out_tx,
            &mut stream_diag,
        )
        .await?;
        if capture.finish() && ttft_ms.is_none() {
            ttft_ms = Some(request_ctx.elapsed_ms());
        }
        capture.terminal_success = Some(false);
        services.observe_payment(&capture);
        Box::pin(services.finish_payment()).await;
        let (code, message) = failure_details(responses_stream_terminal);
        Box::pin(finish_failure(
            responses_stream_terminal,
            &context,
            status.as_u16(),
            &mut capture,
            &raw_response_body,
            responses_error_body.as_deref(),
            ttft_ms,
        ))
        .await?;
        stream_diag.record_timings(request_ctx.elapsed_ms(), ttft_ms);
        stream_diag.mark_terminal(code, Some(message.to_string()));
        stream_diag.finish();
        return Ok(());
    }
    if capture.finish() && ttft_ms.is_none() {
        ttft_ms = Some(request_ctx.elapsed_ms());
    }
    services.observe_payment(&capture);
    Box::pin(services.payment_success()).await;
    emit_output_chunks(
        &request.request_id,
        buffered_output,
        &services.out_tx,
        &mut stream_diag,
    )
    .await?;
    if let Some(assistant_capture) = assistant_capture.as_mut() {
        assistant_capture.finish();
    }
    if let Some(responses_capture) = responses_capture.as_mut() {
        responses_capture.finish();
    }

    send_stream_message(
        &services.out_tx,
        BridgeMessage::ResponseEnd(ResponseEnd {
            request_id: request.request_id.clone(),
        }),
        &mut stream_diag,
    )
    .await?;
    if let Some(feedback) = &context.attempt_feedback {
        feedback.completed_success();
    }
    stream_diag.record_timings(request_ctx.elapsed_ms(), ttft_ms);
    stream_diag.mark_terminal("completed", None);
    stream_diag.finish();
    let captured_artifact = assistant_capture
        .as_ref()
        .and_then(|capture| capture.artifact())
        .or_else(|| {
            responses_capture
                .as_ref()
                .and_then(|capture| capture.artifact())
        });
    let (response_prompt, response_raw_body) = super::forward::response_logging_payload_for_route(
        &route_ctx.route,
        &capture.response_text,
        &raw_response_body,
        content_logging_enabled,
        raw_content_logging_enabled,
        redact_content,
        request_ctx.user_id,
    );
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
                    ttft_ms,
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
                    capture.response_text_truncated || raw_response_capture_truncated,
                ),
        ),
    )
    .await;
    let artifact_capture_expected = assistant_capture.is_some() || responses_capture.is_some();
    let artifact = if crate::audio_transcriptions::is_path(&request.path) {
        None
    } else {
        resolve_assistant_artifact(
            captured_artifact,
            Some(&capture.response_text),
            response_prompt.as_deref(),
        )
    };
    persist_assistant_artifact(PersistAssistantArtifactParams {
        admin_state: services.admin_state(),
        usage_event_id,
        artifact,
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

async fn forward_buffered_non_sse_response(
    response: reqwest::Response,
    context: ResponseForwardContext<'_>,
    mut assistant_capture: Option<&mut AssistantArtifactCapture>,
    mut responses_capture: Option<&mut ResponsesArtifactCapture>,
    upstream_content_type: Option<String>,
) -> anyhow::Result<()> {
    let route_ctx = context.route_ctx;
    let request = context.request;
    let request_ctx = context.request_ctx;
    let upstream_redacted_request_json = context.upstream_redacted_request_json.clone();
    let upstream_restore_session = context.upstream_restore_session.clone();
    let redact_content = context.logging.redact_content;
    let content_logging_enabled = context.logging.content_logging_enabled;
    let raw_content_logging_enabled = context.logging.raw_content_logging_enabled;
    let response_adapter = context.response_adapter;
    let services = context.services;
    let status = response.status();
    let response_headers = forwarded_response_headers(response.headers());
    let response_content_type = upstream_content_type;
    let mut stream_diag = UpstreamStreamDiag::new(
        request.request_id.clone(),
        request.path.clone(),
        route_ctx,
        response_adapter,
        response_content_type.as_deref(),
    );
    let mut stream = response.bytes_stream();
    let mut raw_response_body = Vec::new();
    let mut output = Vec::new();
    let mut upstream_response_bytes = 0usize;
    let mut raw_response_capture_truncated = false;

    while let Some(chunk) = stream.next().await {
        let chunk = match chunk {
            Ok(chunk) => chunk,
            Err(err) => {
                let retryable = UpstreamFailurePhase::BufferedResponseBody.is_transient(&err);
                let failure = UpstreamAttemptFailure {
                    phase: UpstreamFailurePhase::BufferedResponseBody,
                    error: anyhow!(err).context("failed reading upstream response"),
                    retryable,
                };
                stream_diag.record_timings(request_ctx.elapsed_ms(), None);
                stream_diag.mark_terminal("upstream_read_error", Some(failure.error.to_string()));
                stream_diag.finish();
                return Err(failure.into());
            }
        };
        upstream_response_bytes = upstream_response_bytes
            .checked_add(chunk.len())
            .ok_or_else(|| anyhow!("upstream_response_too_large"))?;
        if upstream_response_bytes > services.response_limits.max_upstream_response_bytes {
            return Err(anyhow!("upstream_response_too_large"));
        }
        stream_diag.record_upstream_chunk(chunk.len());
        output.reserve(chunk.len());
        if raw_content_logging_enabled {
            append_limited_capture(
                &mut raw_response_body,
                &chunk,
                services.response_limits.max_raw_response_capture_bytes,
                &mut raw_response_capture_truncated,
            );
        }
        if let Some(capture) = assistant_capture.as_mut() {
            capture.observe_chunk(&chunk);
        }
        if let Some(capture) = responses_capture.as_mut() {
            capture.observe_chunk(&chunk);
        }
        output.extend_from_slice(&chunk);
    }

    if let Some(capture) = assistant_capture.as_mut() {
        capture.finish();
    }
    if let Some(capture) = responses_capture.as_mut() {
        capture.finish();
    }

    if crate::audio_transcriptions::is_path(&request.path) {
        services.observe_audio_duration(&output);
    }
    let buffered_bytes = output.len();
    let restored_output = match upstream_restore_session.as_ref() {
        Some(session) => {
            match restore_ai_response_json_blocking(request.path.clone(), output, session.clone())
                .await
            {
                Ok(restored_output) => restored_output,
                Err(err) => {
                    stream_diag.record_timings(request_ctx.elapsed_ms(), None);
                    stream_diag.mark_terminal("restore_validation_error", Some(err.to_string()));
                    stream_diag.finish();
                    return Err(err);
                }
            }
        }
        None => output,
    };
    debug!(
        request_id = %request.request_id,
        path = %request.path,
        response_adapter = response_adapter_name(response_adapter),
        buffered_bytes,
        restored_bytes = restored_output.len(),
        raw_logging = raw_content_logging_enabled,
        "completed buffered non-SSE restore path"
    );

    let response_is_sse = response_content_type
        .as_deref()
        .is_some_and(|value| value.contains("text/event-stream"));
    let mut capture = UsageCapture::new(response_is_sse, request_ctx.request_model.clone());
    let embedding_route = route_ctx.route.native_api == crate::config::NativeApi::Embeddings;
    if embedding_route {
        capture.set_embedding_response();
    }
    capture
        .set_response_text_capture_limit(services.response_limits.max_response_text_capture_bytes);
    if embedding_route && !response_is_sse {
        // The buffered body is already owned here, so the embeddings accounting
        // runs directly over it instead of accumulating the body in the capture.
        capture.observe_embedding_body(&restored_output);
    } else {
        let _ = capture.observe_chunk(&restored_output);
    }
    capture.finish();
    services.observe_payment(&capture);
    Box::pin(services.payment_success()).await;

    send_stream_message(
        &services.out_tx,
        BridgeMessage::ResponseStart(ResponseStart {
            request_id: request.request_id.clone(),
            status: status.as_u16(),
            content_type: response_content_type,
            headers: response_headers,
        }),
        &mut stream_diag,
    )
    .await?;
    stream_diag.record_emitted_chunk(restored_output.len());
    send_stream_message(
        &services.out_tx,
        BridgeMessage::ResponseChunk(ResponseChunk {
            request_id: request.request_id.clone(),
            data: restored_output,
        }),
        &mut stream_diag,
    )
    .await?;
    send_stream_message(
        &services.out_tx,
        BridgeMessage::ResponseEnd(ResponseEnd {
            request_id: request.request_id.clone(),
        }),
        &mut stream_diag,
    )
    .await?;
    if let Some(feedback) = &context.attempt_feedback {
        feedback.completed_success();
    }
    stream_diag.record_timings(request_ctx.elapsed_ms(), None);
    stream_diag.mark_terminal("completed", None);
    stream_diag.finish();

    let captured_artifact = assistant_capture
        .as_ref()
        .and_then(|capture| capture.artifact())
        .or_else(|| {
            responses_capture
                .as_ref()
                .and_then(|capture| capture.artifact())
        });
    let (response_prompt, response_raw_body) = super::forward::response_logging_payload_for_route(
        &route_ctx.route,
        &capture.response_text,
        &raw_response_body,
        content_logging_enabled,
        raw_content_logging_enabled,
        redact_content,
        request_ctx.user_id,
    );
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
                    capture.response_text_truncated || raw_response_capture_truncated,
                ),
        ),
    )
    .await;
    let artifact_capture_expected = assistant_capture.is_some() || responses_capture.is_some();
    persist_assistant_artifact(PersistAssistantArtifactParams {
        admin_state: services.admin_state(),
        usage_event_id,
        artifact: resolve_assistant_artifact(
            captured_artifact,
            Some(&capture.response_text),
            response_prompt.as_deref(),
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

fn append_limited_capture(output: &mut Vec<u8>, chunk: &[u8], limit: usize, truncated: &mut bool) {
    let remaining = limit.saturating_sub(output.len());
    let take = remaining.min(chunk.len());
    output.extend_from_slice(&chunk[..take]);
    if take < chunk.len() {
        *truncated = true;
    }
}
