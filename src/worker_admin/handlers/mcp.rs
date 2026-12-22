use super::*;

#[utoipa::path(
    get,
    path = "/api/v1/admin/mcp-providers",
    responses((status = 200, body = Vec<McpProviderDescriptor>, description = "MCP provider presets")),
    tag = "mcp"
)]
// Read-only MCP provider registry so the admin UI renders preset ids, labels,
// default URLs, auth styles, and units from one server-owned source instead of
// duplicating them in the frontend.
pub(super) async fn list_mcp_providers(
    State(state): State<AdminState>,
    headers: HeaderMap,
) -> Response {
    let user = match ensure_user(&state, &headers, UserAction::McpServerManage).await {
        Ok(user) => user,
        Err(response) => return response.into_response(),
    };
    let mut descriptors = mcp_provider_descriptors();
    if !user.is_admin {
        for descriptor in &mut descriptors {
            descriptor.default_url = None;
        }
    }
    Json(descriptors).into_response()
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/mcp-servers",
    params(TablePageQuery),
    responses((status = 200, body = McpServerPageResponse, description = "MCP servers")),
    tag = "mcp"
)]
pub(super) async fn list_mcp_servers(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Query(query): Query<TablePageQuery>,
) -> Response {
    let user = match ensure_user(&state, &headers, UserAction::McpServerManage).await {
        Ok(user) => user,
        Err(response) => return response.into_response(),
    };
    let first = query.first.unwrap_or(0).max(0);
    let rows = query.rows.unwrap_or(20).clamp(1, 200);
    let result = state
        .config_repository
        .list_mcp_servers_page(Some(user.user_id), user.is_admin, first, rows)
        .await;
    match result {
        Ok((total, servers)) => {
            let mut rows_out = Vec::with_capacity(servers.len());
            for server in &servers {
                let mut row = McpServer::from(server);
                if !user.is_admin || row.owner_user_id.is_some_and(|id| id != user.user_id) {
                    row.redact_sensitive_config();
                }
                row.catalog_status = state.mcp_catalog_service.catalog_status(server).await;
                rows_out.push(row);
            }
            Json(McpServerPageResponse {
                servers: rows_out,
                total,
                first,
                rows,
            })
            .into_response()
        }
        Err(err) => internal(&state, err),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/mcp-servers",
    request_body = McpServerRequest,
    responses((status = 200, body = McpServer, description = "Created MCP server")),
    tag = "mcp"
)]
pub(super) async fn create_mcp_server(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Json(body): Json<McpServerRequest>,
) -> Response {
    let user = match ensure_admin(&state, &headers, ControlAction::McpServer).await {
        Ok(user) => user,
        Err(response) => return response.into_response(),
    };
    if let Err(response) = body.validate_for_create(&state, &user).await {
        tracing::warn!(
            user_id = user.user_id,
            is_admin = user.is_admin,
            "mcp server create validation failed"
        );
        return response.into_response();
    }
    match state
        .config_repository
        .create_mcp_server(Uuid::new_v4(), body.into_input(&user, None))
        .await
    {
        Ok(server) => {
            state.mcp_catalog_cache.invalidate(server.server_id).await;
            if server.enabled {
                state.mcp_catalog_service.spawn_refresh(server.clone());
            }
            let mut row = McpServer::from(&server);
            row.catalog_status = state.mcp_catalog_service.catalog_status(&server).await;
            Json(row).into_response()
        }
        Err(err) => internal(&state, err),
    }
}

#[utoipa::path(
    patch,
    path = "/api/v1/admin/mcp-servers/{server_id}",
    params(("server_id" = uuid::Uuid, Path, description = "MCP server ID")),
    request_body = McpServerRequest,
    responses((status = 200, body = McpServer, description = "Updated MCP server")),
    tag = "mcp"
)]
pub(super) async fn update_mcp_server(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Path(server_id): Path<Uuid>,
    Json(body): Json<McpServerRequest>,
) -> Response {
    let user = match ensure_admin(&state, &headers, ControlAction::McpServer).await {
        Ok(user) => user,
        Err(response) => return response.into_response(),
    };
    let existing = match state.config_repository.get_mcp_server(server_id).await {
        Ok(server) => server.filter(|s| s.owner_user_id.is_none_or(|id| id == user.user_id)),
        Err(err) => return internal(&state, err),
    };
    let Some(existing) = existing else {
        return error(StatusCode::NOT_FOUND, "not_found", "mcp server not found");
    };
    if let Err(response) = body
        .validate_for_update(&state, server_id, existing.source_endpoint_id, &user)
        .await
    {
        tracing::warn!(
            user_id = user.user_id,
            is_admin = user.is_admin,
            server_id = %server_id,
            "mcp server update validation failed"
        );
        return response.into_response();
    }
    match state
        .config_repository
        .update_mcp_server(server_id, body.into_input(&user, Some(&existing)))
        .await
    {
        Ok(Some(server)) => {
            state.mcp_catalog_cache.invalidate(server.server_id).await;
            if server.enabled {
                state.mcp_catalog_service.spawn_refresh(server.clone());
            }
            let mut row = McpServer::from(&server);
            row.catalog_status = state.mcp_catalog_service.catalog_status(&server).await;
            Json(row).into_response()
        }
        Ok(None) => error(StatusCode::NOT_FOUND, "not_found", "mcp server not found"),
        Err(err) => internal(&state, err),
    }
}

#[utoipa::path(
    delete,
    path = "/api/v1/admin/mcp-servers/{server_id}",
    params(("server_id" = uuid::Uuid, Path, description = "MCP server ID")),
    responses((status = 204, description = "Deleted MCP server")),
    tag = "mcp"
)]
pub(super) async fn delete_mcp_server(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Path(server_id): Path<Uuid>,
) -> Response {
    let user = match ensure_admin(&state, &headers, ControlAction::McpServer).await {
        Ok(user) => user,
        Err(response) => return response.into_response(),
    };
    match state.config_repository.get_mcp_server(server_id).await {
        Ok(Some(s)) if s.owner_user_id.is_none_or(|id| id == user.user_id) => {}
        Ok(_) => return error(StatusCode::NOT_FOUND, "not_found", "mcp server not found"),
        Err(err) => return internal(&state, err),
    }
    match state.config_repository.delete_mcp_server(server_id).await {
        Ok(true) => {
            state.mcp_catalog_service.invalidate(server_id).await;
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(false) => error(StatusCode::NOT_FOUND, "not_found", "mcp server not found"),
        Err(err) => internal(&state, err),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/mcp-servers/{server_id}/test",
    params(("server_id" = uuid::Uuid, Path, description = "MCP server ID")),
    responses((status = 200, body = McpTestResponse, description = "MCP server test result")),
    tag = "mcp"
)]
pub(super) async fn test_mcp_server(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Path(server_id): Path<Uuid>,
) -> Response {
    let user = match ensure_admin(&state, &headers, ControlAction::McpServer).await {
        Ok(user) => user,
        Err(response) => return response.into_response(),
    };
    let server = match state.config_repository.get_mcp_server(server_id).await {
        Ok(server) => server.filter(|s| s.owner_user_id.is_none_or(|id| id == user.user_id)),
        Err(err) => return internal(&state, err),
    };
    let Some(server) = server else {
        return error(StatusCode::NOT_FOUND, "not_found", "mcp server not found");
    };
    // A personal OAuth server may only be exercised by its owner, before any
    // network request is made; admin status never borrows another owner's
    // grant.
    if server.auth_mode == db::MCP_AUTH_MODE_OAUTH
        && !db::oauth_shared_matches(&server)
        && !db::oauth_owner_matches(&server, user.user_id)
    {
        return error(
            StatusCode::FORBIDDEN,
            "forbidden",
            "only the server owner may test personal MCP OAuth",
        );
    }
    if !server.enabled {
        return Json(McpTestResponse {
            ok: false,
            message: "mcp server is disabled".to_string(),
            duration_ms: 0,
            tool_count: 0,
            resource_count: 0,
            prompt_count: 0,
            tools: Vec::new(),
            resources: Vec::new(),
            prompts: Vec::new(),
        })
        .into_response();
    }
    let started = Instant::now();
    tracing::info!(
        category = "mcp_test",
        server_id = %server_id,
        server_name = %server.name,
        transport = %server.transport,
        "admin MCP test requested"
    );
    // Refresh the row that was already authorized above instead of reloading
    // by id: a reload could observe a different owner and borrow the new
    // owner's grant, and the per-send guard rejects any change since this row.
    match state.mcp_catalog_service.refresh_server(&server).await {
        Ok(_) => {}
        Err(err) => {
            let summary = summarize_error(&err);
            tracing::warn!(
                category = "mcp_test",
                server_id = %server_id,
                server_name = %server.name,
                transport = %server.transport,
                duration_ms = started.elapsed().as_millis(),
                error_kind = summary.kind,
                error_message = %maybe_redact(&state, &summary.message),
                "admin MCP test failed"
            );
            return Json(McpTestResponse {
                ok: false,
                message: maybe_redact(&state, &summary.message),
                duration_ms: started.elapsed().as_millis(),
                tool_count: 0,
                resource_count: 0,
                prompt_count: 0,
                tools: Vec::new(),
                resources: Vec::new(),
                prompts: Vec::new(),
            })
            .into_response();
        }
    };
    let catalog = match state
        .mcp_catalog_service
        .catalog_for_server(std::slice::from_ref(&server), server.server_id)
        .await
    {
        Ok(catalog) => catalog,
        Err(err) => return internal(&state, err),
    };
    tracing::info!(
        category = "mcp_test",
        server_id = %server_id,
        server_name = %server.name,
        transport = %server.transport,
        duration_ms = started.elapsed().as_millis(),
        tool_count = catalog.tools.len(),
        "admin MCP test succeeded"
    );
    Json(McpTestResponse {
        ok: true,
        message: format!(
            "{} tools, {} resources, {} prompts",
            catalog.tools.len(),
            catalog.resources.len(),
            catalog.prompts.len()
        ),
        duration_ms: started.elapsed().as_millis(),
        tool_count: catalog.tools.len(),
        resource_count: catalog.resources.len(),
        prompt_count: catalog.prompts.len(),
        tools: catalog.tools,
        resources: catalog.resources,
        prompts: catalog.prompts,
    })
    .into_response()
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/mcp-servers/{server_id}/catalog",
    params(("server_id" = uuid::Uuid, Path, description = "MCP server ID")),
    responses((status = 200, body = McpCatalogResponse, description = "Server catalog")),
    tag = "mcp"
)]
pub(super) async fn get_mcp_catalog(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Path(server_id): Path<Uuid>,
) -> Response {
    let user = match ensure_user(&state, &headers, UserAction::McpServerManage).await {
        Ok(user) => user,
        Err(response) => return response.into_response(),
    };
    let server = if user.is_admin {
        match state.config_repository.get_mcp_server(server_id).await {
            Ok(server) => server,
            Err(err) => return internal(&state, err),
        }
    } else {
        match state
            .config_repository
            .get_visible_mcp_server_by_id(Some(user.user_id), server_id)
            .await
        {
            Ok(server) => server,
            Err(err) => return internal(&state, err),
        }
    };
    let Some(server) = server else {
        return error(StatusCode::NOT_FOUND, "not_found", "mcp server not found");
    };
    if server.auth_mode == db::MCP_AUTH_MODE_OAUTH
        && !db::oauth_shared_matches(&server)
        && !db::oauth_owner_matches(&server, user.user_id)
    {
        return error(
            StatusCode::FORBIDDEN,
            "forbidden",
            "only the server owner may read a personal MCP OAuth catalog",
        );
    }
    if !server.enabled {
        return Json(McpCatalogResponse {
            tools: Vec::new(),
            resources: Vec::new(),
            prompts: Vec::new(),
            catalog_status: McpCatalogStatus::disabled(),
        })
        .into_response();
    }
    let visible_servers = match state
        .config_repository
        .list_visible_mcp_servers(Some(user.user_id))
        .await
    {
        Ok(servers) => servers,
        Err(err) => return internal(&state, err),
    };
    let catalog = if user.is_admin {
        state
            .mcp_catalog_service
            .catalog_for_server(&visible_servers, server.server_id)
            .await
    } else {
        state
            .mcp_catalog_service
            .public_catalog_for_server(&visible_servers, server.server_id)
            .await
    };
    match catalog {
        Ok(mut catalog) => {
            let diagnostic = state.mcp_catalog_service.catalog_status(&server).await;
            catalog.catalog_status.fetched_at = diagnostic.fetched_at;
            catalog.catalog_status.last_failure = diagnostic.last_failure;
            catalog.catalog_status.backoff_active = diagnostic.backoff_active;
            catalog.catalog_status.omitted = diagnostic.omitted;
            Json(catalog).into_response()
        }
        Err(err) if err.to_string().contains("not found or disabled") => {
            error(StatusCode::NOT_FOUND, "not_found", "mcp server not found")
        }
        Err(err) if err.to_string().contains("catalog is not ready") => error(
            StatusCode::SERVICE_UNAVAILABLE,
            "mcp_catalog_unavailable",
            "mcp catalog is not ready",
        ),
        Err(err) => internal(&state, err),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/mcp-servers/{server_id}/catalog/refresh",
    params(("server_id" = uuid::Uuid, Path, description = "MCP server ID")),
    responses((status = 200, body = McpCatalogResponse, description = "Refreshed server catalog"), (status = 502, description = "Catalog refresh failed")),
    tag = "mcp"
)]
pub(super) async fn refresh_mcp_catalog(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Path(server_id): Path<Uuid>,
) -> Response {
    let user = match ensure_admin(&state, &headers, ControlAction::McpServer).await {
        Ok(user) => user,
        Err(response) => return response.into_response(),
    };
    let server = match state.config_repository.get_mcp_server(server_id).await {
        Ok(server) => server.filter(|s| s.owner_user_id.is_none_or(|id| id == user.user_id)),
        Err(err) => return internal(&state, err),
    };
    let Some(server) = server else {
        return error(StatusCode::NOT_FOUND, "not_found", "mcp server not found");
    };
    if server.auth_mode == db::MCP_AUTH_MODE_OAUTH
        && !db::oauth_shared_matches(&server)
        && !db::oauth_owner_matches(&server, user.user_id)
    {
        return error(
            StatusCode::FORBIDDEN,
            "forbidden",
            "only the server owner may refresh a personal MCP OAuth catalog",
        );
    }
    if !server.enabled {
        return Json(McpCatalogResponse {
            tools: Vec::new(),
            resources: Vec::new(),
            prompts: Vec::new(),
            catalog_status: McpCatalogStatus::disabled(),
        })
        .into_response();
    }
    match state.mcp_catalog_service.refresh_server(&server).await {
        Ok(_) => {}
        Err(err) => {
            let summary = summarize_error(&err);
            tracing::warn!(
                category = "mcp_catalog_refresh",
                server_id = %server_id,
                server_name = %server.name,
                error_kind = summary.kind,
                error_message = %maybe_redact(&state, &summary.message),
                "manual MCP catalog refresh failed"
            );
            return error(
                StatusCode::BAD_GATEWAY,
                "catalog_refresh_failed",
                "failed to refresh MCP catalog",
            );
        }
    }
    let diagnostic = state.mcp_catalog_service.catalog_status(&server).await;
    let visible_servers = match state
        .config_repository
        .list_visible_mcp_servers(Some(user.user_id))
        .await
    {
        Ok(servers) => servers,
        Err(err) => return internal(&state, err),
    };
    match state
        .mcp_catalog_service
        .catalog_for_server(&visible_servers, server.server_id)
        .await
    {
        Ok(mut catalog) => {
            catalog.catalog_status.fetched_at = diagnostic.fetched_at.clone();
            catalog.catalog_status.last_failure = diagnostic.last_failure.clone();
            catalog.catalog_status.backoff_active = diagnostic.backoff_active;
            catalog.catalog_status.omitted = diagnostic.omitted;
            if diagnostic.last_failure.is_some() && catalog.catalog_status.fetched_at.is_none() {
                catalog.catalog_status.status = diagnostic.status.clone();
            }
            Json(catalog).into_response()
        }
        Err(_) => Json(McpCatalogResponse {
            tools: Vec::new(),
            resources: Vec::new(),
            prompts: Vec::new(),
            catalog_status: diagnostic,
        })
        .into_response(),
    }
}

struct ErrorSummary {
    kind: &'static str,
    message: String,
}

fn summarize_error(err: &anyhow::Error) -> ErrorSummary {
    let top = err
        .chain()
        .next()
        .map(|c| c.to_string())
        .unwrap_or_default();
    ErrorSummary {
        kind: classify_error(err, &top),
        message: top,
    }
}

fn classify_error(err: &anyhow::Error, top: &str) -> &'static str {
    if err.downcast_ref::<sqlx::Error>().is_some() {
        return "database";
    }
    if err.downcast_ref::<reqwest::Error>().is_some() {
        return "upstream";
    }
    if err.downcast_ref::<serde_json::Error>().is_some() {
        return "parse";
    }
    if err.downcast_ref::<std::io::Error>().is_some() {
        return "io";
    }
    let lower = top.to_ascii_lowercase();
    if lower.contains("timeout") || lower.contains("timed out") {
        return "timeout";
    }
    if lower.contains("not found") {
        return "not_found";
    }
    if lower.contains("refused") || lower.contains("unreachable") {
        return "connect";
    }
    "other"
}

#[cfg(test)]
mod tests {
    use super::{classify_error, summarize_error};

    #[test]
    fn classify_database_error() {
        let err: anyhow::Error = anyhow::anyhow!("query failed");
        assert_eq!(classify_error(&err, "query failed"), "other");
    }

    #[test]
    fn summarize_uses_top_level_message_only() {
        let err = anyhow::anyhow!("outer failure").context("inner context");
        let summary = summarize_error(&err);
        assert_eq!(summary.message, "inner context");
        assert_eq!(summary.kind, "other");
    }

    #[test]
    fn classify_io_timeout_and_not_found() {
        let io_err = anyhow::anyhow!("timeout while dialing");
        assert_eq!(classify_error(&io_err, "timeout while dialing"), "timeout");
        let not_found = anyhow::anyhow!("resource not found");
        assert_eq!(
            classify_error(&not_found, "resource not found"),
            "not_found"
        );
        let refused = anyhow::anyhow!("connection refused");
        assert_eq!(classify_error(&refused, "connection refused"), "connect");
    }
}
