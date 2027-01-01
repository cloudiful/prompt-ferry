use crate::{
    protocol::{
        BridgeMessage, BridgeRequestCancel, BridgeRequestChunk, BridgeRequestEnd,
        BridgeRequestStart, RealtimeClientEventMessage, RealtimeSessionClose, RealtimeSessionStart,
    },
    realtime::{
        RealtimeSessionClaims, create_relay_client_secret, parse_client_event,
        verify_relay_client_secret,
    },
    relay_secrets::RelaySecretManager,
    worker_admin_types::{RealtimeClientSecretRequest, RealtimeClientSecretResponse},
};

use super::super::{
    request_compression::{HttpRequestCompressionContext, HttpRequestTransferStats},
    response_forward::{
        PendingCleanup, bridge_error_response, choose_worker, release_response_bytes,
        remove_pending, remove_realtime_pending, request_deadline_unix_ms,
    },
    response_pump::{spawn_realtime_response_pump, spawn_response_pump},
    router::drain_body_then,
    state::{AppState, PendingRequest, RemoteAddr, WorkerSender},
};
use super::{
    ApiError, DownstreamStreamDiag, anthropic_error_response, anthropic_sse_error_event,
    authorize_anthropic_client, authorize_client, enforce_public_ip_policy,
    enforce_public_ip_policy_for, no_worker_response,
};
use axum::{
    Json,
    body::Body,
    extract::{ConnectInfo, Extension, Query, State, WebSocketUpgrade, ws::Message},
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use bytes::Bytes;
use chrono::Utc;
use futures::{SinkExt, StreamExt};
use serde::Deserialize;
use std::{net::IpAddr, time::Duration};
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

use super::super::state::PendingRealtimeSession;
use super::{
    chat_sse_error_event, responses_sse_error_event, retryable_outward_code, sse_error_event,
};
use crate::relay::worker_proxy::is_hop_by_hop_request_header;

fn forwarded_ai_request_headers(headers: &HeaderMap) -> Vec<(String, String)> {
    headers
        .iter()
        .filter(|(name, _)| {
            !is_hop_by_hop_request_header(name)
                && !matches!(name.as_str(), "authorization" | "cookie" | "x-api-key")
        })
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|value| (name.as_str().to_string(), value.to_string()))
        })
        .collect()
}

pub(super) async fn proxy_models(
    State(state): State<AppState>,
    ConnectInfo(peer_addr): ConnectInfo<RemoteAddr>,
    Extension(compression): Extension<HttpRequestCompressionContext>,
    headers: HeaderMap,
) -> Response {
    let anthropic_format =
        headers.contains_key("x-api-key") || headers.contains_key("anthropic-version");
    if anthropic_format
        && headers
            .get("anthropic-version")
            .and_then(|value| value.to_str().ok())
            .is_none_or(|value| value.trim().is_empty())
    {
        return anthropic_error_response(
            StatusCode::BAD_REQUEST,
            "invalid_request_error",
            "anthropic-version header is required",
        );
    }
    proxy_request_with_options(ProxyRequestOptions {
        state,
        peer_ip: peer_addr.0.ip(),
        headers,
        compression,
        method: Method::GET,
        path: "/v1/models",
        body: Body::empty(),
        anthropic_format,
    })
    .await
}

pub(super) async fn proxy_anthropic_messages(
    State(state): State<AppState>,
    ConnectInfo(peer_addr): ConnectInfo<RemoteAddr>,
    Extension(compression): Extension<HttpRequestCompressionContext>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    if headers
        .get("anthropic-version")
        .and_then(|value| value.to_str().ok())
        .is_none_or(|value| value.trim().is_empty())
    {
        return anthropic_error_response(
            StatusCode::BAD_REQUEST,
            "invalid_request_error",
            "anthropic-version header is required",
        );
    }
    proxy_request_with_options(ProxyRequestOptions {
        state,
        peer_ip: peer_addr.0.ip(),
        headers,
        compression,
        method: Method::POST,
        path: "/v1/messages",
        body,
        anthropic_format: true,
    })
    .await
}

pub(super) async fn proxy_chat(
    State(state): State<AppState>,
    ConnectInfo(peer_addr): ConnectInfo<RemoteAddr>,
    Extension(compression): Extension<HttpRequestCompressionContext>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    proxy_request(
        state,
        peer_addr.0.ip(),
        headers,
        compression,
        Method::POST,
        "/v1/chat/completions",
        body,
    )
    .await
}

pub(super) async fn proxy_responses(
    State(state): State<AppState>,
    ConnectInfo(peer_addr): ConnectInfo<RemoteAddr>,
    Extension(compression): Extension<HttpRequestCompressionContext>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    proxy_request(
        state,
        peer_addr.0.ip(),
        headers,
        compression,
        Method::POST,
        "/v1/responses",
        body,
    )
    .await
}

pub(super) async fn proxy_compact(
    State(state): State<AppState>,
    ConnectInfo(peer_addr): ConnectInfo<RemoteAddr>,
    Extension(compression): Extension<HttpRequestCompressionContext>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    proxy_request(
        state,
        peer_addr.0.ip(),
        headers,
        compression,
        Method::POST,
        "/v1/responses/compact",
        body,
    )
    .await
}

/// Issue #1032: the public embeddings relay route.
///
/// It is a real AI relay route (client-key authorization + the public-IP
/// policy + the same body limit as the other AI routes), never the admin
/// fallback. The worker resolves whether the target is an Auto endpoint or an
/// explicit embeddings target; an incompatible target refuses before any
/// upstream contact.
pub(super) async fn proxy_embeddings(
    State(state): State<AppState>,
    ConnectInfo(peer_addr): ConnectInfo<RemoteAddr>,
    Extension(compression): Extension<HttpRequestCompressionContext>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    proxy_request(
        state,
        peer_addr.0.ip(),
        headers,
        compression,
        Method::POST,
        "/v1/embeddings",
        body,
    )
    .await
}

pub(super) async fn proxy_images(
    State(state): State<AppState>,
    ConnectInfo(peer_addr): ConnectInfo<RemoteAddr>,
    Extension(compression): Extension<HttpRequestCompressionContext>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let prefixed = Body::from_stream(async_stream::stream! {
        yield Ok::<Bytes, std::io::Error>(Bytes::from_static(
            crate::upstream_adapter::IMAGES_BRIDGE_PREFIX,
        ));
        let mut body_stream = body.into_data_stream();
        while let Some(chunk) = body_stream.next().await {
            yield chunk.map_err(std::io::Error::other);
        }
    });
    proxy_request(
        state,
        peer_addr.0.ip(),
        headers,
        compression,
        Method::POST,
        crate::upstream_adapter::IMAGES_BRIDGE_PATH,
        prefixed,
    )
    .await
}

pub(super) async fn proxy_transcriptions(
    State(state): State<AppState>,
    ConnectInfo(peer_addr): ConnectInfo<RemoteAddr>,
    Extension(compression): Extension<HttpRequestCompressionContext>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    proxy_request(
        state,
        peer_addr.0.ip(),
        headers,
        compression,
        Method::POST,
        crate::audio_transcriptions::PATH,
        body,
    )
    .await
}

pub(super) async fn proxy_conversations(
    State(state): State<AppState>,
    ConnectInfo(peer_addr): ConnectInfo<RemoteAddr>,
    headers: HeaderMap,
) -> Response {
    if let Err(err) = enforce_public_ip_policy(&state, peer_addr.0.ip(), &headers).await {
        return err.into_response();
    }
    if let Err(err) = authorize_client(&state, &headers).await {
        return err.into_response();
    }

    Json(serde_json::json!({
        "id": format!("conv_{}", Uuid::new_v4().simple()),
        "object": "conversation",
        "created_at": Utc::now().timestamp(),
        "metadata": {},
    }))
    .into_response()
}

#[derive(Debug, Deserialize)]
pub(super) struct RealtimeQuery {
    pub model: Option<String>,
    pub client_secret: Option<String>,
}

pub(super) async fn create_realtime_client_secret_handler(
    State(state): State<AppState>,
    ConnectInfo(peer_addr): ConnectInfo<RemoteAddr>,
    headers: HeaderMap,
    Json(body): Json<RealtimeClientSecretRequest>,
) -> Response {
    if let Err(err) = enforce_public_ip_policy(&state, peer_addr.0.ip(), &headers).await {
        return err.into_response();
    }
    let route = match authorize_client(&state, &headers).await {
        Ok(route) => route,
        Err(err) => return err.into_response(),
    };
    let manager = match relay_secret_manager(&state) {
        Ok(manager) => manager,
        Err(err) => {
            return crate::auth::error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "realtime_secret_unavailable",
                &err,
            );
        }
    };
    let expires_after = body.expires_after.as_ref().map(|value| value.seconds);
    let secret = match create_relay_client_secret(
        &manager,
        RealtimeSessionClaims {
            version: 0,
            user_id: route.as_ref().map(|route| route.user_id),
            route_id: route.as_ref().map(|route| route.route_id.clone()),
            client_key_hash: route.as_ref().map(|route| route.key_hash.clone()),
            model: body
                .session
                .get("model")
                .and_then(serde_json::Value::as_str)
                .map(str::to_string),
            session: body.session.clone(),
            expires_at: 0,
        },
        expires_after,
    ) {
        Ok(secret) => secret,
        Err(err) => {
            return crate::auth::error_response(
                StatusCode::BAD_REQUEST,
                "invalid_realtime_session",
                &err.to_string(),
            );
        }
    };
    Json(RealtimeClientSecretResponse {
        value: secret.value,
        expires_at: secret.expires_at,
        session: secret.session,
    })
    .into_response()
}

pub(super) async fn proxy_realtime(
    State(state): State<AppState>,
    ConnectInfo(peer_addr): ConnectInfo<RemoteAddr>,
    Query(query): Query<RealtimeQuery>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    if let Err(err) = enforce_public_ip_policy(&state, peer_addr.0.ip(), &headers).await {
        return err.into_response();
    }
    let model = match query
        .model
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(model) => model.to_string(),
        None => {
            return crate::auth::error_response(
                StatusCode::BAD_REQUEST,
                "missing_model",
                "model query parameter is required",
            );
        }
    };
    let auth =
        match authorize_realtime_client(&state, &headers, query.client_secret.as_deref()).await {
            Ok(auth) => auth,
            Err(err) => return err.into_response(),
        };
    let selection = match choose_worker(&state).await {
        Some(selection) => selection,
        None => {
            return no_worker_response(false);
        }
    };
    let request_id = Uuid::new_v4().to_string();
    let request_user_agent = headers
        .get(header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);

    let (event_tx, event_rx) = mpsc::channel(state.config.response_stream_buffer);
    let (forward_tx, forward_rx) = mpsc::unbounded_channel();
    let event_tx_for_pump = event_tx.clone();
    state.inner.pending_realtime_sessions.lock().await.insert(
        request_id.clone(),
        PendingRealtimeSession {
            event_tx,
            forward_tx,
            worker_id: selection.worker_id,
            worker: selection.sender.clone(),
            queued_bytes: 0,
            response_started: false,
        },
    );
    spawn_realtime_response_pump(
        state.clone(),
        request_id.clone(),
        selection.worker_id,
        selection.sender.clone(),
        forward_rx,
        event_tx_for_pump,
        Duration::from_millis(state.config.response_stream_backpressure_timeout_ms),
    );
    let start = RealtimeSessionStart {
        request_id: request_id.clone(),
        model,
        path: "/v1/realtime".to_string(),
        user_id: auth.user_id,
        route_id: auth.route_id,
        client_key_hash: auth.client_key_hash,
        request_user_agent,
    };
    let state_clone = state.clone();
    let worker = selection.sender;
    ws.on_upgrade(move |socket| async move {
        handle_realtime_socket(state_clone, worker, request_id, start, socket, event_rx).await;
    })
}

pub(super) async fn proxy_files(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<RemoteAddr>,
    Extension(compression): Extension<HttpRequestCompressionContext>,
    method: Method,
    uri: axum::http::Uri,
    headers: HeaderMap,
    body: Body,
) -> Response {
    if method == Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    proxy_request(
        state,
        peer.0.ip(),
        headers,
        compression,
        method,
        uri.path(),
        body,
    )
    .await
}

struct ProxyRequestOptions<'a> {
    state: AppState,
    peer_ip: IpAddr,
    headers: HeaderMap,
    compression: HttpRequestCompressionContext,
    method: Method,
    path: &'a str,
    body: Body,
    anthropic_format: bool,
}

async fn proxy_request(
    state: AppState,
    peer_ip: IpAddr,
    headers: HeaderMap,
    compression: HttpRequestCompressionContext,
    method: Method,
    path: &str,
    body: Body,
) -> Response {
    proxy_request_with_options(ProxyRequestOptions {
        state,
        peer_ip,
        headers,
        compression,
        method,
        path,
        body,
        anthropic_format: false,
    })
    .await
}

async fn proxy_request_with_options(options: ProxyRequestOptions<'_>) -> Response {
    let ProxyRequestOptions {
        state,
        peer_ip,
        headers,
        compression,
        method,
        path,
        body,
        anthropic_format,
    } = options;
    if let Err(err) =
        enforce_public_ip_policy_for(&state, peer_ip, &headers, anthropic_format).await
    {
        return err.into_response();
    }
    let route = match if anthropic_format {
        authorize_anthropic_client(&state, &headers).await
    } else {
        authorize_client(&state, &headers).await
    } {
        Ok(route) => route,
        Err(err) => return err.into_response(),
    };
    if route.is_none() && (path == "/v1/files" || path.starts_with("/v1/files/")) {
        return ApiError::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Files requires a managed client key",
        )
        .into_response();
    }

    let request_id = Uuid::new_v4().to_string();
    let selection = match choose_worker(&state).await {
        Some(selection) => selection,
        None => return drain_body_then(body, no_worker_response(anthropic_format)).await,
    };

    let upload = path == "/v1/files" && method == Method::POST;
    let (start_tx, mut start_rx) = oneshot::channel();
    let mut capacity = state.config.response_stream_buffer;
    if upload {
        capacity = capacity
            .max(crate::bridge_wire::FILE_WINDOW / crate::bridge_wire::FILE_CREDIT_BATCH + 1);
    }
    let (chunk_tx, mut chunk_rx) = mpsc::channel(capacity);
    let (forward_tx, forward_rx) = mpsc::unbounded_channel();
    let chunk_tx_for_pump = chunk_tx.clone();

    state.inner.pending.lock().await.insert(
        request_id.clone(),
        PendingRequest {
            start_tx: Some(start_tx),
            chunk_tx,
            forward_tx,
            worker_id: selection.worker_id,
            worker: selection.sender.clone(),
            queued_bytes: 0,
            response_started: false,
        },
    );
    spawn_response_pump(
        state.clone(),
        request_id.clone(),
        selection.worker_id,
        selection.sender.clone(),
        forward_rx,
        chunk_tx_for_pump,
        Duration::from_millis(state.config.response_stream_backpressure_timeout_ms),
    );
    let worker = selection.sender;

    let route_user_id = route.as_ref().map(|route| route.user_id);
    let route_id = route.as_ref().map(|route| route.route_id.clone());
    let client_key_hash = route.as_ref().map(|route| route.key_hash.clone());
    let request_user_agent = headers
        .get(header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let bridge_method = if path == crate::upstream_adapter::IMAGES_BRIDGE_PATH {
        crate::upstream_adapter::IMAGES_BRIDGE_METHOD
    } else {
        method.as_str()
    };
    let bridge_request = BridgeRequestStart {
        request_id: request_id.clone(),
        method: bridge_method.to_string(),
        path: path.to_string(),
        headers: forwarded_ai_request_headers(&headers),
        request_deadline_unix_ms: request_deadline_unix_ms(&state.config),
        user_id: route_user_id,
        route_id,
        client_key_hash,
        request_user_agent,
        http_request_content_encoding: compression.content_encoding.clone(),
        http_request_compressed: compression.compressed,
        http_request_compressed_bytes: compression.compressed_bytes,
    };

    let mut cleanup = PendingCleanup::ai(state.clone(), request_id.clone());
    let early = tokio::select! {
        biased;
        response = &mut start_rx, if upload => Some(response),
        result = stream_request_body(&worker, bridge_request, compression, body, upload.then_some(&mut chunk_rx)) => {
            if let Err(err) = result {
                remove_pending(&state, &request_id).await;
                cleanup.disarm();
                return err.into_response();
            }
            None
        }
    };
    let timeout = Duration::from_secs(state.config.request_timeout_seconds);
    let response = match early {
        Some(response) => Ok(response),
        None => tokio::time::timeout(timeout, start_rx).await,
    };
    let start = match response {
        Ok(Ok(Ok(start))) => start,
        Ok(Ok(Err(err))) => {
            remove_pending(&state, &request_id).await;
            cleanup.disarm();
            return if anthropic_format {
                anthropic_error_response(
                    StatusCode::from_u16(err.status).unwrap_or(StatusCode::BAD_GATEWAY),
                    &err.code,
                    &err.message,
                )
            } else {
                bridge_error_response(err)
            };
        }
        Ok(Err(_)) => {
            remove_pending(&state, &request_id).await;
            cleanup.disarm();
            return if anthropic_format {
                anthropic_error_response(
                    StatusCode::BAD_GATEWAY,
                    "api_error",
                    "worker response channel closed",
                )
            } else {
                crate::auth::error_response(
                    StatusCode::BAD_GATEWAY,
                    "worker_response_closed",
                    "worker response channel closed",
                )
            };
        }
        Err(_) => {
            remove_pending(&state, &request_id).await;
            cleanup.disarm();
            return if anthropic_format {
                anthropic_error_response(
                    StatusCode::GATEWAY_TIMEOUT,
                    "api_error",
                    "timed out waiting for worker response",
                )
            } else {
                crate::auth::error_response(
                    StatusCode::GATEWAY_TIMEOUT,
                    "request_timeout",
                    "timed out waiting for worker response",
                )
            };
        }
    };

    let status = StatusCode::from_u16(start.status).unwrap_or(StatusCode::BAD_GATEWAY);
    let content_type = start.content_type.unwrap_or_else(|| {
        if method == Method::GET {
            "application/json".to_string()
        } else {
            "text/event-stream".to_string()
        }
    });
    let is_event_stream = content_type.contains("text/event-stream");
    // Issue #502 Task 4 (P3): compact SSE error events render through the
    // Responses error shape, not the Anthropic one.
    let is_responses_stream =
        (path == "/v1/responses" || path == "/v1/responses/compact") && is_event_stream;
    let is_chat_stream = path == "/v1/chat/completions" && is_event_stream;

    let stream_state = state.clone();
    let stream_request_id = request_id.clone();
    let stream_path = path.to_string();
    let stream_content_type = content_type.clone();
    let stream = async_stream::stream! {
        let mut cleanup = cleanup;
        let mut chunk_rx = chunk_rx;
        let mut diag = DownstreamStreamDiag::new(
            "ai",
            stream_request_id.clone(),
            stream_path,
            status.as_u16(),
            stream_content_type,
        );
        while let Some(item) = chunk_rx.recv().await {
            match item {
                Ok(chunk) => {
                    let data = chunk.data;
                    if upload && data.is_empty() {
                        continue;
                    }
                    release_response_bytes(&stream_state, &stream_request_id, data.len()).await;
                    diag.record_chunk(data.len());
                    yield Ok::<Bytes, std::io::Error>(Bytes::from(data));
                }
                Err(err) => {
                    let outward_code = if anthropic_format {
                        anthropic_outward_code(err.status, &err.code)
                    } else {
                        retryable_outward_code(err.status, &err.code)
                    };
                    let body = if is_event_stream {
                        if is_responses_stream {
                            responses_sse_error_event(outward_code, &err.message)
                        } else if is_chat_stream {
                            chat_sse_error_event(outward_code, &err.message)
                        } else if anthropic_format {
                            anthropic_sse_error_event(outward_code, &err.message)
                        } else {
                            sse_error_event(outward_code, &err.message)
                        }
                    } else if anthropic_format {
                        serde_json::to_vec(&serde_json::json!({
                            "type": "error",
                            "error": {
                                "type": outward_code,
                                "message": err.message,
                            },
                        }))
                        .expect("Anthropic error response should serialize")
                    } else {
                        serde_json::json!({
                            "error": {
                                "code": outward_code,
                                "message": err.message,
                            }
                        })
                        .to_string()
                        .into_bytes()
                    };
                    diag.mark_error("response_error", &err.code, &err.message);
                    diag.record_chunk(body.len());
                    yield Ok(Bytes::from(body));
                    break;
                }
            }
        }
        remove_pending(&stream_state, &stream_request_id).await;
        cleanup.disarm();
        diag.mark_completed();
        diag.finish();
    };

    let mut response = Response::new(Body::from_stream(stream));
    *response.status_mut() = status;
    if let Ok(value) = content_type.parse() {
        response.headers_mut().insert(header::CONTENT_TYPE, value);
    }
    for (name, value) in start.headers {
        if let (Ok(name), Ok(value)) = (
            header::HeaderName::try_from(name.as_str()),
            header::HeaderValue::from_str(&value),
        ) {
            response.headers_mut().append(name, value);
        }
    }
    response
}

/// Map an internal error code to the outward Anthropic error type.
///
/// By the time this runs in the streaming path, the HTTP response has already
/// been committed with `200 OK`. The Anthropic SDK and OpenCode's
/// `@ai-sdk/anthropic` decide retryability from `error.type`, not from the
/// HTTP status, so the SSE error envelope must carry the canonical retryable
/// type for any transport/upstream failure:
///
/// * `401 | 403` -> `authentication_error` (terminal, no retry).
/// * `429` -> `rate_limit_error` (terminal here; SDK handles its own retry).
/// * `500..=599` -> `overloaded_error`. This is the only Anthropic error
///   class the SDK marks retryable, and is what causes OpenCode's
///   `SessionRetry` to fire after an unexpected EOF mid-stream. The internal
///   worker code (e.g. `upstream_stream_error`, `502`, `503`, `504`, `529`)
///   is preserved for diagnostics; status takes priority over the code so
///   that genuinely committed-stream 5xx are never mislabelled as a
///   client error.
/// * For other statuses, well-known Anthropic codes pass through unchanged;
///   anything unknown collapses to `invalid_request_error` so that
///   non-retryable client errors stay non-retryable.
fn anthropic_outward_code(status: u16, code: &str) -> &str {
    match status {
        401 | 403 => "authentication_error",
        429 => "rate_limit_error",
        // Committed-stream 5xx must surface as `overloaded_error`; mapping
        // to `api_error` here would be terminally non-retryable for the
        // Anthropic SDK even though the failure is upstream-side and
        // retryable in spirit.
        500..=599 => "overloaded_error",
        _ if matches!(
            code,
            "invalid_request_error"
                | "authentication_error"
                | "permission_error"
                | "not_found_error"
                | "request_too_large"
                | "rate_limit_error"
                | "billing_error"
                | "overloaded_error"
                | "api_error"
        ) =>
        {
            code
        }
        _ => "invalid_request_error",
    }
}

type UploadCredits = mpsc::Receiver<
    Result<super::super::state::QueuedResponseChunk, crate::protocol::ResponseError>,
>;

pub(crate) async fn stream_request_body(
    worker: &WorkerSender,
    start: BridgeRequestStart,
    compression: HttpRequestCompressionContext,
    body: Body,
    mut credits: Option<&mut UploadCredits>,
) -> Result<(), ApiError> {
    let mut window = crate::bridge_wire::FILE_WINDOW;
    let files = start.path == "/v1/files" || start.path.starts_with("/v1/files/");
    let body_limit = if files {
        Some(if start.method == "POST" {
            crate::bridge_wire::FILE_BODY_LIMIT
        } else {
            0
        })
    } else {
        crate::audio_transcriptions::is_path(&start.path)
            .then_some(crate::bridge_wire::PUBLIC_API_BODY_LIMIT_BYTES)
    };
    let mut stream = body.into_data_stream();
    let request_id = start.request_id.clone();
    let mut started = false;
    let mut decompressed_bytes = 0i64;
    while let Some(next) = stream.next().await {
        let chunk = match next {
            Ok(chunk) => chunk,
            Err(err) => {
                if started && !files {
                    let _ = send_request_end(
                        worker,
                        &request_id,
                        compression.final_stats(decompressed_bytes),
                    )
                    .await;
                }
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "request_body_read_failed",
                    format!("failed to read request body: {err}"),
                ));
            }
        };
        if !started {
            send_request_start(worker, start.clone()).await?;
            started = true;
        }
        decompressed_bytes =
            decompressed_bytes.saturating_add(i64::try_from(chunk.len()).unwrap_or(i64::MAX));
        if body_limit
            .is_some_and(|limit| decompressed_bytes > i64::try_from(limit).unwrap_or(i64::MAX))
        {
            if started {
                let _ = worker.try_send(BridgeMessage::RequestCancel(BridgeRequestCancel {
                    request_id: request_id.clone(),
                    reason: "request_too_large".to_string(),
                    response_started: false,
                }));
            }
            return Err(ApiError::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "request_too_large",
                if files {
                    "request body exceeds the Files limit"
                } else {
                    "request body exceeds the transcription limit"
                },
            ));
        }
        if files {
            for data in chunk.chunks(crate::bridge_wire::FILE_CHUNK) {
                if window == 0 {
                    let receiver = credits.as_deref_mut().ok_or_else(|| {
                        ApiError::new(
                            StatusCode::BAD_GATEWAY,
                            "upload_failed",
                            "missing upload credit channel",
                        )
                    })?;
                    match tokio::time::timeout(
                        crate::bridge_wire::FILE_PROGRESS_TIMEOUT,
                        receiver.recv(),
                    )
                    .await
                    {
                        Ok(Some(Ok(credit))) if credit.data.is_empty() => {
                            window = crate::bridge_wire::FILE_CREDIT_BATCH
                        }
                        Err(_) => {
                            return Err(ApiError::new(
                                StatusCode::GATEWAY_TIMEOUT,
                                "upload_timeout",
                                "worker stopped consuming upload",
                            ));
                        }
                        _ => {
                            return Err(ApiError::new(
                                StatusCode::BAD_GATEWAY,
                                "upload_failed",
                                "upload credit channel closed",
                            ));
                        }
                    }
                }
                window -= 1;
                worker
                    .send(BridgeMessage::RequestChunk(BridgeRequestChunk {
                        request_id: request_id.clone(),
                        data: data.to_vec(),
                    }))
                    .await
                    .map_err(|_| {
                        ApiError::new(
                            StatusCode::SERVICE_UNAVAILABLE,
                            "worker_disconnected",
                            "worker disconnected during upload",
                        )
                    })?;
            }
            continue;
        }
        if worker
            .send(BridgeMessage::RequestChunk(BridgeRequestChunk {
                request_id: request_id.clone(),
                data: chunk.to_vec(),
            }))
            .await
            .is_err()
        {
            return Err(ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "worker_disconnected",
                "worker disconnected while streaming request body",
            ));
        }
    }
    if !started {
        send_request_start(worker, start).await?;
    }
    send_request_end(
        worker,
        &request_id,
        compression.final_stats(decompressed_bytes),
    )
    .await?;
    Ok(())
}

async fn send_request_start(
    worker: &WorkerSender,
    start: BridgeRequestStart,
) -> Result<(), ApiError> {
    if worker
        .send(BridgeMessage::RequestStart(start))
        .await
        .is_err()
    {
        return Err(ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "worker_disconnected",
            "worker disconnected before request was sent",
        ));
    }
    Ok(())
}

async fn send_request_end(
    worker: &WorkerSender,
    request_id: &str,
    stats: HttpRequestTransferStats,
) -> Result<(), ApiError> {
    if worker
        .send(BridgeMessage::RequestEnd(BridgeRequestEnd {
            request_id: request_id.to_string(),
            http_request_compressed_bytes: stats.compressed_bytes,
            http_request_decompressed_bytes: stats.decompressed_bytes,
            http_request_compression_ratio: stats.compression_ratio,
        }))
        .await
        .is_err()
    {
        return Err(ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "worker_disconnected",
            "worker disconnected before request finished",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        protocol::{BridgeMessage, ResponseChunk, ResponseError, ResponseStart},
        relay::{
            request_compression::HttpRequestCompressionContext,
            response_forward::{
                handle_response_chunk, handle_response_end, handle_response_error,
                handle_response_start,
            },
            state::test_state,
        },
    };
    use axum::{
        body::{Body, to_bytes},
        http::{HeaderMap, Method, StatusCode, header},
    };
    use tokio::sync::mpsc;

    #[tokio::test]
    async fn streaming_ai_error_body_stays_sse_framed() {
        let mut state = test_state();
        state.config.client_token = "test-token".to_string();

        let (worker_tx, mut worker_rx) = mpsc::channel(8);
        state.inner.workers.lock().await.insert(1, worker_tx);

        let state_for_worker = state.clone();
        tokio::spawn(async move {
            let mut request_id = None;
            while let Some(message) = worker_rx.recv().await {
                match message {
                    BridgeMessage::RequestStart(start) => request_id = Some(start.request_id),
                    BridgeMessage::RequestEnd(end) => {
                        let request_id = request_id.unwrap_or(end.request_id);
                        handle_response_start(
                            &state_for_worker,
                            ResponseStart {
                                request_id: request_id.clone(),
                                status: StatusCode::OK.as_u16(),
                                content_type: Some("text/event-stream".to_string()),
                                headers: Vec::new(),
                            },
                        )
                        .await;
                        handle_response_chunk(
                            &state_for_worker,
                            ResponseChunk {
                                request_id: request_id.clone(),
                                data: b"data: {\"type\":\"response.created\"}\n\n".to_vec(),
                            },
                        )
                        .await;
                        handle_response_error(
                            &state_for_worker,
                            ResponseError {
                                request_id,
                                status: StatusCode::BAD_GATEWAY.as_u16(),
                                code: "upstream_stream_error".to_string(),
                                message: "stream broke".to_string(),
                            },
                        )
                        .await;
                        break;
                    }
                    _ => {}
                }
            }
        });

        let mut headers = HeaderMap::new();
        headers.insert(header::AUTHORIZATION, "Bearer test-token".parse().unwrap());

        let response = proxy_request(
            state,
            "127.0.0.1".parse().unwrap(),
            headers,
            HttpRequestCompressionContext::default(),
            Method::POST,
            "/v1/responses",
            Body::empty(),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "text/event-stream"
        );

        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let text = String::from_utf8_lossy(&body);
        assert_eq!(
            text,
            "data: {\"type\":\"response.created\"}\n\nevent: error\ndata: {\"code\":\"server_error\",\"message\":\"stream broke\",\"param\":null,\"sequence_number\":0,\"type\":\"error\"}\n\n"
        );
        let error_json = text
            .split("event: error\ndata: ")
            .nth(1)
            .and_then(|value| value.split_once("\n\n"))
            .map(|(value, _)| value)
            .expect("Responses error event");
        let error_event: async_openai::types::responses::ResponseStreamEvent =
            serde_json::from_str(error_json).expect("standard Responses error event");
        assert!(matches!(
            error_event,
            async_openai::types::responses::ResponseStreamEvent::ResponseError(_)
        ));
    }

    #[tokio::test]
    async fn chat_stream_error_body_uses_ai_sdk_error_envelope() {
        let mut state = test_state();
        state.config.client_token = "test-token".to_string();

        let (worker_tx, mut worker_rx) = mpsc::channel(8);
        state.inner.workers.lock().await.insert(1, worker_tx);

        let state_for_worker = state.clone();
        tokio::spawn(async move {
            let mut request_id = None;
            while let Some(message) = worker_rx.recv().await {
                match message {
                    BridgeMessage::RequestStart(start) => request_id = Some(start.request_id),
                    BridgeMessage::RequestEnd(end) => {
                        let request_id = request_id.unwrap_or(end.request_id);
                        handle_response_start(
                            &state_for_worker,
                            ResponseStart {
                                request_id: request_id.clone(),
                                status: StatusCode::OK.as_u16(),
                                content_type: Some("text/event-stream".to_string()),
                                headers: Vec::new(),
                            },
                        )
                        .await;
                        handle_response_chunk(
                            &state_for_worker,
                            ResponseChunk {
                                request_id: request_id.clone(),
                                data:
                                    b"data: {\"choices\":[{\"delta\":{\"content\":\"part\"}}]}\n\n"
                                        .to_vec(),
                            },
                        )
                        .await;
                        handle_response_error(
                            &state_for_worker,
                            ResponseError {
                                request_id,
                                status: StatusCode::BAD_GATEWAY.as_u16(),
                                code: "upstream_stream_error".to_string(),
                                message: "stream broke".to_string(),
                            },
                        )
                        .await;
                        break;
                    }
                    _ => {}
                }
            }
        });

        let mut headers = HeaderMap::new();
        headers.insert(header::AUTHORIZATION, "Bearer test-token".parse().unwrap());

        let response = proxy_request(
            state,
            "127.0.0.1".parse().unwrap(),
            headers,
            HttpRequestCompressionContext::default(),
            Method::POST,
            "/v1/chat/completions",
            Body::empty(),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let text = String::from_utf8_lossy(&body);
        assert_eq!(
            text,
            "data: {\"choices\":[{\"delta\":{\"content\":\"part\"}}]}\n\ndata: {\"error\":{\"code\":\"server_error\",\"message\":\"stream broke\",\"param\":null,\"type\":\"server_error\"}}\n\n"
        );
        let error_json = text
            .split("data: ")
            .nth(2)
            .and_then(|value| value.strip_suffix("\n\n"))
            .expect("Chat error event");
        let error_event: serde_json::Value =
            serde_json::from_str(error_json).expect("Chat error event JSON");
        assert_eq!(error_event["error"]["type"], "server_error");
        assert_eq!(error_event["error"]["code"], "server_error");
        assert_eq!(error_event["error"]["message"], "stream broke");
    }

    #[tokio::test]
    async fn non_server_error_code_is_preserved() {
        let mut state = test_state();
        state.config.client_token = "test-token".to_string();

        let (worker_tx, mut worker_rx) = mpsc::channel(8);
        state.inner.workers.lock().await.insert(1, worker_tx);

        let state_for_worker = state.clone();
        tokio::spawn(async move {
            let mut request_id = None;
            while let Some(message) = worker_rx.recv().await {
                match message {
                    BridgeMessage::RequestStart(start) => request_id = Some(start.request_id),
                    BridgeMessage::RequestEnd(end) => {
                        let request_id = request_id.unwrap_or(end.request_id);
                        handle_response_start(
                            &state_for_worker,
                            ResponseStart {
                                request_id: request_id.clone(),
                                status: StatusCode::OK.as_u16(),
                                content_type: Some("text/event-stream".to_string()),
                                headers: Vec::new(),
                            },
                        )
                        .await;
                        handle_response_error(
                            &state_for_worker,
                            ResponseError {
                                request_id,
                                status: StatusCode::BAD_REQUEST.as_u16(),
                                code: "invalid_request".to_string(),
                                message: "stream broke".to_string(),
                            },
                        )
                        .await;
                        break;
                    }
                    _ => {}
                }
            }
        });

        let mut headers = HeaderMap::new();
        headers.insert(header::AUTHORIZATION, "Bearer test-token".parse().unwrap());

        let response = proxy_request(
            state,
            "127.0.0.1".parse().unwrap(),
            headers,
            HttpRequestCompressionContext::default(),
            Method::POST,
            "/v1/chat/completions",
            Body::empty(),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let text = String::from_utf8_lossy(&body);
        assert_eq!(
            text,
            "data: {\"error\":{\"code\":\"invalid_request\",\"message\":\"stream broke\",\"param\":null,\"type\":\"invalid_request\"}}\n\n"
        );
    }

    #[tokio::test]
    async fn streaming_ai_proxy_drains_buffered_chunks_before_channel_close() {
        let mut state = test_state();
        state.config.client_token = "test-token".to_string();

        let (worker_tx, mut worker_rx) = mpsc::channel(8);
        state.inner.workers.lock().await.insert(1, worker_tx);

        let state_for_worker = state.clone();
        tokio::spawn(async move {
            let mut request_id = None;
            while let Some(message) = worker_rx.recv().await {
                match message {
                    BridgeMessage::RequestStart(start) => request_id = Some(start.request_id),
                    BridgeMessage::RequestEnd(end) => {
                        let request_id = request_id.unwrap_or(end.request_id);
                        handle_response_start(
                            &state_for_worker,
                            ResponseStart {
                                request_id: request_id.clone(),
                                status: StatusCode::OK.as_u16(),
                                content_type: Some("text/event-stream".to_string()),
                                headers: Vec::new(),
                            },
                        )
                        .await;
                        for chunk in [
                            b"event: response.created\ndata: {\"type\":\"response.created\"}\n\n".to_vec(),
                            b"event: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":0}\n\n".to_vec(),
                            b"event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"item_id\":\"msg_1\",\"output_index\":0,\"content_index\":0,\"delta\":\"feat\"}\n\n".to_vec(),
                            b"event: response.completed\ndata: {\"type\":\"response.completed\"}\n\n".to_vec(),
                        ] {
                            handle_response_chunk(
                                &state_for_worker,
                                ResponseChunk {
                                    request_id: request_id.clone(),
                                    data: chunk,
                                },
                            )
                            .await;
                        }
                        handle_response_end(
                            &state_for_worker,
                            crate::protocol::ResponseEnd { request_id },
                        )
                        .await;
                        break;
                    }
                    _ => {}
                }
            }
        });

        let mut headers = HeaderMap::new();
        headers.insert(header::AUTHORIZATION, "Bearer test-token".parse().unwrap());

        let response = proxy_request(
            state,
            "127.0.0.1".parse().unwrap(),
            headers,
            HttpRequestCompressionContext::default(),
            Method::POST,
            "/v1/responses",
            Body::empty(),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let text = String::from_utf8_lossy(&body);
        assert_eq!(
            text,
            concat!(
                "event: response.created\n",
                "data: {\"type\":\"response.created\"}\n\n",
                "event: response.output_item.added\n",
                "data: {\"type\":\"response.output_item.added\",\"output_index\":0}\n\n",
                "event: response.output_text.delta\n",
                "data: {\"type\":\"response.output_text.delta\",\"item_id\":\"msg_1\",\"output_index\":0,\"content_index\":0,\"delta\":\"feat\"}\n\n",
                "event: response.completed\n",
                "data: {\"type\":\"response.completed\"}\n\n"
            )
        );
    }

    #[tokio::test]
    async fn anthropic_messages_accepts_x_api_key_and_forwards_protocol_headers() {
        let mut state = test_state();
        state.config.client_token = "test-token".to_string();

        let (worker_tx, mut worker_rx) = mpsc::channel(8);
        state.inner.workers.lock().await.insert(1, worker_tx);
        let state_for_worker = state.clone();
        tokio::spawn(async move {
            let mut request_id = None;
            while let Some(message) = worker_rx.recv().await {
                match message {
                    BridgeMessage::RequestStart(start) => {
                        assert_eq!(start.path, "/v1/messages");
                        assert!(
                            start
                                .headers
                                .iter()
                                .any(|(name, value)| name == "anthropic-version"
                                    && value == "2024-10-22")
                        );
                        assert!(
                            start
                                .headers
                                .iter()
                                .any(|(name, value)| name == "anthropic-beta" && value == "tools")
                        );
                        assert!(!start.headers.iter().any(|(name, _)| name == "x-api-key"));
                        request_id = Some(start.request_id);
                    }
                    BridgeMessage::RequestEnd(end) => {
                        let request_id = request_id.unwrap_or(end.request_id);
                        handle_response_start(
                            &state_for_worker,
                            ResponseStart {
                                request_id: request_id.clone(),
                                status: StatusCode::OK.as_u16(),
                                content_type: Some("application/json".to_string()),
                                headers: vec![("request-id".to_string(), "msg_req_1".to_string())],
                            },
                        )
                        .await;
                        handle_response_chunk(
                            &state_for_worker,
                            ResponseChunk {
                                request_id: request_id.clone(),
                                data: br#"{"id":"msg_1","type":"message"}"#.to_vec(),
                            },
                        )
                        .await;
                        handle_response_end(
                            &state_for_worker,
                            crate::protocol::ResponseEnd { request_id },
                        )
                        .await;
                        break;
                    }
                    _ => {}
                }
            }
        });

        let mut headers = HeaderMap::new();
        headers.insert("x-api-key", "test-token".parse().unwrap());
        headers.insert("anthropic-version", "2024-10-22".parse().unwrap());
        headers.insert("anthropic-beta", "tools".parse().unwrap());
        let response = proxy_request_with_options(ProxyRequestOptions {
            state,
            peer_ip: "127.0.0.1".parse().unwrap(),
            headers,
            compression: HttpRequestCompressionContext::default(),
            method: Method::POST,
            path: "/v1/messages",
            body: Body::from(
                &br#"{"model":"claude-sonnet","max_tokens":32,"messages":[{"role":"user","content":"hi"}]}"#[..],
            ),
            anthropic_format: true,
        })
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers().get("request-id").unwrap(), "msg_req_1");
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert_eq!(body.as_ref(), &br#"{"id":"msg_1","type":"message"}"#[..]);
    }

    #[test]
    fn anthropic_outward_code_maps_any_5xx_to_overloaded_error() {
        // Committed-stream 5xx never carry an HTTP status code the SDK can
        // retry on, so the SSE error type must be the retryable
        // `overloaded_error` regardless of the internal code.
        assert_eq!(
            anthropic_outward_code(502, "upstream_stream_error"),
            "overloaded_error"
        );
        assert_eq!(
            anthropic_outward_code(500, "internal_error"),
            "overloaded_error"
        );
        assert_eq!(anthropic_outward_code(503, ""), "overloaded_error");
        assert_eq!(anthropic_outward_code(504, ""), "overloaded_error");
        assert_eq!(anthropic_outward_code(529, ""), "overloaded_error");
        // Pre-existing `overloaded_error` code path stays unchanged.
        assert_eq!(
            anthropic_outward_code(500, "overloaded_error"),
            "overloaded_error"
        );
        assert_eq!(
            anthropic_outward_code(502, "overloaded_error"),
            "overloaded_error"
        );
    }

    #[test]
    fn anthropic_outward_code_preserves_non_retryable_boundaries() {
        // Authentication and rate-limit clients stay non-retryable; they
        // must not be silently converted into a retryable 5xx.
        assert_eq!(anthropic_outward_code(401, ""), "authentication_error");
        assert_eq!(
            anthropic_outward_code(401, "upstream_stream_error"),
            "authentication_error"
        );
        assert_eq!(anthropic_outward_code(403, ""), "authentication_error");
        assert_eq!(anthropic_outward_code(429, ""), "rate_limit_error");

        // 4xx client errors with a known code keep that code; anything
        // unknown collapses to `invalid_request_error` rather than being
        // mislabelled as retryable.
        assert_eq!(
            anthropic_outward_code(400, "invalid_request_error"),
            "invalid_request_error"
        );
        assert_eq!(
            anthropic_outward_code(400, "unknown_code"),
            "invalid_request_error"
        );
        assert_eq!(
            anthropic_outward_code(404, "not_found_error"),
            "not_found_error"
        );
        assert_eq!(
            anthropic_outward_code(400, "permission_error"),
            "permission_error"
        );
    }

    #[tokio::test]
    async fn anthropic_messages_stream_5xx_envelope_uses_overloaded_error() {
        let mut state = test_state();
        state.config.client_token = "test-token".to_string();

        let (worker_tx, mut worker_rx) = mpsc::channel(8);
        state.inner.workers.lock().await.insert(1, worker_tx);

        let state_for_worker = state.clone();
        tokio::spawn(async move {
            let mut request_id = None;
            while let Some(message) = worker_rx.recv().await {
                match message {
                    BridgeMessage::RequestStart(start) => request_id = Some(start.request_id),
                    BridgeMessage::RequestEnd(end) => {
                        let request_id = request_id.unwrap_or(end.request_id);
                        handle_response_start(
                            &state_for_worker,
                            ResponseStart {
                                request_id: request_id.clone(),
                                status: StatusCode::OK.as_u16(),
                                content_type: Some("text/event-stream".to_string()),
                                headers: Vec::new(),
                            },
                        )
                        .await;
                        handle_response_chunk(
                            &state_for_worker,
                            ResponseChunk {
                                request_id: request_id.clone(),
                                data:
                                    b"event: message_start\ndata: {\"type\":\"message_start\"}\n\n"
                                        .to_vec(),
                            },
                        )
                        .await;
                        handle_response_error(
                            &state_for_worker,
                            ResponseError {
                                request_id,
                                status: StatusCode::BAD_GATEWAY.as_u16(),
                                code: "upstream_stream_error".to_string(),
                                message: "stream broke".to_string(),
                            },
                        )
                        .await;
                        break;
                    }
                    _ => {}
                }
            }
        });

        let mut headers = HeaderMap::new();
        headers.insert("x-api-key", "test-token".parse().unwrap());
        headers.insert("anthropic-version", "2024-10-22".parse().unwrap());

        let response = proxy_request_with_options(ProxyRequestOptions {
            state,
            peer_ip: "127.0.0.1".parse().unwrap(),
            headers,
            compression: HttpRequestCompressionContext::default(),
            method: Method::POST,
            path: "/v1/messages",
            body: Body::empty(),
            anthropic_format: true,
        })
        .await;

        // The stream stays HTTP 200 because output was already committed;
        // the Anthropic SDK will rely on `error.type` for retry classification.
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "text/event-stream"
        );

        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let text = String::from_utf8_lossy(&body);
        assert_eq!(
            text,
            concat!(
                "event: message_start\n",
                "data: {\"type\":\"message_start\"}\n\n",
                "event: error\n",
                "data: {\"error\":{\"message\":\"stream broke\",\"type\":\"overloaded_error\"},\"type\":\"error\"}\n\n",
            )
        );
        let error_payload = text
            .split("\n\n")
            .find(|part| part.starts_with("event: error"))
            .and_then(|part| part.strip_prefix("event: error\ndata: "))
            .expect("Anthropic SSE error event");
        let value: serde_json::Value = serde_json::from_str(error_payload)
            .expect("Anthropic SSE error event should be valid JSON");
        assert_eq!(value["type"], "error");
        assert_eq!(value["error"]["type"], "overloaded_error");
        assert_eq!(value["error"]["message"], "stream broke");
    }
}

#[derive(Debug, Clone)]
struct RealtimeAuthContext {
    user_id: Option<i64>,
    route_id: Option<String>,
    client_key_hash: Option<String>,
}

fn relay_secret_manager(state: &AppState) -> Result<RelaySecretManager, String> {
    let key = state.config.bridge_encryption_key.trim();
    if key.is_empty() {
        return Err(
            "relay bridge_encryption_key is required for Realtime client secrets".to_string(),
        );
    }
    RelaySecretManager::from_base64(key).map_err(|err| err.to_string())
}

async fn authorize_realtime_client(
    state: &AppState,
    headers: &HeaderMap,
    client_secret: Option<&str>,
) -> Result<RealtimeAuthContext, ApiError> {
    if let Some(client_secret) = client_secret {
        let manager = relay_secret_manager(state).map_err(|err| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "realtime_secret_unavailable",
                err,
            )
        })?;
        let claims = verify_relay_client_secret(&manager, client_secret).map_err(|err| {
            ApiError::new(
                StatusCode::UNAUTHORIZED,
                "invalid_realtime_client_secret",
                err.to_string(),
            )
        })?;
        return Ok(RealtimeAuthContext {
            user_id: claims.user_id,
            route_id: claims.route_id,
            client_key_hash: claims.client_key_hash,
        });
    }
    let route = authorize_client(state, headers).await?;
    Ok(RealtimeAuthContext {
        user_id: route.as_ref().map(|route| route.user_id),
        route_id: route.as_ref().map(|route| route.route_id.clone()),
        client_key_hash: route.as_ref().map(|route| route.key_hash.clone()),
    })
}

async fn handle_realtime_socket(
    state: AppState,
    worker: WorkerSender,
    request_id: String,
    start: RealtimeSessionStart,
    socket: axum::extract::ws::WebSocket,
    mut event_rx: mpsc::Receiver<
        Result<crate::relay::state::QueuedRealtimeEvent, crate::protocol::ResponseError>,
    >,
) {
    let mut cleanup = PendingCleanup::realtime(state.clone(), request_id.clone());
    if worker
        .send(BridgeMessage::RealtimeSessionStart(start))
        .await
        .is_err()
    {
        remove_realtime_pending(&state, &request_id).await;
        cleanup.disarm();
        return;
    }
    let (mut ws_tx, mut ws_rx) = socket.split();
    loop {
        tokio::select! {
            incoming = ws_rx.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        if let Err(err) = parse_client_event(&text) {
                            let _ = ws_tx.send(Message::Text(serde_json::json!({"type":"error","error":{"type":"invalid_request_error","code":"invalid_realtime_event","message":err.to_string(),"param":null,"event_id":null},"event_id":request_id}).to_string().into())).await;
                            break;
                        }
                        if worker.send(BridgeMessage::RealtimeClientEvent(RealtimeClientEventMessage { request_id: request_id.clone(), event_json: text.to_string() })).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Binary(_))) => {
                        let _ = ws_tx.send(Message::Text(serde_json::json!({"type":"error","error":{"type":"invalid_request_error","code":"binary_frames_not_supported","message":"binary realtime frames are not supported","param":null,"event_id":null},"event_id":request_id}).to_string().into())).await;
                        break;
                    }
                    Some(Ok(Message::Close(frame))) => {
                        let _ = worker.send(BridgeMessage::RealtimeSessionClose(RealtimeSessionClose {
                            request_id: request_id.clone(),
                            code: frame.as_ref().map(|frame| frame.code),
                            reason: frame.as_ref().map(|frame| frame.reason.to_string()),
                            response_started: true,
                        })).await;
                        break;
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        let _ = ws_tx.send(Message::Pong(payload)).await;
                    }
                    Some(Ok(Message::Pong(_))) => {}
                    Some(Err(_)) | None => break,
                }
            }
            outbound = event_rx.recv() => {
                match outbound {
                    Some(Ok(event)) => {
                        let event_json = event.event.event_json;
                        crate::relay::response_forward::release_realtime_event_bytes(
                            &state,
                            &request_id,
                            event_json.len(),
                        ).await;
                        if ws_tx.send(Message::Text(event_json.into())).await.is_err() {
                            break;
                        }
                    }
                    Some(Err(err)) => {
                        let _ = ws_tx.send(Message::Text(serde_json::json!({"type":"error","error":{"type":"server_error","code":err.code,"message":err.message,"param":null,"event_id":null},"event_id":request_id}).to_string().into())).await;
                        break;
                    }
                    None => break,
                }
            }
        }
    }
    remove_realtime_pending(&state, &request_id).await;
    cleanup.disarm();
}
