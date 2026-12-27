//! PostgreSQL persistence for personal MCP OAuth records (issue #1208 P2).
//!
//! Every secret is encrypted by the caller-supplied
//! [`crate::relay_secrets::RelaySecretManager`] before it reaches this module;
//! the public status types never carry an envelope.

mod renewal;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde::de::DeserializeOwned;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::relay_secrets::{EncryptedSecretEnvelope, RelaySecretManager};

use crate::db::{
    MCP_OAUTH_INITIAL_GENERATION, MCP_OAUTH_SHARED_SCOPE, MCP_OAUTH_SUPPORTED_SCOPE,
    McpOAuthAuthorizationState, McpOAuthCredential, McpOAuthCredentialSecrets, McpOAuthGrant,
    McpOAuthLease, McpOAuthRefreshFence, McpOAuthRegistration, McpOAuthStateBinding,
    McpOAuthStateInput, McpOAuthStoredCredentials, authorize_mcp_oauth_fields,
    config_fingerprint_parts, join_scopes, parse_scopes,
};

#[derive(Debug, sqlx::FromRow)]
struct CredentialRow {
    server_id: Uuid,
    owner_user_id: i64,
    connection_id: Uuid,
    generation: i64,
    config_fingerprint: String,
    registration_ciphertext: Vec<u8>,
    registration_nonce: Vec<u8>,
    registration_key_version: i16,
    credentials_ciphertext: Vec<u8>,
    credentials_nonce: Vec<u8>,
    credentials_key_version: i16,
    scopes: String,
    expires_at: Option<DateTime<Utc>>,
    issuer: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl CredentialRow {
    fn status(&self) -> McpOAuthCredential {
        McpOAuthCredential {
            server_id: self.server_id,
            owner_user_id: self.owner_user_id,
            connection_id: self.connection_id,
            generation: self.generation,
            config_fingerprint: self.config_fingerprint.clone(),
            scopes: parse_scopes(&self.scopes),
            expires_at: self.expires_at,
            issuer: self.issuer.clone(),
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }

    fn registration(&self) -> EncryptedSecretEnvelope {
        EncryptedSecretEnvelope {
            ciphertext: self.registration_ciphertext.clone(),
            nonce: self.registration_nonce.clone(),
            key_version: self.registration_key_version,
        }
    }

    fn credentials(&self) -> EncryptedSecretEnvelope {
        EncryptedSecretEnvelope {
            ciphertext: self.credentials_ciphertext.clone(),
            nonce: self.credentials_nonce.clone(),
            key_version: self.credentials_key_version,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct StateBindingRow {
    server_id: Uuid,
    owner_user_id: i64,
    session_binding_hash: String,
    connection_id: Uuid,
    config_fingerprint: String,
    redirect_uri: String,
    expires_at: DateTime<Utc>,
}

impl StateBindingRow {
    fn binding(&self) -> McpOAuthStateBinding {
        McpOAuthStateBinding {
            server_id: self.server_id,
            owner_user_id: self.owner_user_id,
            session_binding_hash: self.session_binding_hash.clone(),
            connection_id: self.connection_id,
            config_fingerprint: self.config_fingerprint.clone(),
            redirect_uri: self.redirect_uri.clone(),
            expires_at: self.expires_at,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
struct ConsumedStateRow {
    server_id: Uuid,
    owner_user_id: i64,
    session_binding_hash: String,
    connection_id: Uuid,
    config_fingerprint: String,
    redirect_uri: String,
    expires_at: DateTime<Utc>,
    authorization_ciphertext: Vec<u8>,
    authorization_nonce: Vec<u8>,
    authorization_key_version: i16,
    pending_client_ciphertext: Option<Vec<u8>>,
    pending_client_nonce: Option<Vec<u8>>,
    pending_client_key_version: Option<i16>,
}

#[derive(Debug, sqlx::FromRow)]
struct LeaseRow {
    server_id: Uuid,
    owner_user_id: i64,
    connection_id: Uuid,
    generation: i64,
    lease_owner: Uuid,
    expires_at: DateTime<Utc>,
}

#[derive(Debug, sqlx::FromRow)]
struct ServerOAuthRow {
    scope: String,
    owner_user_id: Option<i64>,
    auth_mode: String,
    transport: String,
    url: Option<String>,
    proxy_url: Option<String>,
    provider_kind: Option<String>,
}

#[derive(Debug, sqlx::FromRow)]
struct SharedGrantorRow {
    owner_user_id: i64,
    active_admin: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CredentialClearScope {
    Private,
    Shared,
}

pub(crate) fn authorized_credential_clear(
    scope: &str,
    server_owner_user_id: Option<i64>,
    auth_mode: &str,
    transport: &str,
    url: Option<&str>,
    proxy_url: Option<&str>,
    provider_kind: Option<&str>,
    caller_user_id: i64,
    expected_fingerprint: &str,
    active_admin: bool,
) -> Option<CredentialClearScope> {
    let fingerprint = config_fingerprint_parts(
        url,
        auth_mode,
        scope,
        transport,
        proxy_url,
        server_owner_user_id,
        provider_kind,
    );
    if fingerprint != expected_fingerprint {
        return None;
    }
    if scope == MCP_OAUTH_SUPPORTED_SCOPE && server_owner_user_id == Some(caller_user_id) {
        Some(CredentialClearScope::Private)
    } else if scope == MCP_OAUTH_SHARED_SCOPE && server_owner_user_id.is_none() && active_admin {
        Some(CredentialClearScope::Shared)
    } else {
        None
    }
}

impl LeaseRow {
    fn lease(self) -> McpOAuthLease {
        McpOAuthLease {
            server_id: self.server_id,
            owner_user_id: self.owner_user_id,
            connection_id: self.connection_id,
            generation: self.generation,
            lease_owner: self.lease_owner,
            expires_at: self.expires_at,
        }
    }
}

fn seal<T: Serialize>(manager: &RelaySecretManager, value: &T) -> Result<EncryptedSecretEnvelope> {
    let plaintext = serde_json::to_string(value).context("serialize MCP OAuth secret")?;
    manager.encrypt(&plaintext)
}

fn open<T: DeserializeOwned>(
    manager: &RelaySecretManager,
    envelope: &EncryptedSecretEnvelope,
) -> Result<T> {
    let plaintext = manager.decrypt(envelope)?;
    serde_json::from_str(&plaintext).context("deserialize MCP OAuth secret")
}

fn pending_client_parts(
    envelope: Option<&EncryptedSecretEnvelope>,
) -> (Option<Vec<u8>>, Option<Vec<u8>>, Option<i16>) {
    match envelope {
        Some(envelope) => (
            Some(envelope.ciphertext.clone()),
            Some(envelope.nonce.clone()),
            Some(envelope.key_version),
        ),
        None => (None, None, None),
    }
}

fn pending_client_envelope(
    ciphertext: Option<Vec<u8>>,
    nonce: Option<Vec<u8>>,
    key_version: Option<i16>,
) -> Result<Option<EncryptedSecretEnvelope>> {
    match (ciphertext, nonce, key_version) {
        (None, None, None) => Ok(None),
        (Some(ciphertext), Some(nonce), Some(key_version)) => Ok(Some(EncryptedSecretEnvelope {
            ciphertext,
            nonce,
            key_version,
        })),
        _ => anyhow::bail!("stored MCP OAuth pending client envelope is incomplete"),
    }
}

/// Load the decryptable credential bundle for one server owner.
pub async fn load_credential(
    pool: &PgPool,
    manager: &RelaySecretManager,
    server_id: Uuid,
    owner_user_id: i64,
) -> Result<Option<McpOAuthCredentialSecrets>> {
    let Some(row) = sqlx::query_file_as!(
        CredentialRow,
        "src/sql/mcp_oauth/load_credentials.sql",
        server_id,
        owner_user_id,
    )
    .fetch_optional(pool)
    .await?
    else {
        return Ok(None);
    };
    Ok(Some(McpOAuthCredentialSecrets {
        credential: row.status(),
        registration: open(manager, &row.registration())?,
        credentials: open(manager, &row.credentials())?,
    }))
}

/// Load only the public credential status.
pub async fn load_credential_status(
    pool: &PgPool,
    server_id: Uuid,
    owner_user_id: i64,
) -> Result<Option<McpOAuthCredential>> {
    Ok(sqlx::query_file_as!(
        CredentialRow,
        "src/sql/mcp_oauth/load_credentials.sql",
        server_id,
        owner_user_id,
    )
    .fetch_optional(pool)
    .await?
    .map(|row| row.status()))
}

pub async fn load_credential_by_server(
    pool: &PgPool,
    manager: &RelaySecretManager,
    server_id: Uuid,
) -> Result<Option<McpOAuthCredentialSecrets>> {
    let rows = sqlx::query_file_as!(
        CredentialRow,
        "src/sql/mcp_oauth/load_credentials_by_server.sql",
        server_id,
    )
    .fetch_all(pool)
    .await?;
    let Some(row) = (match rows.len() {
        0 => None,
        1 => rows.into_iter().next(),
        _ => anyhow::bail!("ambiguous shared MCP OAuth credential"),
    }) else {
        return Ok(None);
    };
    Ok(Some(McpOAuthCredentialSecrets {
        credential: row.status(),
        registration: open(manager, &row.registration())?,
        credentials: open(manager, &row.credentials())?,
    }))
}

pub async fn resolve_shared_grantor(pool: &PgPool, server_id: Uuid) -> Result<Option<i64>> {
    let rows = sqlx::query_file_as!(
        SharedGrantorRow,
        "src/sql/mcp_oauth/resolve_shared_grantor.sql",
        server_id,
    )
    .fetch_all(pool)
    .await?;
    Ok(match rows.as_slice() {
        [row] if row.active_admin == Some(true) => Some(row.owner_user_id),
        _ => None,
    })
}

pub async fn is_active_admin(pool: &PgPool, user_id: i64) -> Result<bool> {
    Ok(
        sqlx::query_file_scalar!("src/sql/mcp_oauth/is_active_admin.sql", user_id)
            .fetch_one(pool)
            .await?
            .unwrap_or(false),
    )
}

pub async fn has_active_state_for_server(
    pool: &PgPool,
    server_id: Uuid,
    config_fingerprint: &str,
) -> Result<bool> {
    Ok(sqlx::query_file_scalar!(
        "src/sql/mcp_oauth/has_active_state_for_server.sql",
        server_id,
        config_fingerprint,
    )
    .fetch_one(pool)
    .await?
    .unwrap_or(false))
}

/// Install a fresh callback grant, replacing any previous epoch.
///
/// Pending states and leases belong to the previous epoch and are cleared in
/// the same short transaction.
pub async fn install_grant(
    pool: &PgPool,
    manager: &RelaySecretManager,
    server_id: Uuid,
    owner_user_id: i64,
    config_fingerprint: &str,
    grant: &McpOAuthGrant,
) -> Result<McpOAuthCredential> {
    let mut tx = pool.begin().await?;
    let credential = install_grant_in_transaction(
        &mut tx,
        manager,
        server_id,
        owner_user_id,
        config_fingerprint,
        grant,
    )
    .await?;
    tx.commit().await?;
    Ok(credential)
}

/// Install a grant on a connection the caller already owns.
///
/// The caller keeps the transaction: the configuration import uses this inside
/// its own replace transaction, so a failed grant never leaves a half-written
/// configuration behind and no nested independent commit can land.
pub async fn install_grant_in_transaction(
    conn: &mut PgConnection,
    manager: &RelaySecretManager,
    server_id: Uuid,
    owner_user_id: i64,
    config_fingerprint: &str,
    grant: &McpOAuthGrant,
) -> Result<McpOAuthCredential> {
    install_grant_locked(
        conn,
        manager,
        server_id,
        owner_user_id,
        config_fingerprint,
        grant,
        None,
    )
    .await
}

pub async fn install_grant_with_state(
    pool: &PgPool,
    manager: &RelaySecretManager,
    server_id: Uuid,
    owner_user_id: i64,
    state_key_hash: &str,
    session_binding_hash: &str,
    expected_connection_id: Uuid,
    config_fingerprint: &str,
    grant: &McpOAuthGrant,
) -> Result<McpOAuthCredential> {
    let mut tx = pool.begin().await?;
    let credential = install_grant_locked(
        &mut tx,
        manager,
        server_id,
        owner_user_id,
        config_fingerprint,
        grant,
        Some((state_key_hash, session_binding_hash, expected_connection_id)),
    )
    .await?;
    tx.commit().await?;
    Ok(credential)
}

async fn install_grant_locked(
    conn: &mut PgConnection,
    manager: &RelaySecretManager,
    server_id: Uuid,
    owner_user_id: i64,
    config_fingerprint: &str,
    grant: &McpOAuthGrant,
    state_fence: Option<(&str, &str, Uuid)>,
) -> Result<McpOAuthCredential> {
    let registration = seal(manager, &grant.registration)?;
    let credentials = seal(manager, &grant.credentials)?;
    let connection_id = Uuid::new_v4();
    let generation = MCP_OAUTH_INITIAL_GENERATION;
    let scopes = join_scopes(&grant.credentials.scopes);

    let Some(server) = sqlx::query_file_as!(
        ServerOAuthRow,
        "src/sql/mcp_oauth/lock_server_for_oauth.sql",
        server_id,
    )
    .fetch_optional(&mut *conn)
    .await?
    else {
        anyhow::bail!("mcp server not found");
    };
    let shared = server.scope == MCP_OAUTH_SHARED_SCOPE && server.owner_user_id.is_none();
    let current_fingerprint = config_fingerprint_parts(
        server.url.as_deref(),
        server.auth_mode.as_str(),
        server.scope.as_str(),
        server.transport.as_str(),
        server.proxy_url.as_deref(),
        server.owner_user_id,
        server.provider_kind.as_deref(),
    );
    anyhow::ensure!(
        current_fingerprint == config_fingerprint,
        "MCP OAuth grant was created for a stale server configuration"
    );
    authorize_mcp_oauth_fields(
        server.scope.as_str(),
        server.owner_user_id,
        server.auth_mode.as_str(),
        server.transport.as_str(),
        server.url.as_deref(),
        server.provider_kind.as_deref(),
        owner_user_id,
    )?;
    if shared {
        let active_admin =
            sqlx::query_file_scalar!("src/sql/mcp_oauth/is_active_admin.sql", owner_user_id,)
                .fetch_one(&mut *conn)
                .await?
                .unwrap_or(false);
        anyhow::ensure!(
            active_admin,
            "shared MCP OAuth requires an active administrator grantor"
        );
    }
    if let Some((state_key_hash, session_binding_hash, expected_connection_id)) = state_fence {
        let consumed = sqlx::query_file_as!(
            ConsumedStateRow,
            "src/sql/mcp_oauth/consume_state.sql",
            state_key_hash,
            server_id,
            owner_user_id,
            session_binding_hash,
            expected_connection_id,
            config_fingerprint,
        )
        .fetch_optional(&mut *conn)
        .await?;
        let Some(consumed) = consumed else {
            anyhow::bail!("MCP OAuth authorization state is invalid or expired");
        };
        anyhow::ensure!(
            consumed.server_id == server_id && consumed.connection_id == expected_connection_id,
            "MCP OAuth authorization state is stale"
        );
    }
    if shared {
        sqlx::query_file!("src/sql/mcp_oauth/delete_states_for_server.sql", server_id,)
            .execute(&mut *conn)
            .await?;
        sqlx::query_file!("src/sql/mcp_oauth/delete_leases_for_server.sql", server_id,)
            .execute(&mut *conn)
            .await?;
        sqlx::query_file!(
            "src/sql/mcp_oauth/delete_credentials_for_server.sql",
            server_id,
        )
        .execute(&mut *conn)
        .await?;
    } else {
        sqlx::query_file!(
            "src/sql/mcp_oauth/delete_states_for_owner.sql",
            server_id,
            owner_user_id,
        )
        .execute(&mut *conn)
        .await?;
        sqlx::query_file!(
            "src/sql/mcp_oauth/delete_leases_for_owner.sql",
            server_id,
            owner_user_id,
        )
        .execute(&mut *conn)
        .await?;
    }
    let row = sqlx::query_file_as!(
        CredentialRow,
        "src/sql/mcp_oauth/upsert_credentials.sql",
        server_id,
        owner_user_id,
        connection_id,
        generation,
        config_fingerprint,
        registration.ciphertext,
        registration.nonce,
        registration.key_version,
        credentials.ciphertext,
        credentials.nonce,
        credentials.key_version,
        scopes,
        grant.credentials.expires_at,
        grant.credentials.issuer,
        grant.credentials.next_refresh(Utc::now()),
    )
    .fetch_one(&mut *conn)
    .await?;
    Ok(row.status())
}

/// Save a refresh result through a live lease fence.
///
/// `None` covers a stale connection epoch, stale generation, changed config
/// fingerprint, or an expired/absent lease: the caller must not treat the
/// refresh as applied.
pub async fn save_refresh(
    pool: &PgPool,
    manager: &RelaySecretManager,
    server_id: Uuid,
    owner_user_id: i64,
    config_fingerprint: &str,
    fence: McpOAuthRefreshFence,
    credentials: &McpOAuthStoredCredentials,
) -> Result<Option<McpOAuthCredential>> {
    let envelope = seal(manager, credentials)?;
    let scopes = join_scopes(&credentials.scopes);
    Ok(sqlx::query_file_as!(
        CredentialRow,
        "src/sql/mcp_oauth/save_refresh.sql",
        server_id,
        owner_user_id,
        fence.connection_id,
        fence.generation,
        config_fingerprint,
        envelope.ciphertext,
        envelope.nonce,
        envelope.key_version,
        scopes,
        credentials.expires_at,
        credentials.issuer,
        fence.lease_owner,
        credentials.next_refresh(Utc::now()),
        credentials.engine["token_response"].is_null(),
    )
    .fetch_optional(pool)
    .await?
    .map(|row| row.status()))
}

pub async fn clear_credential_fenced(
    pool: &PgPool,
    server_id: Uuid,
    owner_user_id: i64,
    connection_id: Uuid,
    generation: i64,
) -> Result<bool> {
    let mut tx = pool.begin().await?;
    let Some(server) = sqlx::query_file_as!(
        ServerOAuthRow,
        "src/sql/mcp_oauth/lock_server_for_oauth.sql",
        server_id,
    )
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(false);
    };
    let shared = server.scope == MCP_OAUTH_SHARED_SCOPE && server.owner_user_id.is_none();
    let current = sqlx::query_file_scalar!(
        "src/sql/mcp_oauth/credential_matches_fence.sql",
        server_id,
        owner_user_id,
        connection_id,
        generation,
    )
    .fetch_one(&mut *tx)
    .await?
    .unwrap_or(false);
    if !current {
        return Ok(false);
    }
    if shared {
        sqlx::query_file!("src/sql/mcp_oauth/delete_states_for_server.sql", server_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query_file!("src/sql/mcp_oauth/delete_leases_for_server.sql", server_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query_file!(
            "src/sql/mcp_oauth/delete_credentials_for_server.sql",
            server_id,
        )
        .execute(&mut *tx)
        .await?;
    } else {
        sqlx::query_file!(
            "src/sql/mcp_oauth/delete_states_for_owner.sql",
            server_id,
            owner_user_id,
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query_file!(
            "src/sql/mcp_oauth/delete_leases_for_owner.sql",
            server_id,
            owner_user_id,
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query_file!(
            "src/sql/mcp_oauth/delete_credentials.sql",
            server_id,
            owner_user_id,
        )
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(true)
}

/// Clear the stored credential and every pending state/lease for the owner.
pub async fn clear_credential(
    pool: &PgPool,
    server_id: Uuid,
    owner_user_id: i64,
    expected_fingerprint: &str,
) -> Result<bool> {
    let mut tx = pool.begin().await?;
    let Some(server) = sqlx::query_file_as!(
        ServerOAuthRow,
        "src/sql/mcp_oauth/lock_server_for_oauth.sql",
        server_id,
    )
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(false);
    };
    let active_admin = if server.scope == MCP_OAUTH_SHARED_SCOPE && server.owner_user_id.is_none() {
        sqlx::query_file_scalar!("src/sql/mcp_oauth/is_active_admin.sql", owner_user_id)
            .fetch_one(&mut *tx)
            .await?
            .unwrap_or(false)
    } else {
        false
    };
    let Some(clear_scope) = authorized_credential_clear(
        server.scope.as_str(),
        server.owner_user_id,
        server.auth_mode.as_str(),
        server.transport.as_str(),
        server.url.as_deref(),
        server.proxy_url.as_deref(),
        server.provider_kind.as_deref(),
        owner_user_id,
        expected_fingerprint,
        active_admin,
    ) else {
        return Ok(false);
    };
    let shared = clear_scope == CredentialClearScope::Shared;
    if shared {
        sqlx::query_file!("src/sql/mcp_oauth/delete_states_for_server.sql", server_id,)
            .execute(&mut *tx)
            .await?;
        sqlx::query_file!("src/sql/mcp_oauth/delete_leases_for_server.sql", server_id,)
            .execute(&mut *tx)
            .await?;
    } else {
        sqlx::query_file!(
            "src/sql/mcp_oauth/delete_states_for_owner.sql",
            server_id,
            owner_user_id,
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query_file!(
            "src/sql/mcp_oauth/delete_leases_for_owner.sql",
            server_id,
            owner_user_id,
        )
        .execute(&mut *tx)
        .await?;
    }
    let removed = if shared {
        sqlx::query_file!(
            "src/sql/mcp_oauth/delete_credentials_for_server.sql",
            server_id,
        )
        .execute(&mut *tx)
        .await?
        .rows_affected()
            > 0
    } else {
        sqlx::query_file!(
            "src/sql/mcp_oauth/delete_credentials.sql",
            server_id,
            owner_user_id,
        )
        .execute(&mut *tx)
        .await?
        .rows_affected()
            > 0
    };
    tx.commit().await?;
    Ok(removed)
}

/// Store one single-use authorization state.
pub async fn create_state(
    pool: &PgPool,
    manager: &RelaySecretManager,
    input: &McpOAuthStateInput,
) -> Result<()> {
    let authorization = seal(manager, &input.authorization)?;
    let pending_client = input
        .pending_client
        .as_ref()
        .map(|registration| seal(manager, registration))
        .transpose()?;
    let (pending_ciphertext, pending_nonce, pending_key_version) =
        pending_client_parts(pending_client.as_ref());
    sqlx::query_file!(
        "src/sql/mcp_oauth/insert_state.sql",
        input.state_key_hash,
        input.server_id,
        input.owner_user_id,
        input.session_binding_hash,
        input.connection_id,
        input.config_fingerprint,
        input.redirect_uri,
        authorization.ciphertext,
        authorization.nonce,
        authorization.key_version,
        pending_ciphertext,
        pending_nonce,
        pending_key_version,
        input.expires_at,
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Whether an unexpired authorization state is still pending for this server,
/// owner and current configuration fingerprint.
///
/// This is a storage fact, not process-local memory: every worker that reads
/// the same store sees the same answer, and a state that expired or was
/// consumed stops reporting.
pub async fn has_active_state(
    pool: &PgPool,
    server_id: Uuid,
    owner_user_id: i64,
    config_fingerprint: &str,
) -> Result<bool> {
    Ok(sqlx::query_file_scalar!(
        "src/sql/mcp_oauth/has_active_state.sql",
        server_id,
        owner_user_id,
        config_fingerprint,
    )
    .fetch_one(pool)
    .await?
    .unwrap_or(false))
}

/// Read the non-secret binding of an unexpired state row.
pub async fn peek_state(
    pool: &PgPool,
    state_key_hash: &str,
) -> Result<Option<McpOAuthStateBinding>> {
    Ok(sqlx::query_file_as!(
        StateBindingRow,
        "src/sql/mcp_oauth/peek_state.sql",
        state_key_hash,
    )
    .fetch_optional(pool)
    .await?
    .map(|row| row.binding()))
}

/// Decrypted pending authorization read by the callback preflight.
///
/// It is never public API data: the service only uses it to validate the
/// callback before the atomic consume, and it is dropped immediately after.
pub struct PendingAuthorizationState {
    pub binding: McpOAuthStateBinding,
    pub authorization: McpOAuthAuthorizationState,
    pub pending_client: Option<McpOAuthRegistration>,
}

fn pending_authorization_from_row(
    manager: &RelaySecretManager,
    row: ConsumedStateRow,
) -> Result<PendingAuthorizationState> {
    let authorization = open(
        manager,
        &EncryptedSecretEnvelope {
            ciphertext: row.authorization_ciphertext,
            nonce: row.authorization_nonce,
            key_version: row.authorization_key_version,
        },
    )?;
    let pending_client = pending_client_envelope(
        row.pending_client_ciphertext,
        row.pending_client_nonce,
        row.pending_client_key_version,
    )?
    .as_ref()
    .map(|envelope| open::<McpOAuthRegistration>(manager, envelope))
    .transpose()?;
    Ok(PendingAuthorizationState {
        binding: McpOAuthStateBinding {
            server_id: row.server_id,
            owner_user_id: row.owner_user_id,
            session_binding_hash: row.session_binding_hash,
            connection_id: row.connection_id,
            config_fingerprint: row.config_fingerprint,
            redirect_uri: row.redirect_uri,
            expires_at: row.expires_at,
        },
        authorization,
        pending_client,
    })
}

/// Read one unexpired pending authorization without consuming it.
///
/// Every predicate the atomic consume requires (exact state digest, server,
/// owner, session binding, current fingerprint and expiry) is enforced by the
/// query, so a preflight can never see another server's, another owner's or a
/// stale-configuration attempt.
pub async fn peek_authorization_state(
    pool: &PgPool,
    manager: &RelaySecretManager,
    state_key_hash: &str,
    server_id: Uuid,
    owner_user_id: i64,
    session_binding_hash: &str,
    config_fingerprint: &str,
) -> Result<Option<PendingAuthorizationState>> {
    let Some(row) = sqlx::query_file_as!(
        ConsumedStateRow,
        "src/sql/mcp_oauth/peek_authorization_state.sql",
        state_key_hash,
        server_id,
        owner_user_id,
        session_binding_hash,
        config_fingerprint,
    )
    .fetch_optional(pool)
    .await?
    else {
        return Ok(None);
    };
    pending_authorization_from_row(manager, row).map(Some)
}

pub async fn claim_authorization_state(
    pool: &PgPool,
    manager: &RelaySecretManager,
    state_key_hash: &str,
    server_id: Uuid,
    owner_user_id: i64,
    session_binding_hash: &str,
    config_fingerprint: &str,
    claim_key: &str,
) -> Result<Option<PendingAuthorizationState>> {
    let Some(row) = sqlx::query_file_as!(
        ConsumedStateRow,
        "src/sql/mcp_oauth/claim_state.sql",
        state_key_hash,
        server_id,
        owner_user_id,
        session_binding_hash,
        config_fingerprint,
        claim_key,
    )
    .fetch_optional(pool)
    .await?
    else {
        return Ok(None);
    };
    pending_authorization_from_row(manager, row).map(Some)
}

pub async fn delete_claimed_state(
    pool: &PgPool,
    claim_key: &str,
    server_id: Uuid,
    owner_user_id: i64,
    session_binding_hash: &str,
    connection_id: Uuid,
    config_fingerprint: &str,
) -> Result<bool> {
    Ok(sqlx::query_file!(
        "src/sql/mcp_oauth/delete_claimed_state.sql",
        claim_key,
        server_id,
        owner_user_id,
        session_binding_hash,
        connection_id,
        config_fingerprint,
    )
    .execute(pool)
    .await?
    .rows_affected()
        > 0)
}

/// Claim the short refresh lease for one epoch/generation.
pub async fn claim_lease(
    pool: &PgPool,
    server_id: Uuid,
    owner_user_id: i64,
    connection_id: Uuid,
    generation: i64,
    lease_owner: Uuid,
    expires_at: DateTime<Utc>,
) -> Result<Option<McpOAuthLease>> {
    Ok(sqlx::query_file_as!(
        LeaseRow,
        "src/sql/mcp_oauth/claim_lease.sql",
        server_id,
        owner_user_id,
        connection_id,
        generation,
        lease_owner,
        expires_at,
    )
    .fetch_optional(pool)
    .await?
    .map(LeaseRow::lease))
}

/// Release a lease only when it still belongs to this epoch, generation and owner.
pub async fn release_lease(
    pool: &PgPool,
    server_id: Uuid,
    owner_user_id: i64,
    connection_id: Uuid,
    generation: i64,
    lease_owner: Uuid,
) -> Result<bool> {
    Ok(sqlx::query_file!(
        "src/sql/mcp_oauth/release_lease.sql",
        server_id,
        owner_user_id,
        connection_id,
        generation,
        lease_owner,
    )
    .execute(pool)
    .await?
    .rows_affected()
        > 0)
}
