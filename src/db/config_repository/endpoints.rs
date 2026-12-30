//! Provider endpoint CRUD for the unified configuration repository.
//!
//! The endpoint DTO is shared with the legacy admin API; mapping helpers live
//! in `endpoints_map.rs` and the PostgreSQL backing uses the SQL files in
//! `src/sql/endpoints/`.

use crate::db::entities::postgres::{endpoint_oauth_tokens, provider_endpoints};
use crate::db::seaorm::{native_error, postgres_connection};
use anyhow::{Context, Result};
use sea_orm::sea_query::{Expr, ExprTrait, Func, OnConflict};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QuerySelect, Set};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

use super::{ConfigRepository, endpoints_map};
use crate::{
    config::NativeApi,
    db::{
        EndpointCreate, EndpointOAuthToken, EndpointOAuthTokenSet, EndpointPage, EndpointPlan,
        ProviderEndpoint as PgProviderEndpoint,
    },
};

pub(crate) struct EndpointProbe {
    pub endpoint: UnifiedProviderEndpoint,
    pub api_key: String,
    pub proxy_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UnifiedProviderEndpoint {
    pub endpoint_id: Uuid,
    pub scope: String,
    pub owner_user_id: Option<i64>,
    pub name: String,
    pub provider: crate::db::EndpointProvider,
    pub provider_region: Option<crate::db::EndpointRegion>,
    /// Issue #599 R2a: upstream plan axis, derived server-side from the
    /// stored OAuth token (`EndpointPlan::resolve`). Never trusted blindly
    /// from the client.
    pub plan: EndpointPlan,
    /// Issue #637: free-form service-tier override carried through the
    /// unified admin shape; `None` means inherit (no override).
    pub service_tier: Option<String>,
    pub base_url: String,
    pub native_api: NativeApi,
    pub native_api_source: String,
    pub key_lb_enabled: bool,
    pub enabled: bool,
    pub mcp_enabled: bool,
    // Issue #368 Phase C (P2): response-side saved-proxy indicator.
    // `true` when a proxy URL is stored; the secret itself is never echoed.
    pub has_proxy_url: bool,
    // Issue #599 R2a: response-side saved-OAuth-token indicator. `true` when
    // a ChatGPT OAuth token is stored; the secrets themselves are never
    // echoed, mirroring `has_proxy_url`.
    pub has_oauth_token: bool,
    // Issue #589: response-side saved-Admin-API-Key indicator. The secret is
    // read through the dedicated repository query and never reaches this
    // shape.
    pub has_admin_api_key: bool,
    // Issue #392 Phase K: endpoint default windows (empty means all-day).
    pub active_windows: Vec<crate::db::ActiveWindow>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
    pub api_keys: Vec<UnifiedEndpointApiKey>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UnifiedEndpointApiKey {
    pub key_id: Uuid,
    pub endpoint_id: Uuid,
    pub key_label: String,
    pub position: i32,
    pub enabled: bool,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UnifiedEndpointPage {
    pub total: i64,
    pub endpoints: Vec<UnifiedProviderEndpoint>,
    pub first: i64,
    pub rows: i64,
    #[serde(skip)]
    pub admin_proxy_urls: HashMap<Uuid, String>,
}

impl From<UnifiedProviderEndpoint> for PgProviderEndpoint {
    fn from(value: UnifiedProviderEndpoint) -> Self {
        endpoints_map::unified_to_pg(value)
    }
}

impl From<UnifiedEndpointPage> for crate::worker_admin_types::EndpointPageResponse {
    fn from(value: UnifiedEndpointPage) -> Self {
        let proxy_urls = value.admin_proxy_urls;
        Self {
            total: value.total,
            endpoints: value
                .endpoints
                .into_iter()
                .map(|endpoint| {
                    let proxy_url = proxy_urls.get(&endpoint.endpoint_id).cloned();
                    crate::worker_admin_types::AdminProviderEndpoint::from_unified(
                        endpoint, proxy_url,
                    )
                })
                .collect(),
            first: value.first,
            rows: value.rows,
        }
    }
}

impl UnifiedProviderEndpoint {
    /// Render the unified endpoint into the legacy `ProviderEndpoint` shape
    /// that the existing admin API returns to callers.
    pub fn into_pg(self) -> PgProviderEndpoint {
        endpoints_map::unified_to_pg(self)
    }
}

/// Issue #599 R2a: stamp the derived plan + token presence onto a unified
/// endpoint after mapping. `token_ids` holds every endpoint with a stored
/// (non-cleared) OAuth token.
fn stamp_oauth_presence(endpoint: &mut UnifiedProviderEndpoint, token_ids: &HashSet<Uuid>) {
    endpoint.has_oauth_token = token_ids.contains(&endpoint.endpoint_id);
    endpoint.plan = EndpointPlan::resolve(endpoint.provider, endpoint.has_oauth_token);
}

impl super::ConfigRepository {
    pub async fn list_endpoints_page(
        &self,
        first: i64,
        rows: i64,
        viewer: Option<i64>,
    ) -> Result<UnifiedEndpointPage> {
        let page: EndpointPage =
            crate::db::list_endpoints_page(&self.pool, first, rows, viewer).await?;
        // Issue #599 R2a: one presence query stamps the whole page (no N+1);
        // the secrets themselves never leave the token table.
        let token_ids = self
            .list_endpoint_oauth_token_ids()
            .await?
            .into_iter()
            .collect::<HashSet<_>>();
        // Issue #589: same one-query presence stamp for the saved Admin API
        // key; the secret never leaves its column.
        let admin_key_ids = self.endpoint_admin_key_ids().await?;
        let admin_proxy_urls = if viewer.is_none() {
            page.endpoints
                .iter()
                .filter(|endpoint| endpoint.scope == "admin" && endpoint.owner_user_id.is_none())
                .filter_map(|endpoint| {
                    let proxy_url = endpoint
                        .proxy_url
                        .as_deref()
                        .map(str::trim)
                        .filter(|value| !value.is_empty())?;
                    Some((endpoint.endpoint_id, proxy_url.to_string()))
                })
                .collect()
        } else {
            HashMap::new()
        };
        Ok(UnifiedEndpointPage {
            total: page.total,
            endpoints: page
                .endpoints
                .into_iter()
                .map(|endpoint| {
                    let mut unified = endpoints_map::from_postgres(endpoint);
                    stamp_oauth_presence(&mut unified, &token_ids);
                    unified.has_admin_api_key = admin_key_ids.contains(&unified.endpoint_id);
                    unified
                })
                .collect(),
            first: page.first,
            rows: page.rows,
            admin_proxy_urls,
        })
    }

    /// Issue #99 P1: the endpoint ids a viewer may see. The route targets of
    /// the safe model-route catalog are filtered against this set, so a
    /// target never names a hidden endpoint.
    pub async fn list_visible_endpoint_ids(&self, viewer: Option<i64>) -> Result<HashSet<Uuid>> {
        crate::db::list_visible_endpoint_ids(self.pool(), viewer).await
    }

    pub async fn get_endpoint(&self, endpoint_id: Uuid) -> Result<Option<UnifiedProviderEndpoint>> {
        let endpoint = crate::db::get_endpoint(&self.pool, endpoint_id)
            .await?
            .map(endpoints_map::from_postgres);
        let Some(mut unified) = endpoint else {
            return Ok(None);
        };
        // Issue #599 R2a: presence reuses the secret read; the row is dropped
        // without logging, keeping single-endpoint fetches at one extra
        // indexed query.
        let present = self.get_endpoint_oauth_token(endpoint_id).await?.is_some();
        unified.has_oauth_token = present;
        unified.plan = EndpointPlan::resolve(unified.provider, present);
        // Issue #589: reuse the secret read for presence; the value is
        // dropped without logging.
        unified.has_admin_api_key = self.endpoint_admin_api_key(endpoint_id).await?.is_some();
        Ok(Some(unified))
    }

    /// Load an endpoint with its decrypted API keys for an internal provider
    /// integration. This is intentionally crate-private; admin responses use
    /// the redacted unified endpoint shape above.
    pub(crate) async fn get_endpoint_for_mcp(
        &self,
        endpoint_id: Uuid,
    ) -> Result<Option<PgProviderEndpoint>> {
        crate::db::get_endpoint(self.pool(), endpoint_id).await
    }

    pub async fn create_endpoint(
        &self,
        _endpoint_id: Uuid,
        input: EndpointCreate,
        mcp_enabled: bool,
    ) -> Result<UnifiedProviderEndpoint> {
        let endpoint = crate::db::create_endpoint_with_mcp(&self.pool, input, mcp_enabled)
            .await
            .context("failed to create endpoint")?;
        Ok(endpoints_map::from_postgres(endpoint))
    }

    pub async fn update_endpoint(
        &self,
        existing: &UnifiedProviderEndpoint,
        input: EndpointCreate,
        mcp_enabled: bool,
    ) -> Result<Option<UnifiedProviderEndpoint>> {
        Ok(crate::db::update_endpoint(
            &self.pool,
            existing.endpoint_id,
            input,
            mcp_enabled,
            existing.updated_at,
        )
        .await?
        .map(endpoints_map::from_postgres))
    }

    pub(crate) async fn update_endpoint_keys(
        &self,
        existing: &PgProviderEndpoint,
        keys: &[crate::db::EndpointApiKeyCreate],
        key_lb_enabled: bool,
        admin_api_key: Option<&str>,
    ) -> Result<Option<UnifiedProviderEndpoint>> {
        use crate::db::endpoints;
        use provider_endpoints::{Column, Entity};
        use sea_orm::TransactionTrait;

        let endpoint_id = existing.endpoint_id;
        let tx = postgres_connection(&self.pool)
            .begin()
            .await
            .map_err(native_error)?;
        let mut update = Entity::update_many();
        if let Some(key) = admin_api_key {
            update = update.col_expr(
                Column::AdminApiKey,
                Expr::value(normalize_admin_api_key(Some(key))),
            );
        }
        let updated = update
            .col_expr(
                Column::ApiKey,
                Expr::value(
                    keys.iter()
                        .find(|key| key.enabled)
                        .map(|key| key.api_key.clone())
                        .unwrap_or_default(),
                ),
            )
            .col_expr(Column::KeyLbEnabled, Expr::value(key_lb_enabled))
            .col_expr(Column::UpdatedAt, Expr::current_timestamp())
            .filter(Column::EndpointId.eq(endpoint_id))
            .filter(Column::Scope.eq(existing.scope.clone()))
            .filter(Column::UpdatedAt.eq(existing.updated_at))
            .exec(&tx)
            .await
            .map_err(native_error)?;
        if updated.rows_affected == 0 {
            tx.rollback().await.map_err(native_error)?;
            return Ok(None);
        }
        endpoints::replace_endpoint_api_keys(&tx, endpoint_id, keys).await?;
        let endpoint = endpoints::load_endpoint_projection(&tx, endpoint_id)
            .await?
            .context("missing locked endpoint")?;
        let endpoint = endpoints::attach_endpoint_api_keys(&tx, vec![endpoint])
            .await?
            .remove(0);
        let mut endpoint = endpoints_map::from_postgres(endpoint);
        stamp_oauth_presence(
            &mut endpoint,
            &endpoints::oauth_token_endpoint_ids_on(&tx, Some(&[endpoint_id])).await?,
        );
        endpoint.has_admin_api_key = Entity::find_by_id(endpoint_id)
            .select_only()
            .column(Column::EndpointId)
            .filter(Column::AdminApiKey.is_not_null())
            .filter(Column::AdminApiKey.ne(""))
            .into_tuple::<Uuid>()
            .one(&tx)
            .await
            .map_err(native_error)?
            .is_some();
        tx.commit().await.map_err(native_error)?;
        Ok(Some(endpoint))
    }

    pub async fn delete_endpoint(&self, endpoint_id: Uuid) -> Result<bool> {
        crate::db::delete_endpoint(self.pool(), endpoint_id).await
    }

    pub(crate) async fn endpoint_probe(&self, endpoint_id: Uuid) -> Result<Option<EndpointProbe>> {
        use crate::db::endpoints;
        let tx = endpoints::endpoint_snapshot(&self.pool).await?;
        let Some(mut endpoint) = endpoints::load_endpoint_projection(&tx, endpoint_id).await?
        else {
            return Ok(None);
        };
        endpoint.has_oauth_token = endpoint.provider.supports_chatgpt_subscription_plan()
            && endpoints::oauth_token_endpoint_ids_on(&tx, Some(&[endpoint_id]))
                .await?
                .contains(&endpoint_id);
        endpoint.plan = EndpointPlan::resolve(endpoint.provider, endpoint.has_oauth_token);
        if endpoint.has_oauth_token {
            tx.commit().await.map_err(native_error)?;
            endpoint.api_key.clear();
        } else {
            endpoint = endpoints::hydrate_endpoint_snapshot(tx, vec![endpoint])
                .await?
                .remove(0);
        }
        Ok(Some(EndpointProbe {
            api_key: std::mem::take(&mut endpoint.api_key),
            proxy_url: endpoint.proxy_url.take(),
            endpoint: endpoints_map::from_postgres(endpoint),
        }))
    }

    /// Issue #368 Phase A: decrypted outbound proxy default for an endpoint.
    /// `None` means direct. PG reads the plaintext column. Admin listings
    /// never expose this value.
    pub async fn endpoint_proxy_url(&self, endpoint_id: Uuid) -> Result<Option<String>> {
        let endpoint = crate::db::get_endpoint(&self.pool, endpoint_id).await?;
        Ok(endpoint.and_then(|e| e.proxy_url))
    }

    /// Issue #599 R2a: store (`Some`) or clear (`None`, NULL convention) the
    /// ChatGPT OAuth token for an endpoint. The endpoint must exist either
    /// way. The OpenAI-only gate guards storing a credential, so a non-OpenAI
    /// endpoint can never acquire one; clearing deliberately bypasses that
    /// gate, because a provider or plan switch moves the endpoint first and
    /// only then drops the orphaned token (issue #599 R2a P1). Secrets stay
    /// server-side; admin responses only ever see `has_oauth_token`.
    pub async fn set_endpoint_oauth_token(
        &self,
        endpoint_id: Uuid,
        token: Option<EndpointOAuthTokenSet>,
    ) -> Result<()> {
        use sea_orm::TransactionTrait;
        let tx = postgres_connection(&self.pool)
            .begin()
            .await
            .map_err(native_error)?;
        let provider = provider_endpoints::Entity::find_by_id(endpoint_id)
            .select_only()
            .column(provider_endpoints::Column::Provider)
            .lock_exclusive()
            .into_tuple::<String>()
            .one(&tx)
            .await
            .map_err(native_error)?
            .ok_or_else(|| anyhow::anyhow!("endpoint {endpoint_id} not found"))?;
        let provider = crate::db::EndpointProvider::from_str_or_default(&provider);
        if token.is_some() && !provider.supports_chatgpt_subscription_plan() {
            anyhow::bail!("chatgpt oauth token requires an openai endpoint (found {provider:?})");
        }
        let has_token = token.is_some();
        Self::postgres_set_endpoint_oauth_token(&tx, endpoint_id, token).await?;
        if has_token {
            crate::db::public_accounts::legacy::sync_endpoint_owners(&tx, endpoint_id).await?;
        }
        provider_endpoints::Entity::update_many()
            .col_expr(
                provider_endpoints::Column::UpdatedAt,
                Expr::current_timestamp(),
            )
            .filter(provider_endpoints::Column::EndpointId.eq(endpoint_id))
            .exec(&tx)
            .await
            .map_err(native_error)?;
        crate::db::public_accounts::revoke_changed_pools(&tx, Some(endpoint_id)).await?;
        tx.commit().await.map_err(native_error)
    }

    /// Issue #599 R2a: drop the stored OAuth token (plan-switch hygiene).
    /// Works on any provider so a switch away from OpenAI still removes the
    /// orphaned credential; never fails for a missing token and leaves the
    /// endpoint itself untouched.
    pub async fn clear_endpoint_oauth_token(&self, endpoint_id: Uuid) -> Result<()> {
        self.set_endpoint_oauth_token(endpoint_id, None).await
    }

    /// Issue #599 R2a/R2b: load the decrypted OAuth token for internal use
    /// (token refresh and login completion in R2b). Crate-private on purpose:
    /// the return type carries secrets, so no admin response type may contain
    /// it. `None` means absent or cleared.
    pub(crate) async fn get_endpoint_oauth_token(
        &self,
        endpoint_id: Uuid,
    ) -> Result<Option<EndpointOAuthToken>> {
        self.read_endpoint_oauth_token(endpoint_id, None).await
    }

    pub(crate) async fn read_endpoint_oauth_token(
        &self,
        endpoint_id: Uuid,
        probe: Option<(chrono::DateTime<chrono::Utc>, Option<Uuid>)>,
    ) -> Result<Option<EndpointOAuthToken>> {
        use crate::db::entities::postgres::model_route_targets as targets;
        use endpoint_oauth_tokens::{Column, Entity};
        use sea_orm::sea_query::Query;
        let mut query = Entity::find_by_id(endpoint_id);
        if let Some((updated_at, target_id)) = probe {
            query = query.filter(
                Column::EndpointId.in_subquery(
                    Query::select()
                        .column(provider_endpoints::Column::EndpointId)
                        .from(provider_endpoints::Entity)
                        .and_where(provider_endpoints::Column::EndpointId.eq(endpoint_id))
                        .and_where(provider_endpoints::Column::UpdatedAt.eq(updated_at))
                        .to_owned(),
                ),
            );
            if let Some(id) = target_id {
                query = query.filter(
                    Column::EndpointId.in_subquery(
                        Query::select()
                            .column(targets::Column::EndpointId)
                            .from(targets::Entity)
                            .and_where(targets::Column::TargetId.eq(id))
                            .and_where(targets::Column::Enabled.eq(true))
                            .to_owned(),
                    ),
                );
            }
        }
        let row = query
            .select_only()
            .columns([
                Column::AccessToken,
                Column::RefreshToken,
                Column::ExpiresAt,
                Column::InvalidatedAt,
            ])
            .into_tuple::<(
                Option<String>,
                Option<String>,
                Option<chrono::DateTime<chrono::Utc>>,
                Option<chrono::DateTime<chrono::Utc>>,
            )>()
            .one(&postgres_connection(&self.pool))
            .await
            .map_err(native_error)?;
        let Some((access_token, refresh_token, expires_at, invalidated_at)) = row else {
            if probe.is_some() {
                return Ok(None);
            }
            return self.public_oauth_token(endpoint_id).await;
        };
        match (access_token, refresh_token) {
            (Some(access_token), Some(refresh_token)) => Ok(Some(EndpointOAuthToken {
                contributed: false,
                endpoint_id,
                access_token,
                refresh_token,
                expires_at,
                invalidated_at,
            })),
            // Cleared (NULL convention) or never stored.
            (None, None) => Ok(None),
            // Refresh without access cannot be used; fail closed.
            (None, Some(_)) => {
                anyhow::bail!("endpoint oauth token is missing its access token")
            }
            // Stale access without refresh reads as absent (clear marker).
            (Some(_), None) => Ok(None),
        }
    }

    /// Issue #599 R2a: IDs of endpoints with a stored (non-cleared) OAuth
    /// token. Drives the derived plan and the admin `has_oauth_token`
    /// indicator without ever touching the secrets themselves.
    pub async fn list_endpoint_oauth_token_ids(&self) -> Result<Vec<Uuid>> {
        Ok(
            crate::db::endpoints::list_oauth_token_endpoint_ids(&self.pool)
                .await?
                .into_iter()
                .collect(),
        )
    }

    /// Issue #589: decrypted Admin API key for the server-side PATCH carry and
    /// the organization usage read. Crate-private on purpose: the return value
    /// is a secret, so no admin response type may contain it. `None` means not
    /// configured or cleared.
    pub(crate) async fn endpoint_admin_api_key(&self, endpoint_id: Uuid) -> Result<Option<String>> {
        use provider_endpoints::{Column, Entity};
        let value = Entity::find_by_id(endpoint_id)
            .select_only()
            .column(Column::AdminApiKey)
            .into_tuple::<Option<String>>()
            .one(&postgres_connection(&self.pool))
            .await
            .map_err(native_error)?
            .flatten();
        Ok(normalize_admin_api_key(value.as_deref()))
    }

    pub async fn get_user_endpoint_setting(&self, user_id: i64) -> Result<Option<Uuid>> {
        crate::db::get_user_endpoint_setting(self.pool(), user_id).await
    }

    pub async fn set_user_endpoint_setting(
        &self,
        user_id: i64,
        endpoint_id: Option<Uuid>,
    ) -> Result<()> {
        crate::db::set_user_endpoint_setting(self.pool(), user_id, endpoint_id).await
    }
}

impl ConfigRepository {
    /// Issue #599 R2a: upsert (`Some`) or clear (`None`, NULL convention) the
    /// OAuth token row. The caller (`ConfigRepository::set_...`) enforces the
    /// OpenAI-only gate, so this stays a plain secret write.
    async fn postgres_set_endpoint_oauth_token(
        tx: &sea_orm::DatabaseTransaction,
        endpoint_id: Uuid,
        token: Option<EndpointOAuthTokenSet>,
    ) -> Result<()> {
        let (access_token, refresh_token, expires_at) = match token {
            Some(token) => (
                Some(token.access_token),
                Some(token.refresh_token),
                token.expires_at,
            ),
            None => (None, None, None),
        };
        use endpoint_oauth_tokens::{ActiveModel, Column, Entity};
        Entity::insert(ActiveModel {
            endpoint_id: Set(endpoint_id),
            access_token: Set(access_token),
            refresh_token: Set(refresh_token),
            expires_at: Set(expires_at),
            invalidated_at: Set(None),
            ..Default::default()
        })
        .on_conflict(
            OnConflict::column(Column::EndpointId)
                .update_columns([
                    Column::AccessToken,
                    Column::RefreshToken,
                    Column::ExpiresAt,
                    Column::InvalidatedAt,
                ])
                .value(Column::UpdatedAt, Expr::current_timestamp())
                .to_owned(),
        )
        .exec(tx)
        .await
        .map_err(native_error)?;
        Ok(())
    }

    pub(crate) async fn replace_endpoint_oauth_token_if_current(
        &self,
        endpoint_id: Uuid,
        revision: Option<Uuid>,
        expected: &EndpointOAuthToken,
        token: EndpointOAuthTokenSet,
    ) -> Result<bool> {
        if expected.contributed != revision.is_some() {
            return Ok(false);
        }
        if let Some(revision) = revision {
            return self
                .change_public_oauth_if_current(endpoint_id, revision, expected, Ok(&token))
                .await;
        }
        use endpoint_oauth_tokens::{Column, Entity};
        let result = Entity::update_many()
            .col_expr(Column::AccessToken, Expr::val(Some(token.access_token)))
            .col_expr(Column::RefreshToken, Expr::val(Some(token.refresh_token)))
            .col_expr(Column::ExpiresAt, Expr::val(token.expires_at))
            .col_expr(
                Column::InvalidatedAt,
                Expr::val(Option::<chrono::DateTime<chrono::Utc>>::None),
            )
            .col_expr(Column::UpdatedAt, Expr::current_timestamp())
            .filter(Column::EndpointId.eq(endpoint_id))
            .filter(Column::AccessToken.eq(expected.access_token.clone()))
            .filter(Column::RefreshToken.eq(expected.refresh_token.clone()))
            .filter(Column::InvalidatedAt.is_null())
            .exec(&postgres_connection(&self.pool))
            .await
            .map_err(native_error)?;
        Ok(result.rows_affected == 1)
    }

    pub(crate) async fn invalidate_endpoint_oauth_token_if_current(
        &self,
        endpoint_id: Uuid,
        revision: Option<Uuid>,
        expected: &EndpointOAuthToken,
        invalidated_at: chrono::DateTime<chrono::Utc>,
    ) -> Result<bool> {
        if expected.contributed != revision.is_some() {
            return Ok(false);
        }
        if let Some(revision) = revision {
            return self
                .change_public_oauth_if_current(
                    endpoint_id,
                    revision,
                    expected,
                    Err(invalidated_at),
                )
                .await;
        }
        use endpoint_oauth_tokens::{Column, Entity};
        let result = Entity::update_many()
            .col_expr(Column::InvalidatedAt, Expr::val(Some(invalidated_at)))
            .col_expr(Column::UpdatedAt, Expr::current_timestamp())
            .filter(Column::EndpointId.eq(endpoint_id))
            .filter(Column::AccessToken.eq(expected.access_token.clone()))
            .filter(Column::RefreshToken.eq(expected.refresh_token.clone()))
            .filter(Column::InvalidatedAt.is_null())
            .exec(&postgres_connection(&self.pool))
            .await
            .map_err(native_error)?;
        Ok(result.rows_affected == 1)
    }

    /// Issue #589: write (or clear) the optional Admin API key column. Blank
    /// values collapse to `NULL`, so a cleared key reads as absent.

    /// Issue #589: decrypted Admin API key for the server-side PATCH carry and
    /// the organization usage read.

    /// Issue #589: endpoints with a stored (non-blank) Admin API key. Drives
    /// the admin `has_admin_api_key` indicator for a page in one query.
    async fn endpoint_admin_key_ids(&self) -> Result<HashSet<Uuid>> {
        use provider_endpoints::{Column, Entity};
        let rows = Entity::find()
            .select_only()
            .column(Column::EndpointId)
            .filter(Column::AdminApiKey.is_not_null())
            .filter(
                Expr::expr(
                    Func::cust(sea_orm::sea_query::Alias::new("btrim"))
                        .arg(Expr::col(Column::AdminApiKey)),
                )
                .ne(""),
            )
            .into_tuple::<Uuid>()
            .all(&postgres_connection(&self.pool))
            .await
            .map_err(native_error)?;
        Ok(rows.into_iter().collect())
    }
}

/// Issue #589: trim an incoming Admin API key and collapse an empty/whitespace
/// value to `None` (clear). Shared by the PostgreSQL read/write paths; the
fn normalize_admin_api_key(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_admin_api_key_trims_and_treats_blank_as_absent() {
        assert_eq!(normalize_admin_api_key(None), None);
        assert_eq!(normalize_admin_api_key(Some("   ")), None);
        assert_eq!(
            normalize_admin_api_key(Some("  sk-admin  ")),
            Some("sk-admin".to_string())
        );
    }

    #[test]
    fn pg_endpoint_round_trips_via_mapper() {
        let endpoint_id = Uuid::new_v4();
        let now = chrono::Utc::now();
        let unified = UnifiedProviderEndpoint {
            endpoint_id,
            scope: "admin".to_string(),
            owner_user_id: None,
            name: "primary".to_string(),
            provider: crate::db::EndpointProvider::Generic,
            provider_region: None,
            plan: crate::db::EndpointPlan::PlatformApiKey,
            service_tier: None,
            base_url: "https://example.test".to_string(),
            native_api: NativeApi::Chat,
            native_api_source: "manual".to_string(),
            key_lb_enabled: false,
            enabled: true,
            mcp_enabled: false,
            has_proxy_url: false,
            has_oauth_token: false,
            has_admin_api_key: true,
            active_windows: vec![],
            created_at: now,
            updated_at: now,
            api_keys: vec![],
        };
        let pg: PgProviderEndpoint = unified.into();
        assert_eq!(pg.endpoint_id, endpoint_id);
        assert_eq!(pg.base_url, "https://example.test");
        // Issue #589: the saved-Admin-API-Key indicator survives into the
        // response shape; the secret itself never travels this path.
        assert!(pg.has_admin_api_key);
    }
}
