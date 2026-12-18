use super::{BufferedMcpRequest, RuntimeServices, send_mcp_response};
use crate::{
    authz, db,
    mcp::{
        McpTransportResponse,
        targeting::{downstream_challenge, downstream_resource},
    },
    relay_secrets::RelaySecretManager,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};

fn open_session(
    manager: &RelaySecretManager,
    value: &str,
    user: i64,
    resource: &str,
) -> Option<String> {
    let bytes = URL_SAFE_NO_PAD.decode(value.strip_prefix("mcp1.")?).ok()?;
    let envelope = serde_json::from_slice(&bytes).ok()?;
    let plaintext = manager.decrypt(&envelope).ok()?;
    let (purpose, owner, audience, id): (String, i64, String, String) =
        serde_json::from_str(&plaintext).ok()?;
    (purpose == "mcp-session-v1" && owner == user && audience == resource && !id.is_empty())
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

async fn verify(request: &mut BufferedMcpRequest, services: &RuntimeServices) -> Option<()> {
    let access = request.downstream.as_ref()?;
    let state = services.admin_state()?;
    services.mcp_state()?;
    let resource = downstream_resource(
        &state.downstream_base,
        &request.path,
        request.server_name.as_deref(),
    )?;
    if resource != access.resource
        || request.user_id.is_some()
        || request.client_key_hash.is_some()
        || !matches!(request.method.as_str(), "GET" | "POST" | "DELETE")
    {
        return None;
    }
    let user = db::downstream::access_user(&state.pool, &access.token_hash, &resource)
        .await
        .ok()??;
    if !authz::check(
        &state.authorizer,
        user.user_id,
        false,
        authz::Operation::User(authz::UserAction::McpOauthManage),
    )
    .is_allowed()
    {
        return None;
    }
    if let Some(name) = &request.server_name {
        db::get_visible_mcp_server(&state.pool, Some(user.user_id), name)
            .await
            .ok()??;
    }
    let mut seen = false;
    for (name, value) in &mut request.headers {
        if name.eq_ignore_ascii_case("mcp-session-id") {
            if seen {
                return None;
            }
            seen = true;
            *value = open_session(
                state.relay_secret_manager.as_ref()?,
                value,
                user.user_id,
                &resource,
            )?;
        }
    }
    request.user_id = Some(user.user_id);
    Some(())
}

pub(super) async fn admit(request: &mut BufferedMcpRequest, services: &RuntimeServices) -> bool {
    if request.downstream.is_none() || verify(request, services).await.is_some() {
        return true;
    }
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
