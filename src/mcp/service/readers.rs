//! The catalog readers.
//!
//! Every reader acquires its catalogs through the coordinated service, so a
//! cold or old catalog is recovered instead of silently skipped.

use futures::{Stream, StreamExt, stream};
use serde_json::Value;
use tracing::warn;

use crate::{
    db::{McpServer, downstream::GrantPolicy},
    worker_admin_types::{McpCatalogResponse, McpCatalogStatus},
};

use crate::mcp::cache::ServerCatalogSnapshot;

use super::{
    builder::{
        AggregateKind, CatalogVisibility, aggregate_item, catalog_items_for_server,
        entries_for_kind,
    },
    catalog::{AGGREGATE_ACQUISITION_BUDGET, McpCatalogService},
};

fn retain_pending(
    pending: Vec<McpServer>,
    delivered: &std::collections::HashSet<uuid::Uuid>,
) -> Vec<McpServer> {
    pending
        .into_iter()
        .filter(|server| !delivered.contains(&server.server_id))
        .collect()
}

async fn collect_aggregate_snapshots(
    results: impl Stream<Item = (McpServer, Option<ServerCatalogSnapshot>)>,
    deadline: tokio::time::Instant,
) -> Vec<(McpServer, ServerCatalogSnapshot)> {
    tokio::pin!(results);
    let mut loaded = Vec::new();
    while let Ok(Some((server, snapshot))) = tokio::time::timeout_at(deadline, results.next()).await
    {
        if let Some(snapshot) = snapshot {
            loaded.push((server, snapshot));
        }
    }
    loaded
}

impl McpCatalogService {
    pub async fn catalog_status(&self, server: &McpServer) -> McpCatalogStatus {
        if !server.enabled {
            return McpCatalogStatus::disabled();
        }
        let lookup = self.cache().lookup(server).await;
        let (last_failure, backoff_active, omitted) = self.cache().recovery_state(server).await;
        let (tool_count, resource_count, prompt_count) = match &lookup.snapshot {
            Some(snapshot) => (
                snapshot
                    .tools
                    .iter()
                    .filter(|item| {
                        item.get("name")
                            .and_then(Value::as_str)
                            .is_none_or(|name| crate::mcp::filtering::is_tool_allowed(server, name))
                    })
                    .count(),
                if crate::mcp::filtering::provider_allows_service_items(server) {
                    snapshot
                        .resources
                        .iter()
                        .filter(|item| {
                            item.get("uri").and_then(Value::as_str).is_none_or(|uri| {
                                !crate::mcp::filtering::is_disabled_item(server, "resources", uri)
                            })
                        })
                        .count()
                } else {
                    0
                },
                if crate::mcp::filtering::provider_allows_service_items(server) {
                    snapshot.prompts.len()
                } else {
                    0
                },
            ),
            None => (0, 0, 0),
        };
        let status = if lookup.snapshot.is_some() {
            "ready"
        } else if last_failure.is_some() || backoff_active {
            "failed"
        } else {
            "recovering"
        };
        McpCatalogStatus {
            status: status.to_string(),
            freshness: lookup.freshness.as_str().to_string(),
            fetched_at: lookup.fetched_at,
            tool_count,
            resource_count,
            prompt_count,
            last_failure: last_failure.map(|failure| failure.as_str().to_string()),
            backoff_active,
            omitted,
        }
    }

    /// The admin and named-server catalog of one server.
    ///
    /// The admin catalog keeps every upstream item, including the ones the
    /// runtime filters out. The named server is acquired through the
    /// coordinated service, so a cold or old catalog is recovered; the other
    /// servers only contribute their cached names to the aggregate naming.
    pub async fn catalog_for_server(
        &self,
        servers: &[McpServer],
        server_id: uuid::Uuid,
    ) -> anyhow::Result<McpCatalogResponse> {
        self.catalog_for_server_with_visibility(servers, server_id, CatalogVisibility::Admin)
            .await
    }

    pub async fn public_catalog_for_server(
        &self,
        servers: &[McpServer],
        server_id: uuid::Uuid,
    ) -> anyhow::Result<McpCatalogResponse> {
        self.catalog_for_server_with_visibility(servers, server_id, CatalogVisibility::Public)
            .await
    }

    async fn catalog_for_server_with_visibility(
        &self,
        servers: &[McpServer],
        server_id: uuid::Uuid,
        visibility: CatalogVisibility,
    ) -> anyhow::Result<McpCatalogResponse> {
        let Some(named) = servers.iter().find(|server| server.server_id == server_id) else {
            return Err(anyhow::anyhow!("mcp server not found or disabled"));
        };
        // One operation context for the whole helper: the named acquisition and
        // every sibling lookup share its absolute deadline and activity.
        let Some(operation) = self.begin_operation() else {
            return Err(anyhow::anyhow!("the MCP catalog read was cancelled"));
        };
        let acquired = self
            .acquire_with_operation(named, &operation)
            .await
            .map_err(|err| super::catalog::not_ready(named, err))?;
        let deadline = operation.deadline;
        let mut loaded = Vec::with_capacity(servers.len());
        for server in servers {
            if server.server_id == named.server_id {
                loaded.push((server.clone(), acquired.snapshot.clone()));
                continue;
            }
            match self.bounded(deadline, self.cache().lookup(server)).await {
                Ok(lookup) => {
                    if let Some(snapshot) = lookup.snapshot {
                        loaded.push((server.clone(), snapshot));
                    }
                }
                Err(err) => warn!(
                    category = "mcp_catalog_cache",
                    server_name = %server.name,
                    error = %err,
                    "MCP sibling catalog lookup was bounded out; the server is missing from the server catalog"
                ),
            }
        }
        drop(operation);
        let tools = entries_for_kind(&loaded, AggregateKind::Tools, visibility, None);
        let freshness = acquired.freshness.as_str().to_string();
        if visibility == CatalogVisibility::Public {
            let mut tools = catalog_items_for_server(&tools, server_id, AggregateKind::Tools);
            for item in &mut tools {
                item.title = None;
                item.description = None;
            }
            let tool_count = tools.len();
            return Ok(McpCatalogResponse {
                tools,
                resources: Vec::new(),
                prompts: Vec::new(),
                catalog_status: McpCatalogStatus {
                    status: "ready".to_string(),
                    freshness,
                    fetched_at: None,
                    tool_count,
                    resource_count: 0,
                    prompt_count: 0,
                    last_failure: None,
                    backoff_active: false,
                    omitted: false,
                },
            });
        }
        let resources = entries_for_kind(&loaded, AggregateKind::Resources, visibility, None);
        let prompts = entries_for_kind(&loaded, AggregateKind::Prompts, visibility, None);

        let tools = catalog_items_for_server(&tools, server_id, AggregateKind::Tools);
        let resources = catalog_items_for_server(&resources, server_id, AggregateKind::Resources);
        let prompts = catalog_items_for_server(&prompts, server_id, AggregateKind::Prompts);
        Ok(McpCatalogResponse {
            catalog_status: McpCatalogStatus {
                status: "ready".to_string(),
                freshness,
                fetched_at: None,
                tool_count: tools.len(),
                resource_count: resources.len(),
                prompt_count: prompts.len(),
                last_failure: None,
                backoff_active: false,
                omitted: false,
            },
            tools,
            resources,
            prompts,
        })
    }

    pub async fn aggregate_tools(
        &self,
        servers: &[McpServer],
        grant: Option<&GrantPolicy>,
    ) -> anyhow::Result<Vec<Value>> {
        self.aggregate_prefixed_items(servers, AggregateKind::Tools, grant)
            .await
    }

    pub async fn aggregate_resources(
        &self,
        servers: &[McpServer],
        grant: Option<&GrantPolicy>,
    ) -> anyhow::Result<Vec<Value>> {
        self.aggregate_prefixed_items(servers, AggregateKind::Resources, grant)
            .await
    }

    pub async fn aggregate_resource_templates(
        &self,
        servers: &[McpServer],
        grant: Option<&GrantPolicy>,
    ) -> anyhow::Result<Vec<Value>> {
        self.aggregate_prefixed_items(servers, AggregateKind::Templates, grant)
            .await
    }

    pub async fn aggregate_prompts(
        &self,
        servers: &[McpServer],
        grant: Option<&GrantPolicy>,
    ) -> anyhow::Result<Vec<Value>> {
        self.aggregate_prefixed_items(servers, AggregateKind::Prompts, grant)
            .await
    }

    async fn aggregate_prefixed_items(
        &self,
        servers: &[McpServer],
        kind: AggregateKind,
        grant: Option<&GrantPolicy>,
    ) -> anyhow::Result<Vec<Value>> {
        let loaded = self.acquire_all(servers).await;
        Ok(
            entries_for_kind(&loaded, kind, CatalogVisibility::Public, grant)
                .into_iter()
                .map(|entry| aggregate_item(entry, kind))
                .collect(),
        )
    }

    /// Acquire the catalog of every server.
    ///
    /// A server whose catalog cannot be recovered is left out of the
    /// aggregate and reported, so a configured server is never dropped
    /// silently.
    async fn acquire_all(&self, servers: &[McpServer]) -> Vec<(McpServer, ServerCatalogSnapshot)> {
        use tokio::time::{Duration, Instant};
        let start = Instant::now();
        let deadline = start + AGGREGATE_ACQUISITION_BUDGET;
        let mut loaded = self
            .scan_cache(
                servers,
                start + super::catalog::AGGREGATE_CACHED_READ_BUDGET,
            )
            .await;
        let missing = |server: &&McpServer| {
            server.enabled && !loaded.iter().any(|(s, _)| s.server_id == server.server_id)
        };
        let (oauth, ordinary): (Vec<_>, Vec<_>) = servers
            .iter()
            .filter(missing)
            .cloned()
            .partition(|s| s.effective_auth_mode() == crate::db::MCP_AUTH_MODE_OAUTH);
        let owner_reads = stream::iter(oauth)
            .map(|server| async move {
                let snapshot = self
                    .acquire(&server)
                    .await
                    .ok()
                    .map(|catalog| catalog.snapshot);
                (server, snapshot)
            })
            .buffer_unordered(self.refresh_policy().concurrency);
        tokio::pin!(owner_reads);
        let mut owners_done = false;
        let push_loaded = |loaded: &mut Vec<(McpServer, ServerCatalogSnapshot)>,
                           entry: (McpServer, ServerCatalogSnapshot)| {
            if !loaded.iter().any(|(s, _)| s.server_id == entry.0.server_id) {
                loaded.push(entry);
            }
        };
        let mut pending = Vec::new();
        let mut ordinary = ordinary.into_iter();
        let mut poll_at = Instant::now() + Duration::from_millis(25);
        while Instant::now() < deadline
            && (!owners_done || !pending.is_empty() || ordinary.len() > 0)
        {
            tokio::select! {
                biased;
                result = owner_reads.next(), if !owners_done => match result {
                    Some((server, Some(snapshot))) => push_loaded(&mut loaded, (server, snapshot)),
                    Some((_, None)) => {},
                    None => owners_done = true,
                },
                _ = std::future::ready(()), if ordinary.len() > 0 => {
                    for server in ordinary.by_ref() {
                        if self.schedule_background_recovery(&server).await {
                            pending.push(server);
                        }
                    }
                }
                _ = tokio::time::sleep_until(deadline) => break,
                _ = tokio::time::sleep_until(poll_at), if !pending.is_empty() => {
                    let until = if loaded.is_empty() { deadline } else { deadline.min(Instant::now() + Duration::from_millis(25)) };
                    let found = self.scan_cache(&pending, until).await;
                    let found_ids: std::collections::HashSet<uuid::Uuid> =
                        found.iter().map(|(s, _)| s.server_id).collect();
                    for entry in found {
                        push_loaded(&mut loaded, entry);
                    }
                    pending = retain_pending(pending, &found_ids);
                    if !pending.is_empty() && found_ids.is_empty() {
                        let mut retry = Vec::new();
                        for server in pending {
                            if !self.cache().refresh_backoff_active(server.server_id, server.updated_at).await {
                                retry.push(server);
                            }
                        }
                        pending = retry;
                        poll_at = Instant::now() + self.refresh_policy().follower_poll_interval;
                    } else if !pending.is_empty() {
                        poll_at = Instant::now() + Duration::from_millis(25);
                    }
                }
            }
            if self.coordinator().is_cancelled() {
                break;
            }
        }
        for server in servers.iter().filter(|s| s.enabled) {
            if !loaded.iter().any(|(s, _)| s.server_id == server.server_id) {
                let reason = if self.coordinator().is_cancelled() {
                    "cancelled"
                } else if Instant::now() >= deadline {
                    "aggregate_deadline"
                } else if server.effective_auth_mode() == crate::db::MCP_AUTH_MODE_OAUTH {
                    "owner_read_failed"
                } else if self
                    .cache()
                    .refresh_backoff_active(server.server_id, server.updated_at)
                    .await
                {
                    "refresh_backoff"
                } else {
                    "discovery_grace_elapsed"
                };
                self.cache()
                    .note_omission(server, start.elapsed(), reason)
                    .await;
            }
        }
        loaded
    }

    async fn scan_cache(
        &self,
        servers: &[McpServer],
        deadline: tokio::time::Instant,
    ) -> Vec<(McpServer, ServerCatalogSnapshot)> {
        let results = stream::iter(servers.iter().cloned())
            .map(|server| async move {
                let snapshot = self.aggregate_snapshot(&server, deadline).await;
                (server, snapshot)
            })
            .buffer_unordered(self.refresh_policy().concurrency);
        collect_aggregate_snapshots(results, deadline).await
    }
}
