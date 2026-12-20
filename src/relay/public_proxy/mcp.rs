use crate::mcp::targeting::{downstream_challenge, downstream_origin, downstream_resource};
use crate::protocol::{BridgeMessage, McpRequestChunk, McpRequestEnd, McpRequestStart};
use axum::extract::OriginalUri;
use axum::http::Uri;

use super::super::{
    request_compression::{HttpRequestCompressionContext, HttpRequestTransferStats},
    response_forward::{
        PendingCleanup, bridge_error_response, choose_worker, release_mcp_response_bytes,
        remove_mcp_pending, send_mcp_request_cancel,
    },
    response_pump::spawn_mcp_response_pump,
    router::drain_body_then,
    state::{AppState, PendingMcpRequest, RemoteAddr, WorkerSender},
};
use super::{
    ApiError, DownstreamStreamDiag, authorize_client, enforce_public_ip_policy, header_value,
    no_worker_response, sse_error_event,
};
use axum::{
    body::Body,
    extract::{ConnectInfo, Extension, State},
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use bytes::Bytes;
use futures::StreamExt;
use std::{net::IpAddr, time::Duration};
use tokio::sync::{mpsc, oneshot};
use tracing::{info, warn};
use uuid::Uuid;

pub(super) async fn proxy_mcp_root(
    OriginalUri(uri): OriginalUri,
    State(state): State<AppState>,
    ConnectInfo(peer_addr): ConnectInfo<RemoteAddr>,
    Extension(compression): Extension<HttpRequestCompressionContext>,
    headers: HeaderMap,
    method: Method,
    body: Body,
) -> Response {
    proxy_mcp_request(
        uri,
        state,
        peer_addr.0.ip(),
        headers,
        compression,
        method,
        None,
        body,
    )
    .await
}

pub(super) async fn proxy_mcp_server(
    OriginalUri(uri): OriginalUri,
    State(state): State<AppState>,
    ConnectInfo(peer_addr): ConnectInfo<RemoteAddr>,
    axum::extract::Path(server): axum::extract::Path<String>,
    Extension(compression): Extension<HttpRequestCompressionContext>,
    headers: HeaderMap,
    method: Method,
    body: Body,
) -> Response {
    proxy_mcp_request(
        uri,
        state,
        peer_addr.0.ip(),
        headers,
        compression,
        method,
        Some(server),
        body,
    )
    .await
}

async fn proxy_mcp_request(
    uri: Uri,
    state: AppState,
    peer_ip: IpAddr,
    headers: HeaderMap,
    compression: HttpRequestCompressionContext,
    method: Method,
    server_name: Option<String>,
    body: Body,
) -> Response {
    let request_path = server_name
        .as_deref()
        .map(|server| format!("/mcp/{server}"))
        .unwrap_or_else(|| "/mcp".to_string());
    let accept = header_value(&headers, header::ACCEPT);
    let content_type = header_value(&headers, header::CONTENT_TYPE);
    let user_agent = header_value(&headers, header::USER_AGENT);
    let mcp_session_id = headers
        .get("mcp-session-id")
        .or_else(|| headers.get("MCP-Session-Id"))
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let mcp_protocol_version = headers
        .get("mcp-protocol-version")
        .or_else(|| headers.get("MCP-Protocol-Version"))
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);

    info!(
        category = "mcp_diag",
        peer_ip = %peer_ip,
        method = %method,
        path = %request_path,
        server_name = server_name.as_deref().unwrap_or("-"),
        accept = accept.as_deref().unwrap_or("-"),
        content_type = content_type.as_deref().unwrap_or("-"),
        has_session = mcp_session_id.is_some(),
        mcp_protocol_version = mcp_protocol_version.as_deref().unwrap_or("-"),
        user_agent = user_agent.as_deref().unwrap_or("-"),
        "mcp request received"
    );

    if let Err(err) = enforce_public_ip_policy(&state, peer_ip, &headers).await {
        return err.into_response();
    }
    let base = &state.config.mcp_oauth_redirect_base;
    let deny = || {
        let mut response = ApiError::new(
            StatusCode::UNAUTHORIZED,
            "invalid_token",
            "MCP authentication required",
        )
        .into_response();
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            axum::http::HeaderValue::from_static("no-store"),
        );
        if let Some(value) = downstream_challenge(base, uri.path(), server_name.as_deref())
            .and_then(|v| v.parse().ok())
        {
            response
                .headers_mut()
                .insert(header::WWW_AUTHENTICATE, value);
        }
        response
    };
    if headers.get_all(header::AUTHORIZATION).iter().count() != 1
        || headers.contains_key("x-api-key")
        || headers.get_all("mcp-session-id").iter().count() > 1
    {
        return deny();
    }
    let bearer = headers[header::AUTHORIZATION]
        .to_str()
        .ok()
        .and_then(|v| v.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
        .map(|(_, v)| v);
    let (route, downstream) = if let Some(token) = bearer.filter(|v| v.starts_with("pfmcp_")) {
        let Some(resource) = downstream_resource(base, uri.path(), server_name.as_deref()) else {
            return deny();
        };
        if !matches_origin(base, &uri, &headers)
            || !matches!(uri.query(), None | Some("codemode=false"))
            || token.len() != 49
            || !token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        {
            return deny();
        }
        (
            None,
            Some(crate::protocol::DownstreamAccess {
                token_hash: crate::keys::hash_client_key(token),
                resource,
            }),
        )
    } else {
        match authorize_client(&state, &headers).await {
            Ok(route) => (route, None),
            Err(err)
                if err.status() == StatusCode::UNAUTHORIZED
                    && downstream_origin(base).is_some() =>
            {
                return deny();
            }
            Err(err) => return err.into_response(),
        }
    };
    let selection = match choose_worker(&state).await {
        Some(selection) => selection,
        None => return drain_body_then(body, no_worker_response(false)).await,
    };
    let request_id = Uuid::new_v4().to_string();
    let (start_tx, start_rx) = oneshot::channel();
    let (chunk_tx, chunk_rx) = mpsc::channel(state.config.response_stream_buffer);
    let (forward_tx, forward_rx) = mpsc::unbounded_channel();
    let chunk_tx_for_pump = chunk_tx.clone();
    state.inner.pending_mcp.lock().await.insert(
        request_id.clone(),
        PendingMcpRequest {
            start_tx: Some(start_tx),
            chunk_tx,
            forward_tx,
            worker_id: selection.worker_id,
            worker: selection.sender.clone(),
            queued_bytes: 0,
            response_started: false,
        },
    );
    spawn_mcp_response_pump(
        state.clone(),
        request_id.clone(),
        selection.worker_id,
        selection.sender.clone(),
        forward_rx,
        chunk_tx_for_pump,
        Duration::from_millis(state.config.response_stream_backpressure_timeout_ms),
    );
    let worker_id = selection.worker_id;
    let worker = selection.sender;
    let request_headers = forwardable_mcp_headers(&headers);
    let client_key_hash = route.as_ref().map(|route| route.key_hash.clone());
    let start = McpRequestStart {
        downstream,
        request_id: request_id.clone(),
        server_name: server_name.clone(),
        method: method.to_string(),
        path: request_path.clone(),
        headers: request_headers,
        user_id: route.map(|route| route.user_id),
        client_key_hash,
        http_request_content_encoding: compression.content_encoding.clone(),
        http_request_compressed: compression.compressed,
        http_request_compressed_bytes: compression.compressed_bytes,
    };
    if let Err(err) = stream_mcp_body(&state, worker_id, &worker, start, compression, body).await {
        remove_mcp_pending(&state, &request_id).await;
        return err.into_response();
    }
    let timeout = Duration::from_secs(state.config.request_timeout_seconds);
    let mut cleanup = PendingCleanup::mcp(state.clone(), request_id.clone());
    let start = match tokio::time::timeout(timeout, start_rx).await {
        Ok(Ok(Ok(start))) => start,
        Ok(Ok(Err(err))) => {
            warn!(
                category = "mcp_bridge_diag",
                request_id = %request_id,
                worker_id = selection.worker_id,
                status = err.status,
                error_code = %err.code,
                "relay received an MCP response error before streaming"
            );
            remove_mcp_pending(&state, &request_id).await;
            cleanup.disarm();
            return bridge_error_response(err);
        }
        Ok(Err(_)) => {
            warn!(
                category = "mcp_bridge_diag",
                request_id = %request_id,
                worker_id = selection.worker_id,
                "MCP response start channel closed before a response was received"
            );
            remove_mcp_pending(&state, &request_id).await;
            cleanup.disarm();
            return crate::auth::error_response(
                StatusCode::BAD_GATEWAY,
                "mcp_response_closed",
                "worker MCP response channel closed",
            );
        }
        Err(_) => {
            warn!(
                category = "mcp_bridge_diag",
                request_id = %request_id,
                worker_id = selection.worker_id,
                timeout_seconds = timeout.as_secs(),
                "timed out waiting for MCP response start"
            );
            remove_mcp_pending(&state, &request_id).await;
            cleanup.disarm();
            return crate::auth::error_response(
                StatusCode::GATEWAY_TIMEOUT,
                "mcp_timeout",
                "timed out waiting for MCP response",
            );
        }
    };

    let status = StatusCode::from_u16(start.status).unwrap_or(StatusCode::BAD_GATEWAY);
    info!(
        category = "mcp_diag",
        peer_ip = %peer_ip,
        worker_id = selection.worker_id,
        method = %method,
        path = %request_path,
        server_name = server_name.as_deref().unwrap_or("-"),
        status = status.as_u16(),
        response_content_type = start.content_type.as_deref().unwrap_or("-"),
        "mcp response started"
    );
    let content_type = start.content_type.unwrap_or_else(|| {
        if method == Method::GET {
            "text/event-stream".to_string()
        } else {
            "application/json".to_string()
        }
    });
    let stream_state = state.clone();
    let stream_request_id = request_id.clone();
    let is_event_stream = content_type.contains("text/event-stream");
    let stream_path = request_path.clone();
    let stream_content_type = content_type.clone();
    let stream = async_stream::stream! {
        let mut cleanup = cleanup;
        let mut chunk_rx = chunk_rx;
        let mut diag = DownstreamStreamDiag::new(
            "mcp",
            stream_request_id.clone(),
            stream_path,
            status.as_u16(),
            stream_content_type,
        );
        let mut emitted_chunk = false;
        while let Some(item) = chunk_rx.recv().await {
            match item {
                Ok(chunk) => {
                    let data = chunk.data;
                    release_mcp_response_bytes(&stream_state, &stream_request_id, data.len()).await;
                    diag.record_chunk(data.len());
                    emitted_chunk = true;
                    yield Ok::<Bytes, std::io::Error>(Bytes::from(data));
                }
                Err(err) => {
                    if is_event_stream && emitted_chunk {
                        diag.mark_error("response_error", &err.code, &err.message);
                        break;
                    }
                    let body = if is_event_stream {
                        sse_error_event(&err.code, &err.message)
                    } else {
                        serde_json::json!({
                            "error": {
                                "code": err.code,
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
        remove_mcp_pending(&stream_state, &stream_request_id).await;
        cleanup.disarm();
        diag.mark_completed();
        diag.finish();
    };
    let mut out = Response::new(Body::from_stream(stream));
    *out.status_mut() = status;
    if let Ok(content_type) = content_type.parse() {
        out.headers_mut().insert(header::CONTENT_TYPE, content_type);
    }
    for (name, value) in start.headers {
        if let (Ok(name), Ok(value)) = (
            header::HeaderName::try_from(name.as_str()),
            header::HeaderValue::from_str(&value),
        ) {
            out.headers_mut().append(name, value);
        }
    }
    out
}

async fn stream_mcp_body(
    state: &AppState,
    worker_id: usize,
    worker: &WorkerSender,
    start: McpRequestStart,
    compression: HttpRequestCompressionContext,
    body: Body,
) -> Result<(), ApiError> {
    let mut stream = body.into_data_stream();
    let request_id = start.request_id.clone();
    let mut started = false;
    let mut decompressed_bytes = 0i64;
    while let Some(next) = stream.next().await {
        let chunk = match next {
            Ok(chunk) => chunk,
            Err(err) => {
                if started {
                    let _ = send_mcp_request_end(
                        worker,
                        &request_id,
                        compression.final_stats(decompressed_bytes),
                    )
                    .await;
                }
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    "request_body_read_failed",
                    format!("failed to read MCP request body: {err}"),
                ));
            }
        };
        let new_decompressed_bytes =
            decompressed_bytes.saturating_add(i64::try_from(chunk.len()).unwrap_or(i64::MAX));
        if new_decompressed_bytes > crate::mcp::MAX_MCP_REQUEST_BODY_BYTES as i64 {
            if started {
                send_mcp_request_cancel(
                    state,
                    worker_id,
                    worker,
                    &request_id,
                    "request_body_too_large",
                    false,
                );
            }
            return Err(ApiError::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "request_too_large",
                "request body exceeds the maximum allowed size",
            ));
        }
        decompressed_bytes = new_decompressed_bytes;
        if !started {
            send_mcp_request_start(worker, start.clone()).await?;
            started = true;
        }
        if worker
            .send(BridgeMessage::McpRequestChunk(McpRequestChunk {
                request_id: request_id.clone(),
                data: chunk.to_vec(),
            }))
            .await
            .is_err()
        {
            return Err(ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "worker_disconnected",
                "worker disconnected while streaming MCP request body",
            ));
        }
    }
    if !started {
        send_mcp_request_start(worker, start).await?;
    }
    send_mcp_request_end(
        worker,
        &request_id,
        compression.final_stats(decompressed_bytes),
    )
    .await?;
    Ok(())
}

/// Headers forwarded to the worker for MCP requests.
///
/// Authorization credentials, cookies, and hop-by-hop headers must never
/// reach the worker (or the usage/raw logs it produces). Everything else —
/// including `MCP-Protocol-Version`, `Mcp-Method`, `Mcp-Name`, `Mcp-Param-*`,
/// `Origin`, `User-Agent`, and `x-prompt-ferry-conversation-id` — passes
/// through unchanged.
fn forwardable_mcp_headers(headers: &HeaderMap) -> Vec<(String, String)> {
    headers
        .iter()
        .filter(|(name, _)| !crate::mcp::targeting::is_forward_blocked_mcp_header(name.as_str()))
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|value| (name.as_str().to_string(), value.to_string()))
        })
        .collect()
}

fn matches_origin(base: &str, uri: &Uri, headers: &HeaderMap) -> bool {
    let Some(authority) = downstream_origin(base).and_then(|s| s.strip_prefix("https://")) else {
        return false;
    };
    let hosts = headers.get_all(header::HOST);
    if hosts.iter().count() > 1 || uri.scheme_str().is_some_and(|s| s != "https") {
        return false;
    }
    let mut values = hosts
        .iter()
        .map(|h| h.to_str().unwrap_or_default())
        .chain(uri.authority().map(|a| a.as_str()))
        .peekable();
    let default_port = authority
        .parse::<axum::http::uri::Authority>()
        .is_ok_and(|a| a.port().is_none());
    values.peek().is_some()
        && values.all(|v| {
            v.eq_ignore_ascii_case(authority)
                || default_port
                    && v.strip_suffix(":443")
                        .is_some_and(|a| a.eq_ignore_ascii_case(authority))
        })
}

async fn send_mcp_request_start(
    worker: &WorkerSender,
    start: McpRequestStart,
) -> Result<(), ApiError> {
    if worker
        .send(BridgeMessage::McpRequestStart(start))
        .await
        .is_err()
    {
        return Err(ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "worker_disconnected",
            "worker disconnected before MCP request was sent",
        ));
    }
    Ok(())
}

async fn send_mcp_request_end(
    worker: &WorkerSender,
    request_id: &str,
    stats: HttpRequestTransferStats,
) -> Result<(), ApiError> {
    if worker
        .send(BridgeMessage::McpRequestEnd(McpRequestEnd {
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
            "worker disconnected before MCP request finished",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        protocol::{
            BridgeMessage, ClientRoute, McpResponseChunk, McpResponseEnd, McpResponseStart,
            ResponseError,
        },
        relay::{
            request_compression::HttpRequestCompressionContext,
            response_forward::{
                handle_mcp_response_end, handle_mcp_response_error, handle_mcp_response_start,
            },
            state::{test_state, test_state_with_authorizer},
        },
    };
    use axum::{
        body::{Body, to_bytes},
        http::{HeaderMap, Method, StatusCode, header},
    };
    use tokio::sync::mpsc;

    #[tokio::test]
    async fn streaming_mcp_error_body_stays_sse_framed() {
        let mut state = test_state();
        state.config.client_token = "test-token".to_string();

        let (worker_tx, mut worker_rx) = mpsc::channel(8);
        state.inner.workers.lock().await.insert(1, worker_tx);

        let state_for_worker = state.clone();
        tokio::spawn(async move {
            let mut request_id = None;
            while let Some(message) = worker_rx.recv().await {
                match message {
                    BridgeMessage::McpRequestStart(start) => request_id = Some(start.request_id),
                    BridgeMessage::McpRequestEnd(end) => {
                        let request_id = request_id.unwrap_or(end.request_id);
                        handle_mcp_response_start(
                            &state_for_worker,
                            McpResponseStart {
                                request_id: request_id.clone(),
                                status: StatusCode::OK.as_u16(),
                                content_type: Some("text/event-stream".to_string()),
                                headers: Vec::new(),
                            },
                        )
                        .await;
                        handle_mcp_response_error(
                            &state_for_worker,
                            ResponseError {
                                request_id,
                                status: StatusCode::BAD_GATEWAY.as_u16(),
                                code: "mcp_stream_error".to_string(),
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

        let response = proxy_mcp_request(
            "/mcp".parse().unwrap(),
            state,
            "127.0.0.1".parse().unwrap(),
            headers,
            HttpRequestCompressionContext::default(),
            Method::GET,
            None,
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
            "data: {\"error\":{\"code\":\"mcp_stream_error\",\"message\":\"stream broke\"}}\n\n"
        );
    }

    #[tokio::test]
    async fn streaming_mcp_error_is_suppressed_after_first_event() {
        let mut state = test_state();
        state.config.client_token = "test-token".to_string();

        let (worker_tx, mut worker_rx) = mpsc::channel(8);
        state.inner.workers.lock().await.insert(1, worker_tx);

        let state_for_worker = state.clone();
        tokio::spawn(async move {
            let mut request_id = None;
            while let Some(message) = worker_rx.recv().await {
                match message {
                    BridgeMessage::McpRequestStart(start) => request_id = Some(start.request_id),
                    BridgeMessage::McpRequestEnd(end) => {
                        let request_id = request_id.unwrap_or(end.request_id);
                        handle_mcp_response_start(
                            &state_for_worker,
                            McpResponseStart {
                                request_id: request_id.clone(),
                                status: StatusCode::OK.as_u16(),
                                content_type: Some("text/event-stream".to_string()),
                                headers: Vec::new(),
                            },
                        )
                        .await;
                        state_for_worker
                            .inner
                            .pending_mcp
                            .lock()
                            .await
                            .get(&request_id)
                            .expect("pending request");
                        crate::relay::response_forward::handle_mcp_response_chunk(
                            &state_for_worker,
                            McpResponseChunk {
                                request_id: request_id.clone(),
                                data: b"data: {\"jsonrpc\":\"2.0\",\"method\":\"first\"}\n\n"
                                    .to_vec(),
                            },
                        )
                        .await;
                        handle_mcp_response_error(
                            &state_for_worker,
                            ResponseError {
                                request_id,
                                status: StatusCode::BAD_GATEWAY.as_u16(),
                                code: "mcp_stream_error".to_string(),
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

        let response = proxy_mcp_request(
            "/mcp".parse().unwrap(),
            state,
            "127.0.0.1".parse().unwrap(),
            headers,
            HttpRequestCompressionContext::default(),
            Method::GET,
            None,
            Body::empty(),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let text = String::from_utf8_lossy(&body);
        assert_eq!(text, "data: {\"jsonrpc\":\"2.0\",\"method\":\"first\"}\n\n");
    }

    #[tokio::test]
    async fn oversized_mcp_request_body_is_rejected_with_413_and_cancelled() {
        let mut state = test_state();
        state.config.client_token = "test-token".to_string();

        let (worker_tx, mut worker_rx) = mpsc::channel(8);
        state.inner.workers.lock().await.insert(1, worker_tx);

        let worker = tokio::spawn(async move {
            let mut saw_cancel = false;
            while let Some(message) = worker_rx.recv().await {
                if matches!(message, BridgeMessage::McpRequestCancel(_)) {
                    saw_cancel = true;
                    break;
                }
            }
            saw_cancel
        });

        let mut headers = HeaderMap::new();
        headers.insert(header::AUTHORIZATION, "Bearer test-token".parse().unwrap());
        headers.insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
        let body = Body::from(vec![b'x'; crate::mcp::MAX_MCP_REQUEST_BODY_BYTES + 1]);
        let response = proxy_mcp_request(
            "/mcp".parse().unwrap(),
            state,
            "127.0.0.1".parse().unwrap(),
            headers,
            HttpRequestCompressionContext::default(),
            Method::POST,
            None,
            body,
        )
        .await;

        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
        assert!(
            worker.await.unwrap(),
            "the worker must be told to cancel the oversized request"
        );
    }

    #[tokio::test]
    async fn managed_mcp_route_forwards_its_key_hash_to_the_worker() {
        let mut state = test_state_with_authorizer().await;
        state.config.client_token = "test-token".to_string();

        let token = "pfy-managed-client-key";
        let key_hash = crate::keys::hash_client_key(token);
        state.inner.routes.lock().await.insert(
            key_hash.clone(),
            ClientRoute {
                key_hash: key_hash.clone(),
                key_prefix: token.chars().take(12).collect(),
                user_id: 7,
                route_id: "route-managed".to_string(),
            },
        );

        let (worker_tx, mut worker_rx) = mpsc::channel(8);
        state.inner.workers.lock().await.insert(1, worker_tx);

        let mut headers = HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            format!("Bearer {token}").parse().unwrap(),
        );
        headers.insert(header::CONTENT_TYPE, "application/json".parse().unwrap());

        let state_for_proxy = state.clone();
        let proxy = tokio::spawn(async move {
            proxy_mcp_request(
                "/mcp".parse().unwrap(),
                state_for_proxy,
                "127.0.0.1".parse().unwrap(),
                headers,
                HttpRequestCompressionContext::default(),
                Method::POST,
                None,
                Body::from(br#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#.to_vec()),
            )
            .await
        });

        let start = loop {
            match worker_rx.recv().await.expect("the worker stays connected") {
                BridgeMessage::McpRequestStart(start) => break start,
                _ => continue,
            }
        };
        assert_eq!(start.user_id, Some(7));
        assert_eq!(start.client_key_hash.as_deref(), Some(key_hash.as_str()));
        assert!(
            !start
                .headers
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("authorization")),
            "the authenticated credential must not reach the worker"
        );

        handle_mcp_response_start(
            &state,
            McpResponseStart {
                request_id: start.request_id.clone(),
                status: StatusCode::OK.as_u16(),
                content_type: Some("application/json".to_string()),
                headers: Vec::new(),
            },
        )
        .await;
        handle_mcp_response_end(
            &state,
            McpResponseEnd {
                request_id: start.request_id,
            },
        )
        .await;
        assert_eq!(proxy.await.unwrap().status(), StatusCode::OK);
    }
}
