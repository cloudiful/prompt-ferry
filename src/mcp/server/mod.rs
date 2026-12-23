use std::{borrow::Cow, sync::Mutex};

use rmcp::{
    ErrorData, ServerHandler,
    model::{
        CallToolRequestParams, CallToolResponse, CompleteRequestParams, CompleteResult,
        GetPromptRequestParams, GetPromptResponse, InitializeRequestParams, InitializeResult,
        ListPromptsResult, ListResourceTemplatesResult, ListResourcesResult, ListToolsResult,
        PaginatedRequestParams, ProtocolVersion, ReadResourceRequestParams, ReadResourceResponse,
        ServerConfig, SubscriptionFilter,
    },
    service::{NotificationContext, RequestContext, RoleServer, SubscriptionContext},
};

use crate::db::McpServer;

use super::{
    McpCatalogCache, McpRuntimeStorage, aggregate, filtering, targeting::load_visible_server,
};

mod ops;
mod value;

use value::{dispatch_error, internal_error, server_info_with_tools_list_changed};

#[derive(Clone)]
pub(super) struct RequestScope {
    pub(super) user_id: Option<i64>,
    pub(super) server_name: Option<String>,
    pub(super) conversation_id: Option<String>,
    pub(super) storage: McpRuntimeStorage,
    pub(super) cache: McpCatalogCache,
    pub(super) selected_credential: Option<crate::db::McpCredential>,
    pub(super) grant: Option<crate::db::downstream::DownstreamGrantScope>,
    pub(super) client_key_hash: Option<String>,
}

pub(super) struct ProxyService {
    session_scope: Mutex<Option<RequestScope>>,
    negotiated_version: Mutex<Option<ProtocolVersion>>,
    last_listed_tools: Mutex<Option<Vec<String>>>,
}

impl ProxyService {
    pub(super) fn new() -> Self {
        Self {
            session_scope: Mutex::new(None),
            negotiated_version: Mutex::new(None),
            last_listed_tools: Mutex::new(None),
        }
    }

    fn advertises_tools_list_changed(&self) -> bool {
        match self.negotiated_version.lock() {
            Ok(guard) => match &*guard {
                None => true,
                Some(version) => *version == ProtocolVersion::V_2026_07_28,
            },
            Err(_) => true,
        }
    }

    fn visible_tool_digests(
        server: &McpServer,
        snapshot: &super::ServerCatalogSnapshot,
        grant: Option<&crate::db::downstream::GrantPolicy>,
        named: bool,
    ) -> Vec<(String, String)> {
        use sha2::{Digest, Sha256};

        fn canonical(value: &serde_json::Value, out: &mut String) {
            match value {
                serde_json::Value::Null => out.push_str("null"),
                serde_json::Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
                serde_json::Value::Number(n) => out.push_str(&n.to_string()),
                serde_json::Value::String(s) => {
                    out.push_str(&serde_json::to_string(s).unwrap_or_default())
                }
                serde_json::Value::Array(items) => {
                    out.push('[');
                    for (i, item) in items.iter().enumerate() {
                        if i > 0 {
                            out.push(',');
                        }
                        canonical(item, out);
                    }
                    out.push(']');
                }
                serde_json::Value::Object(map) => {
                    let mut keys: Vec<&String> = map.keys().collect();
                    keys.sort();
                    out.push('{');
                    for (i, key) in keys.iter().enumerate() {
                        if i > 0 {
                            out.push(',');
                        }
                        out.push_str(&serde_json::to_string(key).unwrap_or_default());
                        out.push(':');
                        canonical(&map[*key], out);
                    }
                    out.push('}');
                }
            }
        }

        let mut digests = Vec::new();
        for tool in &snapshot.tools {
            let Some(name) = tool.get("name").and_then(serde_json::Value::as_str) else {
                continue;
            };
            if !filtering::is_tool_allowed(server, name)
                || !grant.is_none_or(|grant| grant.allows_tool(server.server_id, name))
            {
                continue;
            }
            let visible = if named {
                name.to_string()
            } else {
                format!("{}__{}", server.name, name)
            };
            let mut canonical_tool = String::new();
            canonical(tool, &mut canonical_tool);
            let mut hasher = Sha256::new();
            hasher.update((visible.len() as u64).to_be_bytes());
            hasher.update(visible.as_bytes());
            hasher.update(canonical_tool.as_bytes());
            digests.push((
                visible,
                hasher
                    .finalize()
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect(),
            ));
        }
        digests
    }

    async fn tool_list_fingerprint(scope: &RequestScope) -> anyhow::Result<Option<Vec<String>>> {
        let grant = scope.grant.as_ref().map(|grant| &grant.policy);
        let servers = if let Some(name) = scope.server_name.as_deref() {
            match load_visible_server(&scope.storage, scope.user_id, name).await? {
                Some(server) => vec![server],
                None => return Ok(None),
            }
        } else {
            scope
                .storage
                .repository()
                .list_visible_mcp_servers(scope.user_id)
                .await?
        };
        let mut digests: Vec<(String, String)> = Vec::new();
        for server in &servers {
            if !server.enabled {
                continue;
            }
            if let Some(grant) = grant {
                if !grant.allows_server(server.server_id) {
                    if scope.server_name.is_some() {
                        return Ok(None);
                    }
                    continue;
                }
            }
            let lookup = scope.cache.lookup(server).await;
            let Some(snapshot) = &lookup.snapshot else {
                continue;
            };
            digests.extend(Self::visible_tool_digests(
                server,
                snapshot,
                grant,
                scope.server_name.is_some(),
            ));
        }
        digests.sort();
        Ok(Some(
            digests.into_iter().map(|(_, digest)| digest).collect(),
        ))
    }

    fn bind_scope(&self, extensions: &rmcp::model::Extensions) -> Result<RequestScope, ErrorData> {
        let parts = extensions
            .get::<http::request::Parts>()
            .ok_or_else(|| ErrorData::internal_error("missing HTTP request parts", None))?;
        let scope = parts
            .extensions
            .get::<RequestScope>()
            .cloned()
            .ok_or_else(|| ErrorData::internal_error("missing MCP request scope", None))?;

        let mut guard = self
            .session_scope
            .lock()
            .map_err(|_| ErrorData::internal_error("mcp session lock poisoned", None))?;
        match guard.as_ref() {
            Some(bound) if bound.server_name != scope.server_name => Err(
                ErrorData::invalid_params("MCP session target mismatch", None),
            ),
            Some(bound) if bound.user_id != scope.user_id => {
                Err(ErrorData::invalid_params("MCP session user mismatch", None))
            }
            Some(bound) if bound.conversation_id != scope.conversation_id => Err(
                ErrorData::invalid_params("MCP session conversation mismatch", None),
            ),
            Some(bound)
                if bound.grant.as_ref().map(|grant| grant.grant_id)
                    != scope.grant.as_ref().map(|grant| grant.grant_id) =>
            {
                Err(ErrorData::invalid_params(
                    "MCP session grant mismatch",
                    None,
                ))
            }
            Some(_) => Ok(scope),
            None => {
                *guard = Some(scope.clone());
                Ok(scope)
            }
        }
    }

    async fn dispatch(
        &self,
        scope: &RequestScope,
        request: serde_json::Value,
    ) -> Result<serde_json::Value, ErrorData> {
        // Issue #1179 P2: the handler is the boundary that sees every tool
        // call, including the ones rejected before they reach a server. It
        // records the outcome in the tracker of this request.
        let is_tool_call =
            request.get("method").and_then(serde_json::Value::as_str) == Some("tools/call");
        let outcome = if scope.server_name.is_none() {
            aggregate::aggregate(
                &scope.storage,
                &scope.cache,
                scope.user_id,
                scope.grant.as_ref().map(|grant| &grant.policy),
                scope.conversation_id.as_deref(),
                request,
            )
            .await
            .map_err(dispatch_error)
        } else {
            match self.load_server(scope).await {
                Ok(server) => filtering::call_server_filtered(
                    &scope.storage,
                    &server,
                    request,
                    scope.conversation_id.as_deref(),
                    scope.selected_credential.as_ref(),
                    scope.grant.as_ref().map(|grant| &grant.policy),
                )
                .await
                .map_err(dispatch_error),
                Err(err) => Err(err),
            }
        };
        match outcome {
            Ok(value) => {
                if is_tool_call {
                    super::call_record::record_response_outcome(scope.storage.tracker(), &value);
                }
                Ok(value)
            }
            Err(err) => {
                if is_tool_call {
                    // The handler error text may carry request input; the
                    // record keeps a fixed diagnostic only.
                    scope.storage.tracker().record_failure(
                        super::call_record::McpCallFailure::CallFailed { status: None },
                    );
                }
                Err(err)
            }
        }
    }

    async fn load_server(&self, scope: &RequestScope) -> Result<McpServer, ErrorData> {
        let Some(server_name) = scope.server_name.as_deref() else {
            return Err(ErrorData::internal_error("missing MCP server name", None));
        };
        self.load_server_by_name(scope.user_id, server_name, &scope.storage)
            .await
    }

    async fn load_server_by_name(
        &self,
        user_id: Option<i64>,
        server_name: &str,
        storage: &McpRuntimeStorage,
    ) -> Result<McpServer, ErrorData> {
        load_visible_server(storage, user_id, server_name)
            .await
            .map_err(internal_error)?
            .ok_or_else(|| ErrorData::invalid_params("mcp server not found or disabled", None))
    }
}

impl ServerHandler for ProxyService {
    async fn initialize(
        &self,
        request: InitializeRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<InitializeResult, ErrorData> {
        if context.peer.peer_info().is_none() {
            context.peer.set_peer_info(request.clone());
        }
        self.bind_scope(&context.extensions)?;
        let mut info = server_info_with_tools_list_changed(
            request.protocol_version == ProtocolVersion::V_2026_07_28,
        );
        if self
            .supported_protocol_versions()
            .contains(&request.protocol_version)
        {
            info.protocol_version = request.protocol_version.clone();
        }
        if let Ok(mut guard) = self.negotiated_version.lock() {
            *guard = Some(info.protocol_version.clone());
        }
        Ok(info)
    }

    fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
        Cow::Borrowed(&[ProtocolVersion::V_2026_07_28, ProtocolVersion::V_2025_11_25])
    }

    async fn on_initialized(&self, context: NotificationContext<RoleServer>) {
        if let Err(err) = self.bind_scope(&context.extensions) {
            tracing::warn!(error = %err, "mcp session scope bind failed on initialized notification");
        }
    }

    async fn list_tools(
        &self,
        request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let scope = self.bind_scope(&context.extensions)?;
        let result = self
            .list_tools_for_scope(
                &scope,
                &context.id,
                request,
                context.protocol_version().as_ref(),
            )
            .await;
        if result.is_ok()
            && let Ok(Some(fingerprint)) = Self::tool_list_fingerprint(&scope).await
            && let Ok(mut guard) = self.last_listed_tools.lock()
        {
            *guard = Some(fingerprint);
        }
        result
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let scope = self.bind_scope(&context.extensions)?;
        self.call_tool_for_scope(&scope, &context.id, request, context.meta)
            .await
    }

    async fn list_resources(
        &self,
        request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        let scope = self.bind_scope(&context.extensions)?;
        self.list_resources_for_scope(
            &scope,
            &context.id,
            request,
            context.protocol_version().as_ref(),
        )
        .await
    }

    async fn list_resource_templates(
        &self,
        request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListResourceTemplatesResult, ErrorData> {
        let scope = self.bind_scope(&context.extensions)?;
        self.list_resource_templates_for_scope(
            &scope,
            &context.id,
            request,
            context.protocol_version().as_ref(),
        )
        .await
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        let scope = self.bind_scope(&context.extensions)?;
        let protocol_version = context.protocol_version();
        self.read_resource_for_scope(
            &scope,
            &context.id,
            request,
            context.meta,
            protocol_version.as_ref(),
        )
        .await
    }

    async fn complete(
        &self,
        request: CompleteRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CompleteResult, ErrorData> {
        let scope = self.bind_scope(&context.extensions)?;
        self.complete_for_scope(&scope, &context.id, request, context.meta)
            .await
    }

    async fn list_prompts(
        &self,
        request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, ErrorData> {
        let scope = self.bind_scope(&context.extensions)?;
        self.list_prompts_for_scope(
            &scope,
            &context.id,
            request,
            context.protocol_version().as_ref(),
        )
        .await
    }

    async fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<GetPromptResponse, ErrorData> {
        let scope = self.bind_scope(&context.extensions)?;
        self.get_prompt_for_scope(&scope, &context.id, request, context.meta)
            .await
    }

    fn get_info(&self) -> ServerConfig {
        server_info_with_tools_list_changed(self.advertises_tools_list_changed())
    }

    fn accepted_subscription_filter(
        &self,
        requested: &SubscriptionFilter,
    ) -> Option<SubscriptionFilter> {
        Some(requested.intersection(&SubscriptionFilter::builder().tools_list_changed().build()))
    }

    async fn listen(&self, context: SubscriptionContext) -> Result<(), ErrorData> {
        let scope = self.bind_scope(&context.request_context().extensions)?;
        let signal = scope.storage.shutdown_signal().cloned();
        let run = async move {
            const MAX_CONSECUTIVE_FAILURES: u32 = 5;
            let sink = context.sink().clone();
            let listed = self
                .last_listed_tools
                .lock()
                .ok()
                .and_then(|guard| guard.clone());
            let mut failures: u32 = 0;
            let mut last = match Self::tool_list_fingerprint(&scope).await {
                Ok(Some(lines)) => {
                    if let Some(listed) = &listed
                        && lines != *listed
                        && sink.notify_tool_list_changed().await.is_err()
                    {
                        return Ok(());
                    }
                    lines
                }
                Ok(None) => return Ok(()),
                Err(err) => {
                    tracing::warn!(error = %err, "mcp tools list subscription initial fingerprint failed");
                    failures += 1;
                    listed.unwrap_or_default()
                }
            };
            let mut interval = std::time::Duration::from_secs(1);
            loop {
                tokio::select! {
                    _ = context.cancelled() => return Ok(()),
                    _ = tokio::time::sleep(interval) => {}
                }
                let mut effective = scope.clone();
                let pool = scope.storage.repository().pool();
                if let Some(grant) = &scope.grant {
                    let Some(user_id) = scope.user_id else {
                        return Ok(());
                    };
                    match crate::db::downstream::get_active_access(
                        pool,
                        &grant.issuer,
                        user_id,
                        grant.grant_id,
                        &grant.access_hash,
                    )
                    .await
                    {
                        Ok(Some(active)) => {
                            let Some(policy) = active.policy else {
                                return Ok(());
                            };
                            effective.grant = Some(crate::db::downstream::DownstreamGrantScope {
                                grant_id: active.id,
                                policy,
                                scope: active.scope,
                                issuer: grant.issuer.clone(),
                                access_hash: grant.access_hash.clone(),
                            });
                        }
                        Ok(None) => return Ok(()),
                        Err(err) => {
                            tracing::warn!(error = %err, "mcp tools list subscription grant re-verification failed");
                            failures += 1;
                            if failures >= MAX_CONSECUTIVE_FAILURES {
                                return Ok(());
                            }
                            interval = interval.mul_f64(2.0).min(std::time::Duration::from_secs(8));
                            continue;
                        }
                    }
                } else if let (Some(user_id), Some(key_hash)) =
                    (scope.user_id, scope.client_key_hash.as_deref())
                {
                    match crate::db::client_key_active_by_hash(pool, user_id, key_hash).await {
                        Ok(true) => {}
                        Ok(false) => return Ok(()),
                        Err(err) => {
                            tracing::warn!(error = %err, "mcp tools list subscription client key re-verification failed");
                            failures += 1;
                            if failures >= MAX_CONSECUTIVE_FAILURES {
                                return Ok(());
                            }
                            interval = interval.mul_f64(2.0).min(std::time::Duration::from_secs(8));
                            continue;
                        }
                    }
                } else if let Some(user_id) = scope.user_id {
                    match crate::db::get_active_user(pool, user_id).await {
                        Ok(Some(_)) => {}
                        Ok(None) => return Ok(()),
                        Err(err) => {
                            tracing::warn!(error = %err, "mcp tools list subscription user re-verification failed");
                            failures += 1;
                            if failures >= MAX_CONSECUTIVE_FAILURES {
                                return Ok(());
                            }
                            interval = interval.mul_f64(2.0).min(std::time::Duration::from_secs(8));
                            continue;
                        }
                    }
                }
                let fingerprint = match Self::tool_list_fingerprint(&effective).await {
                    Ok(Some(lines)) => {
                        failures = 0;
                        lines
                    }
                    Ok(None) => return Ok(()),
                    Err(err) => {
                        tracing::warn!(error = %err, "mcp tools list subscription fingerprint failed");
                        failures += 1;
                        if failures >= MAX_CONSECUTIVE_FAILURES {
                            return Ok(());
                        }
                        interval = interval.mul_f64(2.0).min(std::time::Duration::from_secs(8));
                        continue;
                    }
                };
                if fingerprint != last {
                    last = fingerprint;
                    interval = std::time::Duration::from_secs(1);
                    if sink.notify_tool_list_changed().await.is_err() {
                        return Ok(());
                    }
                } else {
                    interval = interval.mul_f64(2.0).min(std::time::Duration::from_secs(8));
                }
            }
        };
        match signal {
            Some(signal) if signal.is_cancelled() => Ok(()),
            Some(signal) => {
                tokio::select! {
                    biased;
                    _ = signal.cancelled() => Ok(()),
                    result = run => result,
                }
            }
            None => run.await,
        }
    }
}
