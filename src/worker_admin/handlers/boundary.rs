use super::*;
use axum::{
    extract::{ConnectInfo, Request},
    http::{HeaderValue, Method},
    middleware::Next,
};
use reqwest::Url;

fn origin(h: &HeaderMap, base: &str, tls: bool) -> Option<Url> {
    let host = h.get(header::HOST)?.to_str().ok()?;
    let authority = host.parse::<axum::http::uri::Authority>().ok()?;
    if host.contains('@')
        || host.ends_with(':')
        || (authority.port().is_some() && authority.port_u16().is_none())
    {
        return None;
    }
    let mut url = Url::parse(&format!("http://{host}")).ok()?;
    if let Ok(public) = Url::parse(base)
        && public.host() == url.host()
    {
        if !matches!(public.scheme(), "http" | "https") || (tls && public.scheme() != "https") {
            return None;
        }
        url = Url::parse(&format!("{}://{host}", public.scheme())).ok()?;
        return (url.origin() == public.origin()).then_some(url);
    }
    if tls {
        url = Url::parse(&format!("https://{host}")).ok()?;
    }
    Some(url)
}

pub(super) fn same_origin(h: &HeaderMap, expected: &Url, ws: bool) -> bool {
    if h.get_all("sec-fetch-site")
        .iter()
        .any(|v| v != "same-origin")
        || h.get_all("sec-fetch-site").iter().count() > 1
    {
        return false;
    }
    let mut values = h.get_all(header::ORIGIN).iter();
    let Some(value) = values.next() else {
        return !ws
            && !h.contains_key("sec-fetch-site")
            && h.get_all("x-requested-with").iter().count() == 1
            && h.get("x-requested-with")
                .is_some_and(|v| v == "relay-admin");
    };
    let Ok(raw) = value.to_str() else {
        return false;
    };
    let Some((scheme, authority)) = raw.split_once("://") else {
        return false;
    };
    values.next().is_none()
        && scheme == expected.scheme()
        && !authority.contains(['@', '/', '\\', '?', '#', '%'])
        && !authority.ends_with(':')
        && authority.parse::<axum::http::uri::Authority>().is_ok()
        && Url::parse(raw).is_ok_and(|v| v.origin() == expected.origin())
}

pub(super) async fn limit(
    state: &AdminState,
    domain: &str,
    subject: &str,
    max: u64,
    seconds: u64,
) -> Result<(), Response> {
    match state
        .replay_cache
        .admit(domain, subject, max, seconds)
        .await
    {
        Ok(true) => Ok(()),
        Ok(false) => Err((
            StatusCode::TOO_MANY_REQUESTS,
            [(header::RETRY_AFTER, seconds.to_string())],
        )
            .into_response()),
        Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

fn check(state: &AdminState, req: &Request) -> Result<bool, StatusCode> {
    let h = req.headers();
    if [
        "host",
        "authorization",
        "cookie",
        "origin",
        "sec-fetch-site",
    ]
    .iter()
    .any(|k| h.get_all(*k).iter().count() > 1)
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    if let Some(cookie) = h.get(header::COOKIE) {
        let count = cookie
            .to_str()
            .map_err(|_| StatusCode::BAD_REQUEST)?
            .split(';')
            .filter(|v| {
                v.split_once('=')
                    .is_some_and(|(key, _)| key.trim() == SESSION_COOKIE_NAME)
            })
            .count();
        if count > 1
            || (count == 1
                && (h.contains_key(header::AUTHORIZATION) || h.contains_key("x-api-key"))
                && req.uri().path().starts_with("/api/v1/"))
        {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    let ws = h.contains_key(header::UPGRADE)
        || h.contains_key("sec-websocket-key")
        || req.method() == Method::CONNECT;
    if ws
        || (req.uri().path().starts_with("/api/v1/")
            && !matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS))
    {
        let expected =
            origin(h, &state.downstream_base, state.native_tls).ok_or(StatusCode::FORBIDDEN)?;
        if !same_origin(h, &expected, ws) {
            return Err(StatusCode::FORBIDDEN);
        }
        return Ok(expected.scheme() == "https");
    }
    Ok(false)
}

async fn run(state: AdminState, mut req: Request, next: Next) -> Response {
    let secure = match check(&state, &req) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    req.extensions_mut().insert(Secure(secure));
    if crate::bridge::oauth::sensitive(req.uri().path()) {
        req.headers_mut().remove(header::ACCEPT_ENCODING);
    }
    let budget = match req.uri().path() {
        path if path.starts_with("/api/v1/me/totp/") => Some(("totp", 30, 300, 60)),
        "/api/v1/auth/login" => Some(("login", 30, 300, 60)),
        "/api/v1/auth/setup" => Some(("setup", 30, 150, 60)),
        "/oauth/register" => Some(("register", 10, 100, 3600)),
        "/oauth/authorize" => Some(("authorize", 120, 1200, 60)),
        "/oauth/token" => Some(("token", 300, 3000, 60)),
        "/oauth/revoke" => Some(("revoke", 120, 1200, 60)),
        _ => None,
    };
    if let Some((domain, per_ip, global, seconds)) = budget {
        let Some(peer) = req
            .extensions()
            .get::<ConnectInfo<crate::relay::RemoteAddr>>()
        else {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        };
        let ip = peer.0.0.ip().to_canonical().to_string();
        if let Err(r) = limit(&state, domain, "global", global, seconds).await {
            return r;
        }
        if let Err(r) = limit(&state, domain, &ip, per_ip, seconds).await {
            return r;
        }
    }
    next.run(req).await
}

#[derive(Clone, Copy)]
pub(super) struct Secure(pub bool);

pub(super) async fn guard(State(state): State<AdminState>, req: Request, next: Next) -> Response {
    let sensitive = crate::bridge::oauth::sensitive(req.uri().path());
    let mut response = run(state, req, next).await;
    if sensitive
        && matches!(
            response.status(),
            StatusCode::UNPROCESSABLE_ENTITY | StatusCode::BAD_REQUEST
        )
        && response
            .headers()
            .get(header::CONTENT_TYPE)
            .is_some_and(|v| v.as_bytes().starts_with(b"text/plain"))
    {
        response = response.status().into_response();
    }
    let h = response.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}
