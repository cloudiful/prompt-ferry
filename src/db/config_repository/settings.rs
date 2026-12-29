//! Worker settings CRUD for the unified configuration repository.
//!
//! The repository handles every JSON-backed setting the worker reads at
//! startup (request content logging, usage retention, redaction config,
//! relay IP whitelist, model route whitelist, etc.) and persists
//! them in PostgreSQL.

use anyhow::{Context, Result};
use serde::{Serialize, de::DeserializeOwned};

use super::ConfigRepository;
use super::snapshot::SettingSnapshot;

#[derive(Debug, Clone, Serialize)]
pub struct UnifiedSetting {
    pub key: String,
    pub version: i64,
    pub value: serde_json::Value,
}

impl UnifiedSetting {
    fn from_postgres(key: String, version: i64, value: serde_json::Value) -> Self {
        Self {
            key,
            version,
            value,
        }
    }
}

impl super::ConfigRepository {
    pub async fn get_json_setting<T>(&self, key: &str) -> Result<Option<T>>
    where
        T: DeserializeOwned,
    {
        crate::db::get_json_setting(self.pool(), key).await
    }

    pub async fn set_json_setting<T>(&self, key: &str, value: &T) -> Result<()>
    where
        T: Serialize,
    {
        crate::db::set_json_setting(self.pool(), key, value)
            .await
            .context("failed to set JSON setting")?;
        Ok(())
    }

    pub async fn get_setting(&self, key: &str) -> Result<Option<UnifiedSetting>> {
        let setting = crate::db::get_json_setting::<serde_json::Value>(self.pool(), key).await?;
        let Some(value) = setting else {
            return Ok(None);
        };
        Ok(Some(UnifiedSetting::from_postgres(
            key.to_string(),
            1,
            value,
        )))
    }

    pub async fn get_bool_setting(&self, key: &str, default: bool) -> Result<bool> {
        crate::db::get_bool_setting(self.pool(), key, default).await
    }

    pub async fn set_bool_setting(&self, key: &str, enabled: bool) -> Result<()> {
        crate::db::set_bool_setting(self.pool(), key, enabled).await
    }
}

/// Whether a settings row belongs to the running deployment instead of the
/// portable configuration.
///
/// The coordination rows are excluded: the snapshot version counter and the
/// shared Valkey row belong to the deployment that runs the worker, so they
/// never travel in an archive and an import never resets them.
pub(super) fn is_internal_coordination_setting(key: &str) -> bool {
    crate::db::INTERNAL_COORDINATION_SETTING_KEYS.contains(&key)
}

pub(super) const RETIRED_CACHE_ALERT_KEY: &str = "cache_alert";

/// Every row of `worker_settings`, used by the encrypted configuration export.
/// Settings are configuration, never runtime history.
///
/// The internal coordination rows are excluded: the snapshot version counter
/// belongs to the running deployment and must never travel in an archive.
pub(super) async fn list_all_settings_postgres(
    pool: &sqlx::PgPool,
) -> Result<Vec<SettingSnapshot>> {
    use sea_orm::{EntityTrait, QueryOrder};

    let db = crate::db::seaorm::postgres_connection(pool);
    let rows = crate::db::entities::postgres::worker_settings::Entity::find()
        .order_by_asc(crate::db::entities::postgres::worker_settings::Column::SettingKey)
        .all(&db)
        .await
        .map_err(crate::db::seaorm::native_error)?;
    Ok(rows
        .into_iter()
        .filter(|row| row.setting_key != RETIRED_CACHE_ALERT_KEY)
        .filter(|row| !is_internal_coordination_setting(&row.setting_key))
        .map(|row| SettingSnapshot {
            key: row.setting_key,
            // `worker_settings` has no per-row version.
            version: 1,
            value: row.setting_value,
            updated_at: Some(row.updated_at),
        })
        .collect())
}

impl ConfigRepository {
    pub(crate) async fn replace_model_catalog(
        &self,
        old: Option<serde_json::Value>,
        next: serde_json::Value,
    ) -> Result<bool> {
        use crate::db::entities::postgres::worker_settings::{ActiveModel, Column, Entity};
        use sea_orm::{
            ColumnTrait, EntityTrait, QueryFilter, Set,
            sea_query::{Expr, OnConflict},
        };
        let key = crate::worker_admin_types::ModelCatalogSettings::KEY;
        let db = crate::db::seaorm::postgres_connection(self.pool());
        if let Some(old) = old {
            let result = Entity::update_many()
                .filter(Column::SettingKey.eq(key))
                .filter(Column::SettingValue.eq(old))
                .col_expr(Column::SettingValue, Expr::value(next))
                .col_expr(Column::UpdatedAt, Expr::current_timestamp().into())
                .exec(&db)
                .await?;
            Ok(result.rows_affected == 1)
        } else {
            let rows = Entity::insert(ActiveModel {
                setting_key: Set(key.to_owned()),
                setting_value: Set(next),
                ..Default::default()
            })
            .on_conflict(
                OnConflict::column(Column::SettingKey)
                    .do_nothing()
                    .to_owned(),
            )
            .exec_without_returning(&db)
            .await?;
            Ok(rows == 1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::is_internal_coordination_setting;

    #[test]
    fn the_coordination_rows_never_travel_in_an_archive() {
        assert!(is_internal_coordination_setting(
            crate::db::SHARED_VALKEY_SETTINGS_KEY
        ));
        assert!(is_internal_coordination_setting(
            crate::db::RELAY_SNAPSHOT_VERSION_SETTINGS_KEY
        ));
        assert!(!is_internal_coordination_setting(
            crate::db::config_repository::snapshot::legacy::LEGACY_RAW_OBJECT_STORE_SETTINGS_KEY
        ));
        assert!(!is_internal_coordination_setting("redaction_enabled"));
    }
}
