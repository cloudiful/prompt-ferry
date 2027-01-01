mod multipart;
mod policy;

use super::{
    super::{
        RequestExecutionContext,
        context::RuntimeServices,
        request_assembly::{BufferedBridgeRequest, RequestTransferStats},
    },
    request_routes::{RouteResolution, resolve_route},
    upstream::upstream_url_for_route,
};
use crate::{
    config::WorkerConfig,
    protocol::{BridgeMessage, BridgeRequestStart, ResponseError},
    replay_cache::{
        ReplayCache,
        files::{Binding, Destination, now},
    },
};
use http::{Method, StatusCode};
pub(super) use policy::{Policy, denied, platform};
use serde_json::Value;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

const MODEL: &str = "gpt-6.3-astra";
const BAD: StatusCode = StatusCode::BAD_REQUEST;
const LARGE: StatusCode = StatusCode::PAYLOAD_TOO_LARGE;
const GATEWAY: StatusCode = StatusCode::BAD_GATEWAY;
const MISSING: StatusCode = StatusCode::NOT_FOUND;
type Result<T> = std::result::Result<T, StatusCode>;

const _: () = assert!(crate::bridge_wire::FILE_WINDOW < super::super::REQUEST_STREAM_BUFFER);

struct Input {
    chunks: mpsc::Receiver<Vec<u8>>,
    end: oneshot::Receiver<RequestTransferStats>,
    credits: super::super::context::BridgeSender,
    request_id: String,
    consumed: usize,
}

impl Input {
    async fn recv(&mut self) -> Result<Option<Vec<u8>>> {
        let chunk = self.chunks.recv().await;
        if chunk.is_some() {
            self.consumed += 1;
            if self.consumed == crate::bridge_wire::FILE_CREDIT_BATCH {
                self.credits
                    .send(crate::bridge_wire::file_upload_credit(&self.request_id))
                    .await
                    .map_err(|_| GATEWAY)?;
                self.consumed = 0;
            }
        }
        Ok(chunk)
    }
}

fn store(services: &RuntimeServices) -> Option<&ReplayCache> {
    let cache = &services.admin_state()?.replay_cache;
    if !cache.session_available() || (!cache.enabled() && services.node_attribution().is_some()) {
        return None;
    }
    Some(cache)
}

pub(in crate::worker::runtime) async fn handle(
    start: BridgeRequestStart,
    chunks: mpsc::Receiver<Vec<u8>>,
    end: oneshot::Receiver<RequestTransferStats>,
    config: &WorkerConfig,
    services: &RuntimeServices,
    stall: &tokio::sync::Notify,
) {
    let id = start.request_id.clone();
    let input = Input {
        chunks,
        end,
        credits: services.out_tx.clone(),
        request_id: id.clone(),
        consumed: 0,
    };
    let result = tokio::select! {
        biased;
        _ = stall.notified() => Err(StatusCode::GATEWAY_TIMEOUT),
        _ = tokio::time::sleep(Duration::from_secs(3600)) => Err(StatusCode::GATEWAY_TIMEOUT),
        result = execute(start, input, config, services) => result,
    };
    match result {
        Ok(data) => {
            let _ = super::forward::non_stream::send_json_response(services, &id, 200, data).await;
        }
        Err(status) => {
            let _ = services
                .out_tx
                .send(BridgeMessage::ResponseError(ResponseError {
                    request_id: id,
                    status: status.as_u16(),
                    code: if status == LARGE {
                        "request_too_large"
                    } else if status.is_client_error() {
                        "invalid_request_error"
                    } else {
                        "file_service_unavailable"
                    }
                    .to_owned(),
                    message: "File request could not be completed".to_owned(),
                }))
                .await;
        }
    }
}

async fn read(response: reqwest::Response) -> Result<Value> {
    if !response.status().is_success() {
        return Err(if response.status().is_client_error() {
            response.status()
        } else {
            GATEWAY
        });
    }
    let body = super::forward::non_stream::read_response_limited(response, 64 * 1024)
        .await
        .map_err(|_| GATEWAY)?;
    serde_json::from_slice(&body).map_err(|_| GATEWAY)
}

async fn execute(
    start: BridgeRequestStart,
    mut input: Input,
    config: &WorkerConfig,
    services: &RuntimeServices,
) -> Result<Vec<u8>> {
    let cache = store(services).ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let caller = start.route_id.clone();
    let request = BufferedBridgeRequest::from_parts(
        start,
        format!(r#"{{"model":"{MODEL}"}}"#).into_bytes(),
        Default::default(),
    );
    let init = super::request_init::initialize_request(&request, services)
        .await
        .map_err(|_| GATEWAY)?;
    let owner = policy::owner(services, &request, &init.request_ctx, caller.as_deref())
        .await
        .ok_or(StatusCode::FORBIDDEN)?;
    let mut policy = Policy::default();
    policy.operation = true;
    let file_id = match (&init.method, request.path.as_str()) {
        (&Method::POST, "/v1/files") => None,
        (&Method::GET | &Method::DELETE, path) => {
            let id = path
                .strip_prefix("/v1/files/")
                .filter(|s| policy::safe_id(s))
                .ok_or(BAD)?;
            if input.chunks.recv().await.is_some() {
                return Err(BAD);
            }
            (&mut input.end).await.map_err(|_| BAD)?;
            policy.binding = Some(
                cache
                    .file_binding(&policy::cache_key(&owner, id))
                    .await
                    .map_err(|_| MISSING)?,
            );
            Some(id)
        }
        _ => return Err(BAD),
    };
    let RouteResolution::Ready {
        mut route,
        quota_probe: _probe,
        ..
    } = Box::pin(resolve_route(
        &request,
        config,
        services,
        &init.request_ctx,
        &policy,
    ))
    .await
    .map_err(|_| MISSING)?;
    super::request::resolve_auto_protocol(&mut route, "/v1/responses").map_err(|_| MISSING)?;
    if !policy.allows(&route) {
        return Err(MISSING);
    }
    let client = super::proxy::client_for_route_with_restrictions(&services.client, &route, true)
        .map_err(|_| GATEWAY)?;
    let url = upstream_url_for_route(&route, &request.path);
    let outgoing = client
        .request(init.method.clone(), &url)
        .bearer_auth(&route.api_key);
    let data = if let Some(id) = file_id {
        let deleting = init.method == Method::DELETE;
        let data = read(
            outgoing
                .timeout(Duration::from_secs(60))
                .send()
                .await
                .map_err(|_| GATEWAY)?,
        )
        .await?;
        if data["id"] != id || (deleting && data["deleted"] != true) {
            return Err(GATEWAY);
        }
        if deleting {
            cache
                .forget_file(&policy::cache_key(&owner, id))
                .await
                .map_err(|_| GATEWAY)?;
        }
        data
    } else {
        let boundary = uuid::Uuid::new_v4().simple().to_string();
        let (tx, mut rx) = mpsc::channel::<bytes::Bytes>(2);
        let body = reqwest::Body::wrap_stream(async_stream::stream! {
            while let Some(chunk) = rx.recv().await {
                yield Ok::<_, std::io::Error>(chunk);
            }
        });
        let upload = outgoing
            .header(
                http::header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(body);
        let (ttl, data) = tokio::try_join!(
            multipart::pump(input, &request.headers, &boundary, tx),
            async { read(upload.send().await.map_err(|_| GATEWAY)?).await }
        )?;
        let id = data["id"]
            .as_str()
            .filter(|id| policy::safe_id(id))
            .ok_or(GATEWAY)?;
        let expires_at = data["expires_at"].as_i64().unwrap_or_default();
        let valid = data["purpose"] == "user_data"
            && data["created_at"].as_i64().is_some_and(|created| {
                expires_at <= created.saturating_add(ttl) && expires_at > now()
            });
        if !valid
            || cache
                .bind_file(
                    &policy::cache_key(&owner, id),
                    Binding {
                        destination: policy::destination(&route),
                        expires_at,
                    },
                )
                .await
                .is_err()
        {
            let _ = client
                .delete(format!("{url}/{id}"))
                .bearer_auth(&route.api_key)
                .timeout(Duration::from_secs(10))
                .send()
                .await;
            return Err(GATEWAY);
        }
        data
    };
    serde_json::to_vec(&data).map_err(|_| GATEWAY)
}
