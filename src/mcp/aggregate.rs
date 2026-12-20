use serde_json::{Value, json};

use crate::db::downstream::GrantPolicy;

use super::{
    McpCatalogCache, McpCatalogService, McpRuntimeStorage,
    protocol::{aggregate_initialize_result, json_response},
    routing::{route_completion, route_prefixed, route_resource},
};

pub(super) async fn aggregate(
    storage: &McpRuntimeStorage,
    cache: &McpCatalogCache,
    user_id: Option<i64>,
    grant: Option<&GrantPolicy>,
    conversation_id: Option<&str>,
    request: Value,
) -> anyhow::Result<Value> {
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let method = request
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default();
    match method {
        "initialize" => Ok(json_response(id, aggregate_initialize_result()?)),
        "notifications/initialized" => Ok(Value::Null),
        "tools/list" => aggregate_tools(storage, cache, user_id, grant, id).await,
        "resources/list" => aggregate_resources(storage, cache, user_id, grant, id).await,
        "resources/templates/list" => aggregate_templates(storage, cache, user_id, grant, id).await,
        "prompts/list" => aggregate_prompts(storage, cache, user_id, grant, id).await,
        "tools/call" => {
            route_prefixed(
                storage,
                cache,
                user_id,
                grant,
                conversation_id,
                id,
                request,
                "name",
                "tools/call",
            )
            .await
        }
        "prompts/get" => {
            route_prefixed(
                storage,
                cache,
                user_id,
                grant,
                conversation_id,
                id,
                request,
                "name",
                "prompts/get",
            )
            .await
        }
        "resources/read" => {
            route_resource(storage, user_id, grant, conversation_id, id, request).await
        }
        "completion/complete" => {
            route_completion(storage, cache, user_id, grant, conversation_id, id, request).await
        }
        _ => Ok(json_response(id, json!({}))),
    }
}

async fn aggregate_tools(
    storage: &McpRuntimeStorage,
    cache: &McpCatalogCache,
    user_id: Option<i64>,
    grant: Option<&GrantPolicy>,
    id: Value,
) -> anyhow::Result<Value> {
    let mut servers = storage
        .repository()
        .list_visible_mcp_servers(user_id)
        .await?;
    if let Some(grant) = grant {
        servers.retain(|server| grant.allows_server(server.server_id));
    }
    let values = McpCatalogService::from_storage(storage, cache)
        .aggregate_tools(&servers, grant)
        .await?;
    Ok(json_response(id, json!({ "tools": values })))
}

async fn aggregate_resources(
    storage: &McpRuntimeStorage,
    cache: &McpCatalogCache,
    user_id: Option<i64>,
    grant: Option<&GrantPolicy>,
    id: Value,
) -> anyhow::Result<Value> {
    let mut servers = storage
        .repository()
        .list_visible_mcp_servers(user_id)
        .await?;
    if let Some(grant) = grant {
        servers.retain(|server| grant.allows_server(server.server_id));
    }
    let resources = McpCatalogService::from_storage(storage, cache)
        .aggregate_resources(&servers, grant)
        .await?;
    Ok(json_response(id, json!({ "resources": resources })))
}

async fn aggregate_templates(
    storage: &McpRuntimeStorage,
    cache: &McpCatalogCache,
    user_id: Option<i64>,
    grant: Option<&GrantPolicy>,
    id: Value,
) -> anyhow::Result<Value> {
    let mut servers = storage
        .repository()
        .list_visible_mcp_servers(user_id)
        .await?;
    if let Some(grant) = grant {
        servers.retain(|server| grant.allows_server(server.server_id));
    }
    let templates = McpCatalogService::from_storage(storage, cache)
        .aggregate_resource_templates(&servers, grant)
        .await?;
    Ok(json_response(id, json!({ "resourceTemplates": templates })))
}

async fn aggregate_prompts(
    storage: &McpRuntimeStorage,
    cache: &McpCatalogCache,
    user_id: Option<i64>,
    grant: Option<&GrantPolicy>,
    id: Value,
) -> anyhow::Result<Value> {
    let mut servers = storage
        .repository()
        .list_visible_mcp_servers(user_id)
        .await?;
    if let Some(grant) = grant {
        servers.retain(|server| grant.allows_server(server.server_id));
    }
    let prompts = McpCatalogService::from_storage(storage, cache)
        .aggregate_prompts(&servers, grant)
        .await?;
    Ok(json_response(id, json!({ "prompts": prompts })))
}
