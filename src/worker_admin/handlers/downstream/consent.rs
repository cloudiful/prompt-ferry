use super::*;
use crate::{
    authz::UserAction,
    db,
    worker_admin::state::{ensure_user, session_id},
};
use serde::Serialize;
use store::DownstreamGrant;
use utoipa::ToSchema;
use uuid::Uuid;

pub(super) fn routes() -> Router<AdminState> {
    Router::new()
        .route("/api/v1/me/mcp-grants/details", post(downstream_details))
        .route("/api/v1/me/mcp-grants/decide", post(downstream_decide))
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
}
#[derive(Serialize, ToSchema)]
pub(crate) struct ConsentDetails {
    grant: DownstreamGrant,
    login_name: String,
    scope: String,
    grant_duration_seconds: u32,
}
#[derive(Serialize, ToSchema)]
pub(crate) struct ConsentRedirect {
    redirect_uri: String,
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
async fn visible(s: &AdminState, user: i64, i: &str, resource: &str) -> Result<()> {
    let path = resource
        .strip_prefix(i)
        .filter(|p| path_ok(p))
        .ok_or(DENIED)?;
    if let Some(name) = path.strip_prefix("/mcp/")
        && db::get_visible_mcp_server(&s.pool, Some(user), name)
            .await?
            .is_none()
    {
        return Err(DENIED);
    }
    Ok(())
}
#[utoipa::path(post,path="/api/v1/me/mcp-grants/details",tag="mcp",request_body=ConsentRequest,responses((status=200,description="Session-bound MCP consent request",body=ConsentDetails)))]
async fn downstream_details(
    State(s): State<AdminState>,
    h: HeaderMap,
    Json(r): Json<ConsentRequest>,
) -> Result<Json<ConsentDetails>> {
    let (i, u, session) = context(&s, &h, true).await?;
    let grant = store::bind(&s.pool, u.user_id, &session, &i, &hash(&r.request))
        .await?
        .ok_or(DENIED)?;
    visible(&s, u.user_id, &i, &grant.resource).await?;
    Ok(Json(ConsentDetails {
        grant,
        login_name: u.login_name,
        scope: "mcp".into(),
        grant_duration_seconds: 2592000,
    }))
}
#[utoipa::path(post,path="/api/v1/me/mcp-grants/decide",tag="mcp",request_body=ConsentDecision,responses((status=200,description="Registered callback with the consent outcome",body=ConsentRedirect)))]
async fn downstream_decide(
    State(s): State<AdminState>,
    h: HeaderMap,
    Json(r): Json<ConsentDecision>,
) -> Result<Json<ConsentRedirect>> {
    let (i, u, session) = context(&s, &h, true).await?;
    let code = r.approve.then(|| secret("pfc_"));
    let result = store::decide(
        &s.pool,
        &i,
        &hash(&r.request),
        &session,
        u.user_id,
        code.as_deref().map(hash).as_deref(),
    )
    .await?
    .ok_or(DENIED)?;
    if !callback(&result.redirect_uri) {
        return Err(DENIED);
    }
    let mut url = Url::parse(&result.redirect_uri).map_err(|_| DENIED)?;
    if let Some(code) = code {
        visible(&s, u.user_id, &i, &result.resource).await?;
        url.query_pairs_mut().append_pair("code", &code);
    } else {
        url.query_pairs_mut().append_pair("error", "access_denied");
    }
    if let Some(state) = result.state {
        url.query_pairs_mut().append_pair("state", &state);
    }
    url.query_pairs_mut().append_pair("iss", &i);
    Ok(Json(ConsentRedirect {
        redirect_uri: url.into(),
    }))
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
    Ok(Json(DownstreamGrants {
        scope: "mcp".into(),
        grants: store::list(&s.pool, &i, u.user_id).await?,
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
