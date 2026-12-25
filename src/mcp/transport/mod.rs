mod client;
pub(crate) mod pinning;
pub(super) mod pool;
mod profile;
pub(crate) mod proxy;
mod token_selection;
mod tool_headers;

use std::{cell::RefCell, sync::LazyLock, time::Duration};

use reqwest::StatusCode;
use rmcp::transport::streamable_http_client::StreamableHttpError;
use serde_json::Value;
use tracing::warn;

use crate::db::McpServer;

use self::token_selection::{McpBearerTokenBalancer, SelectedToken};
use super::call_record::{self, McpCallTracker};

static TOKEN_BALANCER: LazyLock<McpBearerTokenBalancer> =
    LazyLock::new(McpBearerTokenBalancer::new);
tokio::task_local! {
    static CREDITS_USED_TRACKER: RefCell<Option<f64>>;
    static UPSTREAM_FAILURE_TRACKER: RefCell<Option<(i16, u16)>>;
}

/// Run `future` inside the credits-used tracking scopes. The worker reads the
/// tracked values after the MCP request completes.
///
/// The token slot is not tracked here: it belongs to the request tracker that
/// the request, the rmcp session task and the settlement share (issue #1179
/// P2), so it survives the task boundary.
pub(crate) async fn with_tracked_credits<F, T>(future: F) -> T
where
    F: std::future::Future<Output = T>,
{
    UPSTREAM_FAILURE_TRACKER
        .scope(RefCell::new(None), async {
            CREDITS_USED_TRACKER.scope(RefCell::new(None), future).await
        })
        .await
}

#[cfg(test)]
pub(crate) fn tracked_credits_used() -> Option<f64> {
    CREDITS_USED_TRACKER
        .try_with(|tracker| *tracker.borrow())
        .ok()
        .flatten()
}

/// The (one-based token slot, HTTP status) of the last retryable upstream
/// failure, when the upstream itself rejected the request. `None` when the
/// upstream call succeeded or failed for non-retryable reasons.
#[cfg(test)]
pub(crate) fn tracked_upstream_failure() -> Option<(i16, u16)> {
    UPSTREAM_FAILURE_TRACKER
        .try_with(|tracker| *tracker.borrow())
        .ok()
        .flatten()
}

fn record_credits_used(credits: f64) {
    let _ = CREDITS_USED_TRACKER.try_with(|tracker| {
        let current = tracker.borrow().unwrap_or(0.0);
        *tracker.borrow_mut() = Some(current.max(credits));
    });
}

fn record_upstream_failure(slot: Option<i16>, status: u16) {
    let Some(slot) = slot else {
        return;
    };
    let _ = UPSTREAM_FAILURE_TRACKER.try_with(|tracker| {
        *tracker.borrow_mut() = Some((slot, status));
    });
}

/// Recursively find a positive `creditsUsed` number in an upstream MCP
/// response. Firecrawl includes the real credit cost on search-style results.
/// Only the `creditsUsed` key is accepted; arbitrary numbers elsewhere in the
/// response (ids, counts, sizes) must never be treated as credit costs.
fn scan_credits_used(value: &Value) -> Option<f64> {
    match value {
        Value::Object(object) => object
            .get("creditsUsed")
            .and_then(Value::as_f64)
            .filter(|value| *value > 0.0)
            .or_else(|| {
                object
                    .values()
                    .filter_map(scan_credits_used)
                    .max_by(|left, right| left.total_cmp(right))
            }),
        Value::Array(items) => items
            .iter()
            .filter_map(scan_credits_used)
            .max_by(|left, right| left.total_cmp(right)),
        _ => None,
    }
}

pub(super) async fn call_with_storage(
    storage: Option<&super::McpRuntimeStorage>,
    server: &McpServer,
    request: Value,
    conversation_id: Option<&str>,
    forced: Option<&crate::db::McpCredential>,
) -> anyhow::Result<Value> {
    let timeout = Duration::from_millis(crate::db::MCP_TIMEOUT_MS as u64);
    // Issue #1179 P2: the tracker of this request records the credential and
    // the actual tool outcome, so the settlement knows what happened inside
    // the rmcp session task.
    let tracker = storage.map(|storage| storage.tracker().clone());
    let is_tool_call = is_tool_call_request(&request);
    let is_parallel_tool_call = is_tool_call
        && crate::db::canonical_mcp_provider_kind(server.provider_kind.as_deref())
            == Some(crate::db::MCP_PROVIDER_PARALLEL)
        && request
            .pointer("/params/name")
            .and_then(Value::as_str)
            .is_some_and(|name| {
                crate::db::mcp_provider_tool_allowlist(
                    server.provider_kind.as_deref(),
                    server.url.as_deref(),
                )
                .is_some_and(|allowlist| allowlist.contains(&name))
            });
    let call = async {
        // Basic and none transports use a single credential; bearer uses token
        // balancing with retry on 401/403/429.
        if server.effective_auth_mode() != crate::db::MCP_AUTH_MODE_BEARER {
            // Personal OAuth obtains its token per send inside the guarded
            // client; nothing is resolved or cached here.
            let selected = SelectedToken {
                value: None,
                index: None,
            };
            record_token_slot(tracker.as_ref(), &selected);
            let result =
                client::call_once(storage, server, selected, request.clone(), conversation_id)
                    .await;
            match &result {
                Ok(value) => record_tool_response(
                    tracker.as_ref(),
                    is_tool_call,
                    is_parallel_tool_call,
                    value,
                ),
                Err(error) => record_tool_failure(tracker.as_ref(), is_tool_call, error),
            }
            if let Ok(value) = &result
                && let Some(credits) = scan_credits_used(value)
            {
                record_credits_used(credits);
            }
            return result;
        }
        let tokens = server.bearer_tokens();
        let enabled_token_count = tokens.iter().filter(|token| token.enabled).count();
        let mut attempted = Vec::new();
        let mut attempts = 0usize;
        let mut forced_pending = forced.map(|credential| SelectedToken {
            value: Some(credential.secret.clone()),
            index: Some(credential.position as usize),
        });

        loop {
            let selected = match forced_pending.take() {
                Some(selected) => selected,
                None => {
                    TOKEN_BALANCER
                        .select_token(server.server_id, &tokens, &attempted, conversation_id)
                        .await
                }
            };
            record_token_slot(tracker.as_ref(), &selected);
            attempts += 1;
            let result = client::call_once(
                storage,
                server,
                selected.clone(),
                request.clone(),
                conversation_id,
            )
            .await;
            match result {
                Ok(value) => {
                    record_tool_response(
                        tracker.as_ref(),
                        is_tool_call,
                        is_parallel_tool_call,
                        &value,
                    );
                    if let Some(credits) = scan_credits_used(&value) {
                        record_credits_used(credits);
                    }
                    return Ok(value);
                }
                Err(err) => {
                    let retry_status = retryable_status(&err);
                    if let Some(status) = retry_status {
                        let slot = selected
                            .index
                            .and_then(|index| i16::try_from(index + 1).ok());
                        record_upstream_failure(slot, status.as_u16());
                    }
                    if let Some(index) = selected.index {
                        attempted.push(index);
                    }
                    if retry_status.is_some() && attempted.len() < enabled_token_count {
                        // Issue #1179 P2: an attempt that another credential
                        // may still serve is not the outcome of the call.
                        record_attempt_failure(tracker.as_ref(), is_tool_call);
                        warn!(
                            server_name = %server.name,
                            attempts,
                            status = retry_status.map(|status| status.as_u16()),
                            "retrying mcp request with next bearer token"
                        );
                        continue;
                    }
                    record_tool_failure(tracker.as_ref(), is_tool_call, &err);
                    if let Some(status) = retry_status {
                        warn!(
                            server_name = %server.name,
                            attempts,
                            status = status.as_u16(),
                            "mcp request failed after bearer token attempts"
                        );
                    }
                    return Err(err);
                }
            }
        }
    };
    profile::measure(server, &request, timeout, Box::pin(call)).await
}

pub(super) async fn connect(
    storage: Option<&super::McpRuntimeStorage>,
    server: &McpServer,
    conversation_id: Option<&str>,
) -> anyhow::Result<rmcp::service::RunningService<rmcp::RoleClient, rmcp::model::ClientConfig>> {
    if server.effective_auth_mode() != crate::db::MCP_AUTH_MODE_BEARER {
        let selected = SelectedToken {
            value: None,
            index: None,
        };
        record_token_slot(storage.map(|storage| storage.tracker()), &selected);
        return client::connect_with_selected(storage, server, selected).await;
    }
    let tokens = server.bearer_tokens();
    let selected = TOKEN_BALANCER
        .select_token(server.server_id, &tokens, &[], conversation_id)
        .await;
    record_token_slot(storage.map(|storage| storage.tracker()), &selected);
    client::connect_with_selected(storage, server, selected).await
}

pub(super) fn peer_list_or_empty<T: serde::Serialize>(
    result: Result<Vec<T>, rmcp::ServiceError>,
    result_key: &str,
) -> anyhow::Result<Value> {
    client::peer_list_or_empty(result, result_key)
}

fn retryable_status(err: &anyhow::Error) -> Option<StatusCode> {
    transport_status(err).filter(is_retryable_status)
}

/// The upstream HTTP status a transport error names, when it names one.
fn transport_status(err: &anyhow::Error) -> Option<StatusCode> {
    if let Some(shared) = err.downcast_ref::<std::sync::Arc<anyhow::Error>>() {
        return transport_status(shared);
    }
    if let Some(service_err) = err.downcast_ref::<rmcp::service::ServiceError>() {
        return match service_err {
            rmcp::service::ServiceError::TransportSend(transport_err) => transport_err
                .error
                .downcast_ref::<StreamableHttpError<reqwest::Error>>()
                .and_then(request_time_status),
            _ => None,
        };
    }
    handshake_status(err)
}

fn is_retryable_status(status: &StatusCode) -> bool {
    matches!(
        *status,
        StatusCode::TOO_MANY_REQUESTS | StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
    )
}

fn request_time_status(stream_err: &StreamableHttpError<reqwest::Error>) -> Option<StatusCode> {
    match stream_err {
        StreamableHttpError::Client(reqwest_err) => reqwest_err.status(),
        StreamableHttpError::HttpStatus(error) => StatusCode::from_u16(error.status).ok(),
        StreamableHttpError::AuthRequired(_) => Some(StatusCode::UNAUTHORIZED),
        StreamableHttpError::InsufficientScope(_) => Some(StatusCode::FORBIDDEN),
        StreamableHttpError::UnexpectedServerResponse(message) => {
            parse_status_from_message(message.as_ref())
        }
        _ => None,
    }
}

/// Auth/throttling failures during the connect/initialize handshake surface as
/// `ClientInitializeError::TransportError` (before any request is dispatched);
/// they are retryable with the next bearer token just like request-time
/// 401/403/429s. rmcp converts a 4xx answer to a `server/discover` probe into a
/// JSON-RPC error, so for that shape the message is the only place the HTTP
/// status survives.
fn handshake_status(err: &anyhow::Error) -> Option<StatusCode> {
    match err.downcast_ref::<rmcp::service::ClientInitializeError>()? {
        rmcp::service::ClientInitializeError::TransportError { error, .. } => {
            let stream_err = error
                .error
                .downcast_ref::<StreamableHttpError<reqwest::Error>>()?;
            request_time_status(stream_err)
        }
        rmcp::service::ClientInitializeError::JsonRpcError(error_data) => {
            parse_status_from_message(&error_data.message)
        }
        _ => None,
    }
}

/// The HTTP status named in a transport or discover-rejection message. rmcp
/// prefixes the transport form with `HTTP <code>:` and embeds the
/// discover-rejection form as `server/discover rejected with HTTP <code> ...`.
fn parse_status_from_message(message: &str) -> Option<StatusCode> {
    message
        .split("HTTP ")
        .skip(1)
        .filter_map(|rest| rest.split_whitespace().next())
        .find_map(|code| {
            code.trim_end_matches(':')
                .parse::<u16>()
                .ok()
                .and_then(|value| StatusCode::from_u16(value).ok())
        })
}

/// Record the one-based MCP token slot of the selected credential in the
/// request tracker.
fn record_token_slot(tracker: Option<&McpCallTracker>, selected: &SelectedToken) {
    let Some(tracker) = tracker else {
        return;
    };
    let slot = selected
        .index
        .and_then(|index| i16::try_from(index + 1).ok());
    tracker.record_token_slot(slot);
}

/// Whether the request is a tool call, the only request shape whose outcome
/// the tracker records.
fn is_tool_call_request(request: &Value) -> bool {
    request.get("method").and_then(Value::as_str) == Some("tools/call")
}

/// Record the actual outcome of a tool call.
///
/// An upstream error and a tool result that reports `isError` are failures
/// even when the transport answered with HTTP 200.
fn record_tool_response(
    tracker: Option<&McpCallTracker>,
    is_tool_call: bool,
    is_parallel_tool_call: bool,
    value: &Value,
) {
    if !is_tool_call {
        return;
    }
    let Some(tracker) = tracker else {
        return;
    };
    call_record::record_response_outcome(tracker, value);
    if is_parallel_tool_call && let Some(usage) = call_record::parse_parallel_usage(value) {
        tracker.record_provider_usage(usage);
    }
}

/// Record a tool call that never produced a result.
///
/// Only a safe HTTP status is kept: the transport error text may repeat the
/// request input and never reaches the record.
fn record_tool_failure(
    tracker: Option<&McpCallTracker>,
    is_tool_call: bool,
    error: &anyhow::Error,
) {
    if !is_tool_call {
        return;
    }
    let Some(tracker) = tracker else {
        return;
    };
    tracker.record_failure(call_failure(error));
}

/// The safe failure kind of a tool call that returned no value.
fn call_failure(error: &anyhow::Error) -> call_record::McpCallFailure {
    if let Some(shared) = error.downcast_ref::<std::sync::Arc<anyhow::Error>>() {
        return call_failure(shared);
    }
    // A JSON-RPC error keeps only its numeric code; the transport failure
    // keeps only its HTTP status.
    if let Some(rmcp::service::ServiceError::McpError(data)) =
        error.downcast_ref::<rmcp::service::ServiceError>()
    {
        return call_record::McpCallFailure::UpstreamError {
            code: Some(i64::from(data.code.0)),
        };
    }
    call_record::McpCallFailure::CallFailed {
        status: transport_status(error).map(|status| status.as_u16()),
    }
}

/// Record an attempt that failed while another credential may still serve the
/// call. It never settles the call on its own.
fn record_attempt_failure(tracker: Option<&McpCallTracker>, is_tool_call: bool) {
    if !is_tool_call {
        return;
    }
    let Some(tracker) = tracker else {
        return;
    };
    tracker.record_attempt_failure();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_slot_is_recorded_in_the_request_tracker() {
        let tracker = McpCallTracker::new();
        record_token_slot(
            Some(&tracker),
            &SelectedToken {
                value: Some("b".to_string()),
                index: Some(1),
            },
        );

        assert_eq!(tracker.snapshot().mcp_bearer_token_slot, Some(2));
    }

    #[test]
    fn retryable_status_parses_http_message_status() {
        assert_eq!(
            parse_status_from_message("HTTP 429: quota"),
            Some(StatusCode::TOO_MANY_REQUESTS)
        );
        assert_eq!(parse_status_from_message("boom"), None);
        assert_eq!(
            parse_status_from_message(
                "server/discover rejected with HTTP 429 Too Many Requests: throttled"
            ),
            Some(StatusCode::TOO_MANY_REQUESTS)
        );
    }

    #[test]
    fn scans_credits_used_from_firecrawl_envelope() {
        let value = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 7,
            "result": {
                "success": true,
                "data": { "web": [{ "url": "https://example.com", "title": "t" }] },
                "creditsUsed": 2
            }
        });
        assert_eq!(scan_credits_used(&value), Some(2.0));
    }

    #[test]
    fn scans_credits_used_nested_inside_arrays() {
        let value = serde_json::json!({ "result": { "items": [{ "creditsUsed": 5 }] } });
        assert_eq!(scan_credits_used(&value), Some(5.0));
    }

    #[test]
    fn scan_ignores_unrelated_numbers_and_zeros() {
        assert_eq!(
            scan_credits_used(&serde_json::json!({
                "id": 99,
                "result": { "count": 42, "duration_ms": 123 }
            })),
            None
        );
        assert_eq!(
            scan_credits_used(&serde_json::json!({ "creditsUsed": 0 })),
            None
        );
    }

    #[tokio::test]
    async fn tracked_credits_uses_max_of_records_in_scope() {
        let value = with_tracked_credits(async {
            record_credits_used(3.0);
            record_credits_used(1.0);
            tracked_credits_used()
        })
        .await;
        assert_eq!(value, Some(3.0));
        assert_eq!(tracked_credits_used(), None);
    }

    #[tokio::test]
    async fn tracked_upstream_failure_is_scoped_and_keeps_slot() {
        let failure = with_tracked_credits(async {
            record_upstream_failure(Some(2), 429);
            tracked_upstream_failure()
        })
        .await;
        assert_eq!(failure, Some((2, 429)));
        assert_eq!(tracked_upstream_failure(), None);
    }

    #[tokio::test]
    async fn tracked_upstream_failure_ignores_missing_slot() {
        let failure = with_tracked_credits(async {
            record_upstream_failure(None, 429);
            tracked_upstream_failure()
        })
        .await;
        assert_eq!(failure, None);
    }
}
