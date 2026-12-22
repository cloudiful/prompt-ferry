mod classify;
mod diagnostic;
mod selection;
pub(crate) mod transport;

use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::time::Duration;
use uuid::Uuid;

use crate::db;
use crate::mcp::ServerCatalogSnapshot;
use crate::mcp::call_record::McpCallFailure;

use diagnostic::Diagnostic;
use selection::Candidate;

const MAX_ATTEMPTS: usize = 3;
const MAX_QUERY_CHARS: usize = 10_000;

struct Plan {
    endpoint_id: Uuid,
    body: Value,
    id: Value,
    candidates: Vec<Candidate>,
    lb_enabled: bool,
    deadline: tokio::time::Instant,
}

pub(crate) fn catalog() -> ServerCatalogSnapshot {
    ServerCatalogSnapshot {
        tools: vec![json!({
            "name": "web_search",
            "description": "Search the web with DeepSeek.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "minLength": 1,
                        "maxLength": MAX_QUERY_CHARS
                    }
                },
                "required": ["query"],
                "additionalProperties": false
            }
        })],
        resources: Vec::new(),
        resource_templates: Vec::new(),
        prompts: Vec::new(),
    }
}

pub(crate) async fn call(
    storage: &crate::mcp::McpRuntimeStorage,
    server: &db::McpServer,
    request: &Value,
    conversation_id: Option<&str>,
) -> anyhow::Result<Value> {
    let deadline =
        tokio::time::Instant::now() + Duration::from_millis(server.timeout_ms.max(1) as u64);
    let endpoint_id = server
        .source_endpoint_id
        .ok_or_else(|| Diagnostic::SourceEndpointMissing.into_error())?;
    let endpoint = match storage.repository().get_endpoint_for_mcp(endpoint_id).await {
        Ok(endpoint) => {
            endpoint.ok_or_else(|| Diagnostic::SourceEndpointUnavailable.into_error())?
        }
        Err(error) => {
            tracing::warn!(error = %error, "DeepSeek MCP source endpoint lookup failed");
            return Err(Diagnostic::SourceEndpointUnavailable.into_error());
        }
    };
    if endpoint.provider != db::EndpointProvider::DeepSeek {
        return Err(Diagnostic::SourceEndpointNotDeepSeek.into_error());
    }
    if !endpoint.enabled {
        return Err(Diagnostic::SourceEndpointDisabled.into_error());
    }
    if !endpoint.mcp_enabled {
        return Err(Diagnostic::SourceEndpointNotOptedIn.into_error());
    }
    if !server.enabled {
        return Err(Diagnostic::ServerDisabled.into_error());
    }
    if server.source_endpoint_id != Some(endpoint.endpoint_id)
        || server.scope != endpoint.scope
        || server.owner_user_id != endpoint.owner_user_id
        || server.effective_provider_kind() != db::MCP_PROVIDER_DEEPSEEK
    {
        return Err(Diagnostic::SourceEndpointMismatch.into_error());
    }
    if !is_official_deepseek_base(&endpoint.base_url) {
        return Err(Diagnostic::SourceEndpointNotOfficial.into_error());
    }
    let client = crate::mcp::transport::proxy::client_for_builtin_no_redirect(
        endpoint.proxy_url.as_deref(),
        crate::upstream_presets::DEEPSEEK_BASE_URL,
        server.timeout_ms,
    )
    .map_err(|message| {
        tracing::warn!(server_name = %server.name, "{message}");
        Diagnostic::ProxyRejected.into_error()
    })?;
    let body = prepare_body(request)?;
    let candidates = selection::candidates(&endpoint);
    if candidates.is_empty() {
        return Err(Diagnostic::NoEndpointKey.into_error());
    }
    let plan = Plan {
        endpoint_id,
        body,
        id: request.get("id").cloned().unwrap_or(Value::Null),
        candidates,
        lb_enabled: endpoint.key_lb_enabled,
        deadline,
    };
    let transport = transport::HttpTransport::new(client);
    execute(&plan, &transport, conversation_id, storage.tracker()).await
}

fn is_official_deepseek_base(base_url: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(base_url.trim()) else {
        return false;
    };
    url.scheme() == "https"
        && url.host_str() == Some("api.deepseek.com")
        && url.port().is_none_or(|port| port == 443)
        && url.username().is_empty()
        && url.password().is_none()
        && crate::upstream_presets::derive_route_base(
            db::EndpointProvider::DeepSeek.into(),
            base_url,
            crate::config::NativeApi::Chat.into(),
        )
        .as_deref()
            == Some(crate::upstream_presets::DEEPSEEK_BASE_URL)
}

fn prepare_body(request: &Value) -> anyhow::Result<Value> {
    match request.pointer("/params/name").and_then(Value::as_str) {
        Some("web_search") => {}
        Some(_) => return Err(Diagnostic::UnsupportedTool.into_error()),
        None => return Err(Diagnostic::MissingToolName.into_error()),
    }
    let empty = serde_json::Map::new();
    let arguments = match request.pointer("/params/arguments") {
        None | Some(Value::Null) => &empty,
        Some(Value::Object(arguments)) => arguments,
        Some(_) => return Err(Diagnostic::UnsupportedArguments.into_error()),
    };
    if arguments.keys().any(|key| key != "query") {
        return Err(Diagnostic::UnsupportedArguments.into_error());
    }
    let query = arguments
        .get("query")
        .and_then(Value::as_str)
        .filter(|query| {
            let chars = query.chars().count();
            chars > 0 && chars <= MAX_QUERY_CHARS && !query.trim().is_empty()
        })
        .ok_or_else(|| Diagnostic::QueryRequired.into_error())?;
    Ok(json!({
        "query": query,
        "count": 10,
        "need_content": false
    }))
}

async fn execute(
    plan: &Plan,
    transport: &transport::HttpTransport,
    conversation_id: Option<&str>,
    tracker: &crate::mcp::call_record::McpCallTracker,
) -> anyhow::Result<Value> {
    if plan.candidates.is_empty() {
        tracker.record_failure(McpCallFailure::CallFailed { status: None });
        return Err(Diagnostic::NoEndpointKey.into_error());
    }
    let max_attempts = if plan.lb_enabled { MAX_ATTEMPTS } else { 1 };
    let mut attempted: BTreeSet<usize> = BTreeSet::new();
    let mut attempts = 0usize;
    let mut last_diagnostic: Option<Diagnostic> = None;
    let mut last_failure: Option<McpCallFailure> = None;
    let stable_key = selection::draw_key(conversation_id, selection::nonce());

    while attempts < max_attempts {
        let index = if plan.lb_enabled {
            match selection::draw(&plan.candidates, &attempted, &stable_key) {
                Some(index) => index,
                None => break,
            }
        } else {
            0
        };
        let candidate = &plan.candidates[index];
        attempts += 1;
        tracker.record_endpoint_key(candidate.key_id, Some(candidate.label.clone()));
        tracker.record_token_slot(i16::try_from(candidate.position.max(0) as usize + 1).ok());
        let remaining = plan
            .deadline
            .saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            tracker.record_failure(McpCallFailure::CallFailed { status: None });
            return Err(Diagnostic::Deadline.into_error());
        }
        let response = match tokio::time::timeout(
            remaining,
            transport.send(transport::DeepSeekRequest {
                body: &plan.body,
                secret: &candidate.secret,
            }),
        )
        .await
        {
            Ok(Ok(response)) => response,
            Ok(Err(_error)) => {
                tracker.record_failure(McpCallFailure::CallFailed { status: None });
                return Err(Diagnostic::TransportFailed { status: None }.into_error());
            }
            Err(_elapsed) => {
                tracker.record_failure(McpCallFailure::CallFailed { status: None });
                return Err(Diagnostic::RequestTimedOut.into_error());
            }
        };
        match classify::classify(&response) {
            classify::Outcome::Success => {
                tracker.record_success();
                return success_result(plan, &response.payload);
            }
            classify::Outcome::RateLimited => {
                tracing::warn!(
                    endpoint_id = %plan.endpoint_id,
                    key_label = %candidate.label,
                    attempt = attempts,
                    reason = "rate_limited",
                    "DeepSeek MCP key was rate limited"
                );
                let status = reqwest::StatusCode::TOO_MANY_REQUESTS.as_u16();
                last_diagnostic = Some(Diagnostic::RateLimited { status });
                last_failure = Some(McpCallFailure::CallFailed {
                    status: Some(status),
                });
                attempted.insert(index);
                tracker.record_attempt_failure();
                if !plan.lb_enabled || attempts >= max_attempts {
                    tracker.record_failure(last_failure.unwrap_or(McpCallFailure::CallFailed {
                        status: Some(status),
                    }));
                    return Err(last_diagnostic
                        .unwrap_or(Diagnostic::RateLimited { status })
                        .into_error());
                }
            }
            classify::Outcome::Failed { status } => {
                tracker.record_failure(McpCallFailure::CallFailed {
                    status: Some(status),
                });
                return Err(Diagnostic::UpstreamStatus { status }.into_error());
            }
            classify::Outcome::Malformed => {
                tracker.record_failure(McpCallFailure::CallFailed { status: None });
                return Err(Diagnostic::MalformedResponse.into_error());
            }
        }
    }
    tracker.record_failure(last_failure.unwrap_or(McpCallFailure::CallFailed { status: None }));
    Err(last_diagnostic
        .unwrap_or(Diagnostic::Superseded)
        .into_error())
}

fn success_result(plan: &Plan, payload: &Value) -> anyhow::Result<Value> {
    let text = serde_json::to_string_pretty(payload)?;
    Ok(json!({
        "jsonrpc": "2.0",
        "id": plan.id,
        "result": { "content": [{ "type": "text", "text": text }] }
    }))
}
