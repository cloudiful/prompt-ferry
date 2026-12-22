mod context7;
mod firecrawl;

pub use context7::{Context7Usage, Context7UsageClient};
pub use firecrawl::{FirecrawlBalanceClient, ProviderBalance, ProviderBalanceError};

const MAX_PROVIDER_USAGE_BODY_BYTES: usize = 64 * 1024;

async fn read_bounded_body(
    mut response: reqwest::Response,
) -> Result<String, ProviderBalanceError> {
    if response
        .content_length()
        .is_some_and(|length| length > MAX_PROVIDER_USAGE_BODY_BYTES as u64)
    {
        return Err(ProviderBalanceError::MalformedBody);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|err| {
        if err.is_timeout() {
            ProviderBalanceError::Timeout
        } else {
            ProviderBalanceError::MalformedBody
        }
    })? {
        if bytes.len().saturating_add(chunk.len()) > MAX_PROVIDER_USAGE_BODY_BYTES {
            return Err(ProviderBalanceError::MalformedBody);
        }
        bytes.extend_from_slice(&chunk);
    }
    String::from_utf8(bytes).map_err(|_| ProviderBalanceError::MalformedBody)
}
