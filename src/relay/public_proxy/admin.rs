//! Forward edge browser and admin requests to the processing node over the
//! authenticated peer bridge.

use axum::{
    body::Body,
    extract::{ConnectInfo, Extension, State},
    http::{HeaderMap, Method, Uri},
    response::{IntoResponse, Response},
};

use super::{
    super::{
        request_compression::HttpRequestCompressionContext,
        state::{AppState, RemoteAddr},
        worker_proxy::{WorkerRequest, forward_to_worker},
    },
    enforce_public_ip_policy, no_worker_response,
};

pub(super) async fn proxy_admin_ui(
    secret: Option<Extension<crate::relay_secrets::RelaySecretManager>>,
    State(state): State<AppState>,
    ConnectInfo(peer_addr): ConnectInfo<RemoteAddr>,
    Extension(compression): Extension<HttpRequestCompressionContext>,
    uri: Uri,
    headers: HeaderMap,
    method: Method,
    body: Body,
) -> Response {
    if let Err(err) = enforce_public_ip_policy(&state, peer_addr.0.ip(), &headers).await {
        return err.into_response();
    }

    use crate::bridge::oauth;
    use axum::{body::to_bytes, http::StatusCode};
    let protected = oauth::sensitive(uri.path());
    let id = uuid::Uuid::new_v4();
    let body = if protected {
        if uri.query().is_some() {
            return StatusCode::BAD_REQUEST.into_response();
        }
        let Some(Extension(key)) = &secret else {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        };
        let Ok(payload) = to_bytes(body, 16384).await else {
            return StatusCode::PAYLOAD_TOO_LARGE.into_response();
        };
        let Ok(sealed) = oauth::seal(key, uri.path(), id, false, &payload) else {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        };
        Body::from(sealed)
    } else {
        body
    };
    let response = forward_to_worker(
        &state,
        WorkerRequest {
            method: &method,
            path: uri.path_and_query().map_or("/", |p| p.as_str()),
            headers: &headers,
            compression,
            body,
        },
        || no_worker_response(false),
    )
    .await;
    if !protected || !response.status().is_success() {
        return response;
    }
    let Some(Extension(key)) = secret else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let (parts, body) = response.into_parts();
    let Ok(bytes) = to_bytes(body, 65536).await else {
        return StatusCode::BAD_GATEWAY.into_response();
    };
    match oauth::open(&key, uri.path(), true, &bytes) {
        Ok((nonce, plain)) if nonce == id => Response::from_parts(parts, Body::from(plain)),
        _ => StatusCode::BAD_GATEWAY.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::public_router;
    use crate::relay::{RemoteAddr, state::test_state};
    use axum::{
        body::{Body, to_bytes},
        extract::ConnectInfo,
        http::{Request, StatusCode},
    };
    use tower::ServiceExt as _;

    /// The public listener keeps the fallback contract: with no worker connected
    /// an unknown path answers with the existing `no_worker` envelope, not with
    /// a relay-owned route.
    #[tokio::test]
    async fn an_unconnected_relay_keeps_answering_the_public_fallback_with_no_worker() {
        let (mut parts, body) = Request::builder()
            .uri("/api/v1/admin/endpoints")
            .body(Body::empty())
            .unwrap()
            .into_parts();
        parts.extensions.insert(ConnectInfo(RemoteAddr(
            "203.0.113.4:51000".parse().expect("an address"),
        )));

        let response = public_router(test_state())
            .oneshot(Request::from_parts(parts, body))
            .await
            .expect("the public router answers");

        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("read the body");
        let body = std::str::from_utf8(&body).expect("JSON body");
        assert!(body.contains("no_worker"), "got: {body}");
        assert!(
            !body.contains("worker_not_connected"),
            "the public fallback keeps its own wording, got: {body}"
        );
    }
}
