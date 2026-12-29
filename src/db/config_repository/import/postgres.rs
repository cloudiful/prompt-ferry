//! PostgreSQL configuration import.
//!
//! Replaces the restorable configuration domains inside one transaction. Every
//! statement is built dynamically because the archive carries arbitrary row
//! counts and the destination is a fixed, known table set; values are always
//! bound, never interpolated. Deleting and re-inserting the archive's rows
//! (with their original identifiers) makes the destination match the archive
//! while leaving request/usage/billing/session rows untouched.
//!
//! The domain inserts that live outside this file (routes targets, MCP,
//! settings, redaction) share the same transaction through
//! [`super::postgres_domains`].

use anyhow::{Context, Result};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QuerySelect, Set};
use sqlx::{PgConnection, Postgres, QueryBuilder};
use uuid::Uuid;

use super::super::snapshot::{
    EndpointSnapshot, LegacyAccountSnapshot, ModelRouteSnapshot, SnapshotDomains,
};
use super::{ImportError, postgres_domains};
use crate::db::entities::postgres::model_endpoint_rules;
use crate::db::seaorm::PostgresNativeConnection;

const USER_ID_SEQUENCE: &str = "public.users_user_id_seq";
const CLIENT_KEY_ID_SEQUENCE: &str = "public.client_keys_key_id_seq";

/// Child-before-parent order; deleting an MCP server or endpoint first keeps
/// the cascade graph simple and never touches non-configuration tables.
const DELETE_ORDER: [&str; 11] = [
    "upstream_account_owners",
    "mcp_credentials",
    "mcp_servers",
    "model_route_targets",
    "model_endpoint_rules",
    "endpoint_api_keys",
    "endpoint_oauth_tokens",
    "provider_endpoints",
    "client_keys",
    "user_redaction_configs",
    "users",
];

struct LegacyOwnershipDescriptor {
    kind: &'static str,
    endpoint_id: Uuid,
    credential_id: Uuid,
    explicit: Option<LegacyAccountSnapshot>,
    legacy_secret: Option<String>,
}

fn legacy_ownership_descriptors(domains: &SnapshotDomains) -> Vec<LegacyOwnershipDescriptor> {
    let mut descriptors = Vec::new();
    for endpoint in &domains.endpoints {
        if endpoint.scope != "admin" || endpoint.owner_user_id.is_some() {
            continue;
        }
        for key in &endpoint.api_keys {
            descriptors.push(LegacyOwnershipDescriptor {
                kind: crate::db::public_accounts::legacy::KIND_API_KEY,
                endpoint_id: endpoint.endpoint_id,
                credential_id: key.key_id,
                explicit: key.legacy_account.clone(),
                legacy_secret: None,
            });
        }
        if let Some(oauth) = &endpoint.oauth {
            descriptors.push(LegacyOwnershipDescriptor {
                kind: crate::db::public_accounts::legacy::KIND_OAUTH,
                endpoint_id: endpoint.endpoint_id,
                credential_id: endpoint.endpoint_id,
                explicit: oauth.legacy_account.clone(),
                legacy_secret: None,
            });
        }
        if endpoint.api_keys.is_empty()
            && endpoint
                .api_key
                .as_deref()
                .is_some_and(|key| !key.trim().is_empty())
        {
            descriptors.push(LegacyOwnershipDescriptor {
                kind: crate::db::public_accounts::legacy::KIND_LEGACY_API_KEY,
                endpoint_id: endpoint.endpoint_id,
                credential_id: endpoint.endpoint_id,
                explicit: endpoint.legacy_api_key_account.clone(),
                legacy_secret: endpoint.api_key.clone(),
            });
        }
    }
    descriptors
}

pub(super) async fn apply(
    pool: &sqlx::PgPool,
    manager: &crate::relay_secrets::RelaySecretManager,
    domains: &SnapshotDomains,
) -> Result<(), ImportError> {
    let mut tx = pool
        .begin()
        .await
        .context("begin configuration import transaction")?;
    let conn = &mut *tx;
    // Freeze identity writers before any row or sequence changes: a concurrent
    // INSERT cannot evaluate a default nextval() against a sequence this
    // transaction is about to restart.
    sqlx::query_file!("src/sql/config_import/lock_identity_tables.sql")
        .execute(&mut *conn)
        .await
        .context("failed to lock the identity tables for the configuration import")?;
    {
        use crate::db::entities::postgres::{public_accounts, users};
        use sea_orm::sea_query::{Condition, Expr};
        use sea_orm::{ColumnTrait, QueryFilter, QuerySelect, sea_query::Query};
        let identities = users::Entity::find()
            .select_only()
            .columns([users::Column::UserId, users::Column::LoginName])
            .filter(
                Condition::any()
                    .add(
                        users::Column::UserId.in_subquery(
                            Query::select()
                                .column(public_accounts::Column::OwnerUserId)
                                .from(public_accounts::Entity)
                                .to_owned(),
                        ),
                    )
                    .add(
                        users::Column::UserId.in_subquery(
                            Query::select()
                                .expr(Expr::cust("unnest(member_user_ids)"))
                                .from(public_accounts::Entity)
                                .to_owned(),
                        ),
                    ),
            )
            .into_tuple::<(i64, String)>()
            .all(&PostgresNativeConnection::new(conn))
            .await
            .context("read account owners and members")?;
        let restored = domains
            .users
            .iter()
            .map(|user| (user.user_id, user.login_name.as_str()))
            .collect::<std::collections::HashMap<_, _>>();
        if identities
            .iter()
            .any(|(id, login)| restored.get(id).copied() != Some(login.as_str()))
        {
            return Err(ImportError::InvalidArchive(
                "cannot remove or replace public account owners or members",
            ));
        }
    }
    let descriptors = legacy_ownership_descriptors(domains);
    let (captured_ownership, captured_by_account) = {
        use crate::db::entities::postgres::{public_accounts, upstream_account_owners, users};
        let rows = upstream_account_owners::Entity::find()
            .all(&PostgresNativeConnection::new(conn))
            .await
            .context("read legacy account ownership")?;
        let owner_ids = rows
            .iter()
            .filter_map(|row| row.owner_user_id)
            .collect::<Vec<_>>();
        if !owner_ids.is_empty() {
            let identities = users::Entity::find()
                .select_only()
                .columns([users::Column::UserId, users::Column::LoginName])
                .filter(users::Column::UserId.is_in(owner_ids))
                .into_tuple::<(i64, String)>()
                .all(&PostgresNativeConnection::new(conn))
                .await
                .context("read legacy account owners")?;
            let restored = domains
                .users
                .iter()
                .map(|user| (user.user_id, user.login_name.as_str()))
                .collect::<std::collections::HashMap<_, _>>();
            if identities
                .iter()
                .any(|(id, login)| restored.get(id).copied() != Some(login.as_str()))
            {
                return Err(ImportError::InvalidArchive(
                    "cannot remove or replace legacy account owners",
                ));
            }
        }
        let mut captured = rows
            .into_iter()
            .map(|row| ((row.credential_kind.clone(), row.credential_id), row))
            .collect::<std::collections::HashMap<_, _>>();
        let by_account = captured
            .iter()
            .map(|((kind, credential_id), row)| (row.account_id, (kind.clone(), *credential_id)))
            .collect::<std::collections::HashMap<_, _>>();
        let explicit_ids = descriptors
            .iter()
            .filter_map(|descriptor| descriptor.explicit.as_ref())
            .map(|explicit| explicit.account_id)
            .collect::<Vec<_>>();
        if !explicit_ids.is_empty() {
            let conflicting = public_accounts::Entity::find()
                .select_only()
                .column(public_accounts::Column::AccountId)
                .filter(public_accounts::Column::AccountId.is_in(explicit_ids))
                .into_tuple::<Uuid>()
                .all(&PostgresNativeConnection::new(conn))
                .await
                .context("check public account identifiers")?;
            if !conflicting.is_empty() {
                return Err(ImportError::InvalidArchive(
                    "legacy account identifier conflicts with an existing account",
                ));
            }
        }
        let promoted_secrets = {
            use crate::db::entities::postgres::endpoint_api_keys;
            if descriptors.iter().any(|descriptor| {
                descriptor.kind == crate::db::public_accounts::legacy::KIND_LEGACY_API_KEY
                    && descriptor.explicit.is_none()
                    && descriptor.legacy_secret.is_some()
                    && !captured
                        .contains_key(&(descriptor.kind.to_string(), descriptor.credential_id))
            }) {
                endpoint_api_keys::Entity::find()
                    .all(&PostgresNativeConnection::new(conn))
                    .await
                    .context("read current endpoint API keys")?
                    .into_iter()
                    .map(|key| ((key.endpoint_id, key.key_id), key.api_key))
                    .collect::<std::collections::HashMap<_, _>>()
            } else {
                std::collections::HashMap::new()
            }
        };
        for descriptor in &descriptors {
            if descriptor.kind != crate::db::public_accounts::legacy::KIND_LEGACY_API_KEY
                || descriptor.explicit.is_some()
            {
                continue;
            }
            let key = (descriptor.kind.to_string(), descriptor.credential_id);
            if captured.contains_key(&key) {
                continue;
            }
            let Some(secret) = descriptor.legacy_secret.as_deref() else {
                continue;
            };
            let matches = captured
                .values()
                .filter(|row| {
                    row.endpoint_id == descriptor.endpoint_id
                        && row.credential_kind == crate::db::public_accounts::legacy::KIND_API_KEY
                        && promoted_secrets
                            .get(&(row.endpoint_id, row.credential_id))
                            .is_some_and(|current| current == secret)
                })
                .collect::<Vec<_>>();
            if let [row] = matches.as_slice() {
                captured.insert(key, (*row).clone());
            }
        }
        let legacy_aliases = descriptors
            .iter()
            .filter_map(|descriptor| {
                let explicit = descriptor.explicit.as_ref()?;
                let key = (descriptor.kind.to_string(), descriptor.credential_id);
                if captured.contains_key(&key) {
                    return None;
                }
                let source_key = by_account.get(&explicit.account_id)?;
                let row = captured.get(source_key)?;
                let compatible = row.endpoint_id == descriptor.endpoint_id
                    && row.account_id == explicit.account_id
                    && row.owner_user_id == explicit.owner_user_id
                    && ((descriptor.kind == crate::db::public_accounts::legacy::KIND_API_KEY
                        && row.credential_kind
                            == crate::db::public_accounts::legacy::KIND_LEGACY_API_KEY
                        && row.credential_id == row.endpoint_id
                        && descriptor.credential_id == row.account_id)
                        || (descriptor.kind
                            == crate::db::public_accounts::legacy::KIND_LEGACY_API_KEY
                            && row.credential_kind
                                == crate::db::public_accounts::legacy::KIND_API_KEY
                            && descriptor.credential_id == descriptor.endpoint_id
                            && row.credential_id == row.account_id));
                compatible.then(|| (key, row.clone()))
            })
            .collect::<Vec<_>>();
        for (key, row) in legacy_aliases {
            captured.insert(key, row);
        }
        (captured, by_account)
    };
    for descriptor in &descriptors {
        let key = (descriptor.kind.to_string(), descriptor.credential_id);
        let existing = captured_ownership.get(&key);
        if let Some(existing) = existing
            && existing.endpoint_id != descriptor.endpoint_id
        {
            return Err(ImportError::InvalidArchive(
                "legacy credential identity changed in the archive",
            ));
        }
        if let Some(explicit) = &descriptor.explicit {
            if let Some(existing) = existing
                && (existing.account_id != explicit.account_id
                    || existing.owner_user_id != explicit.owner_user_id)
            {
                return Err(ImportError::InvalidArchive(
                    "cannot transfer or replace legacy account ownership",
                ));
            }
            if existing.is_none()
                && captured_by_account
                    .get(&explicit.account_id)
                    .is_some_and(|source| source != &key)
            {
                return Err(ImportError::InvalidArchive(
                    "legacy account identifier conflicts with an existing account",
                ));
            }
        }
    }
    let mut existing = std::collections::HashMap::new();
    for row in sqlx::query_file!("src/sql/config_import/user_factors.sql")
        .fetch_all(&mut *conn)
        .await
        .context("read current second factor bindings")?
    {
        if let Some(crate::db::totp::Factor::Enabled { binding, step, .. }) =
            crate::db::totp::parse(row.totp.as_ref())?
        {
            existing.insert(row.user_id, (binding, step));
        }
    }
    let mut factors = std::collections::HashMap::new();
    for user in &domains.users {
        if let Some(binding) = &user.totp_binding {
            crate::db::totp::open(manager, user.user_id, &user.login_name, binding)
                .map_err(|_| ImportError::InvalidArchive("invalid second factor binding"))?;
            let mut step = chrono::Utc::now().timestamp() as u64 / 30 + 1;
            if let Some((old, last)) = existing.remove(&user.user_id) {
                if &old != binding {
                    return Err(ImportError::InvalidArchive(
                        "cannot remove or replace second factor binding",
                    ));
                }
                step = step.max(last);
            }
            factors.insert(
                user.user_id,
                serde_json::to_value(crate::db::totp::Factor::Enabled {
                    binding: binding.clone(),
                    step,
                    codes: vec![],
                })
                .context("encode restored second factor binding")?,
            );
        }
    }
    if !existing.is_empty() {
        return Err(ImportError::InvalidArchive(
            "cannot remove or replace second factor binding",
        ));
    }
    {
        use sea_orm::ConnectionTrait;
        PostgresNativeConnection::new(conn)
            .execute_unprepared("LOCK TABLE public.provider_endpoints IN EXCLUSIVE MODE")
            .await
            .context("lock endpoint bindings for configuration import")?;
    }
    delete_configuration(conn).await?;
    insert_users(conn, domains, &factors).await?;
    insert_client_keys(conn, domains).await?;
    insert_endpoints(conn, domains).await?;
    postgres_domains::insert_user_endpoint_settings(conn, domains).await?;
    insert_endpoint_api_keys(conn, domains).await?;
    insert_endpoint_oauth(conn, domains).await?;
    insert_legacy_ownership(conn, &descriptors, &captured_ownership).await?;
    crate::db::public_accounts::legacy::initialize_missing(&PostgresNativeConnection::new(conn))
        .await
        .context("initialize legacy account ownership")?;
    crate::db::public_accounts::revoke_changed_pools(&PostgresNativeConnection::new(conn), None)
        .await?;
    insert_route_rules(conn, domains).await?;
    postgres_domains::insert_route_targets(conn, domains).await?;
    postgres_domains::insert_mcp_servers(conn, domains).await?;
    postgres_domains::insert_mcp_credentials(conn, domains).await?;
    // The grants are installed inside this transaction: a failed sealing
    // rolls back the whole configuration, and no grant can outlive a
    // half-restored instance.
    postgres_domains::insert_mcp_oauth_grants(conn, manager, domains).await?;
    postgres_domains::insert_settings(conn, manager, domains).await?;
    postgres_domains::insert_user_redaction_configs(conn, domains).await?;
    // Both new heads are computed before either ALTER runs so an overflow
    // fails without partially moving the identity state.
    synchronize_identity_sequences(conn).await?;
    tx.commit()
        .await
        .context("commit configuration import transaction")?;
    Ok(())
}

async fn insert_legacy_ownership(
    conn: &mut PgConnection,
    descriptors: &[LegacyOwnershipDescriptor],
    captured: &std::collections::HashMap<
        (String, Uuid),
        crate::db::entities::postgres::upstream_account_owners::Model,
    >,
) -> Result<()> {
    use crate::db::entities::postgres::upstream_account_owners as owners;
    let now = chrono::Utc::now();
    for descriptor in descriptors {
        let key = (descriptor.kind.to_string(), descriptor.credential_id);
        let (account_id, owner_user_id, created_at, updated_at) =
            if let Some(existing) = captured.get(&key) {
                (
                    existing.account_id,
                    existing.owner_user_id,
                    existing.created_at,
                    existing.updated_at,
                )
            } else if let Some(explicit) = &descriptor.explicit {
                (explicit.account_id, explicit.owner_user_id, now, now)
            } else {
                continue;
            };
        owners::Entity::insert(owners::ActiveModel {
            account_id: Set(account_id),
            endpoint_id: Set(descriptor.endpoint_id),
            credential_kind: Set(descriptor.kind.to_string()),
            credential_id: Set(descriptor.credential_id),
            owner_user_id: Set(owner_user_id),
            created_at: Set(created_at),
            updated_at: Set(updated_at),
        })
        .exec(&PostgresNativeConnection::new(conn))
        .await
        .context("restore legacy account ownership")?;
    }
    Ok(())
}

pub(super) async fn run(conn: &mut PgConnection, mut query: QueryBuilder<Postgres>) -> Result<()> {
    query
        .build()
        .execute(&mut *conn)
        .await
        .context("configuration import statement failed")?;
    Ok(())
}

async fn synchronize_identity_sequences(conn: &mut PgConnection) -> Result<()> {
    let heads = sqlx::query_file!("src/sql/config_import/identity_sequence_heads.sql")
        .fetch_one(&mut *conn)
        .await
        .context("failed to read the identity sequence heads")?;
    let users_next = next_identity_head(
        heads.max_user_id,
        heads.user_last_value,
        heads.user_is_called,
    )?;
    let client_keys_next = next_identity_head(
        heads.max_client_key_id,
        heads.client_key_last_value,
        heads.client_key_is_called,
    )?;
    restart_identity_sequence(conn, USER_ID_SEQUENCE, users_next).await?;
    restart_identity_sequence(conn, CLIENT_KEY_ID_SEQUENCE, client_keys_next).await?;
    Ok(())
}

/// Next value a sequence must be able to hand out without colliding with the
/// imported rows or rewinding an already-advanced destination.
///
/// `last_value`/`is_called` come from the sequence relation itself: an
/// uncalled sequence keeps its advanced head (`is_called = false` means the
/// next `nextval` returns exactly `last_value`), and an ordinary called
/// sequence continues at `last_value + 1`. Gaps are allowed; a rewind is not.
fn next_identity_head(max_id: Option<i64>, last_value: i64, is_called: bool) -> Result<i64> {
    let imported_next = match max_id {
        Some(max_id) => max_id
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("imported identity exceeds the sequence range"))?,
        None => 1,
    };
    let current_next = if is_called {
        last_value
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("current identity head exceeds the sequence range"))?
    } else {
        last_value
    };
    Ok(imported_next.max(current_next).max(1))
}

async fn restart_identity_sequence(
    conn: &mut PgConnection,
    sequence: &'static str,
    next: i64,
) -> Result<()> {
    // ALTER SEQUENCE is utility DDL and cannot take a bind parameter; the two
    // identifiers are fixed constants and the value is a checked positive i64.
    let mut query = QueryBuilder::new("ALTER SEQUENCE ");
    query
        .push(sequence)
        .push(" RESTART WITH ")
        .push(next.to_string());
    run(conn, query).await
}

async fn delete_configuration(conn: &mut PgConnection) -> Result<()> {
    for table in DELETE_ORDER {
        run(conn, QueryBuilder::new(format!("DELETE FROM {table}"))).await?;
    }
    let excluded_keys: Vec<String> = crate::db::INTERNAL_COORDINATION_SETTING_KEYS
        .iter()
        .map(|key| key.to_string())
        .collect();
    sqlx::query_file!(
        "src/sql/settings/delete_restorable_settings.sql",
        &excluded_keys
    )
    .execute(&mut *conn)
    .await
    .context("failed to replace the restorable settings rows")?;
    Ok(())
}

/// The archive stores PostgreSQL client keys as a UUID derived from the
/// bigint identity; recover the original identity so usage references survive.
fn client_key_id(key_id: Uuid) -> i64 {
    key_id.as_u64_pair().0 as i64
}

async fn insert_users(
    conn: &mut PgConnection,
    domains: &SnapshotDomains,
    factors: &std::collections::HashMap<i64, serde_json::Value>,
) -> Result<()> {
    if domains.users.is_empty() {
        return Ok(());
    }
    let mut query = QueryBuilder::new(
        "INSERT INTO users (user_id, login_name, password_hash, display_name, is_admin, \
         is_active, cross_model_replay, created_at, updated_at, totp) ",
    );
    query.push_values(&domains.users, |mut row, user| {
        row.push_bind(user.user_id)
            .push_bind(user.login_name.clone())
            .push_bind(user.password_hash.clone().unwrap_or_default())
            .push_bind(user.display_name.clone())
            .push_bind(user.is_admin)
            .push_bind(user.is_active)
            .push_bind(user.cross_model_replay)
            .push_bind(user.created_at)
            .push_bind(user.updated_at)
            .push_bind(factors.get(&user.user_id).cloned());
    });
    run(conn, query).await
}

async fn insert_client_keys(conn: &mut PgConnection, domains: &SnapshotDomains) -> Result<()> {
    if domains.client_keys.is_empty() {
        return Ok(());
    }
    let mut query = QueryBuilder::new(
        "INSERT INTO client_keys (key_id, user_id, key_prefix, key_hash, label, enabled, secret, \
         created_at) ",
    );
    query.push_values(&domains.client_keys, |mut row, key| {
        let hash = key
            .key_hash
            .clone()
            .or_else(|| key.secret.as_deref().map(crate::keys::hash_client_key));
        row.push_bind(client_key_id(key.key_id))
            .push_bind(key.user_id)
            .push_bind(key.key_prefix.clone())
            .push_bind(hash)
            .push_bind(key.label.clone())
            .push_bind(key.enabled)
            .push_bind(key.secret.clone())
            .push_bind(key.created_at.unwrap_or_else(chrono::Utc::now));
    });
    run(conn, query).await
}

async fn insert_endpoints(conn: &mut PgConnection, domains: &SnapshotDomains) -> Result<()> {
    if domains.endpoints.is_empty() {
        return Ok(());
    }
    let mut query = QueryBuilder::new(
        "INSERT INTO provider_endpoints (endpoint_id, scope, owner_user_id, name, base_url, \
         native_api, native_api_source, api_key, enabled, key_lb_enabled, provider, \
         provider_region, mcp_enabled, service_tier, proxy_url, active_windows, admin_api_key, \
         created_at, updated_at) ",
    );
    query.push_values(&domains.endpoints, |mut row, endpoint| {
        row.push_bind(endpoint.endpoint_id)
            .push_bind(endpoint.scope.clone())
            .push_bind(endpoint.owner_user_id)
            .push_bind(endpoint.name.clone())
            .push_bind(endpoint.base_url.clone())
            .push_bind(endpoint.native_api.clone())
            .push_bind(endpoint.native_api_source.clone())
            .push_bind(fallback_api_key(endpoint))
            .push_bind(endpoint.enabled)
            .push_bind(endpoint.key_lb_enabled)
            .push_bind(endpoint.provider.clone())
            .push_bind(endpoint.provider_region.clone())
            .push_bind(endpoint.mcp_enabled)
            .push_bind(endpoint.service_tier.clone())
            .push_bind(endpoint.proxy_url.clone())
            .push_bind(endpoint.active_windows.clone())
            .push_bind(endpoint.admin_api_key.clone())
            .push_bind(endpoint.created_at)
            .push_bind(endpoint.updated_at);
    });
    run(conn, query).await
}

fn fallback_api_key(endpoint: &EndpointSnapshot) -> String {
    endpoint
        .api_key
        .clone()
        .or_else(|| {
            endpoint
                .api_keys
                .first()
                .and_then(|key| key.api_key.clone())
        })
        .unwrap_or_default()
}

async fn insert_endpoint_api_keys(
    conn: &mut PgConnection,
    domains: &SnapshotDomains,
) -> Result<()> {
    let mut keys = Vec::new();
    for endpoint in &domains.endpoints {
        for key in &endpoint.api_keys {
            keys.push((endpoint, key));
        }
    }
    if keys.is_empty() {
        return Ok(());
    }
    let mut query = QueryBuilder::new(
        "INSERT INTO endpoint_api_keys (key_id, endpoint_id, key_label, api_key, position, \
         enabled, created_at, updated_at) ",
    );
    query.push_values(keys, |mut row, (endpoint, key)| {
        row.push_bind(key.key_id)
            .push_bind(endpoint.endpoint_id)
            .push_bind(key.key_label.clone())
            .push_bind(key.api_key.clone().unwrap_or_default())
            .push_bind(key.position)
            .push_bind(key.enabled)
            .push_bind(endpoint.created_at)
            .push_bind(endpoint.updated_at);
    });
    run(conn, query).await
}

async fn insert_endpoint_oauth(conn: &mut PgConnection, domains: &SnapshotDomains) -> Result<()> {
    let tokens: Vec<&EndpointSnapshot> = domains
        .endpoints
        .iter()
        .filter(|endpoint| endpoint.oauth.is_some())
        .collect();
    if tokens.is_empty() {
        return Ok(());
    }
    let mut query = QueryBuilder::new(
        "INSERT INTO endpoint_oauth_tokens (endpoint_id, access_token, refresh_token, expires_at, \
         invalidated_at, created_at, updated_at) ",
    );
    query.push_values(tokens, |mut row, endpoint| {
        let oauth = endpoint
            .oauth
            .as_ref()
            .expect("filtered to oauth endpoints");
        row.push_bind(endpoint.endpoint_id)
            .push_bind(oauth.access_token.clone())
            .push_bind(oauth.refresh_token.clone())
            .push_bind(oauth.expires_at)
            .push_bind(oauth.invalidated_at)
            .push_bind(endpoint.created_at)
            .push_bind(endpoint.updated_at);
    });
    run(conn, query).await
}

/// Route rules reference their first target's endpoint through the legacy
/// `endpoint_id` column; rules without targets cannot be restored and are
/// skipped (the export never produces them).
async fn insert_route_rules(conn: &mut PgConnection, domains: &SnapshotDomains) -> Result<()> {
    let routes: Vec<&ModelRouteSnapshot> = domains
        .model_routes
        .iter()
        .filter(|route| !route.targets.is_empty())
        .collect();
    if routes.is_empty() {
        return Ok(());
    }
    let connection = PostgresNativeConnection::new(&mut *conn);
    for route in routes {
        let now = route
            .updated_at
            .unwrap_or(route.created_at.unwrap_or_else(chrono::Utc::now));
        model_endpoint_rules::Entity::insert(model_endpoint_rules::ActiveModel {
            rule_id: Set(route.rule_id),
            scope: Set(route.scope.clone()),
            owner_user_id: Set(route.owner_user_id),
            model_pattern: Set(route.model_pattern.clone()),
            routing_strategy: Set(route.routing_strategy.clone()),
            capability_overrides: Set(route
                .capability_overrides
                .as_ref()
                .map(crate::db::RouteCapabilities::storage)
                .transpose()?
                .flatten()),
            endpoint_id: Set(route.targets[0].endpoint_id),
            priority: Set(100),
            enabled: Set(route.enabled),
            created_at: Set(route.created_at.unwrap_or(now)),
            updated_at: Set(now),
        })
        .exec(&connection)
        .await
        .map_err(crate::db::seaorm::native_error)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::next_identity_head;

    #[test]
    fn an_empty_destination_with_an_uncalled_sequence_starts_at_one() {
        assert_eq!(next_identity_head(None, 1, false).expect("head"), 1);
        assert_eq!(next_identity_head(None, 1, true).expect("head"), 2);
    }

    #[test]
    fn imported_ids_advance_past_the_maximum() {
        assert_eq!(
            next_identity_head(Some(1000), 1, false).expect("head"),
            1001
        );
        assert_eq!(
            next_identity_head(Some(1000), 1000, true).expect("head"),
            1001
        );
    }

    #[test]
    fn an_advanced_uncalled_head_is_never_rewound() {
        assert_eq!(
            next_identity_head(Some(1), 5000, false).expect("head"),
            5000
        );
        assert_eq!(next_identity_head(None, 5000, false).expect("head"), 5000);
    }

    #[test]
    fn an_advanced_called_head_continues_after_it() {
        assert_eq!(next_identity_head(Some(1), 5000, true).expect("head"), 5001);
    }

    #[test]
    fn null_or_negative_import_ids_cannot_rewind_below_one() {
        assert_eq!(next_identity_head(Some(-10), -5, false).expect("head"), 1);
        assert_eq!(next_identity_head(None, -50, false).expect("head"), 1);
        assert_eq!(next_identity_head(Some(-1), -50, true).expect("head"), 1);
    }

    #[test]
    fn checked_overflow_rejects_the_import() {
        assert!(next_identity_head(Some(i64::MAX), 1, true).is_err());
        assert!(next_identity_head(Some(1), i64::MAX, true).is_err());
        assert_eq!(
            next_identity_head(Some(1), i64::MAX, false).expect("uncalled head"),
            i64::MAX
        );
    }
}
