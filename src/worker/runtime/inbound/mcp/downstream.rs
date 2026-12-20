use super::{BufferedMcpRequest, RuntimeServices, send_mcp_response};
use crate::{
    authz, db,
    mcp::{
        McpTransportResponse,
        targeting::{
            downstream_challenge, downstream_insufficient_scope_challenge, downstream_resource,
            resolve_mcp_target_server_name_boxed,
        },
    },
    relay_secrets::RelaySecretManager,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use uuid::Uuid;

fn open_session(
    manager: &RelaySecretManager,
    value: &str,
    user: i64,
    resource: &str,
    grant_id: Uuid,
) -> Option<String> {
    let bytes = URL_SAFE_NO_PAD.decode(value.strip_prefix("mcp1.")?).ok()?;
    let envelope = serde_json::from_slice(&bytes).ok()?;
    let plaintext = manager.decrypt(&envelope).ok()?;
    let (purpose, owner, audience, id, bound_grant): (String, i64, String, String, String) =
        serde_json::from_str(&plaintext).ok()?;
    (purpose == "mcp-session-v1"
        && owner == user
        && audience == resource
        && !id.is_empty()
        && bound_grant == grant_id.to_string())
    .then_some(id)
}

pub(super) fn seal_response(
    request: &BufferedMcpRequest,
    services: &RuntimeServices,
    mut response: McpTransportResponse,
) -> anyhow::Result<McpTransportResponse> {
    let Some(access) = &request.downstream else {
        return Ok(response);
    };
    let grant_id = request
        .downstream_grant
        .as_ref()
        .map(|grant| grant.grant_id.to_string())
        .ok_or_else(|| anyhow::anyhow!("MCP grant protection unavailable"))?;
    let headers = match &mut response {
        McpTransportResponse::Buffered { headers, .. }
        | McpTransportResponse::Streaming { headers, .. } => headers,
    };
    for (name, value) in headers {
        if name.eq_ignore_ascii_case("mcp-session-id") {
            let manager = services
                .admin_state()
                .and_then(|s| s.relay_secret_manager.as_ref())
                .ok_or_else(|| anyhow::anyhow!("MCP session protection unavailable"))?;
            let payload = serde_json::to_string(&(
                "mcp-session-v1",
                request.user_id,
                &access.resource,
                &*value,
                grant_id.as_str(),
            ))?;
            let envelope = manager.encrypt(&payload)?;
            *value = format!(
                "mcp1.{}",
                URL_SAFE_NO_PAD.encode(serde_json::to_vec(&envelope)?)
            );
        }
    }
    Ok(response)
}

enum Admission {
    Allowed,
    InvalidToken,
    InsufficientScope(String),
}

async fn verify(request: &mut BufferedMcpRequest, services: &RuntimeServices) -> Admission {
    let Some(access) = request.downstream.clone() else {
        return Admission::InvalidToken;
    };
    let Some(state) = services.admin_state() else {
        return Admission::InvalidToken;
    };
    let Some(mcp_state) = services.mcp_state() else {
        return Admission::InvalidToken;
    };
    let Some(resource) = downstream_resource(
        &state.downstream_base,
        &request.path,
        request.server_name.as_deref(),
    ) else {
        return Admission::InvalidToken;
    };
    if resource != access.resource
        || request.user_id.is_some()
        || request.client_key_hash.is_some()
        || !matches!(request.method.as_str(), "GET" | "POST" | "DELETE")
    {
        return Admission::InvalidToken;
    }
    let Ok(Some(grant)) =
        db::downstream::access_grant(&state.pool, &access.token_hash, &resource).await
    else {
        return Admission::InvalidToken;
    };
    let user = grant.user;
    let policy = grant.policy;
    let insufficient = |server_id: Uuid| {
        Admission::InsufficientScope(
            db::downstream::ScopeSpec::for_policy_with_server(&policy, server_id).canonical(),
        )
    };
    if !authz::check(
        &state.authorizer,
        user.user_id,
        false,
        authz::Operation::User(authz::UserAction::McpOauthManage),
    )
    .is_allowed()
    {
        return Admission::InvalidToken;
    }
    if let Some(name) = &request.server_name {
        let Ok(Some(server)) =
            db::get_visible_mcp_server(&state.pool, Some(user.user_id), name).await
        else {
            return Admission::InvalidToken;
        };
        if !policy.allows_server(server.server_id) {
            return insufficient(server.server_id);
        }
    } else if let Some(target) = resolve_mcp_target_server_name_boxed(
        &request.body,
        &mcp_state.storage,
        &mcp_state.catalog_cache,
        Some(user.user_id),
        Some(&policy),
    )
    .await
    {
        match db::get_visible_mcp_server(&state.pool, Some(user.user_id), &target).await {
            Ok(Some(server)) => {
                if !policy.allows_server(server.server_id) {
                    return insufficient(server.server_id);
                }
            }
            Ok(None) | Err(_) => return Admission::InvalidToken,
        }
    }
    let mut seen = false;
    for (name, value) in &mut request.headers {
        if name.eq_ignore_ascii_case("mcp-session-id") {
            if seen {
                return Admission::InvalidToken;
            }
            seen = true;
            let Some(manager) = state.relay_secret_manager.as_ref() else {
                return Admission::InvalidToken;
            };
            let Some(session) =
                open_session(manager, value, user.user_id, &resource, grant.grant_id)
            else {
                return Admission::InvalidToken;
            };
            *value = session;
        }
    }
    request.user_id = Some(user.user_id);
    request.downstream_grant = Some(db::downstream::DownstreamGrantScope {
        grant_id: grant.grant_id,
        policy,
        scope: grant.scope,
        issuer: crate::mcp::targeting::downstream_origin(&state.downstream_base)
            .unwrap_or_default()
            .to_string(),
        access_hash: grant.access_hash,
    });
    Admission::Allowed
}

pub(super) async fn admit(request: &mut BufferedMcpRequest, services: &RuntimeServices) -> bool {
    if request.downstream.is_none() {
        return true;
    }
    match verify(request, services).await {
        Admission::Allowed => true,
        Admission::InvalidToken => {
            let challenge = services
                .admin_state()
                .and_then(|state| {
                    downstream_challenge(
                        &state.downstream_base,
                        &request.path,
                        request.server_name.as_deref(),
                    )
                })
                .unwrap_or_else(|| "Bearer".into());
            send_mcp_response(
                services,
                &request.request_id,
                401,
                Some("application/json".into()),
                vec![
                    ("www-authenticate".into(), challenge),
                    ("cache-control".into(), "no-store".into()),
                ],
                br#"{"error":"invalid_token"}"#.to_vec(),
            )
            .await;
            false
        }
        Admission::InsufficientScope(scope) => {
            let challenge = services
                .admin_state()
                .and_then(|state| {
                    downstream_insufficient_scope_challenge(
                        &state.downstream_base,
                        &request.path,
                        request.server_name.as_deref(),
                        &scope,
                    )
                })
                .unwrap_or_else(|| "Bearer".into());
            let body = serde_json::json!({
                "error": "insufficient_scope",
                "scope": scope,
            })
            .to_string()
            .into_bytes();
            send_mcp_response(
                services,
                &request.request_id,
                403,
                Some("application/json".into()),
                vec![
                    ("www-authenticate".into(), challenge),
                    ("cache-control".into(), "no-store".into()),
                ],
                body,
            )
            .await;
            false
        }
    }
}
