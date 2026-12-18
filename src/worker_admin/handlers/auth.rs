use super::*;
use crate::openapi_export::schemas::ErrorEnvelope;
use axum::Extension;
use boundary::Secure;

pub(super) fn session_cookie(value: &str, secure: bool) -> String {
    let mut cookie = cookie::Cookie::build((SESSION_COOKIE_NAME, value))
        .path("/")
        .http_only(true)
        .same_site(cookie::SameSite::Lax)
        .secure(secure)
        .build();
    if value.is_empty() {
        cookie.make_removal();
    }
    cookie.to_string()
}

async fn password_job<T: Send + 'static>(
    work: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
) -> anyhow::Result<T> {
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
    let permit = SLOTS.try_acquire()?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        work()
    })
    .await?
}

pub(super) async fn password_hash(password: &str) -> anyhow::Result<String> {
    let password = password.to_owned();
    password_job(move || hash_password(&password)).await
}

pub(super) async fn password_matches(
    password: String,
    hash: Option<String>,
) -> anyhow::Result<bool> {
    password_job(move || match hash {
        Some(hash) => Ok(verify_password(&password, &hash)),
        None => hash_password(&password).map(|_| false),
    })
    .await
}

pub(super) async fn account_limit(state: &AdminState, name: &str) -> Result<(), Response> {
    boundary::limit(state, "account", &name.trim().to_lowercase(), 10, 60).await
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/login",
    operation_id = "auth_login",
    request_body = LoginRequest,
    responses(
        (status = 204, description = "Login successful"),
        (status = 401, body = ErrorEnvelope, description = "Unauthorized")
    ),
    tag = "auth"
)]
pub(super) async fn login(
    State(state): State<AdminState>,
    Extension(Secure(secure)): Extension<Secure>,
    Json(body): Json<LoginRequest>,
) -> Response {
    if let Err(r) = account_limit(&state, &body.login_name).await {
        return r;
    }
    let Ok(user) = state
        .user_store
        .get_user_password_by_login(&body.login_name)
        .await
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let Ok(valid) = password_matches(
        body.password,
        user.as_ref().map(|u| u.password_hash.clone()),
    )
    .await
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    match user {
        Some(user) if user.is_active && valid => {
            let auth_version = match totp::login_factor(&state, &user, body.code.as_deref()).await {
                Ok(version) => version,
                Err(response) => return response,
            };
            let session_id = new_session_id();
            let session_user = SessionUser {
                auth_version,
                issued_at: Utc::now().timestamp(),
                user_id: user.user_id,
                login_name: user.login_name,
                display_name: user.display_name,
                is_admin: user.is_admin,
            };
            if state
                .replay_cache
                .write_session(&session_id, &session_user)
                .await
                .is_err()
            {
                tracing::warn!("session backend unavailable");
                return error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "service_unavailable",
                    "session backend unavailable",
                );
            }
            match state
                .user_store
                .session_identity(user.user_id, auth_version)
                .await
            {
                Ok(Some(_)) => {}
                stale => {
                    let _ = state.replay_cache.delete_session(&session_id).await;
                    return if stale.is_err() {
                        StatusCode::SERVICE_UNAVAILABLE.into_response()
                    } else {
                        error(StatusCode::UNAUTHORIZED, "unauthorized", "login required")
                    };
                }
            }
            (
                StatusCode::NO_CONTENT,
                [(header::SET_COOKIE, session_cookie(&session_id, secure))],
            )
                .into_response()
        }
        _ => error(StatusCode::UNAUTHORIZED, "unauthorized", "invalid login"),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/logout",
    operation_id = "auth_logout",
    responses((status = 204, description = "Logged out")),
    tag = "auth"
)]
pub(super) async fn logout(
    State(state): State<AdminState>,
    Extension(Secure(secure)): Extension<Secure>,
    headers: HeaderMap,
) -> Response {
    if let Some(session_id) = session_id(&headers)
        && state.replay_cache.delete_session(session_id).await.is_err()
    {
        tracing::warn!("failed to delete session");
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "service_unavailable",
            "session backend unavailable",
        );
    }
    (
        StatusCode::NO_CONTENT,
        [(header::SET_COOKIE, session_cookie("", secure))],
    )
        .into_response()
}

#[utoipa::path(
    get,
    path = "/api/v1/auth/me",
    operation_id = "auth_me",
    responses(
        (status = 200, body = MeResponse, description = "Current user"),
        (status = 401, body = ErrorEnvelope, description = "Unauthorized")
    ),
    tag = "auth"
)]
pub(super) async fn me(State(state): State<AdminState>, headers: HeaderMap) -> Response {
    match current_user(&state, &headers).await {
        Ok(user) => Json(MeResponse {
            user_id: user.user_id,
            login_name: user.login_name,
            display_name: user.display_name,
            is_admin: user.is_admin,
        })
        .into_response(),
        Err(response) => response.into_response(),
    }
}
