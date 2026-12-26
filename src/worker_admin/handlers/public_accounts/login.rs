use super::*;
use db::public_accounts::AccountLogin;
use oauth_client::{
    BROWSER_REDIRECT_URI, CHATGPT_ISSUER, DeviceAuthorization, DevicePollOutcome,
    OAuthTokenResponse, authorize_url, exchange_authorization_code, generate_pkce,
    parse_redirect_url, poll_device_authorization, random_state, request_device_authorization,
};
use oauth_session::{
    PendingBrowserFlow, PendingDeviceFlow, browser_flow, device_flow, remove_browser_flow,
    remove_device_flow, store_browser_flow, store_device_flow,
};

#[derive(Serialize, ToSchema)]
pub struct PublicAccountOAuthLoginResponse {
    flow_id: Uuid,
    status: OAuthLoginStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    account: Option<PublicAccount>,
}

fn upstream<T>(_: T) -> ApiError {
    ApiError::new(
        StatusCode::BAD_GATEWAY,
        "oauth_error",
        "ChatGPT authorization failed",
    )
}
fn client() -> Result<reqwest::Client, ApiError> {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(upstream)
}
#[derive(Deserialize)]
pub struct PublicAccountLoginQuery {
    expected_sharing_revision: Uuid,
}

async fn authorize(
    state: &AdminState,
    headers: &HeaderMap,
    id: Uuid,
    revision: Uuid,
) -> Result<AccountLogin, ApiError> {
    let owner = ensure_user(state, headers, UserAction::PublicAccountManage).await?;
    let account = state
        .config_repository
        .public_account(Some(owner.user_id), id)
        .await
        .map_err(|e| ApiError::internal(state, e))?
        .ok_or_else(missing)?;
    if account.binding.plan != db::EndpointPlan::ChatgptSubscription
        || !account.endpoint_open
        || !account.endpoint_enabled
        || account.row.admin_disabled
    {
        return Err(missing());
    }
    if account.row.credential_revision != revision {
        return Err(stale());
    }
    Ok(AccountLogin {
        owner: owner.user_id,
        auth_version: owner.auth_version,
        revision,
    })
}
async fn complete(
    state: &AdminState,
    login: AccountLogin,
    id: Uuid,
    flow_id: Uuid,
    tokens: OAuthTokenResponse,
) -> Result<Json<PublicAccountOAuthLoginResponse>, ApiError> {
    let token = db::EndpointOAuthTokenSet {
        access_token: tokens.access_token,
        refresh_token: tokens
            .refresh_token
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| upstream(()))?,
        expires_at: Some(chatgpt_backend::token_expiry(tokens.expires_in_seconds)),
    };
    let account = state
        .config_repository
        .change_public_account(Some(login.owner), id, Change::Login(token, login))
        .await
        .map_err(|e| account_error(state, e))?
        .ok_or_else(missing)?;
    Ok(Json(PublicAccountOAuthLoginResponse {
        flow_id,
        status: OAuthLoginStatus::Complete,
        account: Some(account.into()),
    }))
}

#[utoipa::path(post,path="/api/v1/me/public-accounts/{account_id}/oauth/device",params(("account_id"=Uuid,Path),("expected_sharing_revision"=Uuid,Query)),responses((status=200,body=OAuthDeviceStartResponse,description="Device login started")),tag="me")]
pub async fn public_account_device_start(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    axum::extract::Query(query): axum::extract::Query<PublicAccountLoginQuery>,
) -> Result<Json<OAuthDeviceStartResponse>, ApiError> {
    let login = authorize(&state, &headers, id, query.expected_sharing_revision).await?;
    let device = request_device_authorization(&client()?, CHATGPT_ISSUER)
        .await
        .map_err(upstream)?;
    let flow_id = Uuid::new_v4();
    let ttl = Duration::from_secs(900);
    store_device_flow(
        flow_id,
        PendingDeviceFlow {
            endpoint_id: id,
            account_login: Some(login),
            device_auth_id: device.device_auth_id,
            user_code: device.user_code.clone(),
            expires_at: Instant::now() + ttl,
        },
    );
    Ok(Json(OAuthDeviceStartResponse {
        flow_id,
        user_code: device.user_code,
        verification_uri: format!("{CHATGPT_ISSUER}/codex/device"),
        interval_seconds: device.interval_seconds.saturating_add(3),
        expires_in_seconds: ttl.as_secs(),
    }))
}

#[utoipa::path(post,path="/api/v1/me/public-accounts/{account_id}/oauth/device/poll",params(("account_id"=Uuid,Path)),request_body=OAuthFlowRequest,responses((status=200,body=PublicAccountOAuthLoginResponse,description="Public account login status")),tag="me")]
pub async fn public_account_device_poll(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<OAuthFlowRequest>,
) -> Result<Json<PublicAccountOAuthLoginResponse>, ApiError> {
    let flow_id = body.flow_id;
    let flow = device_flow(id, flow_id).ok_or_else(missing)?;
    let login = flow.account_login.ok_or_else(missing)?;
    if authorize(&state, &headers, id, login.revision).await? != login {
        return Err(stale());
    }
    if flow.expires_at <= Instant::now() {
        remove_device_flow(flow_id);
        return Err(ApiError::new(
            StatusCode::GONE,
            "oauth_flow_expired",
            "device login expired",
        ));
    }
    let device = DeviceAuthorization {
        device_auth_id: flow.device_auth_id,
        user_code: flow.user_code,
        interval_seconds: 0,
    };
    let client = client()?;
    match poll_device_authorization(&client, CHATGPT_ISSUER, &device)
        .await
        .map_err(upstream)?
    {
        DevicePollOutcome::Pending => Ok(Json(PublicAccountOAuthLoginResponse {
            flow_id,
            status: OAuthLoginStatus::Pending,
            account: None,
        })),
        DevicePollOutcome::Denied(_) => {
            remove_device_flow(flow_id);
            Err(ApiError::bad_request("authorization denied"))
        }
        DevicePollOutcome::Authorized {
            authorization_code,
            code_verifier,
        } => {
            remove_device_flow(flow_id);
            let tokens = exchange_authorization_code(
                &client,
                CHATGPT_ISSUER,
                &authorization_code,
                &format!("{CHATGPT_ISSUER}/deviceauth/callback"),
                &code_verifier,
            )
            .await
            .map_err(upstream)?;
            complete(&state, login, id, flow_id, tokens).await
        }
    }
}

#[utoipa::path(post,path="/api/v1/me/public-accounts/{account_id}/oauth/browser",params(("account_id"=Uuid,Path),("expected_sharing_revision"=Uuid,Query)),responses((status=200,body=OAuthBrowserStartResponse,description="Browser login started")),tag="me")]
pub async fn public_account_browser_start(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    axum::extract::Query(query): axum::extract::Query<PublicAccountLoginQuery>,
) -> Result<Json<OAuthBrowserStartResponse>, ApiError> {
    let login = authorize(&state, &headers, id, query.expected_sharing_revision).await?;
    let flow_id = Uuid::new_v4();
    let pkce = generate_pkce();
    let oauth_state = random_state();
    let authorize_url = authorize_url(CHATGPT_ISSUER, BROWSER_REDIRECT_URI, &pkce, &oauth_state);
    let ttl = Duration::from_secs(600);
    store_browser_flow(
        flow_id,
        PendingBrowserFlow {
            endpoint_id: id,
            account_login: Some(login),
            code_verifier: pkce.verifier,
            redirect_uri: BROWSER_REDIRECT_URI.into(),
            oauth_state,
            expires_at: Instant::now() + ttl,
        },
    );
    Ok(Json(OAuthBrowserStartResponse {
        flow_id,
        authorize_url,
        redirect_uri: BROWSER_REDIRECT_URI.into(),
        expires_in_seconds: ttl.as_secs(),
    }))
}

#[utoipa::path(post,path="/api/v1/me/public-accounts/{account_id}/oauth/browser/complete",params(("account_id"=Uuid,Path)),request_body=OAuthBrowserCompleteRequest,responses((status=200,body=PublicAccountOAuthLoginResponse,description="Public account login status")),tag="me")]
pub async fn public_account_browser_complete(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<OAuthBrowserCompleteRequest>,
) -> Result<Json<PublicAccountOAuthLoginResponse>, ApiError> {
    let flow_id = body.flow_id;
    let flow = browser_flow(id, flow_id).ok_or_else(missing)?;
    let login = flow.account_login.ok_or_else(missing)?;
    if authorize(&state, &headers, id, login.revision).await? != login {
        return Err(stale());
    }
    if flow.expires_at <= Instant::now() {
        remove_browser_flow(flow_id);
        return Err(ApiError::new(
            StatusCode::GONE,
            "oauth_flow_expired",
            "browser login expired",
        ));
    }
    let code = parse_redirect_url(&body.redirect_url, &flow.oauth_state)
        .map_err(|_| ApiError::bad_request("invalid authorization callback"))?;
    remove_browser_flow(flow_id);
    let tokens = exchange_authorization_code(
        &client()?,
        CHATGPT_ISSUER,
        &code,
        &flow.redirect_uri,
        &flow.code_verifier,
    )
    .await
    .map_err(upstream)?;
    complete(&state, login, id, flow_id, tokens).await
}
