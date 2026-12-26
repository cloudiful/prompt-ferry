//! Issue #599 R2b: per-endpoint ChatGPT (Codex) OAuth login routes, token
//! refresh, and clear.
//!
//! The protocol client lives in the private `oauth_client` module and the
//! pending-login registry plus R2a persistence in `oauth_session`; this module
//! owns the admin routes and is the public test surface (`worker_admin::oauth`).

use super::chatgpt_backend::{
    ChatgptBackendError, chatgpt_oauth_issuer, refresh_stored_endpoint_token,
};
use super::oauth_client::BROWSER_REDIRECT_URI;
use super::oauth_session::{
    PendingBrowserFlow, PendingDeviceFlow, browser_flow, complete_login, device_flow,
    endpoint_not_found, ensure_login_endpoint, flow_not_found, oauth_client, oauth_error_response,
    oauth_status_response, publish_token_snapshot, remove_browser_flow, remove_device_flow,
    store_browser_flow, store_device_flow,
};
use super::*;
use crate::openapi_export::schemas::ErrorEnvelope;

pub use super::oauth_client::{
    ChatgptOAuthError, DeviceAuthorization, DevicePollOutcome, OAuthTokenResponse, PkceCodes,
    authorize_url, exchange_authorization_code, generate_pkce, parse_redirect_url,
    poll_device_authorization, random_state, refresh_chatgpt_tokens, request_device_authorization,
};

const DEVICE_FLOW_TTL: Duration = Duration::from_secs(15 * 60);
const BROWSER_FLOW_TTL: Duration = Duration::from_secs(10 * 60);
const DEVICE_POLL_SAFETY_MARGIN_SECONDS: u64 = 3;
const DEVICE_FLOW_EXPIRED: &str = "the ChatGPT device login expired; start a new login";
const BROWSER_FLOW_EXPIRED: &str = "the ChatGPT browser login expired; start a new login";
const DEVICE_FLOW_MISSING: &str = "no pending ChatGPT device login for this endpoint";
const BROWSER_FLOW_MISSING: &str = "no pending ChatGPT browser login for this endpoint";

pub fn routes() -> Router<AdminState> {
    Router::new()
        .route(
            "/admin/endpoints/{endpoint_id}/oauth",
            get(oauth_status).delete(oauth_clear),
        )
        .route(
            "/admin/endpoints/{endpoint_id}/oauth/device",
            post(oauth_device_start),
        )
        .route(
            "/admin/endpoints/{endpoint_id}/oauth/device/poll",
            post(oauth_device_poll),
        )
        .route(
            "/admin/endpoints/{endpoint_id}/oauth/browser",
            post(oauth_browser_start),
        )
        .route(
            "/admin/endpoints/{endpoint_id}/oauth/browser/complete",
            post(oauth_browser_complete),
        )
        .route(
            "/admin/endpoints/{endpoint_id}/oauth/refresh",
            post(oauth_refresh),
        )
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/endpoints/{endpoint_id}/oauth",
    params(("endpoint_id" = uuid::Uuid, Path, description = "Endpoint ID")),
    responses(
        (status = 200, body = EndpointOAuthStatusResponse, description = "Stored ChatGPT OAuth login state"),
        (status = 404, body = ErrorEnvelope, description = "Endpoint not found")
    ),
    tag = "endpoints"
)]
pub(super) async fn oauth_status(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Path(endpoint_id): Path<Uuid>,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Oauth).await {
        return response.into_response();
    }
    oauth_status_response(&state, endpoint_id).await
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/endpoints/{endpoint_id}/oauth/device",
    params(("endpoint_id" = uuid::Uuid, Path, description = "Endpoint ID")),
    responses(
        (status = 200, body = OAuthDeviceStartResponse, description = "Device-code login started"),
        (status = 400, body = ErrorEnvelope, description = "Endpoint is not eligible for ChatGPT OAuth"),
        (status = 404, body = ErrorEnvelope, description = "Endpoint not found")
    ),
    tag = "endpoints"
)]
pub(super) async fn oauth_device_start(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Path(endpoint_id): Path<Uuid>,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Oauth).await {
        return response.into_response();
    }
    if let Err(response) = ensure_login_endpoint(&state, endpoint_id).await {
        return response.into_response();
    }
    let client = match oauth_client(&state, endpoint_id).await {
        Ok(client) => client,
        Err(response) => return response.into_response(),
    };
    let issuer = chatgpt_oauth_issuer();
    let device = match request_device_authorization(&client, &issuer).await {
        Ok(device) => device,
        Err(error) => return oauth_error_response(&state, error),
    };
    let flow_id = Uuid::new_v4();
    store_device_flow(
        flow_id,
        PendingDeviceFlow {
            endpoint_id,
            account_login: None,
            device_auth_id: device.device_auth_id,
            user_code: device.user_code.clone(),
            expires_at: Instant::now() + DEVICE_FLOW_TTL,
        },
    );
    Json(OAuthDeviceStartResponse {
        flow_id,
        user_code: device.user_code,
        verification_uri: format!("{issuer}/codex/device"),
        // Poll after the upstream interval plus a safety margin (matches the
        // Codex client) so a slow confirmation is never polled twice.
        interval_seconds: device.interval_seconds + DEVICE_POLL_SAFETY_MARGIN_SECONDS,
        expires_in_seconds: DEVICE_FLOW_TTL.as_secs(),
    })
    .into_response()
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/endpoints/{endpoint_id}/oauth/device/poll",
    params(("endpoint_id" = uuid::Uuid, Path, description = "Endpoint ID")),
    request_body = OAuthFlowRequest,
    responses(
        (status = 200, body = OAuthLoginResponse, description = "Device-code login poll result"),
        (status = 400, body = ErrorEnvelope, description = "OAuth authorization denied"),
        (status = 404, body = ErrorEnvelope, description = "Endpoint or pending device login not found"),
        (status = 410, body = ErrorEnvelope, description = "OAuth flow expired")
    ),
    tag = "endpoints"
)]
pub(super) async fn oauth_device_poll(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Path(endpoint_id): Path<Uuid>,
    Json(body): Json<OAuthFlowRequest>,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Oauth).await {
        return response.into_response();
    }
    let Some(flow) =
        device_flow(endpoint_id, body.flow_id).filter(|flow| flow.account_login.is_none())
    else {
        return flow_not_found(DEVICE_FLOW_MISSING);
    };
    if flow.expires_at <= Instant::now() {
        remove_device_flow(body.flow_id);
        return error(StatusCode::GONE, "oauth_flow_expired", DEVICE_FLOW_EXPIRED);
    }
    // Issue #599 R2b P3: re-check the provider gate at completion time. The
    // endpoint may have moved off OpenAI inside the flow TTL, and the stored
    // token must never land on a provider that cannot carry it.
    if let Err(response) = ensure_login_endpoint(&state, endpoint_id).await {
        remove_device_flow(body.flow_id);
        return response.into_response();
    }
    let client = match oauth_client(&state, endpoint_id).await {
        Ok(client) => client,
        Err(response) => return response.into_response(),
    };
    let issuer = chatgpt_oauth_issuer();
    let device = DeviceAuthorization {
        device_auth_id: flow.device_auth_id.clone(),
        user_code: flow.user_code.clone(),
        interval_seconds: 0,
    };
    let outcome = match poll_device_authorization(&client, &issuer, &device).await {
        Ok(outcome) => outcome,
        // Transient upstream failure: keep the flow so the poll can retry.
        Err(error) => return oauth_error_response(&state, error),
    };
    match outcome {
        DevicePollOutcome::Pending => Json(OAuthLoginResponse {
            flow_id: body.flow_id,
            status: OAuthLoginStatus::Pending,
            endpoint: None,
        })
        .into_response(),
        DevicePollOutcome::Denied(message) => {
            remove_device_flow(body.flow_id);
            error(
                StatusCode::BAD_REQUEST,
                "oauth_authorization_denied",
                &truncate_message(&maybe_redact(&state, &message)),
            )
        }
        DevicePollOutcome::Authorized {
            authorization_code,
            code_verifier,
        } => {
            remove_device_flow(body.flow_id);
            match exchange_authorization_code(
                &client,
                &issuer,
                &authorization_code,
                &format!("{issuer}/deviceauth/callback"),
                &code_verifier,
            )
            .await
            {
                Ok(tokens) => complete_login(&state, endpoint_id, body.flow_id, tokens).await,
                Err(error) => oauth_error_response(&state, error),
            }
        }
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/endpoints/{endpoint_id}/oauth/browser",
    params(("endpoint_id" = uuid::Uuid, Path, description = "Endpoint ID")),
    responses(
        (status = 200, body = OAuthBrowserStartResponse, description = "Browser login started"),
        (status = 400, body = ErrorEnvelope, description = "Endpoint is not eligible for ChatGPT OAuth"),
        (status = 404, body = ErrorEnvelope, description = "Endpoint not found")
    ),
    tag = "endpoints"
)]
pub(super) async fn oauth_browser_start(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Path(endpoint_id): Path<Uuid>,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Oauth).await {
        return response.into_response();
    }
    if let Err(response) = ensure_login_endpoint(&state, endpoint_id).await {
        return response.into_response();
    }
    let pkce = generate_pkce();
    let oauth_state = random_state();
    let flow_id = Uuid::new_v4();
    store_browser_flow(
        flow_id,
        PendingBrowserFlow {
            endpoint_id,
            account_login: None,
            code_verifier: pkce.verifier.clone(),
            redirect_uri: BROWSER_REDIRECT_URI.to_string(),
            oauth_state: oauth_state.clone(),
            expires_at: Instant::now() + BROWSER_FLOW_TTL,
        },
    );
    let issuer = chatgpt_oauth_issuer();
    Json(OAuthBrowserStartResponse {
        flow_id,
        authorize_url: authorize_url(&issuer, BROWSER_REDIRECT_URI, &pkce, &oauth_state),
        redirect_uri: BROWSER_REDIRECT_URI.to_string(),
        expires_in_seconds: BROWSER_FLOW_TTL.as_secs(),
    })
    .into_response()
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/endpoints/{endpoint_id}/oauth/browser/complete",
    params(("endpoint_id" = uuid::Uuid, Path, description = "Endpoint ID")),
    request_body = OAuthBrowserCompleteRequest,
    responses(
        (status = 200, body = OAuthLoginResponse, description = "Browser login completed from the pasted redirect"),
        (status = 400, body = ErrorEnvelope, description = "Invalid authorization callback or missing refresh token"),
        (status = 404, body = ErrorEnvelope, description = "Endpoint or pending browser login not found"),
        (status = 410, body = ErrorEnvelope, description = "OAuth flow expired")
    ),
    tag = "endpoints"
)]
pub(super) async fn oauth_browser_complete(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Path(endpoint_id): Path<Uuid>,
    Json(body): Json<OAuthBrowserCompleteRequest>,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Oauth).await {
        return response.into_response();
    }
    let Some(flow) =
        browser_flow(endpoint_id, body.flow_id).filter(|flow| flow.account_login.is_none())
    else {
        return flow_not_found(BROWSER_FLOW_MISSING);
    };
    if flow.expires_at <= Instant::now() {
        remove_browser_flow(body.flow_id);
        return error(StatusCode::GONE, "oauth_flow_expired", BROWSER_FLOW_EXPIRED);
    }
    // Issue #599 R2b P3: re-check the provider gate at completion time (see
    // `oauth_device_poll`); a provider move inside the TTL drops the flow.
    if let Err(response) = ensure_login_endpoint(&state, endpoint_id).await {
        remove_browser_flow(body.flow_id);
        return response.into_response();
    }
    let code = match parse_redirect_url(&body.redirect_url, &flow.oauth_state) {
        Ok(code) => code,
        Err(error) => {
            if error.is_terminal_flow_error() {
                remove_browser_flow(body.flow_id);
            }
            return oauth_error_response(&state, error);
        }
    };
    let client = match oauth_client(&state, endpoint_id).await {
        Ok(client) => client,
        Err(response) => return response.into_response(),
    };
    let exchange = exchange_authorization_code(
        &client,
        &chatgpt_oauth_issuer(),
        &code,
        &flow.redirect_uri,
        &flow.code_verifier,
    )
    .await;
    match exchange {
        Ok(tokens) => {
            remove_browser_flow(body.flow_id);
            complete_login(&state, endpoint_id, body.flow_id, tokens).await
        }
        Err(error) => {
            if error.is_terminal_flow_error() {
                remove_browser_flow(body.flow_id);
            }
            oauth_error_response(&state, error)
        }
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/endpoints/{endpoint_id}/oauth/refresh",
    params(("endpoint_id" = uuid::Uuid, Path, description = "Endpoint ID")),
    responses(
        (status = 200, body = EndpointOAuthStatusResponse, description = "ChatGPT OAuth login state after refresh"),
        (status = 400, body = ErrorEnvelope, description = "No stored ChatGPT OAuth token or refresh rejected"),
        (status = 404, body = ErrorEnvelope, description = "Endpoint not found")
    ),
    tag = "endpoints"
)]
pub(super) async fn oauth_refresh(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Path(endpoint_id): Path<Uuid>,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Oauth).await {
        return response.into_response();
    }
    if let Err(response) = ensure_login_endpoint(&state, endpoint_id).await {
        return response.into_response();
    }
    let token = match state
        .config_repository
        .get_endpoint_oauth_token(endpoint_id)
        .await
    {
        Ok(Some(token)) => token,
        Ok(None) => {
            return error(
                StatusCode::BAD_REQUEST,
                "oauth_not_configured",
                "no ChatGPT OAuth token is stored for this endpoint",
            );
        }
        Err(err) => return internal(&state, err),
    };
    if token.invalidated_at.is_some() {
        return oauth_error_response(
            &state,
            ChatgptOAuthError::InvalidGrant(
                "ChatGPT subscription session has ended; complete the OAuth login again"
                    .to_string(),
            ),
        );
    }
    let client = match oauth_client(&state, endpoint_id).await {
        Ok(client) => client,
        Err(response) => return response.into_response(),
    };
    match refresh_stored_endpoint_token(&state.config_repository, &client, endpoint_id).await {
        Ok(_) => {
            publish_token_snapshot(&state).await;
            oauth_status_response(&state, endpoint_id).await
        }
        Err(ChatgptBackendError::InvalidGrant(message)) => {
            publish_token_snapshot(&state).await;
            oauth_error_response(&state, ChatgptOAuthError::InvalidGrant(message))
        }
        Err(ChatgptBackendError::NotConfigured(message)) => {
            if message.starts_with("no ChatGPT OAuth token is stored") {
                error(
                    StatusCode::BAD_REQUEST,
                    "oauth_not_configured",
                    &maybe_redact(&state, &message),
                )
            } else {
                internal(&state, anyhow::anyhow!(message))
            }
        }
        Err(ChatgptBackendError::Upstream {
            status: Some(429),
            message,
        }) => oauth_error_response(&state, ChatgptOAuthError::RateLimited(message)),
        Err(ChatgptBackendError::Upstream { status, message }) => {
            oauth_error_response(&state, ChatgptOAuthError::Upstream { status, message })
        }
        Err(ChatgptBackendError::Timeout) => oauth_error_response(
            &state,
            ChatgptOAuthError::Upstream {
                status: None,
                message: "ChatGPT OAuth token refresh timed out".to_string(),
            },
        ),
    }
}

#[utoipa::path(
    delete,
    path = "/api/v1/admin/endpoints/{endpoint_id}/oauth",
    params(("endpoint_id" = uuid::Uuid, Path, description = "Endpoint ID")),
    responses(
        (status = 204, description = "Stored ChatGPT OAuth token cleared"),
        (status = 404, body = ErrorEnvelope, description = "Endpoint not found")
    ),
    tag = "endpoints"
)]
pub(super) async fn oauth_clear(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Path(endpoint_id): Path<Uuid>,
) -> Response {
    if let Err(response) = ensure_admin(&state, &headers, ControlAction::Oauth).await {
        return response.into_response();
    }
    match state.config_repository.get_endpoint(endpoint_id).await {
        Ok(Some(_)) => {}
        Ok(None) => return endpoint_not_found(),
        Err(err) => return internal(&state, err),
    }
    match state
        .config_repository
        .clear_endpoint_oauth_token(endpoint_id)
        .await
    {
        Ok(()) => {
            publish_token_snapshot(&state).await;
            StatusCode::NO_CONTENT.into_response()
        }
        Err(err) => internal(&state, err),
    }
}
