use super::{callback, has_dot_segments};
use crate::mcp::oauth::http;
use reqwest::Url;
use serde_json::Value;

pub(super) struct Client {
    pub(super) name: String,
    pub(super) callbacks: Vec<String>,
}

pub(super) enum ResolveError {
    Invalid,
    Unavailable,
}

pub(super) fn url_like(raw: &str) -> bool {
    raw.get(..8)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("https://"))
}

pub(super) fn client_id_url(raw: &str) -> Option<Url> {
    if raw.len() > 2048 || !raw.bytes().all(|b| b.is_ascii_graphic() && b != b'\\') {
        return None;
    }
    let (scheme, rest) = raw.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty()
        || authority.ends_with(':')
        || authority.contains(['@', '%'])
        || raw.contains('#')
        || raw.contains('?')
    {
        return None;
    }
    if urlencoding::decode(raw)
        .ok()?
        .chars()
        .any(|c| c.is_control() || c == '\\')
    {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    if url.as_str() != raw
        || url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.query().is_some()
        || url.port() == Some(0)
        || url.host_str().filter(|host| !host.is_empty()).is_none()
    {
        return None;
    }
    if url.path() == "/" || url.path().is_empty() || has_dot_segments(raw) {
        return None;
    }
    Some(url)
}

pub(super) fn valid_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.len() <= 128
        && !name.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

fn string_array(value: &Value) -> Option<Vec<&str>> {
    value
        .as_array()?
        .iter()
        .map(Value::as_str)
        .collect::<Option<Vec<_>>>()
}

fn shared_secret_method(method: &str) -> bool {
    method.contains("secret")
}

fn reject_sensitive(value: &Value) -> Option<()> {
    match value {
        Value::Object(map) => {
            for (key, value) in map {
                let key_lower = key.to_ascii_lowercase();
                if matches!(
                    key_lower.as_str(),
                    "client_secret"
                        | "client_secret_expires_at"
                        | "private_key"
                        | "private_keys"
                        | "registration_access_token"
                ) {
                    return None;
                }
                reject_sensitive(value)?;
            }
            if map.contains_key("jwks") && map.contains_key("jwks_uri") {
                return None;
            }
            if let Some(kty) = map.get("kty") {
                if kty.as_str()? == "oct" {
                    return None;
                }
                for key in ["d", "p", "q", "dp", "dq", "qi", "oth", "k"] {
                    if map.contains_key(key) {
                        return None;
                    }
                }
            }
            Some(())
        }
        Value::Array(items) => {
            for item in items {
                reject_sensitive(item)?;
            }
            Some(())
        }
        _ => Some(()),
    }
}

fn parse_document(raw_id: &str, value: Value) -> Option<Client> {
    let object = value.as_object()?;
    if object.get("client_id")?.as_str()? != raw_id {
        return None;
    }
    reject_sensitive(&value)?;
    let name = object.get("client_name")?.as_str()?;
    if !valid_name(name) {
        return None;
    }
    let redirects = object.get("redirect_uris")?.as_array()?;
    if !(1..=8).contains(&redirects.len()) {
        return None;
    }
    let mut callbacks = Vec::with_capacity(redirects.len());
    for redirect in redirects {
        let redirect = redirect.as_str()?;
        if !callback(redirect) || has_dot_segments(redirect) {
            return None;
        }
        callbacks.push(redirect.to_string());
    }
    let singular = match object.get("token_endpoint_auth_method") {
        Some(value) => Some(value.as_str()?),
        None => None,
    };
    let methods = match object.get("token_endpoint_auth_methods_supported") {
        Some(value) => Some(string_array(value)?),
        None => None,
    };
    if singular.is_some_and(|method| method != "none") {
        return None;
    }
    if let Some(methods) = methods {
        if methods.is_empty()
            || methods.iter().any(|method| shared_secret_method(method))
            || !methods.contains(&"none")
        {
            return None;
        }
        if let Some(singular) = singular
            && !methods.contains(&singular)
        {
            return None;
        }
    }
    if let Some(application_type) = object.get("application_type")
        && !matches!(application_type.as_str()?, "native" | "web")
    {
        return None;
    }
    if let Some(scope) = object.get("scope") {
        let raw = scope.as_str()?;
        if crate::db::downstream::ScopeSpec::parse(raw).is_none() {
            return None;
        }
    }
    if let Some(value) = object.get("grant_types") {
        let grants = string_array(value)?;
        if !grants.contains(&"authorization_code") {
            return None;
        }
    }
    if let Some(value) = object.get("response_types") {
        let responses = string_array(value)?;
        if !responses.contains(&"code") {
            return None;
        }
    }
    Some(Client {
        name: name.to_string(),
        callbacks,
    })
}

fn json_content_type(value: &str) -> bool {
    let media = value
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    media == "application/json"
        || (media.starts_with("application/")
            && media.ends_with("+json")
            && media.len() > "application/+json".len())
}

fn transient_status(status: u16) -> bool {
    status == 429 || (500..=599).contains(&status)
}

pub(super) async fn resolve(
    issuer: &str,
    client_id: &str,
) -> std::result::Result<Client, ResolveError> {
    client_id_url(client_id).ok_or(ResolveError::Invalid)?;
    if client_id == issuer {
        return Err(ResolveError::Invalid);
    }
    let fetched = http::fetch_client_metadata_document(client_id)
        .await
        .map_err(|error| match error {
            http::ClientMetadataError::Invalid => ResolveError::Invalid,
            http::ClientMetadataError::Unavailable => ResolveError::Unavailable,
        })?;
    if fetched.status != 200 {
        return Err(if transient_status(fetched.status) {
            ResolveError::Unavailable
        } else {
            ResolveError::Invalid
        });
    }
    if !fetched
        .content_type
        .as_deref()
        .is_some_and(json_content_type)
    {
        return Err(ResolveError::Invalid);
    }
    let value: Value = serde_json::from_slice(&fetched.body).map_err(|_| ResolveError::Invalid)?;
    parse_document(client_id, value).ok_or(ResolveError::Invalid)
}
