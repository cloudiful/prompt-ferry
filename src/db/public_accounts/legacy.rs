use std::collections::{HashMap, HashSet};

use anyhow::Result;
use chrono::{DateTime, Utc};
use sea_orm::{
    ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect, Set,
    sea_query::Expr,
};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use super::{Destination, SharingScope};
use crate::{
    db::ConfigRepository,
    db::{
        EndpointApiKey, EndpointOAuthToken, EndpointPlan, EndpointProvider, EndpointRegion,
        entities::postgres::{
            endpoint_api_keys, endpoint_oauth_tokens, provider_endpoints as endpoints,
            public_accounts, upstream_account_owners as owners, users,
        },
        seaorm::{native_error, postgres_connection},
    },
};

pub(crate) const KIND_API_KEY: &str = "api_key";
pub(crate) const KIND_OAUTH: &str = "oauth";
pub(crate) const KIND_LEGACY_API_KEY: &str = "legacy_api_key";

const ACCOUNT_NAMESPACE: [u8; 16] = [
    0x91, 0x4a, 0x5d, 0x6e, 0x37, 0x8b, 0x4c, 0x02, 0xa1, 0x63, 0x9f, 0x2d, 0x4e, 0x7b, 0x8c, 0x10,
];
const REVISION_NAMESPACE: [u8; 16] = [
    0x3c, 0x7e, 0x21, 0x8a, 0x95, 0x4f, 0x4b, 0xc3, 0x86, 0x1d, 0x2a, 0x5f, 0x70, 0x9b, 0x6e, 0x24,
];

fn deterministic_uuid(namespace: &[u8; 16], parts: &[&[u8]]) -> Uuid {
    let mut hasher = Sha256::new();
    hasher.update(namespace);
    for part in parts {
        hasher.update((part.len() as u32).to_be_bytes());
        hasher.update(part);
    }
    let digest = hasher.finalize();
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x50;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes)
}

pub(crate) fn oauth_revision(endpoint_id: Uuid) -> Uuid {
    deterministic_uuid(&REVISION_NAMESPACE, &[b"oauth", endpoint_id.as_bytes()])
}

pub(crate) fn api_key_revision(endpoint_id: Uuid, key_id: Uuid) -> Uuid {
    deterministic_uuid(
        &REVISION_NAMESPACE,
        &[b"api_key", endpoint_id.as_bytes(), key_id.as_bytes()],
    )
}

pub(crate) fn single_key_revision(endpoint_id: Uuid) -> Uuid {
    deterministic_uuid(
        &REVISION_NAMESPACE,
        &[b"legacy_api_key", endpoint_id.as_bytes()],
    )
}

pub(crate) fn is_legacy_oauth_key(key: &EndpointApiKey, endpoint_id: Uuid) -> bool {
    key.contributor_user_id.is_some()
        && !key.key_id.is_nil()
        && key.api_key.is_empty()
        && key.credential_revision == Some(oauth_revision(endpoint_id))
}

pub(crate) fn is_legacy_credential(key: &EndpointApiKey, endpoint_id: Uuid) -> bool {
    if key.contributor_user_id.is_none() {
        return false;
    }
    let Some(revision) = key.credential_revision else {
        return false;
    };
    if key.api_key.is_empty() {
        return revision == oauth_revision(endpoint_id);
    }
    revision == api_key_revision(endpoint_id, key.key_id)
        || revision == single_key_revision(endpoint_id)
}

pub(crate) struct LegacyAccount {
    pub account_id: Uuid,
    pub endpoint_id: Uuid,
    pub owner_user_id: Option<i64>,
    pub owner_username: Option<String>,
    pub endpoint_name: String,
    pub endpoint_open: bool,
    pub endpoint_enabled: bool,
    pub provider: EndpointProvider,
    pub provider_region: Option<EndpointRegion>,
    pub plan: EndpointPlan,
    pub label: String,
    pub enabled: bool,
    pub sharing_scope: SharingScope,
    pub credential_revision: Uuid,
    pub has_credential: bool,
    pub expires_at: Option<DateTime<Utc>>,
    pub invalidated_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

pub(crate) enum ListedAccount {
    Account(super::Account),
    Legacy(LegacyAccount),
}

async fn resolve_owner<C: ConnectionTrait>(db: &C) -> Result<Option<i64>> {
    use users::Column as U;
    let exact = users::Entity::find()
        .select_only()
        .column(U::UserId)
        .filter(U::LoginName.eq("admin"))
        .filter(U::IsAdmin.eq(true))
        .filter(U::IsActive.eq(true))
        .into_tuple::<i64>()
        .one(db)
        .await
        .map_err(native_error)?;
    if exact.is_some() {
        return Ok(exact);
    }
    let admins = users::Entity::find()
        .select_only()
        .column(U::UserId)
        .filter(U::IsAdmin.eq(true))
        .filter(U::IsActive.eq(true))
        .order_by_asc(U::UserId)
        .limit(2)
        .into_tuple::<i64>()
        .all(db)
        .await
        .map_err(native_error)?;
    Ok(match admins.as_slice() {
        [id] => Some(*id),
        _ => None,
    })
}

async fn public_account_id_taken<C: ConnectionTrait>(db: &C, id: Uuid) -> Result<bool> {
    use public_accounts::Column as A;
    Ok(public_accounts::Entity::find()
        .select_only()
        .column(A::AccountId)
        .filter(A::AccountId.eq(id))
        .into_tuple::<Uuid>()
        .one(db)
        .await
        .map_err(native_error)?
        .is_some())
}

async fn endpoint_id_taken<C: ConnectionTrait>(db: &C, id: Uuid) -> Result<bool> {
    use endpoints::Column as E;
    Ok(endpoints::Entity::find()
        .select_only()
        .column(E::EndpointId)
        .filter(E::EndpointId.eq(id))
        .into_tuple::<Uuid>()
        .one(db)
        .await
        .map_err(native_error)?
        .is_some())
}

async fn owner_account_id_taken<C: ConnectionTrait>(db: &C, id: Uuid) -> Result<bool> {
    use owners::Column as O;
    Ok(owners::Entity::find()
        .select_only()
        .column(O::AccountId)
        .filter(O::AccountId.eq(id))
        .into_tuple::<Uuid>()
        .one(db)
        .await
        .map_err(native_error)?
        .is_some())
}

async fn api_key_id_taken<C: ConnectionTrait>(db: &C, id: Uuid) -> Result<bool> {
    use endpoint_api_keys::Column as K;
    Ok(endpoint_api_keys::Entity::find()
        .select_only()
        .column(K::KeyId)
        .filter(K::KeyId.eq(id))
        .into_tuple::<Uuid>()
        .one(db)
        .await
        .map_err(native_error)?
        .is_some())
}

pub(crate) async fn account_id_available<C: ConnectionTrait>(db: &C, id: Uuid) -> Result<bool> {
    if id.is_nil() {
        return Ok(false);
    }
    if endpoint_id_taken(db, id).await? || public_account_id_taken(db, id).await? {
        return Ok(false);
    }
    if owner_account_id_taken(db, id).await? || api_key_id_taken(db, id).await? {
        return Ok(false);
    }
    Ok(true)
}

async fn generated_account_id<C: ConnectionTrait>(
    db: &C,
    kind: &str,
    endpoint_id: Uuid,
) -> Result<Option<Uuid>> {
    for attempt in 0..32_u32 {
        let attempt = attempt.to_be_bytes();
        let candidate = deterministic_uuid(
            &ACCOUNT_NAMESPACE,
            &[kind.as_bytes(), endpoint_id.as_bytes(), &attempt],
        );
        if account_id_available(db, candidate).await? {
            return Ok(Some(candidate));
        }
    }
    Ok(None)
}

async fn insert_owner<C: ConnectionTrait>(
    db: &C,
    account_id: Uuid,
    endpoint_id: Uuid,
    kind: &str,
    credential_id: Uuid,
    owner_user_id: Option<i64>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
) -> Result<bool> {
    let existing = owners::Entity::find()
        .select_only()
        .column(owners::Column::AccountId)
        .filter(owners::Column::CredentialKind.eq(kind))
        .filter(owners::Column::CredentialId.eq(credential_id))
        .into_tuple::<Uuid>()
        .one(db)
        .await
        .map_err(native_error)?;
    if existing.is_some() {
        return Ok(false);
    }
    owners::Entity::insert(owners::ActiveModel {
        account_id: Set(account_id),
        endpoint_id: Set(endpoint_id),
        credential_kind: Set(kind.to_string()),
        credential_id: Set(credential_id),
        owner_user_id: Set(owner_user_id),
        created_at: Set(created_at),
        updated_at: Set(updated_at),
    })
    .exec(db)
    .await
    .map_err(native_error)?;
    Ok(true)
}

pub(crate) async fn initialize_missing<C: ConnectionTrait>(db: &C) -> Result<()> {
    use endpoints::Column as E;
    let admin_endpoints = endpoints::Entity::find()
        .filter(E::Scope.eq("admin"))
        .filter(E::OwnerUserId.is_null())
        .all(db)
        .await
        .map_err(native_error)?;
    if admin_endpoints.is_empty() {
        return Ok(());
    }
    let endpoint_ids = admin_endpoints
        .iter()
        .map(|endpoint| endpoint.endpoint_id)
        .collect::<Vec<_>>();
    let endpoint_set = endpoint_ids.iter().copied().collect::<HashSet<_>>();
    let owner = resolve_owner(db).await?;

    let existing = owners::Entity::find()
        .filter(owners::Column::EndpointId.is_in(endpoint_ids.clone()))
        .all(db)
        .await
        .map_err(native_error)?;
    let existing_keys = existing
        .iter()
        .map(|row| (row.credential_kind.as_str(), row.credential_id))
        .collect::<HashSet<_>>();

    let keys = endpoint_api_keys::Entity::find()
        .filter(endpoint_api_keys::Column::EndpointId.is_in(endpoint_ids.clone()))
        .all(db)
        .await
        .map_err(native_error)?;
    for key in keys {
        if key.key_id.is_nil()
            || key.key_id == key.endpoint_id
            || !endpoint_set.contains(&key.endpoint_id)
            || existing_keys.contains(&(KIND_API_KEY, key.key_id))
        {
            continue;
        }
        if !public_account_id_taken(db, key.key_id).await?
            && !endpoint_id_taken(db, key.key_id).await?
            && !owner_account_id_taken(db, key.key_id).await?
        {
            insert_owner(
                db,
                key.key_id,
                key.endpoint_id,
                KIND_API_KEY,
                key.key_id,
                owner,
                key.created_at,
                key.updated_at,
            )
            .await?;
        }
    }

    let oauth_tokens = endpoint_oauth_tokens::Entity::find()
        .filter(endpoint_oauth_tokens::Column::EndpointId.is_in(endpoint_ids.clone()))
        .all(db)
        .await
        .map_err(native_error)?;
    for token in oauth_tokens {
        if !endpoint_set.contains(&token.endpoint_id)
            || existing_keys.contains(&(KIND_OAUTH, token.endpoint_id))
        {
            continue;
        }
        if let Some(account_id) = generated_account_id(db, KIND_OAUTH, token.endpoint_id).await? {
            insert_owner(
                db,
                account_id,
                token.endpoint_id,
                KIND_OAUTH,
                token.endpoint_id,
                owner,
                token.created_at,
                token.updated_at,
            )
            .await?;
        }
    }

    let keyed_endpoints = endpoint_api_keys::Entity::find()
        .select_only()
        .column(endpoint_api_keys::Column::EndpointId)
        .filter(endpoint_api_keys::Column::EndpointId.is_in(endpoint_ids.clone()))
        .into_tuple::<Uuid>()
        .all(db)
        .await
        .map_err(native_error)?
        .into_iter()
        .collect::<HashSet<_>>();
    for endpoint in admin_endpoints {
        if endpoint.api_key.trim().is_empty()
            || keyed_endpoints.contains(&endpoint.endpoint_id)
            || existing_keys.contains(&(KIND_LEGACY_API_KEY, endpoint.endpoint_id))
        {
            continue;
        }
        if let Some(account_id) =
            generated_account_id(db, KIND_LEGACY_API_KEY, endpoint.endpoint_id).await?
        {
            insert_owner(
                db,
                account_id,
                endpoint.endpoint_id,
                KIND_LEGACY_API_KEY,
                endpoint.endpoint_id,
                owner,
                endpoint.created_at,
                endpoint.updated_at,
            )
            .await?;
        }
    }
    Ok(())
}

pub(crate) async fn initialize_pool(pool: &PgPool) -> Result<()> {
    initialize_missing(&postgres_connection(pool)).await
}

pub(crate) async fn legacy_api_key_account_id<C: ConnectionTrait>(
    db: &C,
    endpoint_id: Uuid,
) -> Result<Option<Uuid>> {
    use owners::Column as O;
    owners::Entity::find()
        .select_only()
        .column(O::AccountId)
        .filter(O::EndpointId.eq(endpoint_id))
        .filter(O::CredentialKind.eq(KIND_LEGACY_API_KEY))
        .filter(O::CredentialId.eq(endpoint_id))
        .into_tuple::<Uuid>()
        .one(db)
        .await
        .map_err(native_error)
}

pub(crate) async fn sync_endpoint_owners<C: ConnectionTrait>(
    db: &C,
    endpoint_id: Uuid,
) -> Result<()> {
    let Some(endpoint) = endpoints::Entity::find_by_id(endpoint_id)
        .one(db)
        .await
        .map_err(native_error)?
    else {
        return Ok(());
    };
    if endpoint.scope != "admin" || endpoint.owner_user_id.is_some() {
        owners::Entity::delete_many()
            .filter(owners::Column::EndpointId.eq(endpoint_id))
            .exec(db)
            .await
            .map_err(native_error)?;
        return Ok(());
    }
    let owner = resolve_owner(db).await?;
    let keys = endpoint_api_keys::Entity::find()
        .filter(endpoint_api_keys::Column::EndpointId.eq(endpoint_id))
        .all(db)
        .await
        .map_err(native_error)?;
    let key_ids = keys
        .iter()
        .map(|key| key.key_id)
        .filter(|id| !id.is_nil())
        .collect::<Vec<_>>();
    let key_ids_set = key_ids.iter().copied().collect::<HashSet<_>>();
    let legacy_rows = owners::Entity::find()
        .filter(owners::Column::EndpointId.eq(endpoint_id))
        .filter(owners::Column::CredentialKind.eq(KIND_LEGACY_API_KEY))
        .filter(owners::Column::CredentialId.eq(endpoint_id))
        .all(db)
        .await
        .map_err(native_error)?;
    for row in legacy_rows {
        if !key_ids_set.contains(&row.account_id) {
            continue;
        }
        owners::Entity::update_many()
            .col_expr(owners::Column::CredentialKind, Expr::value(KIND_API_KEY))
            .col_expr(owners::Column::CredentialId, Expr::value(row.account_id))
            .col_expr(owners::Column::UpdatedAt, Expr::current_timestamp())
            .filter(owners::Column::AccountId.eq(row.account_id))
            .filter(owners::Column::EndpointId.eq(endpoint_id))
            .filter(owners::Column::CredentialKind.eq(KIND_LEGACY_API_KEY))
            .exec(db)
            .await
            .map_err(native_error)?;
    }
    let mut delete_keys = owners::Entity::delete_many()
        .filter(owners::Column::EndpointId.eq(endpoint_id))
        .filter(owners::Column::CredentialKind.eq(KIND_API_KEY));
    if !key_ids.is_empty() {
        delete_keys = delete_keys.filter(owners::Column::CredentialId.is_not_in(key_ids.clone()));
    }
    delete_keys.exec(db).await.map_err(native_error)?;

    let existing = owners::Entity::find()
        .filter(owners::Column::EndpointId.eq(endpoint_id))
        .all(db)
        .await
        .map_err(native_error)?;
    let existing_creds = existing
        .iter()
        .map(|row| (row.credential_kind.as_str(), row.credential_id))
        .collect::<HashSet<_>>();
    for key in &keys {
        if key.key_id.is_nil()
            || key.key_id == endpoint_id
            || existing_creds.contains(&(KIND_API_KEY, key.key_id))
            || public_account_id_taken(db, key.key_id).await?
            || endpoint_id_taken(db, key.key_id).await?
            || owner_account_id_taken(db, key.key_id).await?
        {
            continue;
        }
        insert_owner(
            db,
            key.key_id,
            endpoint_id,
            KIND_API_KEY,
            key.key_id,
            owner,
            key.created_at,
            key.updated_at,
        )
        .await?;
    }

    if key_ids.is_empty() && !endpoint.api_key.trim().is_empty() {
        if !existing_creds.contains(&(KIND_LEGACY_API_KEY, endpoint_id))
            && let Some(account_id) =
                generated_account_id(db, KIND_LEGACY_API_KEY, endpoint_id).await?
        {
            insert_owner(
                db,
                account_id,
                endpoint_id,
                KIND_LEGACY_API_KEY,
                endpoint_id,
                owner,
                endpoint.created_at,
                endpoint.updated_at,
            )
            .await?;
        }
    } else {
        owners::Entity::delete_many()
            .filter(owners::Column::EndpointId.eq(endpoint_id))
            .filter(owners::Column::CredentialKind.eq(KIND_LEGACY_API_KEY))
            .exec(db)
            .await
            .map_err(native_error)?;
    }

    if !existing_creds.contains(&(KIND_OAUTH, endpoint_id))
        && let Some(token) = endpoint_oauth_tokens::Entity::find_by_id(endpoint_id)
            .one(db)
            .await
            .map_err(native_error)?
        && (token.access_token.is_some() || token.refresh_token.is_some())
        && let Some(account_id) = generated_account_id(db, KIND_OAUTH, endpoint_id).await?
    {
        insert_owner(
            db,
            account_id,
            endpoint_id,
            KIND_OAUTH,
            endpoint_id,
            owner,
            token.created_at,
            token.updated_at,
        )
        .await?;
    }
    Ok(())
}

pub(crate) async fn hydrate_credentials<C: ConnectionTrait>(
    db: &C,
    endpoint_ids: &[Uuid],
    keys_by_endpoint: &mut HashMap<Uuid, Vec<EndpointApiKey>>,
) -> Result<()> {
    if endpoint_ids.is_empty() {
        return Ok(());
    }
    use endpoints::Column as E;
    let endpoints = endpoints::Entity::find()
        .filter(E::EndpointId.is_in(endpoint_ids.to_vec()))
        .filter(E::Scope.eq("admin"))
        .filter(E::OwnerUserId.is_null())
        .all(db)
        .await
        .map_err(native_error)?;
    if endpoints.is_empty() {
        return Ok(());
    }
    let admin_ids = endpoints
        .iter()
        .map(|endpoint| endpoint.endpoint_id)
        .collect::<Vec<_>>();
    let ownership = owners::Entity::find()
        .filter(owners::Column::EndpointId.is_in(admin_ids.clone()))
        .all(db)
        .await
        .map_err(native_error)?;
    let api_owners = ownership
        .iter()
        .filter(|row| row.credential_kind == KIND_API_KEY)
        .map(|row| ((row.endpoint_id, row.credential_id), row))
        .collect::<HashMap<_, _>>();
    let oauth_owners = ownership
        .iter()
        .filter(|row| row.credential_kind == KIND_OAUTH)
        .map(|row| (row.endpoint_id, row))
        .collect::<HashMap<_, _>>();
    let single_owners = ownership
        .iter()
        .filter(|row| row.credential_kind == KIND_LEGACY_API_KEY)
        .map(|row| (row.endpoint_id, row))
        .collect::<HashMap<_, _>>();
    use endpoint_oauth_tokens::Column as T;
    let oauth_tokens = endpoint_oauth_tokens::Entity::find()
        .select_only()
        .columns([T::EndpointId, T::CreatedAt, T::UpdatedAt])
        .filter(T::EndpointId.is_in(admin_ids))
        .filter(T::RefreshToken.is_not_null())
        .into_tuple::<(Uuid, DateTime<Utc>, DateTime<Utc>)>()
        .all(db)
        .await
        .map_err(native_error)?
        .into_iter()
        .map(|(endpoint_id, created_at, updated_at)| (endpoint_id, (created_at, updated_at)))
        .collect::<HashMap<_, _>>();

    for endpoint in endpoints {
        let entries = keys_by_endpoint.entry(endpoint.endpoint_id).or_default();
        for key in entries.iter_mut() {
            if let Some(row) = api_owners.get(&(endpoint.endpoint_id, key.key_id))
                && let Some(owner) = row.owner_user_id
            {
                key.contributor_user_id = Some(owner);
                key.credential_revision = Some(api_key_revision(endpoint.endpoint_id, key.key_id));
            }
        }
        let has_key_rows = !entries.is_empty();
        if !has_key_rows && !endpoint.api_key.trim().is_empty() {
            let row = single_owners.get(&endpoint.endpoint_id);
            let owner = row.and_then(|row| row.owner_user_id);
            let revision = match owner {
                Some(_) => Some(single_key_revision(endpoint.endpoint_id)),
                None => None,
            };
            entries.push(EndpointApiKey {
                contributor_user_id: owner,
                credential_revision: revision,
                key_id: row.map(|row| row.account_id).unwrap_or(Uuid::nil()),
                endpoint_id: endpoint.endpoint_id,
                key_label: endpoint.name.clone(),
                api_key: endpoint.api_key.clone(),
                position: 0,
                enabled: true,
                created_at: endpoint.created_at,
                updated_at: endpoint.updated_at,
            });
        }
        if let Some((created_at, updated_at)) = oauth_tokens.get(&endpoint.endpoint_id)
            && let Some(row) = oauth_owners.get(&endpoint.endpoint_id)
            && let Some(owner) = row.owner_user_id
            && !row.account_id.is_nil()
            && row.account_id != endpoint.endpoint_id
            && !entries.iter().any(|key| key.key_id == row.account_id)
        {
            entries.push(EndpointApiKey {
                contributor_user_id: Some(owner),
                credential_revision: Some(oauth_revision(endpoint.endpoint_id)),
                key_id: row.account_id,
                endpoint_id: endpoint.endpoint_id,
                key_label: endpoint.name.clone(),
                api_key: String::new(),
                position: i32::MAX,
                enabled: true,
                created_at: *created_at,
                updated_at: *updated_at,
            });
        }
    }
    Ok(())
}

pub(crate) async fn legacy_contribution_available<C: ConnectionTrait>(
    db: &C,
    endpoint_id: Uuid,
    account_id: Uuid,
    owner_user_id: i64,
) -> Result<bool> {
    use owners::Column as O;
    let Some(row) = owners::Entity::find()
        .filter(O::AccountId.eq(account_id))
        .filter(O::EndpointId.eq(endpoint_id))
        .filter(O::OwnerUserId.eq(owner_user_id))
        .one(db)
        .await
        .map_err(native_error)?
    else {
        return Ok(false);
    };
    use endpoints::Column as E;
    let endpoint_enabled = endpoints::Entity::find_by_id(endpoint_id)
        .select_only()
        .column(E::Enabled)
        .filter(E::Scope.eq("admin"))
        .filter(E::OwnerUserId.is_null())
        .into_tuple::<bool>()
        .one(db)
        .await
        .map_err(native_error)?;
    if endpoint_enabled != Some(true) {
        return Ok(false);
    }
    match row.credential_kind.as_str() {
        KIND_API_KEY => {
            use endpoint_api_keys::Column as K;
            let key = endpoint_api_keys::Entity::find_by_id(row.credential_id)
                .select_only()
                .columns([K::EndpointId, K::Enabled, K::ApiKey])
                .filter(K::EndpointId.eq(endpoint_id))
                .into_tuple::<(Uuid, bool, String)>()
                .one(db)
                .await
                .map_err(native_error)?;
            Ok(key.is_some_and(|(_, enabled, secret)| enabled && !secret.trim().is_empty()))
        }
        KIND_LEGACY_API_KEY => {
            let endpoint = endpoints::Entity::find_by_id(endpoint_id)
                .select_only()
                .column(E::ApiKey)
                .into_tuple::<String>()
                .one(db)
                .await
                .map_err(native_error)?;
            if !endpoint.is_some_and(|secret| !secret.trim().is_empty()) {
                return Ok(false);
            }
            let has_keys = endpoint_api_keys::Entity::find()
                .select_only()
                .column(endpoint_api_keys::Column::KeyId)
                .filter(endpoint_api_keys::Column::EndpointId.eq(endpoint_id))
                .into_tuple::<Uuid>()
                .one(db)
                .await
                .map_err(native_error)?
                .is_some();
            Ok(!has_keys)
        }
        KIND_OAUTH => {
            use endpoint_oauth_tokens::Column as T;
            let token = endpoint_oauth_tokens::Entity::find_by_id(endpoint_id)
                .select_only()
                .columns([T::AccessToken, T::RefreshToken, T::InvalidatedAt])
                .into_tuple::<(Option<String>, Option<String>, Option<DateTime<Utc>>)>()
                .one(db)
                .await
                .map_err(native_error)?;
            Ok(token.is_some_and(|(access, refresh, invalidated)| {
                access.is_some() && refresh.is_some() && invalidated.is_none()
            }))
        }
        _ => Ok(false),
    }
}

pub(crate) async fn legacy_oauth_token_at<C: ConnectionTrait>(
    db: &C,
    endpoint_id: Uuid,
    account_id: Uuid,
    owner_user_id: i64,
) -> Result<Option<EndpointOAuthToken>> {
    use owners::Column as O;
    let valid = owners::Entity::find()
        .select_only()
        .column(O::AccountId)
        .filter(O::AccountId.eq(account_id))
        .filter(O::EndpointId.eq(endpoint_id))
        .filter(O::CredentialKind.eq(KIND_OAUTH))
        .filter(O::OwnerUserId.eq(owner_user_id))
        .into_tuple::<Uuid>()
        .one(db)
        .await
        .map_err(native_error)?
        .is_some();
    if !valid {
        return Ok(None);
    }
    use endpoint_oauth_tokens::Column as T;
    let row = endpoint_oauth_tokens::Entity::find_by_id(endpoint_id)
        .select_only()
        .columns([
            T::AccessToken,
            T::RefreshToken,
            T::ExpiresAt,
            T::InvalidatedAt,
        ])
        .into_tuple::<(
            Option<String>,
            Option<String>,
            Option<DateTime<Utc>>,
            Option<DateTime<Utc>>,
        )>()
        .one(db)
        .await
        .map_err(native_error)?;
    let Some((Some(access_token), Some(refresh_token), expires_at, invalidated_at)) = row else {
        return Ok(None);
    };
    Ok(Some(EndpointOAuthToken {
        contributed: false,
        endpoint_id,
        access_token,
        refresh_token,
        expires_at,
        invalidated_at,
    }))
}

impl ConfigRepository {
    pub(crate) async fn legacy_contribution_available(
        &self,
        endpoint_id: Uuid,
        account_id: Uuid,
        owner_user_id: i64,
    ) -> Result<bool> {
        legacy_contribution_available(
            &postgres_connection(self.pool()),
            endpoint_id,
            account_id,
            owner_user_id,
        )
        .await
    }

    pub(crate) async fn legacy_oauth_token_at(
        &self,
        endpoint_id: Uuid,
        account_id: Uuid,
        owner_user_id: i64,
    ) -> Result<Option<EndpointOAuthToken>> {
        legacy_oauth_token_at(
            &postgres_connection(self.pool()),
            endpoint_id,
            account_id,
            owner_user_id,
        )
        .await
    }

    pub(crate) async fn all_public_destinations(&self) -> Result<HashMap<Uuid, Destination>> {
        super::ConfigRepository::destinations_on(&postgres_connection(self.pool()), None, false)
            .await
    }
}

pub(crate) async fn list_accounts(
    repository: &ConfigRepository,
    viewer: Option<i64>,
    destinations: &HashMap<Uuid, Destination>,
) -> Result<Vec<LegacyAccount>> {
    if destinations.is_empty() {
        return Ok(Vec::new());
    }
    let db = postgres_connection(repository.pool());
    let endpoint_ids = destinations.keys().copied().collect::<Vec<_>>();
    let endpoints = endpoints::Entity::find()
        .filter(endpoints::Column::EndpointId.is_in(endpoint_ids.clone()))
        .all(&db)
        .await
        .map_err(native_error)?;
    let endpoint_models = endpoints
        .into_iter()
        .map(|endpoint| (endpoint.endpoint_id, endpoint))
        .collect::<HashMap<_, _>>();
    let keys = endpoint_api_keys::Entity::find()
        .filter(endpoint_api_keys::Column::EndpointId.is_in(endpoint_ids.clone()))
        .all(&db)
        .await
        .map_err(native_error)?;
    let keys_by_endpoint = keys
        .into_iter()
        .map(|key| ((key.endpoint_id, key.key_id), key))
        .collect::<HashMap<_, _>>();
    let keyed_endpoints = keys_by_endpoint
        .keys()
        .map(|(endpoint_id, _)| *endpoint_id)
        .collect::<HashSet<_>>();
    let oauth_tokens = endpoint_oauth_tokens::Entity::find()
        .filter(endpoint_oauth_tokens::Column::EndpointId.is_in(endpoint_ids.clone()))
        .all(&db)
        .await
        .map_err(native_error)?
        .into_iter()
        .map(|token| (token.endpoint_id, token))
        .collect::<HashMap<_, _>>();
    let rows = owners::Entity::find()
        .filter(owners::Column::EndpointId.is_in(endpoint_ids))
        .order_by_asc(owners::Column::CreatedAt)
        .order_by_asc(owners::Column::AccountId)
        .all(&db)
        .await
        .map_err(native_error)?;
    let owner_ids = rows
        .iter()
        .filter_map(|row| row.owner_user_id)
        .collect::<HashSet<_>>();
    let names = users::Entity::find()
        .select_only()
        .columns([users::Column::UserId, users::Column::LoginName])
        .filter(users::Column::UserId.is_in(owner_ids))
        .into_tuple::<(i64, String)>()
        .all(&db)
        .await
        .map_err(native_error)?
        .into_iter()
        .collect::<HashMap<_, _>>();

    let mut listed = Vec::new();
    for row in rows {
        let Some(destination) = destinations.get(&row.endpoint_id) else {
            continue;
        };
        let Some(endpoint) = endpoint_models.get(&row.endpoint_id) else {
            continue;
        };
        let owner_user_id = row.owner_user_id.filter(|owner| names.contains_key(owner));
        let owner_username = owner_user_id.and_then(|owner| names.get(&owner).cloned());
        let mut account = match row.credential_kind.as_str() {
            KIND_API_KEY => {
                let Some(key) = keys_by_endpoint.get(&(row.endpoint_id, row.credential_id)) else {
                    continue;
                };
                let label = if key.key_label.trim().is_empty() {
                    destination.name.clone()
                } else {
                    key.key_label.clone()
                };
                LegacyAccount {
                    account_id: row.account_id,
                    endpoint_id: row.endpoint_id,
                    owner_user_id,
                    owner_username,
                    endpoint_name: destination.name.clone(),
                    endpoint_open: destination.open,
                    endpoint_enabled: destination.enabled,
                    provider: destination.binding.provider,
                    provider_region: destination.binding.region,
                    plan: EndpointPlan::PlatformApiKey,
                    label,
                    enabled: key.enabled,
                    sharing_scope: SharingScope::Public,
                    credential_revision: row.account_id,
                    has_credential: true,
                    expires_at: None,
                    invalidated_at: None,
                    created_at: key.created_at,
                    updated_at: key.updated_at,
                }
            }
            KIND_LEGACY_API_KEY => {
                if keyed_endpoints.contains(&row.endpoint_id) || endpoint.api_key.trim().is_empty()
                {
                    continue;
                }
                LegacyAccount {
                    account_id: row.account_id,
                    endpoint_id: row.endpoint_id,
                    owner_user_id,
                    owner_username,
                    endpoint_name: destination.name.clone(),
                    endpoint_open: destination.open,
                    endpoint_enabled: destination.enabled,
                    provider: destination.binding.provider,
                    provider_region: destination.binding.region,
                    plan: EndpointPlan::PlatformApiKey,
                    label: destination.name.clone(),
                    enabled: true,
                    sharing_scope: SharingScope::Public,
                    credential_revision: row.account_id,
                    has_credential: true,
                    expires_at: None,
                    invalidated_at: None,
                    created_at: endpoint.created_at,
                    updated_at: endpoint.updated_at,
                }
            }
            KIND_OAUTH => {
                let Some(token) = oauth_tokens.get(&row.endpoint_id) else {
                    continue;
                };
                if token.refresh_token.is_none() || token.access_token.is_none() {
                    continue;
                }
                LegacyAccount {
                    account_id: row.account_id,
                    endpoint_id: row.endpoint_id,
                    owner_user_id,
                    owner_username,
                    endpoint_name: destination.name.clone(),
                    endpoint_open: destination.open,
                    endpoint_enabled: destination.enabled,
                    provider: destination.binding.provider,
                    provider_region: destination.binding.region,
                    plan: EndpointPlan::ChatgptSubscription,
                    label: destination.name.clone(),
                    enabled: true,
                    sharing_scope: SharingScope::Public,
                    credential_revision: row.account_id,
                    has_credential: true,
                    expires_at: token.expires_at,
                    invalidated_at: token.invalidated_at,
                    created_at: token.created_at,
                    updated_at: token.updated_at,
                }
            }
            _ => continue,
        };
        if let Some(viewer) = viewer {
            let own = account.owner_user_id == Some(viewer);
            let usable = account.endpoint_enabled
                && account.enabled
                && account.invalidated_at.is_none()
                && account.has_credential;
            if !own && !usable {
                continue;
            }
        }
        account.owner_username = account
            .owner_user_id
            .and_then(|owner| names.get(&owner).cloned());
        listed.push(account);
    }
    Ok(listed)
}
