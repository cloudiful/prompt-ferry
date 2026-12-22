use reqwest::StatusCode;
use serde_json::Value;

use super::diagnostic::Diagnostic;

const SEARCH_URL: &str = "https://api.deepseek.com/v1/tools/search";
const MAX_RESPONSE_BYTES: usize = 1024 * 1024;

pub(crate) struct DeepSeekRequest<'a> {
    pub body: &'a Value,
    pub secret: &'a str,
}

pub(super) struct DeepSeekResponse {
    pub status: StatusCode,
    pub payload: Value,
}

pub(super) struct HttpTransport {
    client: reqwest::Client,
}

impl HttpTransport {
    pub(super) fn new(client: reqwest::Client) -> Self {
        Self { client }
    }

    pub(super) async fn send(
        &self,
        request: DeepSeekRequest<'_>,
    ) -> anyhow::Result<DeepSeekResponse> {
        let response = self
            .client
            .post(SEARCH_URL)
            .bearer_auth(request.secret)
            .json(request.body)
            .send()
            .await
            .map_err(|_error| Diagnostic::TransportFailed { status: None }.into_error())?;
        let status = response.status();
        if !status.is_success() {
            return Ok(DeepSeekResponse {
                status,
                payload: Value::Null,
            });
        }
        let bytes = read_bounded(response)
            .await
            .map_err(|_| Diagnostic::TransportFailed {
                status: Some(status.as_u16()),
            })
            .map_err(|diagnostic| diagnostic.into_error())?;
        let payload = serde_json::from_slice::<Value>(&bytes).map_err(|_| {
            Diagnostic::TransportFailed {
                status: Some(status.as_u16()),
            }
            .into_error()
        })?;
        Ok(DeepSeekResponse { status, payload })
    }
}

async fn read_bounded(mut response: reqwest::Response) -> Result<Vec<u8>, Diagnostic> {
    if response
        .content_length()
        .is_some_and(|length| length > MAX_RESPONSE_BYTES as u64)
    {
        return Err(Diagnostic::TransportFailed { status: None });
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| Diagnostic::TransportFailed { status: None })?
    {
        if bytes.len().saturating_add(chunk.len()) > MAX_RESPONSE_BYTES {
            return Err(Diagnostic::TransportFailed { status: None });
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
