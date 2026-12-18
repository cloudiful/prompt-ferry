use super::{
    context::{BridgeSender, RuntimeServices},
    request_assembly::BufferedBridgeRequest,
};
use crate::protocol::{BridgeMessage, ResponseChunk, ResponseEnd, ResponseError, ResponseStart};
use anyhow::Context;
use axum::{
    body::Body,
    http::{HeaderMap, Request, StatusCode, header},
};
use futures::StreamExt;
use tower::ServiceExt;

pub(super) async fn process_admin_request(
    request: BufferedBridgeRequest,
    services: &RuntimeServices,
) -> anyhow::Result<()> {
    let Some(mut state) = services.admin_state().cloned() else {
        return send_static_response(
            &services.out_tx,
            &request.request_id,
            StatusCode::NOT_FOUND,
            "text/plain; charset=utf-8",
            b"admin UI unavailable".to_vec(),
        )
        .await;
    };

    let mut builder = Request::builder()
        .method(request.method.as_str())
        .uri(request.path.as_str());
    if let Some(headers) = builder.headers_mut() {
        apply_request_headers(headers, &request.headers);
    }
    let (body, protection) = if crate::bridge::oauth::protected(&request.method, &request.path) {
        let key = state
            .relay_secret_manager
            .clone()
            .context("missing OAuth bridge key")?;
        let (id, plain) = crate::bridge::oauth::open(&key, &request.path, false, &request.body)
            .map_err(|_| anyhow::anyhow!("invalid OAuth request envelope"))?;
        (plain, Some((key, id)))
    } else {
        (request.body, None)
    };
    let mut admin_request = builder
        .body(Body::from(body))
        .context("failed to build admin proxy request")?;

    let headers = admin_request.headers_mut();
    if protection.is_some() {
        headers.remove(header::CONTENT_LENGTH);
    }
    if let Some(host) = headers.remove("x-pfy-host") {
        headers.insert(header::HOST, host);
    }
    state.native_tls = headers.remove("x-pfy-tls").is_some_and(|v| v == "1");
    if let Some(ip) = headers
        .remove("x-pfy-ip")
        .and_then(|v| v.to_str().ok()?.parse::<std::net::IpAddr>().ok())
    {
        admin_request
            .extensions_mut()
            .insert(axum::extract::ConnectInfo(crate::relay::RemoteAddr(
                (ip, 0).into(),
            )));
    }
    let response = crate::worker_admin::router(state)
        .oneshot(admin_request)
        .await
        .context("admin router failed")?;

    let response = if let Some((key, id)) = protection
        && response.status().is_success()
    {
        let (mut parts, body) = response.into_parts();
        parts.headers.remove(header::CONTENT_LENGTH);
        let bytes = axum::body::to_bytes(body, 32768).await?;
        let sealed = crate::bridge::oauth::seal(&key, &request.path, id, true, &bytes)?;
        axum::response::Response::from_parts(parts, Body::from(sealed))
    } else {
        response
    };
    stream_admin_response(&services.out_tx, &request.request_id, response).await
}

fn apply_request_headers(target: &mut HeaderMap, headers: &[(String, String)]) {
    for (name, value) in headers {
        if let (Ok(name), Ok(value)) = (
            header::HeaderName::try_from(name.as_str()),
            header::HeaderValue::from_str(value),
        ) {
            target.append(name, value);
        }
    }
}

async fn stream_admin_response(
    out_tx: &BridgeSender,
    request_id: &str,
    response: axum::response::Response,
) -> anyhow::Result<()> {
    let (parts, body) = response.into_parts();
    let content_type = parts
        .headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    out_tx
        .send(BridgeMessage::ResponseStart(ResponseStart {
            request_id: request_id.to_string(),
            status: parts.status.as_u16(),
            content_type,
            headers: bridge_response_headers(&parts.headers),
        }))
        .await
        .context("relay response channel closed")?;

    let mut stream = body.into_data_stream();
    while let Some(next) = stream.next().await {
        match next {
            Ok(chunk) => {
                out_tx
                    .send(BridgeMessage::ResponseChunk(ResponseChunk {
                        request_id: request_id.to_string(),
                        data: chunk.to_vec(),
                    }))
                    .await
                    .context("relay response channel closed")?;
            }
            Err(err) => {
                out_tx
                    .send(BridgeMessage::ResponseError(ResponseError {
                        request_id: request_id.to_string(),
                        status: StatusCode::BAD_GATEWAY.as_u16(),
                        code: "admin_response_read_failed".to_string(),
                        message: format!("failed to read admin response body: {err}"),
                    }))
                    .await
                    .context("relay response channel closed")?;
                return Ok(());
            }
        }
    }

    out_tx
        .send(BridgeMessage::ResponseEnd(ResponseEnd {
            request_id: request_id.to_string(),
        }))
        .await
        .context("relay response channel closed")?;
    Ok(())
}

fn bridge_response_headers(headers: &HeaderMap) -> Vec<(String, String)> {
    headers
        .iter()
        .filter_map(|(name, value)| {
            (!is_hop_by_hop_response_header(name)
                && *name != header::CONTENT_TYPE
                && *name != header::CONTENT_LENGTH)
                .then_some((name, value))
        })
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|value| (name.as_str().to_string(), value.to_string()))
        })
        .collect()
}

fn is_hop_by_hop_response_header(name: &header::HeaderName) -> bool {
    matches!(
        name.as_str(),
        "connection"
            | "keep-alive"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "proxy-connection"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
    )
}

async fn send_static_response(
    out_tx: &BridgeSender,
    request_id: &str,
    status: StatusCode,
    content_type: &str,
    body: Vec<u8>,
) -> anyhow::Result<()> {
    out_tx
        .send(BridgeMessage::ResponseStart(ResponseStart {
            request_id: request_id.to_string(),
            status: status.as_u16(),
            content_type: Some(content_type.to_string()),
            headers: Vec::new(),
        }))
        .await
        .context("relay response channel closed")?;
    out_tx
        .send(BridgeMessage::ResponseChunk(ResponseChunk {
            request_id: request_id.to_string(),
            data: body,
        }))
        .await
        .context("relay response channel closed")?;
    out_tx
        .send(BridgeMessage::ResponseEnd(ResponseEnd {
            request_id: request_id.to_string(),
        }))
        .await
        .context("relay response channel closed")?;
    Ok(())
}

#[cfg(test)]
mod request_header_tests {
    use super::*;

    #[test]
    fn setup_host_survives_bridge_reconstruction() {
        let headers = vec![
            ("host".to_string(), "public.example".to_string()),
            ("origin".to_string(), "https://public.example".to_string()),
        ];
        let mut reconstructed = HeaderMap::new();
        apply_request_headers(&mut reconstructed, &headers);
        assert_eq!(reconstructed.get(header::HOST).unwrap(), "public.example");
        assert_eq!(
            reconstructed.get(header::ORIGIN).unwrap(),
            "https://public.example"
        );
    }
}
