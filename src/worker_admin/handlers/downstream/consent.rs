use super::*;
use crate::{
    authz::UserAction,
    db,
    worker_admin::state::{ensure_user, session_id},
};
use serde::Serialize;
use store::{DownstreamGrant, GrantPolicy, GrantServerSelection, ScopeSpec};
use utoipa::ToSchema;
use uuid::Uuid;

pub(super) fn routes() -> Router<AdminState> {
    Router::new()
        .route("/api/v1/me/mcp-grants/details", post(downstream_details))
        .route("/api/v1/me/mcp-grants/decide", post(downstream_decide))
        .route("/api/v1/me/mcp-grants/catalog", post(downstream_catalog))
        .route("/api/v1/me/mcp-grants/narrow", post(downstream_narrow))
        .route("/api/v1/me/mcp-grants", get(downstream_list))
        .route("/api/v1/me/mcp-grants/revoke", post(downstream_remove))
}
#[derive(Deserialize, ToSchema)]
pub(crate) struct ConsentRequest {
    request: String,
}
#[derive(Deserialize, ToSchema)]
pub(crate) struct ConsentDecision {
    request: String,
    approve: bool,
    #[serde(default)]
    policy: Option<GrantPolicy>,
}
#[derive(Serialize, ToSchema)]
pub(crate) struct ConsentService {
    server_id: Uuid,
    name: String,
}
#[derive(Serialize, ToSchema)]
pub(crate) struct ConsentSelection {
    services: Vec<ConsentService>,
    all_services_allowed: bool,
}
#[derive(Serialize, ToSchema)]
pub(crate) struct ConsentDetails {
    grant: DownstreamGrant,
    login_name: String,
    scope: String,
    requested_scope: String,
    existing_grants: Vec<DownstreamGrant>,
    selection: ConsentSelection,
    grant_duration_seconds: u32,
}
#[derive(Serialize, ToSchema)]
pub(crate) struct ConsentRedirect {
    redirect_uri: String,
}
#[derive(Deserialize, ToSchema)]
pub(crate) struct GrantCatalogRequest {
    #[serde(default)]
    request: Option<String>,
    #[serde(default)]
    grant_id: Option<Uuid>,
    server_id: Uuid,
}
#[derive(Serialize, ToSchema)]
pub(crate) struct GrantCatalogResponse {
    server_id: Uuid,
    server_name: String,
    tools: Vec<String>,
}
#[derive(Deserialize, ToSchema)]
pub(crate) struct NarrowGrantRequest {
    id: Uuid,
    policy: GrantPolicy,
}
#[derive(Deserialize, ToSchema)]
pub(crate) struct RemoveGrants {
    ids: Vec<Uuid>,
}

const DENIED: Error = Error("access_denied");
async fn context(s: &AdminState, h: &HeaderMap, write: bool) -> Result<(String, db::User, String)> {
    let i = issuer(s)?;
    if write
        && (h.get_all("origin").iter().count() != 1
            || h["origin"] != i
            || h.get("sec-fetch-site").is_some_and(|v| v != "same-origin"))
    {
        return Err(DENIED);
    }
    let session = hash(session_id(h).ok_or(DENIED)?);
    let u = ensure_user(s, h, UserAction::McpOauthManage)
        .await
        .map_err(|_| DENIED)?;
    let active = db::get_active_user(&s.pool, u.user_id)
        .await?
        .filter(|a| a.login_name == u.login_name)
        .ok_or(DENIED)?;
    Ok((i, active, session))
}
async fn request_grant(
    s: &AdminState,
    h: &HeaderMap,
    request: &str,
) -> Result<(String, db::User, String, DownstreamGrant)> {
    let (i, u, session) = context(s, h, true).await?;
    let grant = store::bind(&s.pool, u.user_id, &session, &i, &hash(request))
        .await?
        .ok_or(DENIED)?;
    Ok((i, u, session, grant))
}
async fn request_servers(
    s: &AdminState,
    user_id: i64,
    issuer: &str,
    grant: &DownstreamGrant,
) -> Result<(Vec<db::McpServer>, Vec<db::McpServer>, bool)> {
    let path = grant
        .resource
        .strip_prefix(issuer)
        .filter(|path| path_ok(path))
        .ok_or(DENIED)?;
    let visible = db::list_visible_mcp_servers(&s.pool, Some(user_id)).await?;
    let named = if let Some(name) = path.strip_prefix("/mcp/") {
        Some(
            db::get_visible_mcp_server(&s.pool, Some(user_id), name)
                .await?
                .ok_or(DENIED)?
                .server_id,
        )
    } else {
        None
    };
    let requested = ScopeSpec::parse(&grant.requested_scope).ok_or(DENIED)?;
    let all_services_allowed =
        path == "/mcp" && named.is_none() && requested.mcp && requested.servers.is_empty();
    let mut allowed = visible.clone();
    if let Some(named) = named {
        allowed.retain(|server| server.server_id == named);
    }
    if !requested.servers.is_empty() {
        allowed.retain(|server| requested.servers.contains(&server.server_id));
    }
    Ok((visible, allowed, all_services_allowed))
}
async fn tool_catalog(
    s: &AdminState,
    visible: &[db::McpServer],
    server_id: Uuid,
) -> Result<(String, Vec<String>)> {
    let server = visible
        .iter()
        .find(|server| server.server_id == server_id)
        .ok_or(DENIED)?;
    let catalog = s
        .mcp_catalog_service
        .public_catalog_for_server(visible, server_id)
        .await
        .map_err(|err| {
            let message = err.to_string();
            if message.contains("catalog is not ready")
                || message.contains("cancelled")
                || message.contains("deadline")
            {
                Error("temporarily_unavailable")
            } else {
                INVALID
            }
        })?;
    let mut tools: Vec<String> = catalog.tools.into_iter().map(|tool| tool.name).collect();
    tools.sort();
    tools.dedup();
    Ok((server.name.clone(), tools))
}
async fn validate_policy(
    s: &AdminState,
    visible: &[db::McpServer],
    allowed: &[db::McpServer],
    policy: GrantPolicy,
    all_services_allowed: bool,
) -> Result<GrantPolicy> {
    let policy = policy.validated().map_err(|_| INVALID)?;
    if policy.is_all_services() {
        if !all_services_allowed {
            return Err(INVALID);
        }
        return Ok(policy);
    }
    for selection in &policy.servers {
        let server_id = selection.server_id();
        if !allowed.iter().any(|server| server.server_id == server_id) {
            return Err(INVALID);
        }
        if let GrantServerSelection::Tools { tools, .. } = selection {
            let (_, available) = tool_catalog(s, visible, server_id).await?;
            if tools.iter().any(|tool| !available.contains(tool)) {
                return Err(INVALID);
            }
        }
    }
    Ok(policy)
}
#[utoipa::path(post,path="/api/v1/me/mcp-grants/details",tag="mcp",request_body=ConsentRequest,responses((status=200,description="Session-bound MCP consent request",body=ConsentDetails)))]
async fn downstream_details(
    State(s): State<AdminState>,
    h: HeaderMap,
    Json(r): Json<ConsentRequest>,
) -> Result<Json<ConsentDetails>> {
    let (i, u, _, grant) = request_grant(&s, &h, &r.request).await?;
    let (_visible, allowed, all_services_allowed) =
        request_servers(&s, u.user_id, &i, &grant).await?;
    let mut existing_grants =
        store::list_existing(&s.pool, &i, u.user_id, &grant.client_id, &grant.resource).await?;
    store::populate_services(&s.pool, Some(u.user_id), &mut existing_grants).await?;
    let selection = ConsentSelection {
        services: allowed
            .into_iter()
            .map(|server| ConsentService {
                server_id: server.server_id,
                name: server.name,
            })
            .collect(),
        all_services_allowed,
    };
    Ok(Json(ConsentDetails {
        requested_scope: grant.requested_scope.clone(),
        scope: grant.requested_scope.clone(),
        grant,
        login_name: u.login_name,
        existing_grants,
        selection,
        grant_duration_seconds: 2592000,
    }))
}
#[utoipa::path(post,path="/api/v1/me/mcp-grants/catalog",tag="mcp",request_body=GrantCatalogRequest,responses((status=200,description="Visible tools for one selectable MCP service",body=GrantCatalogResponse)))]
async fn downstream_catalog(
    State(s): State<AdminState>,
    h: HeaderMap,
    Json(r): Json<GrantCatalogRequest>,
) -> Result<Json<GrantCatalogResponse>> {
    let (server_name, tools) = match (&r.request, &r.grant_id) {
        (Some(request), None) => {
            let (i, u, _, grant) = request_grant(&s, &h, request).await?;
            let (visible, allowed, _) = request_servers(&s, u.user_id, &i, &grant).await?;
            if !allowed.iter().any(|server| server.server_id == r.server_id) {
                return Err(DENIED);
            }
            tool_catalog(&s, &visible, r.server_id).await?
        }
        (None, Some(grant_id)) => {
            let (i, u, _) = context(&s, &h, true).await?;
            let grant = store::get_active(&s.pool, &i, u.user_id, *grant_id)
                .await?
                .ok_or(DENIED)?;
            let policy = grant.policy.as_ref().ok_or(DENIED)?;
            if !policy.allows_service_items(r.server_id) {
                return Err(DENIED);
            }
            let visible = db::list_visible_mcp_servers(&s.pool, Some(u.user_id)).await?;
            tool_catalog(&s, &visible, r.server_id).await?
        }
        _ => return Err(INVALID),
    };
    Ok(Json(GrantCatalogResponse {
        server_id: r.server_id,
        server_name,
        tools,
    }))
}
#[utoipa::path(post,path="/api/v1/me/mcp-grants/decide",tag="mcp",request_body=ConsentDecision,responses((status=200,description="Registered callback with the consent outcome",body=ConsentRedirect)))]
async fn downstream_decide(
    State(s): State<AdminState>,
    h: HeaderMap,
    Json(r): Json<ConsentDecision>,
) -> Result<Json<ConsentRedirect>> {
    let (i, u, session, grant) = request_grant(&s, &h, &r.request).await?;
    if r.approve {
        let (visible, allowed, all_services_allowed) =
            request_servers(&s, u.user_id, &i, &grant).await?;
        let policy = validate_policy(
            &s,
            &visible,
            &allowed,
            r.policy.ok_or(INVALID)?,
            all_services_allowed,
        )
        .await?;
        let requested = ScopeSpec::parse(&grant.requested_scope).ok_or(DENIED)?;
        let scope = requested.actual_for(&policy).ok_or(INVALID)?;
        let code = secret("pfc_");
        let code_hash = hash(&code);
        let result = store::decide(
            &s.pool,
            &i,
            &hash(&r.request),
            &session,
            u.user_id,
            Some(code_hash.as_str()),
            Some(&policy),
            Some(&scope),
        )
        .await?
        .ok_or(DENIED)?;
        let mut url = callback_url(&result.redirect_uri)?;
        url.query_pairs_mut().append_pair("code", &code);
        append_callback_tail(&mut url, result.state.as_deref(), &i);
        return Ok(Json(ConsentRedirect {
            redirect_uri: url.into(),
        }));
    }
    let result = store::decide(
        &s.pool,
        &i,
        &hash(&r.request),
        &session,
        u.user_id,
        None,
        None,
        None,
    )
    .await?
    .ok_or(DENIED)?;
    let mut url = callback_url(&result.redirect_uri)?;
    url.query_pairs_mut().append_pair("error", "access_denied");
    append_callback_tail(&mut url, result.state.as_deref(), &i);
    Ok(Json(ConsentRedirect {
        redirect_uri: url.into(),
    }))
}
fn callback_url(raw: &str) -> Result<Url> {
    if !callback(raw) {
        return Err(DENIED);
    }
    Url::parse(raw).map_err(|_| DENIED)
}
fn append_callback_tail(url: &mut Url, state: Option<&str>, issuer: &str) {
    if let Some(state) = state {
        url.query_pairs_mut().append_pair("state", state);
    }
    url.query_pairs_mut().append_pair("iss", issuer);
}
#[utoipa::path(post,path="/api/v1/me/mcp-grants/narrow",tag="mcp",request_body=NarrowGrantRequest,responses((status=200,description="Updated narrowed MCP grant",body=DownstreamGrant)))]
async fn downstream_narrow(
    State(s): State<AdminState>,
    h: HeaderMap,
    Json(r): Json<NarrowGrantRequest>,
) -> Result<Json<DownstreamGrant>> {
    let (i, u, _) = context(&s, &h, true).await?;
    let existing = store::get_active(&s.pool, &i, u.user_id, r.id)
        .await?
        .ok_or(DENIED)?;
    let current = existing.policy.as_ref().ok_or(DENIED)?;
    let policy = r.policy.validated().map_err(|_| INVALID)?;
    if policy.is_all_services() || !policy.is_subset_of(current) {
        return Err(Error("invalid_scope"));
    }
    let current_scope = ScopeSpec::parse(&existing.scope).ok_or(DENIED)?;
    let scope = current_scope.actual_for(&policy).ok_or(INVALID)?;
    let visible = db::list_visible_mcp_servers(&s.pool, Some(u.user_id)).await?;
    if current.is_all_services() {
        validate_policy(&s, &visible, &visible, policy.clone(), false).await?;
    } else {
        for selection in &policy.servers {
            if let GrantServerSelection::Tools { server_id, tools } = selection {
                let was_service = current.servers.iter().any(|candidate| {
                    matches!(candidate, GrantServerSelection::Service { server_id: id } if id == server_id)
                });
                if was_service {
                    let (_, available) = tool_catalog(&s, &visible, *server_id).await?;
                    if tools.iter().any(|tool| !available.contains(tool)) {
                        return Err(INVALID);
                    }
                }
            }
        }
    }
    let mut updated = store::narrow(&s.pool, &i, u.user_id, r.id, &policy, &scope, current)
        .await?
        .ok_or(Error("conflict"))?;
    store::populate_services(&s.pool, Some(u.user_id), std::slice::from_mut(&mut updated)).await?;
    Ok(Json(updated))
}
#[derive(Serialize, ToSchema)]
pub(crate) struct DownstreamGrants {
    scope: String,
    grants: Vec<DownstreamGrant>,
}
#[utoipa::path(get,path="/api/v1/me/mcp-grants",tag="mcp",responses((status=200,description="Current user's active MCP grants",body=DownstreamGrants)))]
async fn downstream_list(
    State(s): State<AdminState>,
    h: HeaderMap,
) -> Result<Json<DownstreamGrants>> {
    let (i, u, _) = context(&s, &h, false).await?;
    let mut grants = store::list(&s.pool, &i, u.user_id).await?;
    store::populate_services(&s.pool, Some(u.user_id), &mut grants).await?;
    Ok(Json(DownstreamGrants {
        scope: "mcp".into(),
        grants,
    }))
}
#[utoipa::path(post,path="/api/v1/me/mcp-grants/revoke",tag="mcp",request_body=RemoveGrants,responses((status=204,description="Selected MCP grants revoked")))]
async fn downstream_remove(
    State(s): State<AdminState>,
    h: HeaderMap,
    Json(r): Json<RemoveGrants>,
) -> Result<StatusCode> {
    let (i, u, _) = context(&s, &h, true).await?;
    if !(1..=256).contains(&r.ids.len()) {
        return Err(INVALID);
    }
    store::remove(&s.pool, &i, u.user_id, &r.ids).await?;
    Ok(StatusCode::NO_CONTENT)
}
