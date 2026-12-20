use crate::{
    db::downstream as store, keys::hash_client_key as hash, worker_admin::state::AdminState,
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, OriginalUri, RawQuery, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::Url;
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;

mod cimd;
mod consent;
pub(crate) use consent::*;

pub(super) fn routes() -> Router<AdminState> {
    Router::new()
        .route("/.well-known/oauth-authorization-server", get(metadata))
        .route("/.well-known/oauth-protected-resource", get(metadata))
        .route("/.well-known/oauth-protected-resource/mcp", get(metadata))
        .route(
            "/.well-known/oauth-protected-resource/mcp/{server}",
            get(metadata),
        )
        .route("/oauth/register", post(register))
        .route("/oauth/authorize", get(authorize))
        .route("/oauth/token", post(token))
        .route("/oauth/revoke", post(revoke))
        .merge(consent::routes())
        .layer(DefaultBodyLimit::max(16384))
        .layer(axum::middleware::map_response(protect))
}

pub(super) async fn protect(mut response: Response) -> Response {
    for (key, value) in [
        ("cache-control", "no-store"),
        ("referrer-policy", "no-referrer"),
        ("x-frame-options", "DENY"),
        (
            "content-security-policy",
            "frame-ancestors 'none'; base-uri 'none'; object-src 'none'",
        ),
    ] {
        response
            .headers_mut()
            .insert(key, axum::http::HeaderValue::from_static(value));
    }
    response
}

struct Error(&'static str);
const INVALID: Error = Error("invalid_request");
impl From<anyhow::Error> for Error {
    fn from(_: anyhow::Error) -> Self {
        Self("server_error")
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let status = match self.0 {
            "server_error" => StatusCode::INTERNAL_SERVER_ERROR,
            "disabled" => StatusCode::NOT_FOUND,
            "access_denied" => StatusCode::FORBIDDEN,
            "conflict" => StatusCode::CONFLICT,
            "temporarily_unavailable" => StatusCode::SERVICE_UNAVAILABLE,
            _ => StatusCode::BAD_REQUEST,
        };
        (status, Json(json!({"error":self.0}))).into_response()
    }
}
type Result<T> = std::result::Result<T, Error>;
fn secret(prefix: &str) -> String {
    format!(
        "{prefix}{}",
        URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>())
    )
}
fn safe_url(raw: &str) -> Option<Url> {
    let authority = raw.split_once("://")?.1.split(['/', '?', '#']).next()?;
    if raw.len() > 2048
        || !raw.bytes().all(|b| b.is_ascii_graphic() && b != b'\\')
        || authority.is_empty()
        || authority.contains(['@', '%'])
        || urlencoding::decode(raw)
            .ok()?
            .chars()
            .any(|c| c.is_control() || c == '\\')
    {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.port() == Some(0)
        || url.host_str().is_none()
    {
        return None;
    }
    if url.scheme() != "https"
        && !(url.scheme() == "http"
            && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
    {
        return None;
    }
    Some(url)
}
fn issuer(state: &AdminState) -> Result<String> {
    let raw = &state.downstream_base;
    let url = safe_url(raw)
        .filter(|u| u.scheme() == "https" && u.query().is_none() && u.path() == "/")
        .ok_or(Error("disabled"))?;
    let origin = url.origin().ascii_serialization();
    if raw.strip_suffix('/').unwrap_or(raw) != origin {
        return Err(Error("disabled"));
    }
    Ok(origin)
}
pub(super) fn has_dot_segments(raw: &str) -> bool {
    let Some((_, rest)) = raw.split_once("://") else {
        return true;
    };
    let path = rest.find('/').map(|index| &rest[index..]).unwrap_or("");
    let path = path.split(['?', '#']).next().unwrap_or("");
    path.split('/').any(|segment| {
        let Ok(decoded) = urlencoding::decode(segment) else {
            return true;
        };
        let decoded = decoded.as_ref();
        decoded == "." || decoded == ".." || decoded.contains(['/', '\\'])
    })
}
fn callback(raw: &str) -> bool {
    safe_url(raw).is_some_and(|url| {
        !url.query_pairs().any(|(k, _)| {
            matches!(
                k.as_ref(),
                "state"
                    | "code"
                    | "error"
                    | "iss"
                    | "error_description"
                    | "error_uri"
                    | "access_token"
            )
        })
    })
}
fn loopback_parts(raw: &str) -> Option<(&str, &str)> {
    let rest = raw.strip_prefix("http://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    let tail = &rest[end..];
    if authority.contains('@') {
        return None;
    }
    let host = if authority.starts_with('[') {
        let close = authority.find(']')?;
        let after = &authority[close + 1..];
        if !after.is_empty()
            && !after
                .strip_prefix(':')
                .is_some_and(|port| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()))
        {
            return None;
        }
        &authority[..=close]
    } else if let Some((host, port)) = authority.split_once(':') {
        if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        host
    } else {
        authority
    };
    matches!(host, "localhost" | "127.0.0.1" | "[::1]").then_some((host, tail))
}
fn callbacks_match(registered: &str, requested: &str) -> bool {
    if registered == requested {
        return true;
    }
    match (loopback_parts(registered), loopback_parts(requested)) {
        (Some((registered_host, registered_tail)), Some((requested_host, requested_tail))) => {
            registered_host == requested_host && registered_tail == requested_tail
        }
        _ => false,
    }
}
fn path_ok(path: &str) -> bool {
    path == "/mcp"
        || path.strip_prefix("/mcp/").is_some_and(|s| {
            !matches!(s, "" | "." | "..")
                && s.len() <= 255
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
        })
}
async fn metadata(
    State(s): State<AdminState>,
    OriginalUri(uri): OriginalUri,
) -> Result<Json<serde_json::Value>> {
    let i = issuer(&s)?;
    if let Some(path) = uri
        .path()
        .strip_prefix("/.well-known/oauth-protected-resource")
    {
        let path = if path.is_empty() { "/mcp" } else { path };
        if !path_ok(path) {
            return Err(INVALID);
        }
        return Ok(Json(
            json!({"resource":format!("{i}{path}"),"authorization_servers":[i],"bearer_methods_supported":["header"],"scopes_supported":["mcp"]}),
        ));
    }
    Ok(Json(
        json!({"issuer":i,"authorization_endpoint":format!("{i}/oauth/authorize"),"token_endpoint":format!("{i}/oauth/token"),"registration_endpoint":format!("{i}/oauth/register"),"revocation_endpoint":format!("{i}/oauth/revoke"),"token_endpoint_auth_methods_supported":["none"],"revocation_endpoint_auth_methods_supported":["none"],"response_types_supported":["code"],"grant_types_supported":["authorization_code","refresh_token"],"code_challenge_methods_supported":["S256"],"scopes_supported":["mcp"],"client_id_metadata_document_supported":true}),
    ))
}
#[derive(Deserialize)]
struct Registration {
    client_name: Option<String>,
    redirect_uris: Vec<String>,
    token_endpoint_auth_method: Option<String>,
    grant_types: Option<Vec<String>>,
    response_types: Option<Vec<String>>,
    scope: Option<String>,
}
async fn register(
    State(s): State<AdminState>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Result<Response> {
    let i = issuer(&s)?;
    if query.is_some() || headers.contains_key("authorization") {
        return Err(INVALID);
    }
    content(&headers, "application/json")?;
    let r: Registration = serde_json::from_slice(&body).map_err(|_| INVALID)?;
    let name = r.client_name.unwrap_or_else(|| "MCP client".into());
    if !(1..=8).contains(&r.redirect_uris.len()) || !r.redirect_uris.iter().all(|u| callback(u)) {
        return Err(Error("invalid_redirect_uri"));
    }
    if !cimd::valid_name(&name)
        || r.token_endpoint_auth_method
            .as_deref()
            .is_some_and(|v| v != "none")
        || r.scope
            .as_deref()
            .is_some_and(|v| store::ScopeSpec::parse(v).is_none())
        || r.response_types.is_some_and(|v| v != ["code"])
        || r.grant_types.is_some_and(|v| {
            !v.iter().any(|t| t == "authorization_code")
                || v.iter()
                    .any(|t| !matches!(t.as_str(), "refresh_token" | "authorization_code"))
        })
    {
        return Err(Error("invalid_client_metadata"));
    }
    let scope = r
        .scope
        .as_deref()
        .and_then(store::ScopeSpec::parse)
        .unwrap_or_else(store::ScopeSpec::default_mcp)
        .canonical();
    let id = secret("mcp_");
    if !store::register(&s.pool, &id, &i, &name, &r.redirect_uris).await? {
        return Err(Error("temporarily_unavailable"));
    }
    Ok((StatusCode::CREATED,Json(json!({"client_id":id,"client_name":name,"redirect_uris":r.redirect_uris,"token_endpoint_auth_method":"none","grant_types":["authorization_code","refresh_token"],"response_types":["code"],"scope":scope}))).into_response())
}
fn content(h: &HeaderMap, expected: &str) -> Result<()> {
    if h.get_all("content-type").iter().count() != 1
        || !h["content-type"]
            .to_str()
            .unwrap_or_default()
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .eq_ignore_ascii_case(expected)
    {
        return Err(INVALID);
    }
    Ok(())
}
struct Params(HashMap<String, String>);
impl Params {
    fn parse(raw: &str) -> Result<Self> {
        if raw.len() > 8192 || raw.contains('#') {
            return Err(INVALID);
        }
        let mut map = HashMap::new();
        for field in raw.split('&') {
            let (k, v) = field.split_once('=').ok_or(INVALID)?;
            let decode = |s: &str| {
                urlencoding::decode(&s.replace('+', " "))
                    .map(|v| v.into_owned())
                    .map_err(|_| INVALID)
            };
            let (k, v) = (decode(k)?, decode(v)?);
            if k.is_empty()
                || v.len() > 2048
                || v.chars().any(char::is_control)
                || map.insert(k, v).is_some()
                || map.len() > 24
            {
                return Err(INVALID);
            }
        }
        let p = Self(map);
        if p.opt("scope")
            .is_some_and(|v| store::ScopeSpec::parse(v).is_none())
        {
            return Err(Error("invalid_scope"));
        }
        if p.opt("client_secret").is_some() || p.opt("client_assertion").is_some() {
            return Err(Error("invalid_client"));
        }
        Ok(p)
    }
    fn opt(&self, k: &str) -> Option<&str> {
        self.0.get(k).map(String::as_str)
    }
    fn get(&self, k: &str) -> Result<&str> {
        self.opt(k).filter(|v| !v.is_empty()).ok_or(INVALID)
    }
}
async fn authorize(State(s): State<AdminState>, RawQuery(q): RawQuery) -> Result<Redirect> {
    let i = issuer(&s)?;
    let p = Params::parse(q.as_deref().ok_or(INVALID)?)?;
    if p.get("response_type")? != "code" {
        return Err(Error("unsupported_response_type"));
    }
    let challenge = p.get("code_challenge")?;
    if p.get("code_challenge_method")? != "S256"
        || !URL_SAFE_NO_PAD
            .decode(challenge)
            .is_ok_and(|b| b.len() == 32)
    {
        return Err(INVALID);
    }
    let resource = p.get("resource")?;
    if !resource.strip_prefix(&i).is_some_and(path_ok) {
        return Err(Error("invalid_target"));
    }
    let requested_scope = match p.opt("scope") {
        Some(raw) => store::ScopeSpec::parse(raw).ok_or(Error("invalid_scope"))?,
        None => store::ScopeSpec::default_mcp(),
    }
    .canonical();
    let request = secret("req_");
    let redirect = p.get("redirect_uri")?;
    if !callback(redirect) {
        return Err(INVALID);
    }
    let client_id = p.get("client_id")?;
    let started = if cimd::url_like(client_id) {
        let client = match cimd::resolve(&i, client_id).await {
            Ok(client) => client,
            Err(cimd::ResolveError::Unavailable) => {
                return Err(Error("temporarily_unavailable"));
            }
            Err(cimd::ResolveError::Invalid) => return Err(Error("invalid_client")),
        };
        if !client
            .callbacks
            .iter()
            .any(|registered| callbacks_match(registered, redirect))
        {
            return Err(INVALID);
        }
        store::start_cimd(
            &s.pool,
            store::CimdRequest {
                issuer: &i,
                client: client_id,
                name: &client.name,
                redirect,
                resource,
                state: p.opt("state"),
                challenge,
                hash: &hash(&request),
                requested_scope: &requested_scope,
            },
        )
        .await?
    } else {
        store::start(
            &s.pool,
            store::Request {
                issuer: &i,
                client: client_id,
                redirect,
                resource,
                state: p.opt("state"),
                challenge,
                hash: &hash(&request),
                requested_scope: &requested_scope,
            },
        )
        .await?
    };
    if !started {
        return Err(INVALID);
    }
    Ok(Redirect::to(&format!(
        "{i}/oauth/consent?request={request}"
    )))
}
fn form(h: &HeaderMap, body: &str, query: Option<String>) -> Result<Params> {
    if query.is_some() {
        return Err(INVALID);
    }
    content(h, "application/x-www-form-urlencoded")?;
    if h.contains_key("authorization") {
        return Err(Error("invalid_client"));
    }
    Params::parse(body)
}
async fn token(
    State(s): State<AdminState>,
    RawQuery(query): RawQuery,
    h: HeaderMap,
    body: String,
) -> Result<Json<serde_json::Value>> {
    let i = issuer(&s)?;
    let p = form(&h, &body, query)?;
    let grant_type = p.get("grant_type")?;
    let (credential, challenge, redirect) = match grant_type {
        "authorization_code" => {
            let v = p.get("code_verifier")?;
            if !(43..=128).contains(&v.len())
                || !v
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
            {
                return Err(Error("invalid_grant"));
            }
            (p.get("code")?, Some(hash(v)), Some(p.get("redirect_uri")?))
        }
        "refresh_token" => (p.get("refresh_token")?, None, None),
        _ => return Err(Error("unsupported_grant_type")),
    };
    let requested_scope = if grant_type == "refresh_token" {
        match p.opt("scope") {
            Some(raw) => Some(
                store::ScopeSpec::parse(raw)
                    .ok_or(Error("invalid_scope"))?
                    .canonical(),
            ),
            None => None,
        }
    } else {
        None
    };
    let access = secret("pfmcp_");
    let refresh = secret("pfr_");
    let scope = match store::exchange(
        &s.pool,
        store::Exchange {
            issuer: &i,
            client: p.get("client_id")?,
            hash: &hash(credential),
            code: challenge.is_some(),
            redirect,
            challenge: challenge.as_deref(),
            access: &hash(&access),
            refresh: &hash(&refresh),
            resource: p.opt("resource"),
            requested_scope: requested_scope.as_deref(),
        },
    )
    .await?
    {
        store::ExchangeOutcome::Accepted(scope) => scope,
        store::ExchangeOutcome::ScopeMismatch => return Err(Error("invalid_scope")),
        store::ExchangeOutcome::InvalidGrant => return Err(Error("invalid_grant")),
    };
    Ok(Json(
        json!({"access_token":access,"refresh_token":refresh,"expires_in":600,"token_type":"Bearer","scope":scope}),
    ))
}
async fn revoke(
    State(s): State<AdminState>,
    RawQuery(query): RawQuery,
    h: HeaderMap,
    body: String,
) -> Result<StatusCode> {
    let i = issuer(&s)?;
    let p = form(&h, &body, query)?;
    store::revoke(&s.pool, &i, p.get("client_id")?, &hash(p.get("token")?)).await?;
    Ok(StatusCode::OK)
}
