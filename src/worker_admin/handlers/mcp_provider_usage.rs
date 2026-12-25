use super::*;
use std::collections::HashMap;

use crate::db::{McpBearerToken, RequestRecordCategory, RequestRecordMcpScope, RequestRecordQuery};
use crate::mcp::{Context7UsageClient, FirecrawlBalanceClient, ProviderBalanceError};

const FIRECRAWL_DASHBOARD_URL: &str = "https://www.firecrawl.dev/app";
const CONTEXT7_DASHBOARD_URL: &str = "https://context7.com/dashboard";
const PARALLEL_DASHBOARD_URL: &str = "https://platform.parallel.ai/";

fn dashboard_url(provider_kind: &str) -> Option<String> {
    match provider_kind {
        db::MCP_PROVIDER_FIRECRAWL => Some(FIRECRAWL_DASHBOARD_URL.to_string()),
        db::MCP_PROVIDER_CONTEXT7 => Some(CONTEXT7_DASHBOARD_URL.to_string()),
        db::MCP_PROVIDER_PARALLEL => Some(PARALLEL_DASHBOARD_URL.to_string()),
        _ => None,
    }
}

fn provider_unit(provider_kind: &str) -> Option<String> {
    match provider_kind {
        db::MCP_PROVIDER_FIRECRAWL => Some("credits".to_string()),
        db::MCP_PROVIDER_CONTEXT7 | db::MCP_PROVIDER_PARALLEL => Some("requests".to_string()),
        _ => None,
    }
}

fn provider_error(err: &ProviderBalanceError) -> (String, bool) {
    match err {
        ProviderBalanceError::Timeout => ("timeout".to_string(), true),
        ProviderBalanceError::Http {
            status: Some(401 | 403),
        } => ("unauthorized".to_string(), false),
        ProviderBalanceError::Http { status: Some(429) } => ("rate_limited".to_string(), true),
        ProviderBalanceError::Http {
            status: Some(status),
        } if *status >= 500 => ("upstream_error".to_string(), true),
        ProviderBalanceError::Http { .. } => ("request_failed".to_string(), false),
        ProviderBalanceError::UnsuccessfulResponse => ("provider_rejected".to_string(), false),
        ProviderBalanceError::MissingRemainingCredits
        | ProviderBalanceError::MissingMemberRequests
        | ProviderBalanceError::MalformedBody => ("invalid_response".to_string(), false),
        ProviderBalanceError::Configuration => ("configuration_error".to_string(), false),
        ProviderBalanceError::Persistence => ("request_failed".to_string(), false),
    }
}

fn error_slot(slot: i32, label: String, code: String, retryable: bool) -> McpProviderUsageSlot {
    McpProviderUsageSlot {
        slot,
        label,
        status: "error".to_string(),
        remaining_credits: None,
        plan_credits: None,
        requests: None,
        included_in_plan: None,
        resets_at: None,
        error_code: Some(code),
        retryable,
    }
}

fn enabled_tokens(server: &db::McpServer) -> Vec<(i32, String, McpBearerToken)> {
    server
        .bearer_tokens()
        .into_iter()
        .enumerate()
        .filter(|(_, token)| token.enabled && !token.token.trim().is_empty())
        .map(|(index, token)| ((index + 1) as i32, format!("token-{}", index + 1), token))
        .collect()
}

async fn firecrawl_slots(
    server: &db::McpServer,
    tokens: &[(i32, String, McpBearerToken)],
) -> Vec<McpProviderUsageSlot> {
    if tokens.is_empty() {
        return Vec::new();
    }
    let client = match FirecrawlBalanceClient::from_endpoint_proxy(server.proxy_url.as_deref()) {
        Ok(client) => client,
        Err(_) => {
            return tokens
                .iter()
                .map(|(slot, label, _)| {
                    error_slot(
                        *slot,
                        label.clone(),
                        "configuration_error".to_string(),
                        false,
                    )
                })
                .collect();
        }
    };
    let mut responses: HashMap<String, Result<_, ProviderBalanceError>> = HashMap::new();
    let mut slots = Vec::with_capacity(tokens.len());
    for (slot, label, token) in tokens {
        let result = match responses.get(&token.token) {
            Some(result) => result.clone(),
            None => {
                let result = client.fetch_balance(&token.token).await;
                responses.insert(token.token.clone(), result.clone());
                result
            }
        };
        match result {
            Ok(balance) => slots.push(McpProviderUsageSlot {
                slot: *slot,
                label: label.clone(),
                status: "ok".to_string(),
                remaining_credits: Some(balance.remaining),
                plan_credits: balance.plan_credits,
                requests: None,
                included_in_plan: None,
                resets_at: balance.reset_at,
                error_code: None,
                retryable: false,
            }),
            Err(err) => {
                let (code, retryable) = provider_error(&err);
                slots.push(error_slot(*slot, label.clone(), code, retryable));
            }
        }
    }
    slots
}

async fn context7_slots(
    server: &db::McpServer,
    tokens: &[(i32, String, McpBearerToken)],
) -> Vec<McpProviderUsageSlot> {
    if tokens.is_empty() {
        return Vec::new();
    }
    let client = match Context7UsageClient::from_endpoint_proxy(server.proxy_url.as_deref()) {
        Ok(client) => client,
        Err(_) => {
            return tokens
                .iter()
                .map(|(slot, label, _)| {
                    error_slot(
                        *slot,
                        label.clone(),
                        "configuration_error".to_string(),
                        false,
                    )
                })
                .collect();
        }
    };
    let mut responses: HashMap<String, Result<_, ProviderBalanceError>> = HashMap::new();
    let mut slots = Vec::with_capacity(tokens.len());
    for (slot, label, token) in tokens {
        let result = match responses.get(&token.token) {
            Some(result) => result.clone(),
            None => {
                let result = client.fetch_usage(&token.token).await;
                responses.insert(token.token.clone(), result.clone());
                result
            }
        };
        match result {
            Ok(usage) => slots.push(McpProviderUsageSlot {
                slot: *slot,
                label: label.clone(),
                status: "ok".to_string(),
                remaining_credits: None,
                plan_credits: None,
                requests: Some(usage.requests),
                included_in_plan: usage.included_in_plan,
                resets_at: usage.resets_at,
                error_code: None,
                retryable: false,
            }),
            Err(err) => {
                let (code, retryable) = provider_error(&err);
                slots.push(error_slot(*slot, label.clone(), code, retryable));
            }
        }
    }
    slots
}

async fn local_oauth_request_count(
    state: &AdminState,
    user: &SessionUser,
    server_id: Uuid,
) -> anyhow::Result<i64> {
    let page = db::list_request_records(
        &state.pool,
        RequestRecordQuery {
            visible_user_id: (!user.is_admin).then_some(user.user_id),
            request_category: RequestRecordCategory::Mcp,
            mcp_scope: RequestRecordMcpScope::Service,
            first: 0,
            rows: 1,
            sort_field: "created_at".to_string(),
            sort_order: -1,
            search: None,
            date_start: None,
            date_end: None,
            client_key_id: None,
            user: None,
            model: None,
            endpoint_id: None,
            mcp_server_id: Some(server_id),
            mcp_bearer_token_slot: None,
            request_state: None,
            redaction_applied: None,
        },
    )
    .await?;
    Ok(page.total)
}

#[derive(sqlx::FromRow)]
struct ParallelMcpUsage {
    total_request_count: i64,
    reported_request_count: i64,
    reported_cost_usd: Option<String>,
}

async fn parallel_local_usage(
    state: &AdminState,
    user: &SessionUser,
    server_id: Uuid,
) -> anyhow::Result<ParallelMcpUsage> {
    let usage = sqlx::query_file_as!(
        ParallelMcpUsage,
        "src/sql/usage/parallel_mcp_usage.sql",
        (!user.is_admin).then_some(user.user_id),
        server_id,
    )
    .fetch_one(&state.pool)
    .await?;
    Ok(usage)
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/mcp-servers/{server_id}/usage",
    params(("server_id" = uuid::Uuid, Path, description = "MCP server ID")),
    responses((status = 200, body = McpProviderUsageResponse, description = "MCP provider usage")),
    tag = "mcp"
)]
pub(super) async fn get_mcp_provider_usage(
    State(state): State<AdminState>,
    headers: HeaderMap,
    Path(server_id): Path<Uuid>,
) -> Response {
    let user = match ensure_user(&state, &headers, UserAction::McpServerManage).await {
        Ok(user) => user,
        Err(response) => return response.into_response(),
    };
    let server = match state.config_repository.get_mcp_server(server_id).await {
        Ok(Some(server)) => server,
        Ok(None) => return error(StatusCode::NOT_FOUND, "not_found", "mcp server not found"),
        Err(err) => return internal(&state, err),
    };
    let personal = server.scope == "user" || server.owner_user_id.is_some();
    if personal {
        if server.owner_user_id != Some(user.user_id) {
            return error(
                StatusCode::FORBIDDEN,
                "forbidden",
                "only the server owner may read provider usage",
            );
        }
    } else if !user.is_admin {
        return error(StatusCode::NOT_FOUND, "not_found", "mcp server not found");
    }

    let provider_kind = server.effective_provider_kind().to_string();
    let auth_mode = server.effective_auth_mode().to_string();
    let dashboard = dashboard_url(&provider_kind);

    if auth_mode == db::MCP_AUTH_MODE_OAUTH {
        let (local_request_count, local_reported_request_count, local_reported_cost_usd) =
            if provider_kind == db::MCP_PROVIDER_PARALLEL {
                let usage = match parallel_local_usage(&state, &user, server_id).await {
                    Ok(usage) => usage,
                    Err(err) => return internal(&state, err),
                };
                (
                    Some(usage.total_request_count),
                    Some(usage.reported_request_count),
                    usage.reported_cost_usd,
                )
            } else {
                let local_request_count =
                    match local_oauth_request_count(&state, &user, server_id).await {
                        Ok(count) => Some(count),
                        Err(err) => return internal(&state, err),
                    };
                (local_request_count, None, None)
            };
        return Json(McpProviderUsageResponse {
            server_id,
            provider_kind,
            auth_mode,
            updated_at: server.updated_at,
            mode: "oauth_local".to_string(),
            unit: Some("requests".to_string()),
            slots: Vec::new(),
            local_request_count,
            local_reported_request_count,
            local_reported_cost_usd,
            dashboard_url: dashboard,
        })
        .into_response();
    }

    if provider_kind == db::MCP_PROVIDER_PARALLEL && auth_mode == db::MCP_AUTH_MODE_BEARER {
        let usage = match parallel_local_usage(&state, &user, server_id).await {
            Ok(usage) => usage,
            Err(err) => return internal(&state, err),
        };
        let unit = provider_unit(&provider_kind);
        return Json(McpProviderUsageResponse {
            server_id,
            provider_kind,
            auth_mode,
            updated_at: server.updated_at,
            mode: "local".to_string(),
            unit,
            slots: Vec::new(),
            local_request_count: Some(usage.total_request_count),
            local_reported_request_count: Some(usage.reported_request_count),
            local_reported_cost_usd: usage.reported_cost_usd,
            dashboard_url: dashboard,
        })
        .into_response();
    }

    let unit = provider_unit(&provider_kind);
    if unit.is_none() || auth_mode != db::MCP_AUTH_MODE_BEARER {
        return Json(McpProviderUsageResponse {
            server_id,
            provider_kind,
            auth_mode,
            updated_at: server.updated_at,
            mode: "unavailable".to_string(),
            unit,
            slots: Vec::new(),
            local_request_count: None,
            local_reported_request_count: None,
            local_reported_cost_usd: None,
            dashboard_url: dashboard,
        })
        .into_response();
    }

    let tokens = enabled_tokens(&server);
    let slots = if provider_kind == db::MCP_PROVIDER_FIRECRAWL {
        firecrawl_slots(&server, &tokens).await
    } else {
        context7_slots(&server, &tokens).await
    };
    Json(McpProviderUsageResponse {
        server_id,
        provider_kind,
        auth_mode,
        updated_at: server.updated_at,
        mode: "provider_slots".to_string(),
        unit,
        slots,
        local_request_count: None,
        local_reported_request_count: None,
        local_reported_cost_usd: None,
        dashboard_url: dashboard,
    })
    .into_response()
}
