use crate::db::McpServer;
use serde_json::Value;

use super::protocol::{decode_resource_template_uri, decode_resource_uri};

pub(crate) fn downstream_origin(base: &str) -> Option<&str> {
    let origin = base.strip_suffix('/').unwrap_or(base);
    let url = reqwest::Url::parse(origin).ok()?;
    (url.scheme() == "https"
        && url.origin().ascii_serialization() == origin
        && url.port() != Some(0))
    .then_some(origin)
}

pub(crate) fn downstream_resource(base: &str, path: &str, server: Option<&str>) -> Option<String> {
    let origin = downstream_origin(base)?;
    let matches = match server {
        None => path == "/mcp",
        Some(s) => {
            !matches!(s, "" | "." | "..")
                && s.len() <= 255
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
                && path.strip_prefix("/mcp/") == Some(s)
        }
    };
    matches.then(|| format!("{origin}{path}"))
}

pub(crate) fn downstream_challenge(base: &str, path: &str, server: Option<&str>) -> Option<String> {
    downstream_resource(base, path, server)?;
    let origin = downstream_origin(base)?;
    Some(format!(
        "Bearer resource_metadata=\"{origin}/.well-known/oauth-protected-resource{path}\", scope=\"mcp\""
    ))
}

pub(crate) fn downstream_insufficient_scope_challenge(
    base: &str,
    path: &str,
    server: Option<&str>,
    scope: &str,
) -> Option<String> {
    downstream_resource(base, path, server)?;
    let origin = downstream_origin(base)?;
    Some(format!(
        "Bearer resource_metadata=\"{origin}/.well-known/oauth-protected-resource{path}\", error=\"insufficient_scope\", scope=\"{scope}\""
    ))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AggregateNameKind {
    Tools,
    Prompts,
}

pub(crate) async fn resolve_aggregate_target(
    storage: &super::McpRuntimeStorage,
    cache: &super::McpCatalogCache,
    user_id: Option<i64>,
    grant: Option<&crate::db::downstream::GrantPolicy>,
    name: &str,
    kind: AggregateNameKind,
) -> anyhow::Result<Option<PrefixedTarget>> {
    let visible = storage
        .repository()
        .list_visible_mcp_servers(user_id)
        .await?;
    let mut qualified = None;
    for server in &visible {
        let Some(upstream) = name
            .strip_prefix(server.name.as_str())
            .and_then(|rest| rest.strip_prefix("__"))
            .filter(|rest| !rest.is_empty())
        else {
            continue;
        };
        if qualified
            .as_ref()
            .is_none_or(|(current, _): &(String, String)| server.name.len() > current.len())
        {
            qualified = Some((server.name.clone(), upstream.to_string()));
        }
    }
    if let Some((server_name, upstream_name)) = qualified {
        return Ok(Some(PrefixedTarget {
            server_name,
            upstream_name,
        }));
    }
    let mut matched: Option<&McpServer> = None;
    let mut ambiguous = false;
    for server in visible.iter().filter(|server| {
        server.aggregate_naming_mode == "passthrough_preferred"
            && grant.is_none_or(|grant| grant.allows_server(server.server_id))
    }) {
        if kind == AggregateNameKind::Prompts
            && grant.is_some_and(|grant| !grant.allows_service_items(server.server_id))
        {
            continue;
        }
        let snapshot = cache.lookup(server).await.snapshot;
        let found = match (kind, snapshot) {
            (AggregateNameKind::Tools, Some(snapshot)) => snapshot.tools.iter().any(|item| {
                item.get("name").and_then(Value::as_str) == Some(name)
                    && super::filtering::is_tool_allowed(server, name)
                    && grant.is_none_or(|grant| grant.allows_tool(server.server_id, name))
            }),
            (AggregateNameKind::Tools, None) => {
                super::filtering::is_tool_allowed(server, name)
                    && grant.is_some_and(|grant| {
                        grant.servers.iter().any(|selection| {
                            matches!(
                                selection,
                                crate::db::downstream::GrantServerSelection::Tools {
                                    server_id,
                                    tools,
                                } if *server_id == server.server_id
                                    && tools.iter().any(|tool| tool == name)
                            )
                        })
                    })
            }
            (AggregateNameKind::Prompts, Some(snapshot)) => snapshot
                .prompts
                .iter()
                .any(|item| item.get("name").and_then(Value::as_str) == Some(name)),
            (AggregateNameKind::Prompts, None) => false,
        };
        if found {
            if matched.replace(server).is_some() {
                ambiguous = true;
                break;
            }
        }
    }
    if ambiguous {
        return Ok(None);
    }
    if let Some(server) = matched {
        return Ok(Some(PrefixedTarget {
            server_name: server.name.clone(),
            upstream_name: name.to_string(),
        }));
    }
    Ok(parse_prefixed_name(name))
}

pub(crate) fn resolve_aggregate_target_boxed<'a>(
    storage: &'a super::McpRuntimeStorage,
    cache: &'a super::McpCatalogCache,
    user_id: Option<i64>,
    grant: Option<&'a crate::db::downstream::GrantPolicy>,
    name: &'a str,
    kind: AggregateNameKind,
) -> std::pin::Pin<
    Box<dyn std::future::Future<Output = anyhow::Result<Option<PrefixedTarget>>> + Send + 'a>,
> {
    Box::pin(resolve_aggregate_target(
        storage, cache, user_id, grant, name, kind,
    ))
}

pub(crate) fn resolve_mcp_target_server_name_boxed<'a>(
    body: &'a [u8],
    storage: &'a super::McpRuntimeStorage,
    cache: &'a super::McpCatalogCache,
    user_id: Option<i64>,
    grant: Option<&'a crate::db::downstream::GrantPolicy>,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<String>> + Send + 'a>> {
    Box::pin(resolve_mcp_target_server_name(
        body, storage, cache, user_id, grant,
    ))
}

pub(crate) async fn resolve_mcp_target_server_name(
    body: &[u8],
    storage: &super::McpRuntimeStorage,
    cache: &super::McpCatalogCache,
    user_id: Option<i64>,
    grant: Option<&crate::db::downstream::GrantPolicy>,
) -> Option<String> {
    let value: Value = serde_json::from_slice(body).ok()?;
    let method = value.get("method")?.as_str()?;
    let params = value.get("params")?;
    let target = match method {
        "tools/call" => {
            let name = params.get("name")?.as_str()?;
            resolve_aggregate_target_boxed(
                storage,
                cache,
                user_id,
                grant,
                name,
                AggregateNameKind::Tools,
            )
            .await
            .ok()
            .flatten()
        }
        "prompts/get" => {
            let name = params.get("name")?.as_str()?;
            resolve_aggregate_target_boxed(
                storage,
                cache,
                user_id,
                grant,
                name,
                AggregateNameKind::Prompts,
            )
            .await
            .ok()
            .flatten()
        }
        "resources/read" => {
            let uri = params.get("uri")?.as_str()?;
            parse_resource_target(uri).ok().flatten()
        }
        "completion/complete" => {
            let reference = params.get("ref")?;
            match reference.get("type")?.as_str()? {
                "ref/prompt" => {
                    let name = reference.get("name")?.as_str()?;
                    resolve_aggregate_target_boxed(
                        storage,
                        cache,
                        user_id,
                        grant,
                        name,
                        AggregateNameKind::Prompts,
                    )
                    .await
                    .ok()
                    .flatten()
                }
                "ref/resource" => parse_resource_template_target(reference.get("uri")?.as_str()?)
                    .ok()
                    .flatten(),
                _ => None,
            }
        }
        _ => None,
    };
    target.map(|target| target.server_name)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct McpRequestMetadata {
    pub server_name: Option<String>,
    pub protocol_method: Option<String>,
    pub operation_name: Option<String>,
    pub selected_token_slot: Option<i16>,
    pub request_raw_json: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrefixedTarget {
    pub server_name: String,
    pub upstream_name: String,
}

pub fn parse_prefixed_name(name: &str) -> Option<PrefixedTarget> {
    name.split_once("__")
        .map(|(server_name, upstream_name)| PrefixedTarget {
            server_name: server_name.to_string(),
            upstream_name: upstream_name.to_string(),
        })
}

pub fn parse_resource_target(uri: &str) -> anyhow::Result<Option<PrefixedTarget>> {
    decode_resource_uri(uri).map(|value| {
        value.map(|(server_name, upstream_name)| PrefixedTarget {
            server_name,
            upstream_name,
        })
    })
}

/// Resolves a namespaced resource *template* URI (`mcp://server/{...}`) back
/// to its server and upstream template, preserving RFC 6570 expressions.
pub fn parse_resource_template_target(uri: &str) -> anyhow::Result<Option<PrefixedTarget>> {
    decode_resource_template_uri(uri).map(|value| {
        value.map(|(server_name, upstream_name)| PrefixedTarget {
            server_name,
            upstream_name,
        })
    })
}

/// Header names that must never reach the MCP worker or raw usage logs:
/// credentials, cookies, and hop-by-hop headers.
///
/// This list is intentionally narrower than [`RESERVED_MCP_HTTP_HEADERS`]
/// (which governs the outbound upstream connection): `mcp-session-id` and
/// `last-event-id` are transport-managed for the *inbound* relay/worker hop
/// and MUST be forwarded so the worker's rmcp service can route sessions, so
/// they are blocked only on the outbound side.
pub fn is_forward_blocked_mcp_header(name: &str) -> bool {
    const BLOCKED: &[&str] = &[
        "authorization",
        "x-api-key",
        "proxy-authorization",
        "cookie",
        "connection",
        "keep-alive",
        "te",
        "trailer",
        "transfer-encoding",
        "upgrade",
        "proxy-authenticate",
        "host",
        "content-length",
    ];
    BLOCKED.contains(&name.trim().to_ascii_lowercase().as_str())
}

pub fn extract_mcp_request_metadata(
    explicit_server_name: Option<&str>,
    headers: &[(String, String)],
    body: &[u8],
) -> McpRequestMetadata {
    let body_value = serde_json::from_slice(body)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(body).to_string()));
    let protocol_method = body_value
        .get("method")
        .and_then(Value::as_str)
        .map(str::to_string);
    let params = body_value.get("params");
    let mut server_name = explicit_server_name.map(str::to_string);
    let operation_name = match protocol_method.as_deref() {
        Some("tools/call") | Some("prompts/get") => params
            .and_then(|value| value.get("name"))
            .and_then(Value::as_str)
            .map(|name| {
                if server_name.is_none()
                    && let Some(target) = parse_prefixed_name(name)
                {
                    server_name = Some(target.server_name);
                    return target.upstream_name;
                }
                name.to_string()
            }),
        Some("resources/read") => params
            .and_then(|value| value.get("uri"))
            .and_then(Value::as_str)
            .map(|uri| {
                if server_name.is_none()
                    && let Ok(Some(target)) = parse_resource_target(uri)
                {
                    server_name = Some(target.server_name);
                    return target.upstream_name;
                }
                uri.to_string()
            }),
        _ => None,
    };

    let request_raw_json = serde_json::json!({
        "headers": headers
            .iter()
            .filter(|(name, _)| !is_forward_blocked_mcp_header(name))
            .map(|(name, value)| {
                serde_json::json!({ "name": name, "value": value })
            })
            .collect::<Vec<_>>(),
        "body": body_value,
    });

    McpRequestMetadata {
        server_name,
        protocol_method,
        operation_name,
        selected_token_slot: None,
        request_raw_json: Some(request_raw_json),
    }
}

pub async fn load_visible_server(
    storage: &super::McpRuntimeStorage,
    user_id: Option<i64>,
    server_name: &str,
) -> anyhow::Result<Option<McpServer>> {
    let server = storage
        .repository()
        .get_visible_mcp_server(user_id, server_name)
        .await?;
    // A personal OAuth server is bound to its owner. The visibility predicate
    // already scopes user rows, and this assertion makes the named-targeting
    // path fail closed even if that predicate ever widens.
    if let Some(server) = &server
        && server.effective_auth_mode() == crate::db::MCP_AUTH_MODE_OAUTH
    {
        let allowed = user_id.is_some_and(|user_id| {
            crate::db::oauth_shared_matches(server)
                || crate::db::oauth_owner_matches(server, user_id)
        });
        if !allowed {
            return Ok(None);
        }
    }
    Ok(server)
}

#[cfg(test)]
mod tests {
    use super::{
        extract_mcp_request_metadata, is_forward_blocked_mcp_header, parse_resource_target,
    };

    #[test]
    fn extracts_aggregate_tool_target() {
        let metadata = extract_mcp_request_metadata(
            None,
            &[],
            br#"{"method":"tools/call","params":{"name":"ctx__search"}}"#,
        );
        assert_eq!(metadata.server_name.as_deref(), Some("ctx"));
        assert_eq!(metadata.operation_name.as_deref(), Some("search"));
    }

    #[test]
    fn parses_resource_target_round_trip() {
        let target = parse_resource_target("mcp://ctx/file%3A%2F%2F%2Ftmp%2Fa").unwrap();
        assert_eq!(target.expect("target").server_name, "ctx");
    }

    #[test]
    fn raw_usage_metadata_strips_credentials_and_cookies() {
        let headers = vec![
            (
                "authorization".to_string(),
                "Bearer super-secret".to_string(),
            ),
            ("cookie".to_string(), "session=topsecret".to_string()),
            ("connection".to_string(), "keep-alive".to_string()),
            ("mcp-protocol-version".to_string(), "2026-07-28".to_string()),
            (
                "x-prompt-ferry-conversation-id".to_string(),
                "conv-1".to_string(),
            ),
            ("user-agent".to_string(), "opencode/1.0".to_string()),
        ];
        let metadata = extract_mcp_request_metadata(
            None,
            &headers,
            br#"{"method":"tools/call","params":{"name":"t"}}"#,
        );
        let raw = metadata.request_raw_json.unwrap();
        let logged: Vec<(String, String)> = raw["headers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| {
                (
                    entry["name"].as_str().unwrap().to_string(),
                    entry["value"].as_str().unwrap().to_string(),
                )
            })
            .collect();
        assert!(!logged.iter().any(|(name, _)| name == "authorization"));
        assert!(!logged.iter().any(|(name, _)| name == "cookie"));
        assert!(!logged.iter().any(|(name, _)| name == "connection"));
        assert!(
            !serde_json::to_string(&raw)
                .unwrap()
                .contains("super-secret"),
            "raw usage payload must not contain the bearer token"
        );
        assert!(
            !serde_json::to_string(&raw).unwrap().contains("topsecret"),
            "raw usage payload must not contain the cookie value"
        );
        assert!(
            logged
                .iter()
                .any(|(name, _)| name == "mcp-protocol-version")
        );
        assert!(
            logged
                .iter()
                .any(|(name, _)| name == "x-prompt-ferry-conversation-id")
        );
        assert!(logged.iter().any(|(name, _)| name == "user-agent"));
    }

    #[test]
    fn blocked_header_names_are_case_insensitive() {
        assert!(is_forward_blocked_mcp_header("Authorization"));
        assert!(is_forward_blocked_mcp_header("COOKIE"));
        assert!(is_forward_blocked_mcp_header("Host"));
        assert!(!is_forward_blocked_mcp_header("Mcp-Param-X-Region"));
        assert!(!is_forward_blocked_mcp_header("user-agent"));
    }
}
