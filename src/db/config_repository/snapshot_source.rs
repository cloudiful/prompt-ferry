//! PostgreSQL source for the portable configuration snapshot.
//!
//! Users are read from [`UserStore`] (including Argon2id password hashes, never
//! plaintext); the other domains are read by the PostgreSQL reader.

use anyhow::{Context, Result};

use super::snapshot::{ConfigBackendKind, ConfigSnapshot, SnapshotDomains, UserSnapshot};
use crate::{
    db::{UserStore, config_repository::ConfigRepository},
    relay_secrets::RelaySecretManager,
};

/// Build a complete, sealed configuration snapshot for the repository's
/// backend.
pub async fn build_config_snapshot(
    repository: &ConfigRepository,
    users: &UserStore,
    manager: Option<&RelaySecretManager>,
) -> Result<ConfigSnapshot> {
    let backend_kind = ConfigBackendKind::Postgres;
    let user_records = snapshot_users(users).await?;
    let domains = { super::snapshot_postgres::read(repository, manager, user_records).await? };
    let mut snapshot = ConfigSnapshot::new(backend_kind, domains);
    snapshot
        .seal()
        .context("failed to seal the configuration snapshot")?;
    Ok(snapshot)
}

/// Read every user with its password hash. The hash is fetched per login
/// because the user store exposes no bulk hash listing; configuration export
/// is an operator action, so the extra round trips are acceptable.
pub async fn snapshot_users(users: &UserStore) -> Result<Vec<UserSnapshot>> {
    let mut snapshot = Vec::new();
    let opt_outs = users.cross_model_replay_opt_outs().await?;
    for user in users.list_users().await? {
        let row = users
            .get_user_password_by_login(&user.login_name)
            .await?
            .filter(|r| r.user_id == user.user_id)
            .context("user changed during snapshot")?;
        let totp_binding = match crate::db::totp::parse(row.totp.as_ref())? {
            Some(crate::db::totp::Factor::Enabled { binding, .. }) => Some(binding),
            _ => None,
        };
        snapshot.push(UserSnapshot {
            totp_binding,
            user_id: user.user_id,
            login_name: user.login_name,
            display_name: user.display_name,
            password_hash: Some(row.password_hash),
            is_admin: user.is_admin,
            is_active: user.is_active,
            cross_model_replay: !opt_outs.contains(&user.user_id),
            created_at: user.created_at,
            updated_at: user.updated_at,
        });
    }
    Ok(snapshot)
}

/// Empty domain payload, used by tests and as a shape anchor.
pub fn empty_domains() -> SnapshotDomains {
    SnapshotDomains {
        users: Vec::new(),
        client_keys: Vec::new(),
        endpoints: Vec::new(),
        model_routes: Vec::new(),
        mcp_servers: Vec::new(),
        mcp_credentials: Vec::new(),
        settings: Vec::new(),
        user_redaction_configs: Vec::new(),
        mcp_oauth: Vec::new(),
        user_endpoint_settings: Vec::new(),
    }
}
