use base64::Engine as _;
use http::StatusCode;
use serde_json::Value;

use crate::{
    config::NativeApi,
    db,
    openai_compat::CompatError,
    protocol::{BridgeMessage, ResponseError},
    stream_text::Utf8LineDecoder,
    upstream_adapter::{
        IMAGES_BRIDGE_METHOD, IMAGES_BRIDGE_PATH, IMAGES_BRIDGE_PREFIX, IMAGES_PATH,
    },
    worker::runtime::request_assembly::BufferedBridgeRequest,
};

use super::super::context::RuntimeServices;

pub(super) fn is_images_request(path: &str) -> bool {
    path == IMAGES_PATH
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ImagesBridgeRejection {
    DirectPublicPath,
    InvalidEnvelope,
    Unauthenticated,
}

impl ImagesBridgeRejection {
    fn status(self) -> StatusCode {
        match self {
            Self::DirectPublicPath | Self::InvalidEnvelope => StatusCode::BAD_REQUEST,
            Self::Unauthenticated => StatusCode::FORBIDDEN,
        }
    }

    fn code(self) -> &'static str {
        match self {
            Self::DirectPublicPath => "images_bridge_required",
            Self::InvalidEnvelope => "invalid_images_bridge_envelope",
            Self::Unauthenticated => "images_bridge_unauthorized",
        }
    }

    fn message(self) -> &'static str {
        match self {
            Self::DirectPublicPath => {
                "public image generation requests must arrive through the authenticated relay route"
            }
            Self::InvalidEnvelope => "invalid internal images bridge envelope",
            Self::Unauthenticated => {
                "image generation requires an authenticated relay client identity"
            }
        }
    }
}

pub(super) fn admit_bridge_request(
    request: &BufferedBridgeRequest,
) -> Result<Option<(String, Vec<u8>)>, ImagesBridgeRejection> {
    if request.path == IMAGES_PATH {
        return Err(ImagesBridgeRejection::DirectPublicPath);
    }
    if request.path != IMAGES_BRIDGE_PATH {
        return Ok(None);
    }
    if request.method != IMAGES_BRIDGE_METHOD {
        return Err(ImagesBridgeRejection::InvalidEnvelope);
    }
    let Some(payload) = request.body.strip_prefix(IMAGES_BRIDGE_PREFIX) else {
        return Err(ImagesBridgeRejection::InvalidEnvelope);
    };
    let authenticated_user = request.user_id.is_some_and(|user_id| user_id > 0);
    let authenticated_key = request
        .client_key_hash
        .as_deref()
        .is_some_and(|key_hash| !key_hash.trim().is_empty());
    if !authenticated_user || !authenticated_key {
        return Err(ImagesBridgeRejection::Unauthenticated);
    }
    Ok(Some((IMAGES_PATH.to_string(), payload.to_vec())))
}

pub(super) async fn respond_bridge_rejection(
    services: &RuntimeServices,
    request_id: &str,
    rejection: ImagesBridgeRejection,
) -> anyhow::Result<()> {
    services
        .out_tx
        .send(BridgeMessage::ResponseError(ResponseError {
            request_id: request_id.to_string(),
            status: rejection.status().as_u16(),
            code: rejection.code().to_string(),
            message: rejection.message().to_string(),
        }))
        .await?;
    Ok(())
}

pub(super) fn subscription_auth_required() -> CompatError {
    CompatError::new(
        StatusCode::BAD_REQUEST,
        "images_requires_chatgpt_subscription",
        "image generation requires an OpenAI ChatGPT subscription login",
    )
}

pub(super) fn ensure_subscription_route(route: &db::RouteConfig) -> Result<(), CompatError> {
    if route.provider != db::EndpointProvider::OpenAi
        || !route.has_oauth_token
        || route.native_api != NativeApi::Responses
    {
        return Err(CompatError::new(
            StatusCode::BAD_REQUEST,
            "images_requires_chatgpt_subscription",
            "POST /v1/images/generations requires an OpenAI ChatGPT subscription endpoint with the Responses protocol",
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ImagesStreamError {
    TooLarge,
    Invalid,
    MissingResult,
    MultipleResults,
    UpstreamFailed,
    UpstreamIncomplete,
    UpstreamError,
}

impl ImagesStreamError {
    pub(super) fn into_compat_error(self) -> CompatError {
        let (code, message) = match self {
            Self::TooLarge => (
                "upstream_response_too_large",
                "upstream response exceeded the configured size limit",
            ),
            Self::Invalid => (
                "invalid_images_upstream_response",
                "upstream image response was invalid",
            ),
            Self::MissingResult => (
                "images_upstream_missing_result",
                "upstream image response did not include an image result",
            ),
            Self::MultipleResults => (
                "images_upstream_multiple_results",
                "upstream image response included more than one image result",
            ),
            Self::UpstreamFailed => ("images_upstream_failed", "upstream image generation failed"),
            Self::UpstreamIncomplete => (
                "images_upstream_incomplete",
                "upstream image generation did not complete",
            ),
            Self::UpstreamError => (
                "images_upstream_error",
                "upstream image generation returned an error",
            ),
        };
        CompatError::new(StatusCode::BAD_GATEWAY, code, message)
    }
}

pub(super) struct ImagesStreamCollector {
    max_bytes: usize,
    total_bytes: usize,
    decoder: Utf8LineDecoder,
    data_buffer: String,
    result: Option<String>,
    completed: bool,
}

impl ImagesStreamCollector {
    pub(super) fn new(max_bytes: usize) -> Self {
        Self {
            max_bytes: max_bytes.max(1),
            total_bytes: 0,
            decoder: Utf8LineDecoder::default(),
            data_buffer: String::new(),
            result: None,
            completed: false,
        }
    }

    pub(super) fn push(&mut self, chunk: &[u8]) -> Result<(), ImagesStreamError> {
        self.total_bytes = self
            .total_bytes
            .checked_add(chunk.len())
            .ok_or(ImagesStreamError::TooLarge)?;
        if self.total_bytes > self.max_bytes {
            return Err(ImagesStreamError::TooLarge);
        }
        if self.completed {
            return Ok(());
        }
        let lines = self
            .decoder
            .push(chunk)
            .map_err(|_| ImagesStreamError::Invalid)?;
        for line in lines {
            self.process_line(&line)?;
            if self.completed {
                break;
            }
        }
        Ok(())
    }

    pub(super) fn finish(&mut self) -> Result<String, ImagesStreamError> {
        if !self.completed {
            if let Some(line) = self
                .decoder
                .finish()
                .map_err(|_| ImagesStreamError::Invalid)?
            {
                self.process_line(&line)?;
            }
            if !self.completed && !self.data_buffer.is_empty() {
                self.dispatch_data()?;
            }
        }
        if !self.completed {
            return Err(ImagesStreamError::UpstreamIncomplete);
        }
        self.result.take().ok_or(ImagesStreamError::MissingResult)
    }

    fn process_line(&mut self, line: &str) -> Result<(), ImagesStreamError> {
        if line.is_empty() {
            return self.dispatch_data();
        }
        let Some(payload) = line.strip_prefix("data:") else {
            return Ok(());
        };
        let payload = payload.strip_prefix(' ').unwrap_or(payload);
        if !self.data_buffer.is_empty() {
            self.data_buffer.push('\n');
        }
        self.data_buffer.push_str(payload);
        Ok(())
    }

    fn dispatch_data(&mut self) -> Result<(), ImagesStreamError> {
        if self.data_buffer.is_empty() {
            return Ok(());
        }
        let payload = std::mem::take(&mut self.data_buffer);
        let payload = payload.trim();
        if payload.is_empty() || payload == "[DONE]" {
            return Ok(());
        }
        let value: Value = serde_json::from_str(payload).map_err(|_| ImagesStreamError::Invalid)?;
        if value.get("error").is_some_and(|error| !error.is_null()) {
            return Err(ImagesStreamError::UpstreamError);
        }
        let event_type = value.get("type").and_then(Value::as_str);
        match event_type {
            Some("response.output_item.done") => {
                let item = value.get("item").ok_or(ImagesStreamError::Invalid)?;
                self.observe_item(item)
            }
            Some("response.completed") => {
                let response = value.get("response").ok_or(ImagesStreamError::Invalid)?;
                if response.get("error").is_some_and(|error| !error.is_null()) {
                    return Err(ImagesStreamError::UpstreamFailed);
                }
                match response.get("status").and_then(Value::as_str) {
                    Some("completed") | None => {}
                    Some("incomplete") => return Err(ImagesStreamError::UpstreamIncomplete),
                    Some("failed") => return Err(ImagesStreamError::UpstreamFailed),
                    Some(_) => return Err(ImagesStreamError::UpstreamFailed),
                }
                let output = response
                    .get("output")
                    .and_then(Value::as_array)
                    .ok_or(ImagesStreamError::MissingResult)?;
                let mut saw_image = false;
                for item in output {
                    if item.get("type").and_then(Value::as_str) == Some("image_generation_call") {
                        saw_image = true;
                        self.observe_item(item)?;
                    }
                }
                if !saw_image || self.result.is_none() {
                    return Err(ImagesStreamError::MissingResult);
                }
                self.completed = true;
                Ok(())
            }
            Some("response.failed") => Err(ImagesStreamError::UpstreamFailed),
            Some("response.incomplete") => Err(ImagesStreamError::UpstreamIncomplete),
            Some("error") => Err(ImagesStreamError::UpstreamError),
            _ => {
                if let Some(status) = value
                    .get("response")
                    .and_then(|response| response.get("status"))
                    .and_then(Value::as_str)
                {
                    match status {
                        "failed" => return Err(ImagesStreamError::UpstreamFailed),
                        "incomplete" => return Err(ImagesStreamError::UpstreamIncomplete),
                        _ => {}
                    }
                }
                Ok(())
            }
        }
    }

    fn observe_item(&mut self, item: &Value) -> Result<(), ImagesStreamError> {
        if item.get("type").and_then(Value::as_str) != Some("image_generation_call") {
            return Ok(());
        }
        if item.get("error").is_some_and(|error| !error.is_null()) {
            return Err(ImagesStreamError::UpstreamFailed);
        }
        if let Some(status) = item.get("status").and_then(Value::as_str) {
            match status {
                "completed" => {}
                "failed" | "cancelled" => return Err(ImagesStreamError::UpstreamFailed),
                "incomplete" => return Err(ImagesStreamError::UpstreamIncomplete),
                _ => return Err(ImagesStreamError::Invalid),
            }
        }
        let result = item
            .get("result")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|result| !result.is_empty())
            .ok_or(ImagesStreamError::MissingResult)?;
        base64::engine::general_purpose::STANDARD
            .decode(result)
            .map_err(|_| ImagesStreamError::Invalid)?;
        match self.result.as_deref() {
            Some(existing) if existing == result => Ok(()),
            Some(_) => Err(ImagesStreamError::MultipleResults),
            None => {
                self.result = Some(result.to_string());
                Ok(())
            }
        }
    }
}
