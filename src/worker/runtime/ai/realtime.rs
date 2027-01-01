use std::time::Duration;

use anyhow::{Context, anyhow};
use axum::http::StatusCode;
use futures::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{Message, client::IntoClientRequest, protocol::WebSocketConfig},
};
use tracing::info;

use crate::{
    config::{NativeApi, WorkerConfig},
    protocol::{
        BridgeMessage, RealtimeServerEventMessage, RealtimeSessionClose, RealtimeSessionStart,
        ResponseError,
    },
    realtime::{event_json, parse_client_event, parse_server_event},
    upstream_error::{UpstreamFailureCause, classify_upstream_failure},
    worker::runtime::{RealtimeInboundMessage, context::RuntimeServices},
};

use super::{
    quota_feedback::{AttemptFeedbackFactory, parse_retry_after, schedule_quota_refresh},
    request_init::InitializedRequest,
    request_routes::resolve_route,
};

pub(in crate::worker::runtime) async fn start_realtime_session(
    request: RealtimeSessionStart,
    mut inbound_rx: mpsc::Receiver<RealtimeInboundMessage>,
    config: &WorkerConfig,
    services: &RuntimeServices,
) {
    if let Err(err) = Box::pin(run_realtime_session(
        &request,
        &mut inbound_rx,
        config,
        services,
    ))
    .await
    {
        let quota_unavailable = err
            .downcast_ref::<super::super::routing::QuotaUnavailableError>()
            .is_some();
        let message = err.to_string();
        let (code, message) = message
            .strip_prefix("unsupported_auto_protocol: ")
            .map(|message| ("unsupported_auto_protocol", message.to_string()))
            .unwrap_or(("realtime_error", message));
        let _ = services
            .out_tx
            .send(BridgeMessage::ResponseError(ResponseError {
                request_id: request.request_id.clone(),
                status: if quota_unavailable {
                    StatusCode::TOO_MANY_REQUESTS
                } else {
                    StatusCode::BAD_GATEWAY
                }
                .as_u16(),
                code: if quota_unavailable {
                    super::super::routing::QuotaUnavailableError::CODE
                } else {
                    code
                }
                .to_string(),
                message,
            }))
            .await;
    }
    services
        .runtime_state
        .pending_realtime_sessions
        .lock()
        .await
        .remove(&request.request_id);
}

async fn run_realtime_session(
    request: &RealtimeSessionStart,
    inbound_rx: &mut mpsc::Receiver<RealtimeInboundMessage>,
    config: &WorkerConfig,
    services: &RuntimeServices,
) -> anyhow::Result<()> {
    let state = services.admin_state().context("pricing unavailable")?;
    if crate::db::wallet::settlement::restricted_realtime_price(&state.pool, &request.model)
        .await
        .map_err(|_| anyhow!("missing model or pricing unavailable"))?
        .is_some()
    {
        return Err(anyhow!("Realtime is unavailable for paid models"));
    }
    let (route, quota_probe) = resolve_realtime_route(request, config, services).await?;
    let feedback_factory = AttemptFeedbackFactory::new(
        services.admin_state().map(|state| &state.token_plan_quota),
        &route,
        quota_probe,
    );
    let effective_model = route.upstream_model.as_deref().unwrap_or(&request.model);
    // P4 (issue #230): route the WebSocket URL through the runtime
    // helper so the GLM `/v1` strip applies; a GLM Realtime base
    // (`.../api/coding/paas/v4`) joins `/realtime`, not `/v1/realtime`.
    let upstream = format!(
        "{}?model={}",
        super::upstream::upstream_url_for_route_parts(
            &route.base_url,
            route.provider,
            route.native_api,
            NativeApi::Realtime.path(),
        )
        .replace("https://", "wss://")
        .replace("http://", "ws://"),
        urlencoding::encode(effective_model)
    );

    let mut ws_request = upstream
        .into_client_request()
        .context("failed to build Realtime websocket request")?;
    ws_request.headers_mut().insert(
        http::header::AUTHORIZATION,
        http::HeaderValue::from_str(&format!("Bearer {}", route.api_key))
            .context("invalid upstream api key header")?,
    );

    let ws_config = Some(
        WebSocketConfig::default()
            .max_message_size(Some(crate::bridge_wire::BRIDGE_WS_MAX_MESSAGE_BYTES))
            .max_frame_size(Some(crate::bridge_wire::BRIDGE_WS_MAX_FRAME_BYTES)),
    );
    route.ensure_credential_available(services).await?;
    let attempt_feedback = feedback_factory.begin_attempt();
    let (upstream_socket, _) = settle_handshake(
        connect_async_with_config(ws_request, ws_config, false).await,
        &attempt_feedback,
        services,
        &route,
    )?;
    info!(request_id = %request.request_id, endpoint_id = %route.route_id, model = %effective_model, requested_model = %request.model, "connected upstream Realtime websocket");

    let (mut upstream_tx, mut upstream_rx) = upstream_socket.split();

    loop {
        tokio::select! {
            inbound = inbound_rx.recv() => {
                match inbound {
                    Some(RealtimeInboundMessage::Event(event_json_text)) => {
                        reject_unsupported_client_event(&event_json_text,&request.model)?;
                        if super::files::platform(&route) && !super::files::Policy::realtime_allowed(&event_json_text){return Err(anyhow!("unsupported realtime file reference"));}
                        let parsed = parse_client_event(&event_json_text)?;
                        let serialized = event_json(&parsed)?;
                        upstream_tx.send(Message::Text(serialized.into())).await.context("failed to send client Realtime event upstream")?;
                    }
                    Some(RealtimeInboundMessage::Close { code, reason }) => {
                        let close_reason = reason.clone().unwrap_or_default();
                        upstream_tx.send(Message::Close(Some(tokio_tungstenite::tungstenite::protocol::CloseFrame {
                            code: code.map(tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode::from).unwrap_or(tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode::Normal),
                            reason: close_reason.into(),
                        }))).await.ok();
                        let _ = services.out_tx.send(BridgeMessage::RealtimeSessionClose(RealtimeSessionClose {
                            request_id: request.request_id.clone(),
                            code,
                            reason,
                            response_started: false,
                        })).await;
                        break;
                    }
                    None => break,
                }
            }
            upstream = upstream_rx.next() => {
                match upstream {
                    Some(Ok(Message::Text(text))) => {
                        let parsed = parse_server_event(&text)?;
                        let serialized = event_json(&parsed)?;
                        let _ = services.out_tx.send(BridgeMessage::RealtimeServerEvent(RealtimeServerEventMessage {
                            request_id: request.request_id.clone(),
                            event_json: serialized,
                        })).await;
                    }
                    Some(Ok(Message::Binary(_))) => {
                        return Err(anyhow!("upstream returned unsupported binary Realtime frame"));
                    }
                    Some(Ok(Message::Close(frame))) => {
                        let _ = services.out_tx.send(BridgeMessage::RealtimeSessionClose(RealtimeSessionClose {
                            request_id: request.request_id.clone(),
                            code: frame.as_ref().map(|frame| u16::from(frame.code)),
                            reason: frame.map(|frame| frame.reason.to_string()),
                            response_started: true,
                        })).await;
                        break;
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        upstream_tx.send(Message::Pong(payload)).await.ok();
                    }
                    Some(Ok(Message::Pong(_))) => {}
                    Some(Ok(Message::Frame(_))) => {}
                    Some(Err(err)) => return Err(err).context("failed to read upstream Realtime websocket"),
                    None => {
                        let _ = services.out_tx.send(BridgeMessage::RealtimeSessionClose(RealtimeSessionClose {
                            request_id: request.request_id.clone(),
                            code: None,
                            reason: Some("upstream websocket closed".to_string()),
                            response_started: true,
                        })).await;
                        break;
                    }
                }
            }
        }
    }

    tokio::time::sleep(Duration::from_millis(10)).await;
    Ok(())
}

fn settle_handshake<T>(
    result: Result<T, tokio_tungstenite::tungstenite::Error>,
    feedback: &super::quota_feedback::AttemptFeedback,
    services: &RuntimeServices,
    route: &crate::db::RouteConfig,
) -> anyhow::Result<T> {
    match result {
        Ok(response) => {
            feedback.completed_success();
            Ok(response)
        }
        Err(err) => {
            if let tokio_tungstenite::tungstenite::Error::Http(response) = &err
                && response.status() == StatusCode::TOO_MANY_REQUESTS
            {
                // The handshake rejection carries the same classification as a
                // normal response: retry-after is read before the body is
                // sampled, and an unreadable body stays a generic rate limit.
                let retry_after = parse_retry_after(response.headers());
                let body = response
                    .body()
                    .as_deref()
                    .map(String::from_utf8_lossy)
                    .unwrap_or_default();
                let cause =
                    classify_upstream_failure(StatusCode::TOO_MANY_REQUESTS.as_u16(), &body)
                        .unwrap_or(UpstreamFailureCause::RateLimited);
                feedback.record_failure(retry_after, cause);
                schedule_quota_refresh(services, route);
            } else {
                feedback.release_probe();
            }
            Err(err).context("failed to connect upstream Realtime websocket")
        }
    }
}

async fn resolve_realtime_route(
    request: &RealtimeSessionStart,
    config: &WorkerConfig,
    services: &RuntimeServices,
) -> anyhow::Result<(
    crate::db::RouteConfig,
    Option<crate::worker::runtime::routing::QuotaProbePermit>,
)> {
    let mut fake_request = crate::worker::runtime::request_assembly::BufferedBridgeRequest {
        request_id: request.request_id.clone(),
        method: "GET".to_string(),
        path: request.path.clone(),
        headers: Vec::new(),
        body: serde_json::to_vec(&serde_json::json!({"model": request.model})).unwrap_or_default(),
        user_id: request.user_id,
        client_key_hash: request.client_key_hash.clone(),
        request_user_agent: request.request_user_agent.clone(),
        http_request_content_encoding: None,
        http_request_compressed: false,
        http_request_compressed_bytes: None,
        http_request_decompressed_bytes: None,
        http_request_compression_ratio: None,
    };
    let InitializedRequest { request_ctx, .. } =
        super::request_init::initialize_request(&fake_request, services).await?;
    fake_request.user_id = request_ctx.user_id;
    let super::request_routes::RouteResolution::Ready {
        route, quota_probe, ..
    } = resolve_route(
        &fake_request,
        config,
        services,
        &request_ctx,
        &Default::default(),
    )
    .await?;
    let (mut route, quota_probe) = (*route, quota_probe);
    super::request::resolve_auto_protocol(&mut route, &request.path)
        .map_err(|err| anyhow!("{}: {}", err.code, err.message))?;
    let supports_realtime = route.native_api == NativeApi::Realtime && !route.has_oauth_token;
    if supports_realtime {
        super::super::routing::reserve_route(services, &fake_request, &route);
    }
    supports_realtime
        .then_some((route, quota_probe))
        .ok_or_else(|| {
            anyhow!(
                "selected endpoint does not support realtime for model {}",
                request.model
            )
        })
}

fn reject_unsupported_client_event(event_json_text: &str, model: &str) -> anyhow::Result<()> {
    let value: serde_json::Value =
        serde_json::from_str(event_json_text).context("failed to inspect Realtime client event")?;
    for path in ["/model", "/session/model", "/response/model"] {
        if value
            .pointer(path)
            .is_some_and(|v| v.as_str() != Some(model))
        {
            return Err(anyhow!("Realtime model cannot change during a session"));
        }
    }
    let event_type = value
        .get("type")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    if event_type.starts_with("input_audio_buffer.")
        || event_type.starts_with("output_audio_buffer.")
    {
        return Err(anyhow!(
            "Realtime audio events are not implemented in this relay"
        ));
    }
    Ok(())
}
