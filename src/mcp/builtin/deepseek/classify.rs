use reqwest::StatusCode;
use serde_json::Value;

use super::transport::DeepSeekResponse;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    Success,
    RateLimited,
    Failed { status: u16 },
    Malformed,
}

pub(super) fn classify(response: &DeepSeekResponse) -> Outcome {
    if response.status == StatusCode::TOO_MANY_REQUESTS {
        return Outcome::RateLimited;
    }
    if !response.status.is_success() {
        return Outcome::Failed {
            status: response.status.as_u16(),
        };
    }
    if response.payload.get("results").is_some_and(Value::is_array) {
        Outcome::Success
    } else {
        Outcome::Malformed
    }
}
