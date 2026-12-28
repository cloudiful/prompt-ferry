//! PostgreSQL configuration repository for the worker admin API.

pub mod archive;
pub mod audit;
pub mod capabilities;
pub mod client_keys;
pub mod endpoints;
pub mod endpoints_map;
pub mod import;
pub mod mcp;
pub mod mcp_oauth;
pub mod model_routes;
pub mod model_routes_map;
pub mod openrouter_catalog;
pub mod relay_snapshot;
pub mod settings;
pub mod snapshot;
mod snapshot_pg_map;
mod snapshot_postgres;
pub mod snapshot_source;

use sqlx::PgPool;

pub use audit::{
    ConfigAuditAction, ConfigAuditDomainCount, ConfigAuditEntry, ConfigAuditPage,
    ConfigAuditRecord, record_best_effort, repository_backend_kind,
};
pub use capabilities::Capability;
pub use client_keys::{UnifiedClientKey, UnifiedClientKeyCreated};
pub use endpoints::{UnifiedEndpointApiKey, UnifiedEndpointPage, UnifiedProviderEndpoint};
pub use import::{
    ConfigImportApplied, ConfigImportDomainDiff, ConfigImportDomainSummary, ConfigImportPreview,
    ImportError, apply_config_import, preview_config_import,
};
pub use model_routes::{UnifiedModelRoute, UnifiedModelRoutePage, UnifiedModelRouteTarget};
pub use openrouter_catalog::OpenRouterCatalogSnapshot;
pub use settings::UnifiedSetting;
pub use snapshot::{
    ClientKeySnapshot, ConfigBackendKind, ConfigSnapshot, EndpointApiKeySnapshot,
    EndpointOAuthSnapshot, EndpointSnapshot, LegacyAccountSnapshot, McpCredentialSnapshot,
    McpServerSnapshot, ModelRouteSnapshot, ModelRouteTargetSnapshot, SNAPSHOT_FORMAT_VERSION,
    SecretRecovery, SettingSnapshot, SnapshotDomainSummary, SnapshotDomains, SnapshotManifest,
    UserRedactionConfigSnapshot, UserSnapshot,
};
pub use snapshot_source::build_config_snapshot;

#[derive(Clone)]
pub struct ConfigRepository {
    pool: PgPool,
    pub(crate) account_manager: Option<crate::relay_secrets::RelaySecretManager>,
}

impl ConfigRepository {
    pub fn postgres(pool: &PgPool) -> Self {
        Self {
            pool: pool.clone(),
            account_manager: None,
        }
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }
}

#[cfg(test)]
mod archive_test_fixtures;
#[cfg(test)]
mod archive_tests;
