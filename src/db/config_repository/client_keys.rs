//! Client key CRUD for the unified configuration repository.
//!
//! The repository handles the lifetime of the secret (cleartext at creation,
//! persisted in PostgreSQL) and presents the `UnifiedClientKey` shape.

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::Serialize;
use uuid::Uuid;

use super::ConfigRepository;
use crate::{db::ClientKey as PgClientKey, keys::generate_client_key};

#[derive(Debug, Clone, Serialize)]
pub struct UnifiedClientKey {
    pub key_id: Uuid,
    pub user_id: i64,
    pub key_prefix: String,
    pub label: String,
    pub enabled: bool,
    pub created_at: DateTime<Utc>,
    /// Decrypted secret retrieved from the configured backend.
    /// `None` only when the backend could not resolve it; list/update flows
    /// always populate this for callers behind the authenticated endpoints.
    pub secret: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientKeyIdentifier {
    Uuid(Uuid),
    Legacy(i64),
}

pub fn parse_client_key_identifier(value: &str) -> Result<ClientKeyIdentifier> {
    if let Ok(key_id) = Uuid::parse_str(value) {
        return Ok(ClientKeyIdentifier::Uuid(key_id));
    }

    let legacy_key_id = value
        .parse::<i64>()
        .with_context(|| format!("invalid client key identifier {value:?}"))?;
    if legacy_key_id < 0 {
        anyhow::bail!("client key identifier must not be negative");
    }
    Ok(ClientKeyIdentifier::Legacy(legacy_key_id))
}

fn postgres_key_id(key_id: Uuid) -> Result<i64> {
    i64::try_from(key_id.as_u128() >> 64)
        .context("client key UUID is not a PostgreSQL-compatible identifier")
}

impl From<PgClientKey> for UnifiedClientKey {
    fn from(key: PgClientKey) -> Self {
        Self {
            key_id: Uuid::from_u64_pair(key.key_id as u64, 0),
            user_id: key.user_id,
            key_prefix: key.key_prefix,
            label: key.label,
            enabled: key.enabled,
            created_at: key.created_at,
            secret: key.secret,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct UnifiedClientKeyCreated {
    #[serde(flatten)]
    pub key: UnifiedClientKey,
    pub secret: String,
}

impl super::ConfigRepository {
    pub async fn list_client_keys_page(
        &self,
        user_id: i64,
        first: i64,
        rows: i64,
    ) -> Result<(i64, Vec<UnifiedClientKey>)> {
        let (total, keys) = crate::db::list_client_keys_page(&self.pool, user_id, first, rows)
            .await
            .context("failed to list client keys")?;
        Ok((total, keys.into_iter().map(Into::into).collect()))
    }

    pub async fn create_client_key(
        &self,
        user_id: i64,
        label: Option<&str>,
        _enabled: bool,
    ) -> Result<UnifiedClientKeyCreated> {
        let (secret, prefix, hash) = generate_client_key();
        let label = label.unwrap_or("Codex key");
        let key = crate::db::create_client_key(&self.pool, user_id, label, &prefix, &hash, &secret)
            .await
            .context("failed to create client key")?;
        Ok(UnifiedClientKeyCreated {
            key: UnifiedClientKey {
                key_id: Uuid::from_u64_pair(key.key_id as u64, 0),
                user_id: key.user_id,
                key_prefix: key.key_prefix,
                label: key.label,
                enabled: key.enabled,
                created_at: key.created_at,
                secret: key.secret,
            },
            secret,
        })
    }

    pub async fn update_client_key(
        &self,
        user_id: i64,
        key_id: Uuid,
        label: Option<String>,
        enabled: Option<bool>,
    ) -> Result<Option<UnifiedClientKey>> {
        let pg_key_id = postgres_key_id(key_id)?;
        Ok(
            crate::db::update_client_key(&self.pool, user_id, pg_key_id, label, enabled)
                .await?
                .map(Into::into),
        )
    }

    pub async fn delete_client_key(&self, user_id: i64, key_id: Uuid) -> Result<bool> {
        let pg_key_id = postgres_key_id(key_id)?;
        crate::db::delete_client_key(&self.pool, user_id, pg_key_id).await
    }

    /// Resolve a legacy i64 client-key id to the unified UUID identifier. The
    /// PostgreSQL backend stores keys under an i64 primary key so the i64 is
    /// returned as the low 64 bits of the UUID.
    pub async fn resolve_client_key_uuid(
        &self,
        _user_id: i64,
        legacy_key_id: i64,
    ) -> Result<Option<Uuid>> {
        Ok(Some(Uuid::from_u64_pair(legacy_key_id as u64, 0)))
    }

    pub async fn resolve_client_key_identifier(
        &self,
        user_id: i64,
        identifier: ClientKeyIdentifier,
    ) -> Result<Option<Uuid>> {
        match identifier {
            ClientKeyIdentifier::Uuid(key_id) => Ok(Some(key_id)),
            ClientKeyIdentifier::Legacy(legacy_key_id) => {
                self.resolve_client_key_uuid(user_id, legacy_key_id).await
            }
        }
    }
}

impl ConfigRepository {}
