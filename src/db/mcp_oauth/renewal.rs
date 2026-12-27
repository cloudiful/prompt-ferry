use super::*;

pub(crate) struct DueGrant {
    pub server_id: Uuid,
    pub owner_user_id: i64,
    pub connection_id: Uuid,
    pub generation: i64,
}

pub(crate) struct Health {
    pub renewal_enabled: bool,
    pub last_refreshed_at: Option<DateTime<Utc>>,
    pub next_refresh_at: Option<DateTime<Utc>>,
    pub refresh_failures: i32,
    pub refresh_error: Option<String>,
    pub refresh_started_at: Option<DateTime<Utc>>,
}

impl crate::db::ConfigRepository {
    pub(crate) async fn due_grants(&self, cursor: Uuid) -> Result<Vec<DueGrant>> {
        Ok(
            sqlx::query_file_as!(DueGrant, "src/sql/mcp_oauth/due.sql", cursor)
                .fetch_all(self.pool())
                .await?,
        )
    }

    pub(crate) async fn renewal_health(&self, c: &McpOAuthCredential) -> Result<Health> {
        Ok(sqlx::query_file_as!(
            Health,
            "src/sql/mcp_oauth/health.sql",
            c.server_id,
            c.owner_user_id,
            c.connection_id,
            c.generation
        )
        .fetch_one(self.pool())
        .await?)
    }

    pub(crate) async fn toggle_renewal(
        &self,
        c: &McpOAuthCredential,
        viewer: i64,
        enabled: bool,
    ) -> Result<bool> {
        Ok(sqlx::query_file!(
            "src/sql/mcp_oauth/toggle.sql",
            c.server_id,
            c.owner_user_id,
            c.connection_id,
            c.config_fingerprint,
            enabled,
            viewer
        )
        .execute(self.pool())
        .await?
        .rows_affected()
            == 1)
    }

    pub(crate) async fn begin_refresh(
        &self,
        c: &McpOAuthCredential,
        lease_owner: Uuid,
        background: bool,
    ) -> Result<bool> {
        Ok(sqlx::query_file!(
            "src/sql/mcp_oauth/begin_refresh.sql",
            c.server_id,
            c.owner_user_id,
            c.connection_id,
            c.generation,
            c.config_fingerprint,
            lease_owner,
            background
        )
        .execute(self.pool())
        .await?
        .rows_affected()
            == 1)
    }

    pub(crate) async fn refresh_failed(
        &self,
        server: Uuid,
        owner: i64,
        fence: McpOAuthRefreshFence,
        code: &'static str,
        retry_after: Option<i64>,
    ) -> Result<()> {
        sqlx::query_file!(
            "src/sql/mcp_oauth/refresh_failed.sql",
            server,
            owner,
            fence.connection_id,
            fence.generation,
            fence.lease_owner,
            code,
            retry_after
        )
        .execute(self.pool())
        .await?;
        Ok(())
    }
}
