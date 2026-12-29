use std::collections::HashMap;

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Utc};
use sea_orm::{
    ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect, Set,
    TransactionTrait,
    sea_query::{Expr, OnConflict},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::entities::postgres::{
    provider_endpoints as endpoints, public_account_pools as pools, public_accounts as accounts,
    users,
};
use super::seaorm::postgres_connection;
use super::{
    ConfigRepository, EndpointApiKey, EndpointOAuthToken, EndpointOAuthTokenSet, EndpointPlan,
    EndpointProvider, EndpointRegion, ModelRouteCandidate,
};
use crate::config::NativeApi;
use crate::relay_secrets::RelaySecretManager;

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Binding {
    pub provider: EndpointProvider,
    pub region: Option<EndpointRegion>,
    pub plan: EndpointPlan,
    base_url: String,
    native_api: String,
}

pub(crate) struct Destination {
    pub id: Uuid,
    pub name: String,
    pub enabled: bool,
    pub open: bool,
    pub eligible: bool,
    pub binding: Binding,
}

pub(crate) struct Account {
    pub row: accounts::Model,
    pub binding: Binding,
    pub username: String,
    pub sharing_scope: SharingScope,
    pub member_usernames: Vec<String>,
    pub endpoint_name: String,
    pub endpoint_open: bool,
    pub endpoint_enabled: bool,
}

pub(crate) struct Earnings {
    pub account_id: Option<Uuid>,
    pub total: String,
    pub today: String,
    pub month: String,
    pub count: i64,
}

pub(crate) async fn earnings(pool: &sqlx::PgPool, owner: i64) -> Result<Vec<Earnings>> {
    Ok(
        sqlx::query_file_as!(Earnings, "src/sql/wallet/earnings.sql", owner)
            .fetch_all(pool)
            .await?,
    )
}

#[derive(Clone, Copy, Default, Deserialize, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum SharingScope {
    #[default]
    Private,
    Public,
    Members,
}

pub(crate) struct Sharing {
    pub scope: SharingScope,
    pub usernames: Vec<String>,
}

#[derive(Debug)]
pub(crate) enum SharingError {
    InvalidMembers,
    Stale,
}

impl std::fmt::Display for SharingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidMembers => "invalid account members",
            Self::Stale => "account changed; reload before retrying",
        })
    }
}
impl std::error::Error for SharingError {}

async fn lock_owner(tx: &impl ConnectionTrait, owner: i64, auth_version: Uuid) -> Result<bool> {
    tx.execute_unprepared("LOCK TABLE public.users IN ROW EXCLUSIVE MODE")
        .await?;
    Ok(users::Entity::find_by_id(owner)
        .select_only()
        .column(users::Column::UserId)
        .filter(users::Column::IsActive.eq(true))
        .filter(users::Column::AuthVersion.eq(auth_version))
        .lock_shared()
        .into_tuple::<i64>()
        .one(tx)
        .await?
        .is_some())
}

impl Sharing {
    async fn resolve(
        self,
        db: &impl ConnectionTrait,
        owner: i64,
    ) -> Result<(&'static str, Vec<i64>)> {
        use users::Column as U;
        let names = self
            .usernames
            .iter()
            .map(String::as_str)
            .collect::<std::collections::BTreeSet<_>>();
        if names.iter().any(|name| {
            name.trim() != *name
                || name.contains([
                    '\n', '\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}',
                ])
        }) {
            return Err(SharingError::InvalidMembers.into());
        }
        match self.scope {
            SharingScope::Private if names.is_empty() => return Ok(("private", vec![])),
            SharingScope::Public if names.is_empty() => return Ok(("public", vec![])),
            SharingScope::Members if !names.is_empty() && !names.contains("") => (),
            _ => return Err(SharingError::InvalidMembers.into()),
        }
        let ids = users::Entity::find()
            .select_only()
            .column(U::UserId)
            .filter(U::LoginName.is_in(names.iter().copied()))
            .filter(U::IsActive.eq(true))
            .filter(U::UserId.ne(owner))
            .order_by_asc(U::UserId)
            .lock_shared()
            .into_tuple::<i64>()
            .all(db)
            .await?;
        if ids.len() != names.len() {
            return Err(SharingError::InvalidMembers.into());
        }
        Ok(("members", ids))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct AccountLogin {
    pub owner: i64,
    pub auth_version: Uuid,
    pub revision: Uuid,
}

pub(crate) enum Change {
    Owner {
        label: Option<String>,
        enabled: Option<bool>,
        key: Option<String>,
        sharing: Option<Sharing>,
        auth_version: Uuid,
        expected_revision: Option<Uuid>,
    },
    Moderate(bool),
    Login(EndpointOAuthTokenSet, AccountLogin),
}

fn seal(
    manager: &RelaySecretManager,
    row: &accounts::Model,
    access: &str,
    refresh: Option<&str>,
) -> Result<Value> {
    let payload = serde_json::to_string(&(
        "public-account-v1",
        row.account_id,
        row.endpoint_id,
        row.owner_user_id,
        &row.binding,
        access,
        refresh,
    ))?;
    Ok(serde_json::to_value(manager.encrypt(&payload)?)?)
}

fn unseal(manager: &RelaySecretManager, row: &accounts::Model) -> Result<(String, Option<String>)> {
    let envelope = serde_json::from_value(row.credential.clone().context("missing credential")?)?;
    let (purpose, id, endpoint, owner, binding, access, refresh): (
        String,
        Uuid,
        Uuid,
        i64,
        Value,
        String,
        Option<String>,
    ) = serde_json::from_str(&manager.decrypt(&envelope)?)
        .map_err(|_| anyhow::anyhow!("invalid account credential"))?;
    ensure!(
        purpose == "public-account-v1"
            && id == row.account_id
            && endpoint == row.endpoint_id
            && owner == row.owner_user_id
            && binding == row.binding,
        "account credential binding mismatch"
    );
    Ok((access, refresh))
}

impl ConfigRepository {
    fn account_key(&self) -> Result<&RelaySecretManager> {
        self.account_manager
            .as_ref()
            .context("public account encryption unavailable")
    }

    pub(crate) async fn public_destinations(
        &self,
        ids: Option<&[Uuid]>,
    ) -> Result<HashMap<Uuid, Destination>> {
        Self::destinations_on(&postgres_connection(self.pool()), ids, true).await
    }

    pub(super) async fn destinations_on(
        db: &impl ConnectionTrait,
        ids: Option<&[Uuid]>,
        require_eligible: bool,
    ) -> Result<HashMap<Uuid, Destination>> {
        use endpoints::Column as C;
        let mut query = endpoints::Entity::find()
            .select_only()
            .columns([
                C::EndpointId,
                C::Name,
                C::Enabled,
                C::Provider,
                C::ProviderRegion,
                C::BaseUrl,
                C::NativeApi,
            ])
            .filter(C::Scope.eq("admin"))
            .filter(C::OwnerUserId.is_null());
        if let Some(ids) = ids {
            query = query.filter(C::EndpointId.is_in(ids.to_vec()));
        }
        let rows = query
            .into_tuple::<(Uuid, String, bool, String, Option<String>, String, String)>()
            .all(db)
            .await?;
        if rows.is_empty() {
            return Ok(HashMap::new());
        }
        let pools = pools::Entity::find()
            .filter(pools::Column::EndpointId.is_in(rows.iter().map(|r| r.0)))
            .all(db)
            .await?
            .into_iter()
            .map(|r| (r.endpoint_id, r.binding))
            .collect::<HashMap<_, _>>();
        let subscriptions = super::endpoints::oauth_token_endpoint_ids_on(db, ids).await?;
        let mut result = HashMap::new();
        for (id, name, enabled, provider, region, base_url, native_api) in rows {
            let provider = EndpointProvider::from_str_or_default(&provider);
            let region = match region.as_deref() {
                Some("cn") => Some(EndpointRegion::Cn),
                Some("global") => Some(EndpointRegion::Global),
                None => None,
                _ => continue,
            };
            let Ok(protocol) =
                serde_json::from_value::<NativeApi>(Value::String(native_api.clone()))
            else {
                continue;
            };
            let official = crate::upstream_presets::preset_base_url(
                provider.into(),
                region.map(Into::into),
                protocol.into(),
            );
            let eligible = official == Some(base_url.as_str())
                && (provider == EndpointProvider::Minimax) == region.is_some();
            if require_eligible && !eligible {
                continue;
            }
            let plan = EndpointPlan::resolve(provider, subscriptions.contains(&id));
            let binding = Binding {
                provider,
                region,
                plan,
                base_url,
                native_api,
            };
            let open = pools.get(&id) == Some(&serde_json::to_value(&binding)?);
            result.insert(
                id,
                Destination {
                    id,
                    name,
                    enabled,
                    open,
                    eligible,
                    binding,
                },
            );
        }
        Ok(result)
    }

    pub(crate) async fn set_public_destination(
        &self,
        id: Uuid,
        open: bool,
    ) -> Result<Option<Destination>> {
        let tx = postgres_connection(self.pool()).begin().await?;
        let exists = super::endpoints::lock_endpoint_for_update(&tx, id).await?;
        if !open {
            pools::Entity::delete_by_id(id).exec(&tx).await?;
        }
        let mut destination = if exists {
            Self::destinations_on(&tx, Some(&[id]), open)
                .await?
                .remove(&id)
        } else {
            None
        };
        if open && let Some(dest) = destination.as_mut() {
            self.account_key()?;
            pools::Entity::insert(pools::ActiveModel {
                endpoint_id: Set(id),
                binding: Set(serde_json::to_value(&dest.binding)?),
            })
            .on_conflict(
                OnConflict::column(pools::Column::EndpointId)
                    .update_column(pools::Column::Binding)
                    .to_owned(),
            )
            .exec(&tx)
            .await?;
            dest.open = true;
        }
        tx.commit().await?;
        Ok(destination)
    }

    pub(crate) async fn public_accounts(
        &self,
        owner: Option<i64>,
        id: Option<Uuid>,
        destinations: &HashMap<Uuid, Destination>,
    ) -> Result<Vec<Account>> {
        self.accounts_query(owner, id, destinations, false).await
    }

    async fn accounts_query(
        &self,
        owner: Option<i64>,
        id: Option<Uuid>,
        destinations: &HashMap<Uuid, Destination>,
        include_shared: bool,
    ) -> Result<Vec<Account>> {
        use accounts::Column as C;
        use sea_orm::Condition;
        let db = postgres_connection(self.pool())
            .begin_with_config(
                Some(sea_orm::IsolationLevel::RepeatableRead),
                Some(sea_orm::AccessMode::ReadOnly),
            )
            .await?;
        let mut query = accounts::Entity::find();
        if let Some(viewer) = owner {
            if include_shared {
                let own = C::OwnerUserId.eq(viewer);
                let shared = Condition::all()
                    .add(C::OwnerUserId.ne(viewer))
                    .add(C::Enabled.eq(true))
                    .add(C::AdminDisabled.eq(false))
                    .add(C::Credential.is_not_null())
                    .add(C::InvalidatedAt.is_null())
                    .add(
                        C::OwnerUserId.in_subquery(
                            sea_orm::sea_query::Query::select()
                                .column(users::Column::UserId)
                                .from(users::Entity)
                                .and_where(users::Column::IsActive.eq(true))
                                .to_owned(),
                        ),
                    )
                    .add(
                        Condition::any().add(C::SharingScope.eq("public")).add(
                            Condition::all()
                                .add(C::SharingScope.eq("members"))
                                .add(Expr::cust_with_values(
                                    "$1 = ANY(member_user_ids)",
                                    [viewer],
                                ))
                                .add(Expr::cust_with_values(
                                    "EXISTS (SELECT 1 FROM users WHERE user_id = $1 AND is_active)",
                                    [viewer],
                                )),
                        ),
                    );
                query = query.filter(Condition::any().add(own).add(shared));
            } else {
                query = query.filter(C::OwnerUserId.eq(viewer));
            }
        }
        if let Some(id) = id {
            query = query.filter(C::AccountId.eq(id));
        }
        let rows = query
            .order_by_asc(C::CreatedAt)
            .order_by_asc(C::AccountId)
            .all(&db)
            .await?;
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        let mut user_ids = rows
            .iter()
            .map(|r| r.owner_user_id)
            .collect::<std::collections::HashSet<_>>();
        if owner.is_some() {
            user_ids.extend(rows.iter().flat_map(|r| &r.member_user_ids));
        }
        let names = users::Entity::find()
            .select_only()
            .columns([users::Column::UserId, users::Column::LoginName])
            .filter(users::Column::UserId.is_in(user_ids))
            .into_tuple::<(i64, String)>()
            .all(&db)
            .await?
            .into_iter()
            .collect::<HashMap<_, _>>();
        db.commit().await?;
        rows.into_iter()
            .map(|row| {
                let binding: Binding = serde_json::from_value(row.binding.clone())?;
                let dest = destinations
                    .get(&row.endpoint_id)
                    .filter(|d| d.binding == binding);
                let mut member_usernames = Vec::new();
                if owner.is_some_and(|viewer| viewer == row.owner_user_id) {
                    member_usernames.extend(
                        row.member_user_ids
                            .iter()
                            .filter_map(|id| names.get(id).cloned()),
                    );
                    member_usernames.sort();
                }
                Ok(Account {
                    sharing_scope: serde_json::from_value(Value::String(
                        row.sharing_scope.clone(),
                    ))?,
                    member_usernames,
                    username: names.get(&row.owner_user_id).cloned().unwrap_or_default(),
                    endpoint_name: dest.map(|d| d.name.clone()).unwrap_or_default(),
                    endpoint_open: dest.is_some_and(|d| d.open),
                    endpoint_enabled: dest.is_some_and(|d| d.enabled),
                    row,
                    binding,
                })
            })
            .collect()
    }

    pub(crate) async fn listed_accounts(
        &self,
        owner: Option<i64>,
    ) -> Result<Vec<legacy::ListedAccount>> {
        let destinations = self.all_public_destinations().await?;
        let accounts = self
            .accounts_query(owner, None, &destinations, true)
            .await?;
        let legacy = legacy::list_accounts(self, owner, &destinations).await?;
        let mut listed = accounts
            .into_iter()
            .map(legacy::ListedAccount::Account)
            .collect::<Vec<_>>();
        listed.extend(legacy.into_iter().map(legacy::ListedAccount::Legacy));
        Ok(listed)
    }

    pub(crate) async fn public_account(
        &self,
        owner: Option<i64>,
        id: Uuid,
    ) -> Result<Option<Account>> {
        let destinations = self.public_destinations(None).await?;
        Ok(self
            .public_accounts(owner, Some(id), &destinations)
            .await?
            .pop())
    }

    pub(crate) async fn create_public_account(
        &self,
        owner: i64,
        auth_version: Uuid,
        endpoint: Uuid,
        label: String,
        sharing: Sharing,
        key: Option<String>,
    ) -> Result<Option<Account>> {
        let tx = postgres_connection(self.pool()).begin().await?;
        if !lock_owner(&tx, owner, auth_version).await?
            || endpoints::Entity::find_by_id(endpoint)
                .select_only()
                .column(endpoints::Column::EndpointId)
                .lock_shared()
                .into_tuple::<Uuid>()
                .one(&tx)
                .await?
                .is_none()
        {
            return Ok(None);
        }
        let (sharing_scope, member_user_ids) = sharing.resolve(&tx, owner).await?;
        let Some(dest) = Self::destinations_on(&tx, Some(&[endpoint]), true)
            .await?
            .remove(&endpoint)
        else {
            return Ok(None);
        };
        if !dest.enabled
            || !dest.open
            || (dest.binding.plan == EndpointPlan::PlatformApiKey) != key.is_some()
        {
            return Ok(None);
        }
        let manager = self.account_key()?;
        let id = loop {
            let candidate = Uuid::new_v4();
            if legacy::account_id_available(&tx, candidate).await? {
                break candidate;
            }
        };
        let now = Utc::now();
        let mut row = accounts::Model {
            account_id: id,
            endpoint_id: endpoint,
            owner_user_id: owner,
            sharing_scope: sharing_scope.into(),
            member_user_ids,
            binding: serde_json::to_value(dest.binding)?,
            label,
            enabled: true,
            admin_disabled: false,
            credential: None,
            credential_revision: Uuid::new_v4(),
            expires_at: None,
            invalidated_at: None,
            created_at: now,
            updated_at: now,
        };
        if let Some(key) = key {
            row.credential = Some(seal(manager, &row, &key, None)?);
        }
        accounts::Entity::insert(accounts::ActiveModel::from(row))
            .exec(&tx)
            .await?;
        tx.commit().await?;
        self.public_account(Some(owner), id).await
    }

    pub(crate) async fn change_public_account(
        &self,
        owner: Option<i64>,
        id: Uuid,
        change: Change,
    ) -> Result<Option<Account>> {
        use accounts::Column as C;
        let Some(account) = self.public_account(owner, id).await? else {
            return Ok(None);
        };
        let row = &account.row;
        let tx = postgres_connection(self.pool()).begin().await?;
        let mut update = accounts::Entity::update_many()
            .filter(C::AccountId.eq(id))
            .filter(C::OwnerUserId.eq(row.owner_user_id))
            .col_expr(C::UpdatedAt, Expr::current_timestamp());
        let available = account.endpoint_open && account.endpoint_enabled && !row.admin_disabled;
        match (owner, change) {
            (None, Change::Moderate(disabled)) => {
                update = update.col_expr(C::AdminDisabled, Expr::val(disabled));
            }
            (
                Some(owner),
                Change::Owner {
                    label,
                    enabled,
                    key,
                    sharing,
                    auth_version,
                    expected_revision,
                },
            ) => {
                if !lock_owner(&tx, owner, auth_version).await? {
                    return Ok(None);
                }
                if sharing.is_some() || enabled == Some(true) || key.is_some() {
                    if expected_revision != Some(row.credential_revision) {
                        return Err(SharingError::Stale.into());
                    }
                    update = update.filter(C::CredentialRevision.eq(row.credential_revision));
                }
                if sharing.is_some() || enabled.is_some() || key.is_some() {
                    update = update.col_expr(C::CredentialRevision, Expr::val(Uuid::new_v4()));
                }
                if let Some(sharing) = sharing {
                    let (scope, ids) = sharing.resolve(&tx, owner).await?;
                    update = update
                        .col_expr(C::SharingScope, Expr::val(scope))
                        .col_expr(C::MemberUserIds, Expr::val(ids));
                }
                if let Some(label) = label {
                    update = update.col_expr(C::Label, Expr::val(label));
                }
                if let Some(enabled) = enabled {
                    update = update.col_expr(C::Enabled, Expr::val(enabled));
                }
                if let Some(key) = key {
                    if !available || account.binding.plan != EndpointPlan::PlatformApiKey {
                        return Ok(None);
                    }
                    update = update.filter(C::AdminDisabled.eq(false)).col_expr(
                        C::Credential,
                        Expr::val(seal(self.account_key()?, row, &key, None)?),
                    );
                }
            }
            (Some(owner), Change::Login(token, login)) => {
                if owner != login.owner || !lock_owner(&tx, owner, login.auth_version).await? {
                    return Ok(None);
                }
                update = update.filter(C::CredentialRevision.eq(login.revision));
                if !available || account.binding.plan != EndpointPlan::ChatgptSubscription {
                    return Ok(None);
                }
                let credential = seal(
                    self.account_key()?,
                    row,
                    &token.access_token,
                    Some(&token.refresh_token),
                )?;
                update = update
                    .filter(C::AdminDisabled.eq(false))
                    .col_expr(C::CredentialRevision, Expr::val(Uuid::new_v4()))
                    .col_expr(C::Credential, Expr::val(credential))
                    .col_expr(C::ExpiresAt, Expr::val(token.expires_at))
                    .col_expr(C::InvalidatedAt, Expr::val(None::<DateTime<Utc>>));
            }
            _ => return Ok(None),
        }
        if update.exec(&tx).await?.rows_affected != 1 {
            return Err(SharingError::Stale.into());
        }
        tx.commit().await?;
        self.public_account(owner, id).await
    }

    pub(crate) async fn delete_public_account(&self, owner: i64, id: Uuid) -> Result<bool> {
        Ok(accounts::Entity::delete_many()
            .filter(accounts::Column::AccountId.eq(id))
            .filter(accounts::Column::OwnerUserId.eq(owner))
            .exec(&postgres_connection(self.pool()))
            .await?
            .rows_affected
            == 1)
    }
}

pub(crate) async fn revoke_changed_pools(
    db: &impl ConnectionTrait,
    endpoint_id: Option<Uuid>,
) -> Result<()> {
    let mut query = pools::Entity::find()
        .select_only()
        .column(pools::Column::EndpointId);
    if let Some(id) = endpoint_id {
        query = query.filter(pools::Column::EndpointId.eq(id));
    }
    let ids = query.into_tuple::<Uuid>().all(db).await?;
    if ids.is_empty() {
        return Ok(());
    }
    let destinations = ConfigRepository::destinations_on(db, Some(&ids), true).await?;
    let revoked = ids
        .into_iter()
        .filter(|id| !destinations.get(id).is_some_and(|d| d.open))
        .collect::<Vec<_>>();
    if !revoked.is_empty() {
        pools::Entity::delete_many()
            .filter(pools::Column::EndpointId.is_in(revoked))
            .exec(db)
            .await?;
    }
    Ok(())
}

pub(crate) mod legacy;
mod runtime;
