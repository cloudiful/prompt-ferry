use super::*;
use db::public_accounts::{
    Account, Change, Destination, Sharing, SharingError, SharingScope,
    legacy::{LegacyAccount, ListedAccount},
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

mod login;
pub(crate) use login::*;

#[derive(Serialize, ToSchema)]
pub struct PublicAccountEndpoint {
    endpoint_id: Uuid,
    name: String,
    provider: db::EndpointProvider,
    provider_region: Option<db::EndpointRegion>,
    plan: db::EndpointPlan,
    enabled: bool,
    open: bool,
    pool_eligible: bool,
}
impl From<Destination> for PublicAccountEndpoint {
    fn from(d: Destination) -> Self {
        Self {
            endpoint_id: d.id,
            name: d.name,
            provider: d.binding.provider,
            provider_region: d.binding.region,
            plan: d.binding.plan,
            enabled: d.enabled,
            open: d.open,
            pool_eligible: d.eligible,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct ContributionEarnings {
    total: String,
    today: String,
    month: String,
    count: i64,
}

impl Default for ContributionEarnings {
    fn default() -> Self {
        Self {
            total: "0".into(),
            today: "0".into(),
            month: "0".into(),
            count: 0,
        }
    }
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum PublicAccountSource {
    Account,
    Legacy,
}

#[derive(Serialize, ToSchema)]
pub struct PublicAccount {
    #[serde(skip_serializing_if = "Option::is_none")]
    earnings: Option<ContributionEarnings>,
    source: PublicAccountSource,
    account_id: Uuid,
    endpoint_id: Uuid,
    endpoint_name: String,
    provider: db::EndpointProvider,
    provider_region: Option<db::EndpointRegion>,
    plan: db::EndpointPlan,
    owner_user_id: Option<i64>,
    owner_username: Option<String>,
    #[schema(inline)]
    sharing_scope: SharingScope,
    sharing_revision: Uuid,
    member_usernames: Vec<String>,
    label: String,
    enabled: bool,
    admin_disabled: bool,
    endpoint_open: bool,
    endpoint_enabled: bool,
    oauth_state: Option<EndpointOAuthState>,
    expires_at: Option<chrono::DateTime<Utc>>,
    created_at: chrono::DateTime<Utc>,
    updated_at: chrono::DateTime<Utc>,
}
impl From<Account> for PublicAccount {
    fn from(account: Account) -> Self {
        let row = account.row;
        let oauth_state =
            (account.binding.plan == db::EndpointPlan::ChatgptSubscription).then(|| {
                if row.credential.is_none() {
                    EndpointOAuthState::NotLoggedIn
                } else if row.invalidated_at.is_some() {
                    EndpointOAuthState::Invalidated
                } else if oauth_session::token_expired(row.expires_at) {
                    EndpointOAuthState::Expired
                } else {
                    EndpointOAuthState::Valid
                }
            });
        Self {
            earnings: None,
            source: PublicAccountSource::Account,
            account_id: row.account_id,
            endpoint_id: row.endpoint_id,
            endpoint_name: account.endpoint_name,
            provider: account.binding.provider,
            provider_region: account.binding.region,
            plan: account.binding.plan,
            owner_user_id: Some(row.owner_user_id),
            owner_username: (!account.username.is_empty()).then_some(account.username),
            sharing_scope: account.sharing_scope,
            sharing_revision: row.credential_revision,
            member_usernames: account.member_usernames,
            label: row.label,
            enabled: row.enabled,
            admin_disabled: row.admin_disabled,
            endpoint_open: account.endpoint_open,
            endpoint_enabled: account.endpoint_enabled,
            oauth_state,
            expires_at: row.expires_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

impl From<LegacyAccount> for PublicAccount {
    fn from(account: LegacyAccount) -> Self {
        let oauth_state = (account.plan == db::EndpointPlan::ChatgptSubscription).then(|| {
            if !account.has_credential {
                EndpointOAuthState::NotLoggedIn
            } else if account.invalidated_at.is_some() {
                EndpointOAuthState::Invalidated
            } else if oauth_session::token_expired(account.expires_at) {
                EndpointOAuthState::Expired
            } else {
                EndpointOAuthState::Valid
            }
        });
        Self {
            earnings: None,
            source: PublicAccountSource::Legacy,
            account_id: account.account_id,
            endpoint_id: account.endpoint_id,
            endpoint_name: account.endpoint_name,
            provider: account.provider,
            provider_region: account.provider_region,
            plan: account.plan,
            owner_user_id: account.owner_user_id,
            owner_username: account.owner_username,
            sharing_scope: account.sharing_scope,
            sharing_revision: account.credential_revision,
            member_usernames: Vec::new(),
            label: account.label,
            enabled: account.enabled,
            admin_disabled: false,
            endpoint_open: account.endpoint_open,
            endpoint_enabled: account.endpoint_enabled,
            oauth_state,
            expires_at: account.expires_at,
            created_at: account.created_at,
            updated_at: account.updated_at,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct PublicAccountPoolResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    earnings: Option<ContributionEarnings>,
    endpoints: Vec<PublicAccountEndpoint>,
    accounts: Vec<PublicAccount>,
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PublicAccountCreate {
    endpoint_id: Uuid,
    label: String,
    api_key: Option<String>,
    #[schema(inline)]
    sharing_scope: Option<SharingScope>,
    member_usernames: Option<Vec<String>>,
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PublicAccountUpdate {
    expected_sharing_revision: Option<Uuid>,
    label: Option<String>,
    enabled: Option<bool>,
    api_key: Option<String>,
    #[schema(inline)]
    sharing_scope: Option<SharingScope>,
    member_usernames: Option<Vec<String>>,
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PublicAccountModeration {
    admin_disabled: bool,
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct EndpointContributions {
    open: bool,
}

pub(super) fn public_account_routes() -> Router<AdminState> {
    use axum::routing::put;
    Router::new()
        .route(
            "/me/public-accounts",
            get(my_public_accounts).post(create_public_account),
        )
        .route(
            "/me/public-accounts/{account_id}",
            patch(update_public_account).delete(delete_public_account),
        )
        .route("/admin/public-accounts", get(admin_public_accounts))
        .route(
            "/admin/public-accounts/{account_id}",
            put(moderate_public_account),
        )
        .route(
            "/admin/endpoints/{endpoint_id}/contributions",
            put(set_endpoint_contributions),
        )
        .route(
            "/me/public-accounts/{account_id}/oauth/device",
            post(public_account_device_start),
        )
        .route(
            "/me/public-accounts/{account_id}/oauth/device/poll",
            post(public_account_device_poll),
        )
        .route(
            "/me/public-accounts/{account_id}/oauth/browser",
            post(public_account_browser_start),
        )
        .route(
            "/me/public-accounts/{account_id}/oauth/browser/complete",
            post(public_account_browser_complete),
        )
        .layer(axum::extract::DefaultBodyLimit::max(32768))
}

fn account_error(state: &AdminState, error: anyhow::Error) -> ApiError {
    match error.downcast_ref::<SharingError>() {
        Some(SharingError::InvalidMembers) => ApiError::bad_request("invalid account members"),
        Some(SharingError::Stale) => stale(),
        None => ApiError::internal(state, error),
    }
}

fn stale() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "stale_sharing_revision",
        "account changed; reload before retrying",
    )
}

fn missing() -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        "not_found",
        "public account or destination unavailable",
    )
}
fn clean_label(value: String) -> Result<String, ApiError> {
    let label = value.trim();
    if label.is_empty() || label.chars().count() > 100 || label.chars().any(char::is_control) {
        return Err(ApiError::bad_request("invalid account label"));
    }
    Ok(label.to_string())
}
fn clean_key(value: String) -> Result<String, ApiError> {
    let key = value.trim();
    if key.is_empty() || key.len() > 8192 || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(ApiError::bad_request("invalid API key"));
    }
    Ok(key.to_string())
}
async fn own(state: &AdminState, headers: &HeaderMap) -> Result<i64, ApiError> {
    Ok(ensure_user(state, headers, UserAction::PublicAccountManage)
        .await?
        .user_id)
}
async fn list(
    state: &AdminState,
    owner: Option<i64>,
) -> Result<Json<PublicAccountPoolResponse>, ApiError> {
    let repo = &state.config_repository;
    let destinations = repo
        .all_public_destinations()
        .await
        .map_err(|e| ApiError::internal(state, e))?;
    let mut accounts: Vec<PublicAccount> = repo
        .listed_accounts(owner)
        .await
        .map_err(|e| ApiError::internal(state, e))?
        .into_iter()
        .map(|entry| match entry {
            ListedAccount::Account(account) => account.into(),
            ListedAccount::Legacy(account) => account.into(),
        })
        .collect();
    let mut earnings = None;
    if let Some(owner) = owner {
        let rows = db::public_accounts::earnings(&state.pool, owner)
            .await
            .map_err(|e| ApiError::internal(state, e))?;
        let mut by_account = HashMap::new();
        for row in rows {
            let amounts = ContributionEarnings {
                total: billing::aggregate_rmb(state, &row.total)?,
                today: billing::aggregate_rmb(state, &row.today)?,
                month: billing::aggregate_rmb(state, &row.month)?,
                count: row.count,
            };
            if let Some(id) = row.account_id {
                by_account.insert(id, amounts);
            } else {
                earnings = Some(amounts);
            }
        }
        for account in &mut accounts {
            account.earnings = Some(by_account.remove(&account.account_id).unwrap_or_default());
        }
    }
    let mut endpoints: Vec<PublicAccountEndpoint> = destinations
        .into_values()
        .filter(|d| owner.is_none() || (d.eligible && d.enabled && d.open))
        .map(Into::into)
        .collect();
    endpoints.sort_by(|a, b| a.name.cmp(&b.name).then(a.endpoint_id.cmp(&b.endpoint_id)));
    Ok(Json(PublicAccountPoolResponse {
        earnings,
        endpoints,
        accounts,
    }))
}

#[utoipa::path(get,path="/api/v1/me/public-accounts",responses((status=200,body=PublicAccountPoolResponse,description="Visible account pools and contributions")),tag="me")]
pub async fn my_public_accounts(
    State(state): State<AdminState>,
    headers: HeaderMap,
) -> Result<Json<PublicAccountPoolResponse>, ApiError> {
    list(&state, Some(own(&state, &headers).await?)).await
}
#[utoipa::path(get,path="/api/v1/admin/public-accounts",responses((status=200,body=PublicAccountPoolResponse,description="Visible account pools and contributions")),tag="endpoints")]
pub async fn admin_public_accounts(
    State(state): State<AdminState>,
    headers: HeaderMap,
) -> Result<Json<PublicAccountPoolResponse>, ApiError> {
    ensure_admin(&state, &headers, ControlAction::Endpoint).await?;
    list(&state, None).await
}
#[utoipa::path(put,path="/api/v1/admin/endpoints/{endpoint_id}/contributions",params(("endpoint_id"=Uuid,Path)),request_body=EndpointContributions,responses((status=200,body=PublicAccountEndpoint,description="Updated endpoint contribution settings")),tag="endpoints")]
pub async fn set_endpoint_contributions(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<EndpointContributions>,
) -> Result<Json<PublicAccountEndpoint>, ApiError> {
    ensure_admin(&state, &headers, ControlAction::Endpoint).await?;
    let destination = state
        .config_repository
        .set_public_destination(id, body.open)
        .await
        .map_err(|e| ApiError::internal(&state, e))?
        .ok_or_else(missing)?;
    Ok(Json(destination.into()))
}
#[utoipa::path(put,path="/api/v1/admin/public-accounts/{account_id}",params(("account_id"=Uuid,Path)),request_body=PublicAccountModeration,responses((status=200,body=PublicAccount,description="Saved public account")),tag="endpoints")]
pub async fn moderate_public_account(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<PublicAccountModeration>,
) -> Result<Json<PublicAccount>, ApiError> {
    ensure_admin(&state, &headers, ControlAction::Endpoint).await?;
    let account = state
        .config_repository
        .change_public_account(None, id, Change::Moderate(body.admin_disabled))
        .await
        .map_err(|e| ApiError::internal(&state, e))?
        .ok_or_else(missing)?;
    Ok(Json(account.into()))
}
#[utoipa::path(post,path="/api/v1/me/public-accounts",request_body=PublicAccountCreate,responses((status=200,body=PublicAccount,description="Saved public account")),tag="me")]
pub async fn create_public_account(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Json(body): Json<PublicAccountCreate>,
) -> Result<Json<PublicAccount>, ApiError> {
    let owner = ensure_user(&state, &headers, UserAction::PublicAccountManage).await?;
    let account = state
        .config_repository
        .create_public_account(
            owner.user_id,
            owner.auth_version,
            body.endpoint_id,
            clean_label(body.label)?,
            Sharing {
                scope: body.sharing_scope.unwrap_or_default(),
                usernames: body.member_usernames.unwrap_or_default(),
            },
            body.api_key.map(clean_key).transpose()?,
        )
        .await
        .map_err(|e| account_error(&state, e))?
        .ok_or_else(|| {
            ApiError::bad_request("destination unavailable or credential type mismatch")
        })?;
    Ok(Json(account.into()))
}
#[utoipa::path(patch,path="/api/v1/me/public-accounts/{account_id}",params(("account_id"=Uuid,Path)),request_body=PublicAccountUpdate,responses((status=200,body=PublicAccount,description="Saved public account")),tag="me")]
pub async fn update_public_account(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<PublicAccountUpdate>,
) -> Result<Json<PublicAccount>, ApiError> {
    let owner = ensure_user(&state, &headers, UserAction::PublicAccountManage).await?;
    let sharing = match (body.sharing_scope, body.member_usernames) {
        (None, None) => None,
        (None, Some(_)) => return Err(ApiError::bad_request("sharing_scope required")),
        (Some(scope), names) => Some(Sharing {
            scope,
            usernames: names.unwrap_or_default(),
        }),
    };
    let change = Change::Owner {
        auth_version: owner.auth_version,
        expected_revision: body.expected_sharing_revision,
        sharing,
        label: body.label.map(clean_label).transpose()?,
        enabled: body.enabled,
        key: body.api_key.map(clean_key).transpose()?,
    };
    let account = state
        .config_repository
        .change_public_account(Some(owner.user_id), id, change)
        .await
        .map_err(|e| account_error(&state, e))?
        .ok_or_else(missing)?;
    Ok(Json(account.into()))
}
#[utoipa::path(delete,path="/api/v1/me/public-accounts/{account_id}",params(("account_id"=Uuid,Path)),responses((status=204,description="Public account deleted")),tag="me")]
pub async fn delete_public_account(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    let owner = own(&state, &headers).await?;
    if !state
        .config_repository
        .delete_public_account(owner, id)
        .await
        .map_err(|e| ApiError::internal(&state, e))?
    {
        return Err(missing());
    }
    Ok(StatusCode::NO_CONTENT)
}
