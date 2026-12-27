//! SSRF-safe HTTP transport for the personal MCP OAuth backend.
//!
//! Every outbound OAuth request — metadata discovery, dynamic client
//! registration and the token exchange — goes through this client. It enforces
//! HTTPS, rejects embedded credentials and fragments, resolves the host once,
//! rejects private/link-local/metadata/loopback/reserved addresses (including
//! IPv4-mapped IPv6 forms), pins the connection to the validated addresses,
//! never follows redirects, never uses an environment proxy, and bounds both
//! time (30s) and body size (1 MiB).

use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use reqwest::{Client, Method, Url};
use rmcp::transport::auth::{
    OAuthHttpClient, OAuthHttpClientError, OAuthHttpClientFuture, OAuthHttpRequest,
};

use crate::mcp::transport::pinning;

/// Hard ceiling on one outbound OAuth response body.
pub(crate) const MAX_OAUTH_BODY_BYTES: usize = 1024 * 1024;
/// Hard ceiling on one outbound OAuth request.
pub(crate) const MAX_OAUTH_TIMEOUT: Duration = Duration::from_secs(30);
pub(crate) const MAX_CLIENT_METADATA_BYTES: usize = 5 * 1024;
pub(crate) const MAX_CLIENT_METADATA_TIMEOUT: Duration = Duration::from_secs(10);
static CLIENT_METADATA_SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);

pub(crate) struct FetchedDocument {
    pub(crate) status: u16,
    pub(crate) content_type: Option<String>,
    pub(crate) body: Vec<u8>,
}

pub(crate) enum ClientMetadataError {
    Invalid,
    Unavailable,
}

pub(crate) async fn fetch_client_metadata_document(
    url: &str,
) -> std::result::Result<FetchedDocument, ClientMetadataError> {
    let url = Url::parse(url).map_err(|_| ClientMetadataError::Invalid)?;
    let _slot = CLIENT_METADATA_SLOTS
        .try_acquire()
        .map_err(|_| ClientMetadataError::Unavailable)?;
    let timeout = MAX_CLIENT_METADATA_TIMEOUT;
    tokio::time::timeout(timeout.max(Duration::from_millis(100)), async move {
        pinning::validate_https_url(&url).map_err(|_| ClientMetadataError::Invalid)?;
        let host = url
            .host_str()
            .filter(|host| !host.is_empty())
            .ok_or(ClientMetadataError::Invalid)?;
        let port = url.port_or_known_default().unwrap_or(443);
        let resolved = match pinning::resolve_and_validate(host, port)
            .await
            .map_err(|_| ClientMetadataError::Unavailable)?
        {
            Ok(resolved) => resolved,
            Err(_) => return Err(ClientMetadataError::Invalid),
        };
        let client = pinning::client_with_pinned_dns(host, &resolved, timeout)
            .map_err(|_| ClientMetadataError::Invalid)?;
        let response = client
            .get(url)
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await
            .map_err(|_| ClientMetadataError::Unavailable)?;
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let body = if status == 200 {
            read_bounded_with(response, MAX_CLIENT_METADATA_BYTES)
                .await
                .map_err(|_| ClientMetadataError::Invalid)?
        } else {
            Vec::new()
        };
        Ok(FetchedDocument {
            status,
            content_type,
            body,
        })
    })
    .await
    .map_err(|_| ClientMetadataError::Unavailable)?
}

#[derive(Clone, Copy)]
pub(crate) struct RefreshFailure {
    pub code: &'static str,
    pub retry_after: Option<i64>,
}

impl RefreshFailure {
    fn response(status: u16, headers: &reqwest::header::HeaderMap, bytes: &[u8]) -> Self {
        if (200..300).contains(&status) {
            return Self {
                code: "outcome_unknown",
                retry_after: None,
            };
        }
        let body = serde_json::from_slice::<serde_json::Value>(bytes).ok();
        let error = body.as_ref().and_then(|v| v.get("error")?.as_str());
        if matches!(
            error,
            Some("invalid_grant" | "invalid_client" | "unauthorized_client")
        ) {
            return Self {
                code: "invalid_grant",
                retry_after: None,
            };
        }
        if status == 429
            || status >= 500
            || matches!(error, Some("temporarily_unavailable" | "server_error"))
        {
            let delay = headers
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|h| h.to_str().ok())
                .and_then(|s| {
                    s.parse::<i64>().ok().or_else(|| {
                        chrono::DateTime::parse_from_rfc2822(s)
                            .ok()
                            .map(|t| t.timestamp() - chrono::Utc::now().timestamp())
                    })
                })
                .unwrap_or_default()
                .clamp(0, 31536000);
            return Self {
                code: "temporary_error",
                retry_after: Some(delay),
            };
        }
        Self {
            code: "outcome_unknown",
            retry_after: None,
        }
    }
}

pub(crate) struct PinnedOAuthHttpClient(std::sync::Mutex<RefreshFailure>);

impl PinnedOAuthHttpClient {
    pub(crate) fn new() -> Self {
        Self(std::sync::Mutex::new(RefreshFailure {
            code: "network_error",
            retry_after: Some(0),
        }))
    }

    pub(crate) fn failure(&self) -> RefreshFailure {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn observe(&self, failure: RefreshFailure) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = failure;
    }

    fn effective_timeout(&self, requested: Duration) -> Duration {
        requested.min(MAX_OAUTH_TIMEOUT)
    }

    async fn client_for(&self, url: &Url, timeout: Duration) -> Result<Client> {
        let timeout = self.effective_timeout(timeout);
        pinning::pinned_client_for_url(url, timeout).await
    }

    /// POST a JSON body to `url` (used for dynamic client registration, whose
    /// rmcp request constructor is private).
    pub(crate) async fn post_json(&self, url: &str, body: &[u8]) -> Result<(u16, Vec<u8>)> {
        let url =
            Url::parse(url).map_err(|_| anyhow!("registration endpoint is not a valid URL"))?;
        let timeout = self.effective_timeout(MAX_OAUTH_TIMEOUT);
        tokio::time::timeout(timeout.max(Duration::from_millis(100)), async move {
            let client = self.client_for(&url, timeout).await?;
            let response = client
                .request(Method::POST, url)
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .header(reqwest::header::ACCEPT, "application/json")
                .body(body.to_vec())
                .send()
                .await
                .map_err(|_| anyhow!("registration request failed"))?;
            let status = response.status().as_u16();
            let bytes = read_bounded(response).await?;
            Ok((status, bytes))
        })
        .await
        .map_err(|_| anyhow!("registration request timed out"))?
    }
}

/// Read a response body while enforcing [`MAX_OAUTH_BODY_BYTES`].
async fn read_bounded(response: reqwest::Response) -> Result<Vec<u8>> {
    read_bounded_with(response, MAX_OAUTH_BODY_BYTES).await
}

async fn read_bounded_with(mut response: reqwest::Response, max: usize) -> Result<Vec<u8>> {
    if response
        .content_length()
        .is_some_and(|length| length > max as u64)
    {
        bail!("response body exceeds the {max} byte limit");
    }
    let mut collected: Vec<u8> = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| anyhow!("OAuth response read failed"))?
    {
        if collected.len() + chunk.len() > max {
            bail!("response body exceeds the {max} byte limit");
        }
        collected.extend_from_slice(&chunk);
    }
    Ok(collected)
}

fn boxed(message: String) -> OAuthHttpClientError {
    message.into()
}

impl OAuthHttpClient for PinnedOAuthHttpClient {
    fn execute(&self, request: OAuthHttpRequest) -> OAuthHttpClientFuture<'_> {
        Box::pin(async move {
            let timeout = self.effective_timeout(request.timeout.unwrap_or(MAX_OAUTH_TIMEOUT));
            tokio::time::timeout(timeout.max(Duration::from_millis(100)), async move {
                let inner = request.request;
                let method = Method::from_bytes(inner.method().as_str().as_bytes())
                    .map_err(|_| boxed("OAuth request method is not valid".to_string()))?;
                let url = Url::parse(&inner.uri().to_string())
                    .map_err(|_| boxed("OAuth request URL is not valid".to_string()))?;
                let client = self
                    .client_for(&url, timeout)
                    .await
                    .map_err(|error| boxed(format!("OAuth request rejected: {error}")))?;

                let mut builder = client.request(method, url);
                for (name, value) in inner.headers() {
                    builder = builder.header(name, value);
                }
                let body = inner.into_body();
                if !body.is_empty() {
                    builder = builder.body(body);
                }
                self.observe(RefreshFailure {
                    code: "outcome_unknown",
                    retry_after: None,
                });
                let response = builder.send().await.map_err(|error| {
                    if error.is_connect() {
                        self.observe(RefreshFailure {
                            code: "network_error",
                            retry_after: Some(0),
                        });
                    }
                    boxed("OAuth request failed".to_string())
                })?;
                let status = response.status().as_u16();
                let headers = response.headers().clone();
                let bytes = read_bounded(response)
                    .await
                    .map_err(|error| boxed(error.to_string()))?;

                self.observe(RefreshFailure::response(status, &headers, &bytes));
                let mut out = http::Response::builder().status(status);
                for (name, value) in headers.iter() {
                    out = out.header(name, value);
                }
                out.body(bytes)
                    .map_err(|_| boxed("OAuth response could not be built".to_string()))
            })
            .await
            .map_err(|_| boxed("OAuth request timed out".to_string()))?
        })
    }
}
