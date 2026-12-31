use crate::openai_compat::CompatError;
use http::StatusCode;
use serde_json::Value;
use std::{collections::HashSet, fmt};

pub(in crate::worker::runtime::ai) struct ReasoningRetry(
    pub(in crate::worker::runtime::ai) Vec<u8>,
);

impl fmt::Display for ReasoningRetry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("retry without rejected reasoning")
    }
}

impl fmt::Debug for ReasoningRetry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl std::error::Error for ReasoningRetry {}

pub(super) fn recovery(
    status: StatusCode,
    body: &[u8],
    contributed: bool,
    prepared: Option<&[u8]>,
) -> Result<Option<CompatError>, ReasoningRetry> {
    if status != StatusCode::BAD_REQUEST {
        return Ok(None);
    }
    let Some(rejection) = classify(body) else {
        return Ok(None);
    };
    if let Some(retry) = prepared.and_then(|input| rejection.retry(input)) {
        return Err(retry);
    }
    if !contributed
        && crate::upstream_error::map_upstream_invalid_request(&String::from_utf8_lossy(body))
            .is_some()
    {
        return Ok(None);
    }
    Ok(Some(rejection.client_error()))
}

enum Rejection {
    Reasoning(Value),
    Context,
    ToolHistory,
}

fn classify(body: &[u8]) -> Option<Rejection> {
    let mut envelope: Value = serde_json::from_slice(body).ok()?;
    let error = envelope.get_mut("error")?.take();
    let code = error["code"].as_str();
    let message = error["message"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if code == Some("context_length_exceeded") {
        return Some(Rejection::Context);
    }
    if matches!(
        code,
        Some("invalid_tool_history" | "invalid_tool_call_id" | "tool_call_not_found")
    ) || message.contains("no tool output found for function call")
        || message.contains("no tool call found for function call output")
        || message.contains("no function call found for function call output")
        || message.contains("tool_calls' must be followed by tool messages")
    {
        return Some(Rejection::ToolHistory);
    }
    if message.contains("compaction") || message.contains(super::THINKING_ECHO_FINGERPRINT) {
        return None;
    }
    let subject = message
        .trim_start()
        .strip_prefix("the ")
        .unwrap_or(message.trim_start());
    let subject = subject.trim_end().trim_end_matches('.');
    let unverifiable = verification_target(subject).is_some();
    let missing = missing_item(subject).is_some();
    let generic = error["code"].is_null()
        || matches!(
            code,
            Some("invalid_request_error" | "invalid_request" | "invalid_value")
        );
    (code == Some("invalid_encrypted_content")
        || (generic && (unverifiable || missing))
        || (code == Some("item_not_found") && missing))
        .then_some(Rejection::Reasoning(error))
}

impl Rejection {
    fn client_error(&self) -> CompatError {
        let (code, message) = match self {
            Self::Reasoning(_) => (
                "invalid_reasoning_history",
                "The model rejected prior reasoning. Retry with the original model or start a new conversation.",
            ),
            Self::Context => (
                "context_length_exceeded",
                "The request exceeds the model context window. Compact history in the client if available or select a model with a larger context window.",
            ),
            Self::ToolHistory => (
                "invalid_tool_history",
                "Check that each tool call has a matching output with the same call ID before retrying.",
            ),
        };
        CompatError::new(StatusCode::BAD_REQUEST, code, message)
    }

    fn retry(&self, body: &[u8]) -> Option<ReasoningRetry> {
        let Self::Reasoning(error) = self else {
            return None;
        };
        let mut request: Value = serde_json::from_slice(body).ok()?;
        if request["store"] != false
            || request.get("previous_response_id").is_some()
            || request.get("conversation").is_some()
        {
            return None;
        }
        let items = request.get_mut("input")?.as_array_mut()?;
        let target = rejected_items(error, items)?;
        let references: HashSet<_> = items
            .iter()
            .filter(|item| {
                item["type"] == "item_reference"
                    || item
                        .as_object()
                        .is_some_and(|o| o.len() == 1 && o.contains_key("id"))
            })
            .filter_map(|item| item["id"].as_str().map(str::to_owned))
            .collect();
        let original = items.len();
        let mut index = 0;
        items.retain(|item| {
            let remove = target.contains(&index)
                && item["type"] == "reasoning"
                && item["encrypted_content"]
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty())
                && !item["id"]
                    .as_str()
                    .is_some_and(|id| references.contains(id))
                && (item["content"].is_null()
                    || item["content"] == ""
                    || item["content"].as_array().is_some_and(Vec::is_empty));
            index += 1;
            !remove
        });
        if items.is_empty() || items.len() == original {
            return None;
        }
        Some(ReasoningRetry(serde_json::to_vec(&request).ok()?))
    }
}

fn after_prefix<'a>(text: &'a str, prefixes: &[&str]) -> Option<&'a str> {
    prefixes.iter().find_map(|prefix| {
        let (start, rest) = text.split_at_checked(prefix.len())?;
        start.eq_ignore_ascii_case(prefix).then_some(rest)
    })
}

fn before_predicate<'a>(text: &'a str, predicates: &[&str]) -> Option<&'a str> {
    predicates.iter().find_map(|predicate| {
        let (identity, end) = text.split_at_checked(text.len().checked_sub(predicate.len())?)?;
        (end.eq_ignore_ascii_case(predicate) && (identity.is_empty() || identity.ends_with(' ')))
            .then_some(identity.trim())
    })
}

fn missing_item(subject: &str) -> Option<&str> {
    let rest = after_prefix(subject, &["reasoning item ", "referenced reasoning item "])?;
    before_predicate(
        rest,
        &[
            "was not found or has expired",
            "was not found",
            "has expired",
            "is missing",
        ],
    )
    .filter(|id| !id.contains(char::is_whitespace))
}

fn verification_target(subject: &str) -> Option<&str> {
    let rest = after_prefix(
        subject,
        &[
            "encrypted content ",
            "encrypted_content ",
            "encrypted reasoning ",
        ],
    )?;
    before_predicate(rest, &["could not be verified", "cannot be verified"])
}

fn message_target(message: &str) -> Option<Option<(&'static str, &str)>> {
    if message.is_empty() {
        return Some(None);
    }
    let message = message.strip_suffix('.').unwrap_or(message);
    if message.eq_ignore_ascii_case("invalid encrypted content")
        || message.eq_ignore_ascii_case("invalid_encrypted_content")
    {
        return Some(None);
    }
    let subject = after_prefix(message, &["the "]).unwrap_or(message);
    let (field, raw) = if let Some(id) = missing_item(subject) {
        if id.is_empty() {
            return Some(None);
        }
        ("id", id)
    } else if let Some(value) = verification_target(subject) {
        if value.is_empty() {
            return Some(None);
        }
        match after_prefix(value, &["for item ", "for "]) {
            Some(id) => ("id", id),
            None => ("encrypted_content", value),
        }
    } else {
        ("encrypted_content", message)
    };
    let mut value = raw;
    for (open, close) in [('‘', '’'), ('“', '”'), ('\'', '\''), ('"', '"'), ('`', '`')] {
        if let Some(quoted) = raw.strip_prefix(open) {
            value = quoted.strip_suffix(close)?;
            break;
        }
    }
    Some(Some((field, value)))
}

fn rejected_items(error: &Value, items: &[Value]) -> Option<std::ops::Range<usize>> {
    let mut index = match &error["param"] {
        Value::Null => None,
        Value::String(param) if matches!(param.as_str(), "input" | "encrypted_content") => None,
        Value::String(param) => {
            let (n, suffix) = param.strip_prefix("input[")?.split_once(']')?;
            if !matches!(suffix, "" | ".encrypted_content" | ".id") {
                return None;
            }
            Some(n.parse::<usize>().ok()?)
        }
        _ => return None,
    };
    let message = match &error["message"] {
        Value::Null => "",
        Value::String(text) => text.trim(),
        _ => return None,
    };
    if message.contains("...") || message.contains('…') {
        return None;
    }
    let mut targets = Vec::new();
    for field in ["item_id", "reasoning_item_id"] {
        if !error[field].is_null() {
            targets.push(("id", error[field].as_str()?));
        }
    }
    if !error["encrypted_content"].is_null() {
        targets.push(("encrypted_content", error["encrypted_content"].as_str()?));
    }
    if let Some((field, value)) = message_target(message)? {
        if let Some(n) = value
            .strip_prefix("input[")
            .and_then(|v| v.strip_suffix(']'))
        {
            let found = n.parse().ok()?;
            if index.is_some_and(|i| i != found) {
                return None;
            }
            index = Some(found);
        } else {
            targets.push((field, value));
        }
    }
    for (field, value) in targets {
        let mut matches = items
            .iter()
            .enumerate()
            .filter(|(_, item)| item[field] == value);
        let (found, _) = matches.next()?;
        if value.is_empty() || matches.next().is_some() || index.is_some_and(|i| i != found) {
            return None;
        }
        index = Some(found);
    }
    match index {
        Some(i) if i < items.len() => Some(i..i + 1),
        Some(_) => None,
        None if error
            .as_object()?
            .keys()
            .any(|field| !matches!(field.as_str(), "code" | "type" | "message" | "param")) =>
        {
            None
        }
        None if items
            .iter()
            .any(|item| item["type"] != "reasoning" && !item["encrypted_content"].is_null()) =>
        {
            None
        }
        None => Some(0..items.len()),
    }
}
