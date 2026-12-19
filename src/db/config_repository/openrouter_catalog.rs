use anyhow::Result;
use chrono::{DateTime, Utc};
use sea_orm::sea_query::{Expr, OnConflict};
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter, QueryOrder, QuerySelect, Set};

use super::ConfigRepository;
use crate::db::entities::postgres::{openrouter_catalog_sources, provider_endpoints};
use crate::db::seaorm::{native_error, postgres_connection};

#[derive(Debug, Clone)]
pub struct OpenRouterCatalogSnapshot {
    pub source: String,
    pub catalog: serde_json::Value,
    pub fetched_at: DateTime<Utc>,
}

impl ConfigRepository {
    pub async fn load_openrouter_catalog_proxy_candidates(&self) -> Result<Vec<(String, String)>> {
        use provider_endpoints::Column;
        let db = postgres_connection(self.pool());
        provider_endpoints::Entity::find()
            .select_only()
            .columns([Column::BaseUrl, Column::ProxyUrl])
            .filter(Column::Enabled.eq(true))
            .filter(Column::Scope.eq("admin"))
            .filter(Column::OwnerUserId.is_null())
            .filter(Column::ProxyUrl.is_not_null())
            .filter(Expr::cust("btrim(proxy_url) <> ''"))
            .order_by_asc(Column::EndpointId)
            .into_tuple::<(String, String)>()
            .all(&db)
            .await
            .map_err(native_error)
    }

    pub async fn load_openrouter_catalog_sources(&self) -> Result<Vec<OpenRouterCatalogSnapshot>> {
        let db = postgres_connection(self.pool());
        let rows = openrouter_catalog_sources::Entity::find()
            .all(&db)
            .await
            .map_err(native_error)?;
        Ok(rows
            .into_iter()
            .map(|row| OpenRouterCatalogSnapshot {
                source: row.source,
                catalog: row.catalog,
                fetched_at: row.fetched_at,
            })
            .collect())
    }

    pub async fn save_openrouter_catalog_source(
        &self,
        source: &str,
        catalog: &serde_json::Value,
        fetched_at: DateTime<Utc>,
    ) -> Result<()> {
        use openrouter_catalog_sources::{ActiveModel, Column, Entity};
        let db = postgres_connection(self.pool());
        Entity::insert(ActiveModel {
            source: Set(source.to_owned()),
            catalog: Set(catalog.clone()),
            fetched_at: Set(fetched_at),
            ..Default::default()
        })
        .on_conflict(
            OnConflict::column(Column::Source)
                .update_columns([Column::Catalog, Column::FetchedAt])
                .value(
                    Column::UpdatedAt,
                    sea_orm::sea_query::Expr::current_timestamp(),
                )
                .to_owned(),
        )
        .exec(&db)
        .await
        .map_err(native_error)?;
        Ok(())
    }
}
