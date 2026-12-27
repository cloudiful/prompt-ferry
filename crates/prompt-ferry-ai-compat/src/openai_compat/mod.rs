mod request;
mod request_content;
mod request_input;
mod request_tools;
mod response;
mod response_items;
mod response_stream;
mod response_stream_state;
#[cfg(test)]
mod response_stream_tests;
#[cfg(test)]
mod response_stream_utf8_tests;
#[cfg(test)]
mod response_tests;
mod responses_reasoning_echo;
mod responses_reasoning_summary;
mod responses_state;

use http::StatusCode;

pub use request::normalize_chat_request_for_native;
pub use request::{
    chat_request_to_responses, is_streaming_request, responses_request_to_chat,
    responses_stateless_request_to_chat,
};
pub use request::{conversation_key, previous_response_id};
pub use response::{chat_response_to_responses, responses_response_to_chat};
pub use response_items::{extract_text, reasoning_details_from_text};
pub use response_stream::{
    AnthropicResponseStreamAdapter, ChatResponseStreamAdapter, ResponsesChatResponseStreamAdapter,
};
pub use response_stream_state::sse_event;
pub use responses_reasoning_echo::{restore_reasoning_echoes, strip_encrypted_content_for_compact};
pub use responses_reasoning_summary::{
    ensure_reasoning_summary, normalize_responses_reasoning_body,
};
pub(crate) use responses_state::NormalizedResponsesRequest;
pub use responses_state::{
    assistant_message_to_output_items, extract_output_items_from_responses_value,
    normalize_native_responses_request, normalize_native_responses_request_with_reasoning_filter,
    normalize_response_error, output_items_to_assistant_message, persisted_artifact,
    persisted_output_items, responses_stream_output_items, validate_raw_compact_request_body,
    validate_raw_responses_request_body,
};

#[derive(Debug, Clone)]
pub struct CompatError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
}

impl CompatError {
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }
}
#[cfg(test)]
mod stateless_fallback_tests;
