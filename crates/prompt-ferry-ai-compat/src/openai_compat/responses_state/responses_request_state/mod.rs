use super::*;

mod tests;
mod translate;
mod validate;

#[derive(Debug, Clone)]
pub(crate) struct NormalizedResponsesRequest {
    object: Map<String, Value>,
    pub(crate) instructions: Option<String>,
    pub(crate) items: Vec<Value>,
}

fn parse_raw_responses_request_body(body: &[u8]) -> Result<Value, CompatError> {
    let value = serde_json::from_slice::<Value>(body).map_err(|_| {
        CompatError::new(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "request body must be valid JSON",
        )
    })?;
    let object = value.as_object().ok_or_else(|| {
        CompatError::new(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "responses request must be a JSON object",
        )
    })?;
    match object.get("input") {
        Some(Value::Array(items)) => validate::validate_raw_responses_passthrough(items)?,
        _ => validate::validate_raw_responses_passthrough(&input_items_from_object(object)?)?,
    }
    Ok(value)
}

#[cfg(test)]
fn raw_responses_input_items_from_body(body: &[u8]) -> Result<Vec<Value>, CompatError> {
    let value = parse_raw_responses_request_body(body)?;
    input_items_from_object(value.as_object().unwrap())
}

pub fn validate_raw_responses_request_body(body: &[u8]) -> Result<(), CompatError> {
    parse_raw_responses_request_body(body).map(drop)
}

pub fn validate_raw_compact_request_body(body: &[u8]) -> Result<(), CompatError> {
    validate::parse_raw_compact_request_body(body).map(drop)
}

pub fn normalize_native_responses_request(
    body: &[u8],
    compact: bool,
) -> Result<Vec<u8>, CompatError> {
    normalize_native_responses_request_with_reasoning_filter(body, compact, false)
}

fn is_nonportable_reasoning(item: &Value, references: &HashSet<String>) -> bool {
    if item["type"] != "reasoning" {
        return false;
    }
    let Some(id) = item["id"].as_str() else {
        return false;
    };
    id.strip_prefix("rs_").is_some_and(|suffix| {
        suffix.len() == 32
            && suffix
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    }) && !references.contains(id)
        && (item["encrypted_content"].is_null() || item["encrypted_content"] == "")
        && (item["content"].is_null()
            || item["content"] == ""
            || item["content"].as_array().is_some_and(Vec::is_empty))
}

pub fn normalize_native_responses_request_with_reasoning_filter(
    body: &[u8],
    compact: bool,
    filter_reasoning: bool,
) -> Result<Vec<u8>, CompatError> {
    let mut value = if compact {
        validate::parse_raw_compact_request_body(body)?
    } else {
        parse_raw_responses_request_body(body)?
    };
    let items = match value.get_mut("input") {
        Some(Value::Array(items)) => items.as_mut_slice(),
        Some(item @ Value::Object(_)) => std::slice::from_mut(item),
        _ => return Ok(body.to_vec()),
    };
    let references: HashSet<_> = items
        .iter()
        .filter(|item| {
            item["type"] == "item_reference"
                || item
                    .as_object()
                    .is_some_and(|obj| obj.len() == 1 && obj.contains_key("id"))
        })
        .filter_map(|item| item["id"].as_str().map(str::to_owned))
        .collect();
    let mut changed = false;
    for item in items {
        if item["type"] == "function_call"
            && let Some(id) = item["id"].as_str()
            && !id.starts_with("fc_")
            && !references.contains(id)
            && ["call_id", "name", "arguments"]
                .iter()
                .all(|key| item[*key].as_str().is_some_and(|s| !s.trim().is_empty()))
            && let Some(object) = item.as_object_mut()
        {
            object.remove("id");
            changed = true;
        }
    }
    if filter_reasoning
        && !compact
        && value["store"] == false
        && value.get("previous_response_id").is_none()
        && value.get("conversation").is_none()
        && let Some(Value::Array(items)) = value.get_mut("input")
    {
        let original_len = items.len();
        items.retain(|item| !is_nonportable_reasoning(item, &references));
        changed |= !items.is_empty() && items.len() != original_len;
    }
    if changed {
        return Ok(serde_json::to_vec(&value).unwrap_or_else(|_| body.to_vec()));
    }
    Ok(body.to_vec())
}

impl NormalizedResponsesRequest {
    pub(crate) fn from_body(body: &[u8]) -> Result<Self, CompatError> {
        let value = serde_json::from_slice::<Value>(body).map_err(|_| {
            CompatError::new(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "request body must be valid JSON",
            )
        })?;
        let object = value.as_object().cloned().ok_or_else(|| {
            CompatError::new(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "responses request must be a JSON object",
            )
        })?;
        let mut items = input_items_from_object(&object)?;
        let instructions = normalize_instruction_messages(
            object
                .get("instructions")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string),
            &mut items,
        )?;

        Ok(Self {
            object,
            instructions,
            items,
        })
    }

    pub(crate) fn validate_for_chat_compat(
        &self,
        prior_call_ids: &HashSet<String>,
        has_replay_context: bool,
    ) -> Result<(), CompatError> {
        validate::validate_for_chat_compat(&self.items, prior_call_ids, has_replay_context)
    }

    pub(crate) fn to_chat_request_with_prefix(
        &self,
        prefix_messages: &[Value],
    ) -> Result<Vec<u8>, CompatError> {
        translate::to_chat_request_with_prefix(self, prefix_messages)
    }

    #[cfg(test)]
    pub(crate) fn to_responses_request_with_prefix(
        &self,
        prefix_items: &[Value],
        drop_item_references: bool,
        drop_conversation: bool,
    ) -> Result<Vec<u8>, CompatError> {
        translate::to_responses_request_with_prefix(
            self,
            prefix_items,
            drop_item_references,
            drop_conversation,
        )
    }

    fn chat_compat_instructions(&self) -> Result<Option<String>, CompatError> {
        translate::chat_compat_instructions(self.instructions.as_deref(), &self.items)
    }

    fn chat_compat_items(&self) -> Vec<Value> {
        translate::chat_compat_items(&self.items)
    }
}
