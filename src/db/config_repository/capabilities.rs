//! Per-path admin API capabilities.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    Endpoints,
    ModelRoutes,
    ModelRouteTest,
    ClientKeys,
    Settings,
    RequestRecords,
    EndpointSetting,
    McpServers,
    McpCredentials,
    McpCatalog,
    ConversationEndpointOverride,
    AvailableModels,
    SnapshotPublication,
    SharedValkey,
    ConfigExport,
    ConfigImport,
    ConfigAudit,
    Workers,
}

impl Capability {
    pub fn for_path(path: &str) -> Option<Self> {
        if path == "/admin/config-audit" || path.starts_with("/admin/config-audit/") {
            return Some(Self::ConfigAudit);
        }
        if path == "/admin/config-export" || path.starts_with("/admin/config-export/") {
            return Some(Self::ConfigExport);
        }
        if path == "/admin/config-import" || path.starts_with("/admin/config-import/") {
            return Some(Self::ConfigImport);
        }
        if path == "/admin/endpoints" || path == "/admin/endpoints/test" {
            return Some(Self::Endpoints);
        }
        if path.starts_with("/admin/endpoints/") {
            return Some(Self::Endpoints);
        }
        // The dedicated test endpoint depends on PostgreSQL-only
        // `model_route_candidates` and is gated separately from the regular
        // CRUD endpoints so the rejection carries its own capability code.
        if path == "/admin/model-routes/test" {
            return Some(Self::ModelRouteTest);
        }
        if path == "/admin/model-routes" {
            return Some(Self::ModelRoutes);
        }
        if path.starts_with("/admin/model-routes/") {
            return Some(Self::ModelRoutes);
        }
        if path == "/admin/nodes" {
            return Some(Self::Workers);
        }
        if path == "/me/client-keys" || path.starts_with("/me/client-keys/") {
            return Some(Self::ClientKeys);
        }
        if path.starts_with("/admin/users/") && path.contains("/client-keys") {
            return Some(Self::ClientKeys);
        }
        match path {
            "/settings/endpoint" => return Some(Self::EndpointSetting),
            "/settings/redaction"
            | "/settings/redaction/custom-strings"
            | "/settings/redaction/preview" => return Some(Self::Settings),
            "/settings/request-content-logging"
            | "/settings/usage-retention"
            | "/settings/cache-alert"
            | "/settings/stream-delta-batching"
            | "/settings/model-route-whitelist"
            | "/settings/relay-ip-whitelist" => return Some(Self::Settings),
            "/settings/shared-valkey" => return Some(Self::SharedValkey),
            _ => {}
        }
        if path.starts_with("/admin/conversations/") && path.ends_with("/endpoint-override") {
            return Some(Self::ConversationEndpointOverride);
        }
        if path == "/admin/request-records" || path.starts_with("/admin/request-records/") {
            return Some(Self::RequestRecords);
        }
        if path == "/admin/mcp-servers" {
            return Some(Self::McpServers);
        }
        if path.starts_with("/admin/mcp-servers/") {
            if path.ends_with("/catalog") || path.ends_with("/test") {
                return Some(Self::McpCatalog);
            }
            if path.ends_with("/credentials") {
                return Some(Self::McpCredentials);
            }
            return Some(Self::McpServers);
        }
        if path == "/me/models" {
            return Some(Self::AvailableModels);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_paths_map_to_their_capability() {
        assert_eq!(
            Capability::for_path("/admin/endpoints"),
            Some(Capability::Endpoints)
        );
        assert_eq!(
            Capability::for_path("/admin/endpoints/abc/test"),
            Some(Capability::Endpoints)
        );
        assert_eq!(
            Capability::for_path("/admin/model-routes"),
            Some(Capability::ModelRoutes)
        );
        assert_eq!(
            Capability::for_path("/admin/model-routes/abc/test"),
            Some(Capability::ModelRoutes)
        );
        assert_eq!(
            Capability::for_path("/admin/model-routes/test"),
            Some(Capability::ModelRouteTest)
        );
        assert_eq!(
            Capability::for_path("/admin/nodes"),
            Some(Capability::Workers)
        );
        assert_eq!(
            Capability::for_path("/me/client-keys"),
            Some(Capability::ClientKeys)
        );
        assert_eq!(
            Capability::for_path("/admin/users/7/client-keys"),
            Some(Capability::ClientKeys)
        );
        assert_eq!(
            Capability::for_path("/settings/endpoint"),
            Some(Capability::EndpointSetting)
        );
        assert_eq!(
            Capability::for_path("/settings/redaction"),
            Some(Capability::Settings)
        );
        assert_eq!(
            Capability::for_path("/settings/usage-retention"),
            Some(Capability::Settings)
        );
        assert_eq!(
            Capability::for_path("/settings/cache-alert"),
            Some(Capability::Settings)
        );
        assert_eq!(
            Capability::for_path("/settings/shared-valkey"),
            Some(Capability::SharedValkey)
        );
        assert_eq!(
            Capability::for_path("/admin/conversations/abc/endpoint-override"),
            Some(Capability::ConversationEndpointOverride)
        );
        assert_eq!(
            Capability::for_path("/me/models"),
            Some(Capability::AvailableModels)
        );
        assert_eq!(
            Capability::for_path("/admin/mcp-servers"),
            Some(Capability::McpServers)
        );
        assert_eq!(
            Capability::for_path("/admin/mcp-servers/abc/catalog"),
            Some(Capability::McpCatalog)
        );
        assert_eq!(
            Capability::for_path("/admin/mcp-servers/abc/credentials"),
            Some(Capability::McpCredentials)
        );
        // Quota-group and credential-balance routes were removed (issue #414
        // Phase 2); they no longer map to a capability.
        assert_eq!(
            Capability::for_path("/admin/mcp-servers/abc/credentials/def/quota-group"),
            Some(Capability::McpServers)
        );
        assert_eq!(
            Capability::for_path("/admin/mcp-servers/abc/credentials/def/refresh"),
            Some(Capability::McpServers)
        );
        assert_eq!(Capability::for_path("/admin/mcp-quota-groups"), None);
        assert_eq!(
            Capability::for_path("/admin/config-export"),
            Some(Capability::ConfigExport)
        );
        assert_eq!(
            Capability::for_path("/admin/config-export/metadata"),
            Some(Capability::ConfigExport)
        );
        assert_eq!(
            Capability::for_path("/admin/config-import"),
            Some(Capability::ConfigImport)
        );
        assert_eq!(
            Capability::for_path("/admin/config-import/preview"),
            Some(Capability::ConfigImport)
        );
        assert_eq!(
            Capability::for_path("/admin/config-audit"),
            Some(Capability::ConfigAudit)
        );
        assert_eq!(
            Capability::for_path("/admin/request-records/summary"),
            Some(Capability::RequestRecords)
        );
        assert_eq!(Capability::for_path("/auth/me"), None);
    }
}
