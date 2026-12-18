use crate::relay_secrets::RelaySecretManager;
use anyhow::{Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use uuid::Uuid;

pub(crate) fn protected(method: &str, target: &str) -> bool {
    let path = target.split('?').next().unwrap_or_default();
    sensitive(path)
        && !(matches!(path, "/api/v1/admin/users" | "/api/v1/auth/setup")
            && matches!(method, "GET" | "HEAD"))
}

pub(crate) fn sensitive(path: &str) -> bool {
    path.starts_with("/api/v1/me/totp")
        || (path.starts_with("/api/v1/admin/users/") && path.ends_with("/reset-password"))
        || matches!(
            path,
            "/api/v1/auth/login"
                | "/api/v1/auth/setup"
                | "/api/v1/admin/users"
                | "/oauth/token"
                | "/oauth/revoke"
                | "/api/v1/me/mcp-grants/decide"
        )
}

pub(crate) fn seal(
    key: &RelaySecretManager,
    path: &str,
    id: Uuid,
    response: bool,
    body: &[u8],
) -> Result<Vec<u8>> {
    let payload =
        serde_json::to_string(&("oauth-http-v1", path, id, response, STANDARD.encode(body)))?;
    Ok(serde_json::to_vec(&key.encrypt(&payload)?)?)
}

pub(crate) fn open(
    key: &RelaySecretManager,
    path: &str,
    response: bool,
    bytes: &[u8],
) -> Result<(Uuid, Vec<u8>)> {
    let plaintext = key.decrypt(&serde_json::from_slice(bytes)?)?;
    let (purpose, target, id, direction, body): (String, String, Uuid, bool, String) =
        serde_json::from_str(&plaintext)?;
    ensure!(
        purpose == "oauth-http-v1" && path == target && response == direction,
        "invalid OAuth envelope"
    );
    Ok((id, STANDARD.decode(body)?))
}
