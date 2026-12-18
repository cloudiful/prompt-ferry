use super::*;
use crate::{
    db::{
        UserPassword,
        totp::{self as factor, Factor},
    },
    keys::hash_client_key,
};
use axum::Extension;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use boundary::Secure;
use rand::Rng;

type Outcome<T> = Result<T, Response>;

fn unavailable() -> Response {
    StatusCode::SERVICE_UNAVAILABLE.into_response()
}
fn denied() -> Response {
    error(
        StatusCode::UNAUTHORIZED,
        "unauthorized",
        "invalid credentials or expired code",
    )
}

fn codes() -> (TotpCodes, Vec<String>) {
    let mut rng = rand::rng();
    let recovery_codes: Vec<_> = (0..8)
        .map(|_| {
            let mut bytes = [0u8; 16];
            rng.fill_bytes(&mut bytes);
            URL_SAFE_NO_PAD.encode(bytes)
        })
        .collect();
    let hashes = recovery_codes.iter().map(|c| hash_client_key(c)).collect();
    (TotpCodes { recovery_codes }, hashes)
}

fn read(user: &UserPassword) -> Outcome<Option<Factor>> {
    factor::parse(user.totp.as_ref()).map_err(|_| unavailable())
}

async fn save(state: &AdminState, user: &UserPassword, next: Option<Factor>) -> Outcome<Uuid> {
    let value = next
        .map(serde_json::to_value)
        .transpose()
        .map_err(|_| unavailable())?;
    state
        .user_store
        .save_factor(user, value)
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(denied)
}

fn verify(state: &AdminState, user: &UserPassword, code: &str) -> Outcome<Factor> {
    let Some(Factor::Enabled {
        binding,
        mut step,
        mut codes,
    }) = read(user)?
    else {
        return Err(denied());
    };
    let otp = factor::open(
        state.relay_secret_manager().map_err(|_| unavailable())?,
        user.user_id,
        &user.login_name,
        &binding,
    )
    .map_err(|_| unavailable())?;
    if code.len() == 6 {
        step = otp
            .check_current(code)
            .filter(|s| *s > step)
            .ok_or_else(denied)?;
    } else {
        let hash = hash_client_key(code);
        let i = codes.iter().position(|v| *v == hash).ok_or_else(denied)?;
        codes.swap_remove(i);
    }
    Ok(Factor::Enabled {
        binding,
        step,
        codes,
    })
}

pub(super) async fn login_factor(
    state: &AdminState,
    user: &UserPassword,
    code: Option<&str>,
) -> Outcome<Uuid> {
    if !matches!(read(user)?, Some(Factor::Enabled { .. })) {
        return Ok(user.auth_version);
    }
    let code = code.ok_or_else(|| {
        error(
            StatusCode::UNAUTHORIZED,
            "totp_required",
            "second factor required",
        )
    })?;
    save(state, user, Some(verify(state, user, code)?)).await
}

async fn account(
    state: &AdminState,
    h: &HeaderMap,
    write: bool,
) -> Outcome<(SessionUser, UserPassword)> {
    let session = current_user(state, h)
        .await
        .map_err(IntoResponse::into_response)?;
    if write {
        auth::account_limit(state, &session.login_name).await?;
    }
    let user = state
        .user_store
        .get_user_password_by_login(&session.login_name)
        .await
        .map_err(|_| unavailable())?
        .filter(|u| {
            u.is_active && u.user_id == session.user_id && u.auth_version == session.auth_version
        })
        .ok_or_else(denied)?;
    Ok((session, user))
}

async fn password(user: &UserPassword, value: String) -> Outcome<()> {
    auth::password_matches(value, Some(user.password_hash.clone()))
        .await
        .map_err(|_| unavailable())?
        .then_some(())
        .ok_or_else(denied)
}

async fn rotate(
    state: &AdminState,
    mut session: SessionUser,
    version: Uuid,
    secure: bool,
    mut response: Response,
) -> Outcome<Response> {
    session.auth_version = version;
    let id = new_session_id();
    state
        .replay_cache
        .write_session(&id, &session)
        .await
        .map_err(|_| unavailable())?;
    response.headers_mut().insert(
        header::SET_COOKIE,
        auth::session_cookie(&id, secure)
            .parse()
            .map_err(|_| unavailable())?,
    );
    Ok(response)
}

#[utoipa::path(get,path="/api/v1/me/totp",responses((status=200,body=TotpStatus,description="Current enrollment and remaining recovery code count")),tag="auth")]
pub(super) async fn totp_status(
    State(state): State<AdminState>,
    h: HeaderMap,
) -> Outcome<Response> {
    let (_, user) = account(&state, &h, false).await?;
    let (enabled, remaining_codes) = match read(&user)? {
        Some(Factor::Enabled { codes, .. }) => (true, codes.len()),
        _ => (false, 0),
    };
    Ok(Json(TotpStatus {
        enabled,
        remaining_codes,
    })
    .into_response())
}

#[utoipa::path(post,path="/api/v1/me/totp/start",request_body=TotpStart,responses((status=200,body=TotpEnrollment,description="Pending enrollment valid for five minutes")),tag="auth")]
pub(super) async fn totp_start(
    State(state): State<AdminState>,
    h: HeaderMap,
    Json(body): Json<TotpStart>,
) -> Outcome<Response> {
    let (_, user) = account(&state, &h, true).await?;
    password(&user, body.password).await?;
    if matches!(read(&user)?, Some(Factor::Enabled { .. })) {
        return Err(StatusCode::CONFLICT.into_response());
    }
    let seed = totp_rs::Secret::generate();
    let secret = seed.to_base32();
    let pending = factor::seal(
        state.relay_secret_manager().map_err(|_| unavailable())?,
        user.user_id,
        &user.login_name,
        &secret,
    )
    .map_err(|_| unavailable())?;
    let otp = factor::generator(user.user_id, seed).map_err(|_| unavailable())?;
    let qr = tokio::task::spawn_blocking(move || otp.to_qr_base64())
        .await
        .map_err(|_| unavailable())?
        .map_err(|_| unavailable())?;
    save(
        &state,
        &user,
        Some(Factor::Pending {
            pending,
            session: hash_client_key(session_id(&h).ok_or_else(denied)?),
            expires: Utc::now().timestamp() + 300,
        }),
    )
    .await?;
    Ok(Json(TotpEnrollment {
        secret,
        qr_data_uri: format!("data:image/png;base64,{qr}"),
    })
    .into_response())
}

#[utoipa::path(post,path="/api/v1/me/totp/confirm",request_body=TotpConfirm,responses((status=200,body=TotpCodes,description="Enrollment confirmed with single-use recovery codes")),tag="auth")]
pub(super) async fn totp_confirm(
    State(state): State<AdminState>,
    Extension(Secure(secure)): Extension<Secure>,
    h: HeaderMap,
    Json(body): Json<TotpConfirm>,
) -> Outcome<Response> {
    let (current, user) = account(&state, &h, true).await?;
    let Some(Factor::Pending {
        pending,
        session,
        expires,
    }) = read(&user)?
    else {
        return Err(denied());
    };
    if session != hash_client_key(session_id(&h).ok_or_else(denied)?)
        || expires <= Utc::now().timestamp()
    {
        return Err(denied());
    }
    let otp = factor::open(
        state.relay_secret_manager().map_err(|_| unavailable())?,
        user.user_id,
        &user.login_name,
        &pending,
    )
    .map_err(|_| unavailable())?;
    let step = otp.check_current(&body.code).ok_or_else(denied)?;
    let (out, codes) = codes();
    let version = save(
        &state,
        &user,
        Some(Factor::Enabled {
            binding: pending,
            step,
            codes,
        }),
    )
    .await?;
    rotate(&state, current, version, secure, Json(out).into_response()).await
}

async fn change(
    state: AdminState,
    h: HeaderMap,
    secure: bool,
    body: TotpProof,
    disable: bool,
) -> Outcome<Response> {
    let (current, user) = account(&state, &h, true).await?;
    password(&user, body.password).await?;
    let Factor::Enabled { binding, step, .. } = verify(&state, &user, &body.code)? else {
        return Err(denied());
    };
    let (next, response) = if disable {
        (None, StatusCode::NO_CONTENT.into_response())
    } else {
        let (out, codes) = codes();
        (
            Some(Factor::Enabled {
                binding,
                step,
                codes,
            }),
            Json(out).into_response(),
        )
    };
    let version = save(&state, &user, next).await?;
    rotate(&state, current, version, secure, response).await
}

#[utoipa::path(post,path="/api/v1/me/totp/disable",request_body=TotpProof,responses((status=204,description="Disabled")),tag="auth")]
pub(super) async fn totp_disable(
    State(state): State<AdminState>,
    Extension(Secure(secure)): Extension<Secure>,
    h: HeaderMap,
    Json(body): Json<TotpProof>,
) -> Outcome<Response> {
    change(state, h, secure, body, true).await
}

#[utoipa::path(post,path="/api/v1/me/totp/regenerate",request_body=TotpProof,responses((status=200,body=TotpCodes,description="Replacement recovery codes")),tag="auth")]
pub(super) async fn totp_regenerate(
    State(state): State<AdminState>,
    Extension(Secure(secure)): Extension<Secure>,
    h: HeaderMap,
    Json(body): Json<TotpProof>,
) -> Outcome<Response> {
    change(state, h, secure, body, false).await
}
