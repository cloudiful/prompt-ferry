//! MCP configuration for PostgreSQL.

use anyhow::Result;
use uuid::Uuid;

use crate::db::{McpServer, McpServerInput, ProviderEndpoint};

impl super::ConfigRepository {
    pub async fn list_all_mcp_servers(&self) -> Result<Vec<McpServer>> {
        crate::db::list_mcp_servers(self.pool()).await
    }

    pub async fn list_mcp_servers_page(
        &self,
        user_id: Option<i64>,
        is_admin: bool,
        first: i64,
        rows: i64,
    ) -> Result<(i64, Vec<McpServer>)> {
        {
            if is_admin {
                crate::db::list_mcp_servers_page(self.pool(), first, rows).await
            } else {
                crate::db::list_visible_mcp_servers_page(
                    self.pool(),
                    Some(user_id.expect("non-admin MCP requests require a user id")),
                    first,
                    rows,
                )
                .await
            }
        }
    }

    pub async fn list_visible_mcp_servers(&self, user_id: Option<i64>) -> Result<Vec<McpServer>> {
        crate::db::list_visible_mcp_servers(self.pool(), user_id).await
    }

    pub async fn get_visible_mcp_server(
        &self,
        user_id: Option<i64>,
        name: &str,
    ) -> Result<Option<McpServer>> {
        crate::db::get_visible_mcp_server(self.pool(), user_id, name).await
    }

    pub async fn get_mcp_server(&self, server_id: Uuid) -> Result<Option<McpServer>> {
        crate::db::get_mcp_server(self.pool(), server_id).await
    }

    pub async fn get_visible_mcp_server_by_id(
        &self,
        user_id: Option<i64>,
        server_id: Uuid,
    ) -> Result<Option<McpServer>> {
        crate::db::get_visible_mcp_server_by_id(self.pool(), user_id, server_id).await
    }

    pub async fn get_user_mcp_server(
        &self,
        user_id: i64,
        server_id: Uuid,
    ) -> Result<Option<McpServer>> {
        crate::db::get_user_mcp_server(self.pool(), user_id, server_id).await
    }

    pub async fn get_mcp_server_by_name(&self, name: &str) -> Result<Option<McpServer>> {
        crate::db::get_mcp_server_by_name(self.pool(), name).await
    }

    pub async fn get_mcp_server_by_source_endpoint(
        &self,
        endpoint_id: Uuid,
    ) -> Result<Option<McpServer>> {
        crate::db::get_mcp_server_by_source_endpoint(self.pool(), endpoint_id).await
    }

    pub async fn create_mcp_server(
        &self,
        _server_id: Uuid,
        input: McpServerInput,
    ) -> Result<McpServer> {
        crate::db::create_mcp_server(self.pool(), input).await
    }

    pub async fn update_mcp_server(
        &self,
        server_id: Uuid,
        input: McpServerInput,
    ) -> Result<Option<McpServer>> {
        crate::db::update_mcp_server(self.pool(), server_id, input).await
    }

    pub async fn delete_mcp_server(&self, server_id: Uuid) -> Result<bool> {
        crate::db::delete_mcp_server(self.pool(), server_id).await
    }

    pub async fn mark_mcp_lifecycle_learned(
        &self,
        server: &McpServer,
        mode: &str,
        protocol_version: &str,
    ) -> Result<bool> {
        crate::db::mark_mcp_lifecycle_learned(self.pool(), server, mode, protocol_version).await
    }

    pub async fn sync_minimax_mcp_server(
        &self,
        endpoint: &ProviderEndpoint,
        requested_enabled: bool,
    ) -> Result<()> {
        crate::db::sync_minimax_mcp_server(self.pool(), endpoint, requested_enabled).await
    }

    pub async fn list_mcp_credentials(
        &self,
        server_id: Uuid,
    ) -> Result<Vec<crate::db::McpCredential>> {
        crate::db::list_credentials_by_server(self.pool(), server_id).await
    }

    /// Every MCP credential of every server, secrets included.
    ///
    /// Used only by the encrypted configuration export: the payload is sealed
    /// with the operator passphrase before it leaves the process. Runtime
    /// code paths keep using the per-server listing.
    pub async fn list_all_mcp_credentials(&self) -> Result<Vec<crate::db::McpCredential>> {
        list_all_credentials_postgres(self.pool()).await
    }
}

async fn list_all_credentials_postgres(
    pool: &sqlx::PgPool,
) -> Result<Vec<crate::db::McpCredential>> {
    use sea_orm::{EntityTrait, QueryOrder};

    let db = crate::db::seaorm::postgres_connection(pool);
    let rows = crate::db::entities::postgres::mcp_credentials::Entity::find()
        .order_by_asc(crate::db::entities::postgres::mcp_credentials::Column::ServerId)
        .order_by_asc(crate::db::entities::postgres::mcp_credentials::Column::Position)
        .order_by_asc(crate::db::entities::postgres::mcp_credentials::Column::CredentialId)
        .all(&db)
        .await
        .map_err(crate::db::seaorm::native_error)?;
    Ok(rows
        .into_iter()
        .map(|row| crate::db::McpCredential {
            credential_id: row.credential_id,
            server_id: row.server_id,
            credential_label: row.credential_label,
            secret: row.secret,
            position: row.position,
            enabled: row.enabled,
            provider_kind: row.provider_kind,
            provider_remaining: row.provider_remaining,
            provider_synced_at: row.provider_synced_at,
            provider_reset_at: row.provider_reset_at,
            cooldown_until: row.cooldown_until,
            last_error: row.last_error,
            last_error_at: row.last_error_at,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
        .collect())
}
