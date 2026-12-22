use std::time::Duration;

use chrono::{DateTime, Utc};
use serde_json::Value;

use super::firecrawl::{
    ProviderBalanceError, build_direct_client, parse_reset_at, pooled_client_for_url,
};

pub const CONTEXT7_USAGE_URL: &str = "https://context7.com/api/v2/usage?days=1";

pub const CONTEXT7_USAGE_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq)]
pub struct Context7Usage {
    pub requests: f64,
    pub included_in_plan: Option<f64>,
    pub resets_at: Option<DateTime<Utc>>,
}

pub fn parse_context7_usage(body: &str) -> Result<Context7Usage, ProviderBalanceError> {
    let value: Value =
        serde_json::from_str(body).map_err(|_| ProviderBalanceError::MalformedBody)?;
    let member = value
        .get("member")
        .and_then(Value::as_object)
        .ok_or(ProviderBalanceError::MissingMemberRequests)?;
    let requests = member
        .get("requests")
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite() && *value >= 0.0)
        .ok_or(ProviderBalanceError::MissingMemberRequests)?;
    let included_in_plan = member
        .get("includedInPlan")
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite() && *value >= 0.0);
    let resets_at = value
        .get("usageResetsAt")
        .or_else(|| member.get("usageResetsAt"))
        .and_then(parse_reset_at);
    Ok(Context7Usage {
        requests,
        included_in_plan,
        resets_at,
    })
}

#[derive(Clone)]
pub struct Context7UsageClient {
    client: Result<reqwest::Client, String>,
}

impl Context7UsageClient {
    pub fn new() -> Self {
        Self::with_timeout(CONTEXT7_USAGE_TIMEOUT)
    }

    pub fn with_timeout(timeout: Duration) -> Self {
        Self {
            client: build_direct_client(timeout),
        }
    }

    pub fn from_client(client: reqwest::Client) -> Self {
        Self { client: Ok(client) }
    }

    pub fn from_endpoint_proxy(proxy_url: Option<&str>) -> Result<Self, String> {
        pooled_client_for_url(proxy_url, CONTEXT7_USAGE_URL).map(Self::from_client)
    }

    pub async fn fetch_usage(&self, token: &str) -> Result<Context7Usage, ProviderBalanceError> {
        let client = self
            .client
            .as_ref()
            .map_err(|_| ProviderBalanceError::Configuration)?;
        let response = client
            .get(CONTEXT7_USAGE_URL)
            .bearer_auth(token)
            .send()
            .await
            .map_err(|err| {
                if err.is_timeout() {
                    ProviderBalanceError::Timeout
                } else {
                    ProviderBalanceError::Http {
                        status: err.status().map(|status| status.as_u16()),
                    }
                }
            })?;
        let status = response.status();
        if !status.is_success() {
            return Err(ProviderBalanceError::Http {
                status: Some(status.as_u16()),
            });
        }
        let body = super::read_bounded_body(response).await?;
        parse_context7_usage(&body)
    }
}

impl Default for Context7UsageClient {
    fn default() -> Self {
        Self::new()
    }
}
