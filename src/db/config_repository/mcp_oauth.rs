//! Personal MCP OAuth persistence dispatch for PostgreSQL.
//!
//! This layer owns the storage-boundary checks: a secret is only read or
//! written for a user-scoped HTTP server in `oauth` auth mode whose stored
//! config fingerprint still matches the current server row. The backends
//! themselves only encrypt/decrypt and persist.

use anyhow::Result;
use chrono::{Duration, Utc};
use uuid::Uuid;

use crate::db::{
    McpOAuthCredential, McpOAuthCredentialSecrets, McpOAuthGrant, McpOAuthLease,
    McpOAuthRefreshFence, McpOAuthStateBinding, McpOAuthStateInput, McpOAuthStoredCredentials,
    authorize_mcp_oauth_server, oauth_shared_matches,
};
use crate::relay_secrets::RelaySecretManager;

impl super::ConfigRepository {
    async fn require_mcp_oauth_fingerprint(
        &self,
        server_id: Uuid,
        owner_user_id: i64,
    ) -> Result<String> {
        let server = self
            .get_mcp_server(server_id)
            .await?
            .ok_or_else(|| anyhow::anyhow!("mcp server not found"))?;
        let fingerprint = authorize_mcp_oauth_server(&server, owner_user_id)?;
        if oauth_shared_matches(&server) {
            anyhow::ensure!(
                crate::db::mcp_oauth::is_active_admin(self.pool(), owner_user_id).await?,
                "shared MCP OAuth requires an active administrator grantor"
            );
        }
        Ok(fingerprint)
    }

    async fn require_mcp_oauth_owner(&self, server_id: Uuid, owner_user_id: i64) -> Result<()> {
        let server = self
            .get_mcp_server(server_id)
            .await?
            .ok_or_else(|| anyhow::anyhow!("mcp server not found"))?;
        if oauth_shared_matches(&server) {
            anyhow::ensure!(
                crate::db::mcp_oauth::is_active_admin(self.pool(), owner_user_id).await?,
                "shared MCP OAuth requires an active administrator"
            );
            return Ok(());
        }
        anyhow::ensure!(
            server.scope == crate::db::MCP_OAUTH_SUPPORTED_SCOPE,
            "personal MCP OAuth requires a user-scoped server"
        );
        anyhow::ensure!(
            server.owner_user_id == Some(owner_user_id),
            "personal MCP OAuth requires the server owner"
        );
        Ok(())
    }

    pub async fn resolve_shared_mcp_oauth_grantor(&self, server_id: Uuid) -> Result<Option<i64>> {
        crate::db::mcp_oauth::resolve_shared_grantor(self.pool(), server_id).await
    }

    pub async fn has_active_mcp_oauth_state_for_server(
        &self,
        server_id: Uuid,
        config_fingerprint: &str,
    ) -> Result<bool> {
        crate::db::mcp_oauth::has_active_state_for_server(
            self.pool(),
            server_id,
            config_fingerprint,
        )
        .await
    }

    /// Load the decryptable credential bundle for the current server config.
    pub async fn load_mcp_oauth_credential(
        &self,
        manager: &RelaySecretManager,
        server_id: Uuid,
        owner_user_id: i64,
    ) -> Result<Option<McpOAuthCredentialSecrets>> {
        let fingerprint = self
            .require_mcp_oauth_fingerprint(server_id, owner_user_id)
            .await?;
        let loaded = {
            crate::db::mcp_oauth::load_credential(self.pool(), manager, server_id, owner_user_id)
                .await?
        };
        Ok(loaded.filter(|secrets| secrets.credential.config_fingerprint == fingerprint))
    }

    /// Load only the public credential status for the current server config.
    pub async fn mcp_oauth_credential_status(
        &self,
        server_id: Uuid,
        owner_user_id: i64,
    ) -> Result<Option<McpOAuthCredential>> {
        let fingerprint = self
            .require_mcp_oauth_fingerprint(server_id, owner_user_id)
            .await?;
        let status = {
            crate::db::mcp_oauth::load_credential_status(self.pool(), server_id, owner_user_id)
                .await?
        };
        Ok(status.filter(|status| status.config_fingerprint == fingerprint))
    }

    /// Install a fresh callback grant, installing a new connection epoch.
    pub async fn install_mcp_oauth_grant(
        &self,
        manager: &RelaySecretManager,
        server_id: Uuid,
        owner_user_id: i64,
        grant: &McpOAuthGrant,
    ) -> Result<McpOAuthCredential> {
        let fingerprint = self
            .require_mcp_oauth_fingerprint(server_id, owner_user_id)
            .await?;
        {
            crate::db::mcp_oauth::install_grant(
                self.pool(),
                manager,
                server_id,
                owner_user_id,
                &fingerprint,
                grant,
            )
            .await
        }
    }

    pub async fn install_mcp_oauth_grant_from_state(
        &self,
        manager: &RelaySecretManager,
        server_id: Uuid,
        owner_user_id: i64,
        state_key_hash: &str,
        session_binding_hash: &str,
        expected_connection_id: Uuid,
        grant: &McpOAuthGrant,
    ) -> Result<McpOAuthCredential> {
        let fingerprint = self
            .require_mcp_oauth_fingerprint(server_id, owner_user_id)
            .await?;
        crate::db::mcp_oauth::install_grant_with_state(
            self.pool(),
            manager,
            server_id,
            owner_user_id,
            state_key_hash,
            session_binding_hash,
            expected_connection_id,
            &fingerprint,
            grant,
        )
        .await
    }

    /// Save a refresh result through a live lease fence.
    pub async fn save_mcp_oauth_refresh(
        &self,
        manager: &RelaySecretManager,
        server_id: Uuid,
        owner_user_id: i64,
        fence: McpOAuthRefreshFence,
        credentials: &McpOAuthStoredCredentials,
    ) -> Result<Option<McpOAuthCredential>> {
        let fingerprint = self
            .require_mcp_oauth_fingerprint(server_id, owner_user_id)
            .await?;
        {
            crate::db::mcp_oauth::save_refresh(
                self.pool(),
                manager,
                server_id,
                owner_user_id,
                &fingerprint,
                fence,
                credentials,
            )
            .await
        }
    }

    /// Clear the stored credential and every pending state/lease.
    pub async fn clear_mcp_oauth_credential(
        &self,
        server_id: Uuid,
        owner_user_id: i64,
        expected_fingerprint: &str,
    ) -> Result<bool> {
        self.require_mcp_oauth_owner(server_id, owner_user_id)
            .await?;
        crate::db::mcp_oauth::clear_credential(
            self.pool(),
            server_id,
            owner_user_id,
            expected_fingerprint,
        )
        .await
    }

    pub async fn clear_mcp_oauth_credential_if_current(
        &self,
        server_id: Uuid,
        owner_user_id: i64,
        connection_id: Uuid,
        generation: i64,
    ) -> Result<bool> {
        self.require_mcp_oauth_owner(server_id, owner_user_id)
            .await?;
        crate::db::mcp_oauth::clear_credential_fenced(
            self.pool(),
            server_id,
            owner_user_id,
            connection_id,
            generation,
        )
        .await
    }

    /// Store one single-use authorization state for the current config.
    pub async fn create_mcp_oauth_state(
        &self,
        manager: &RelaySecretManager,
        input: &McpOAuthStateInput,
    ) -> Result<()> {
        let fingerprint = self
            .require_mcp_oauth_fingerprint(input.server_id, input.owner_user_id)
            .await?;
        anyhow::ensure!(
            input.config_fingerprint == fingerprint,
            "MCP OAuth state was created for a stale server configuration"
        );
        crate::db::mcp_oauth::create_state(self.pool(), manager, input).await
    }

    /// Whether an unexpired authorization state is still pending for this
    /// server owner under the current configuration.
    ///
    /// Status is derived from this storage fact so every worker agrees, and a
    /// stale binding (different fingerprint) never reports as pending.
    pub async fn has_active_mcp_oauth_state(
        &self,
        server_id: Uuid,
        owner_user_id: i64,
        config_fingerprint: &str,
    ) -> Result<bool> {
        {
            crate::db::mcp_oauth::has_active_state(
                self.pool(),
                server_id,
                owner_user_id,
                config_fingerprint,
            )
            .await
        }
    }

    /// Read the non-secret binding of an unexpired state row.
    pub async fn peek_mcp_oauth_state(
        &self,
        state_key_hash: &str,
    ) -> Result<Option<McpOAuthStateBinding>> {
        crate::db::mcp_oauth::peek_state(self.pool(), state_key_hash).await
    }

    /// Read one unexpired pending authorization without consuming it.
    ///
    /// This is the callback preflight: it enforces the exact state digest, the
    /// expected server, the authenticated owner, the hashed session binding,
    /// the current configuration fingerprint and expiry, and only then
    /// decrypts the pending snapshot for validation.
    pub async fn peek_mcp_oauth_authorization(
        &self,
        manager: &RelaySecretManager,
        state_key_hash: &str,
        server_id: Uuid,
        owner_user_id: i64,
        session_binding_hash: &str,
    ) -> Result<Option<crate::db::mcp_oauth::PendingAuthorizationState>> {
        let fingerprint = self
            .require_mcp_oauth_fingerprint(server_id, owner_user_id)
            .await?;
        {
            crate::db::mcp_oauth::peek_authorization_state(
                self.pool(),
                manager,
                state_key_hash,
                server_id,
                owner_user_id,
                session_binding_hash,
                &fingerprint,
            )
            .await
        }
    }

    pub async fn claim_mcp_oauth_authorization(
        &self,
        manager: &RelaySecretManager,
        state_key_hash: &str,
        server_id: Uuid,
        owner_user_id: i64,
        session_binding_hash: &str,
        claim_key: &str,
    ) -> Result<Option<crate::db::mcp_oauth::PendingAuthorizationState>> {
        let fingerprint = self
            .require_mcp_oauth_fingerprint(server_id, owner_user_id)
            .await?;
        crate::db::mcp_oauth::claim_authorization_state(
            self.pool(),
            manager,
            state_key_hash,
            server_id,
            owner_user_id,
            session_binding_hash,
            &fingerprint,
            claim_key,
        )
        .await
    }

    pub async fn discard_mcp_oauth_claim(
        &self,
        claim_key: &str,
        server_id: Uuid,
        owner_user_id: i64,
        session_binding_hash: &str,
        connection_id: Uuid,
        config_fingerprint: &str,
    ) -> Result<bool> {
        crate::db::mcp_oauth::delete_claimed_state(
            self.pool(),
            claim_key,
            server_id,
            owner_user_id,
            session_binding_hash,
            connection_id,
            config_fingerprint,
        )
        .await
    }

    /// Claim the short refresh lease for the stored epoch/generation.
    pub async fn claim_mcp_oauth_lease(
        &self,
        server_id: Uuid,
        owner_user_id: i64,
        lease_owner: Uuid,
        ttl: Duration,
    ) -> Result<Option<McpOAuthLease>> {
        let fingerprint = self
            .require_mcp_oauth_fingerprint(server_id, owner_user_id)
            .await?;
        let Some(status) = self
            .mcp_oauth_credential_status(server_id, owner_user_id)
            .await?
        else {
            return Ok(None);
        };
        if status.config_fingerprint != fingerprint || status.generation < 1 {
            return Ok(None);
        }
        let expires_at = Utc::now() + ttl;
        {
            crate::db::mcp_oauth::claim_lease(
                self.pool(),
                server_id,
                owner_user_id,
                status.connection_id,
                status.generation,
                lease_owner,
                expires_at,
            )
            .await
        }
    }

    /// Release a lease only when it still belongs to the caller.
    pub async fn release_mcp_oauth_lease(
        &self,
        server_id: Uuid,
        owner_user_id: i64,
        fence: McpOAuthRefreshFence,
    ) -> Result<bool> {
        {
            crate::db::mcp_oauth::release_lease(
                self.pool(),
                server_id,
                owner_user_id,
                fence.connection_id,
                fence.generation,
                fence.lease_owner,
            )
            .await
        }
    }
}
