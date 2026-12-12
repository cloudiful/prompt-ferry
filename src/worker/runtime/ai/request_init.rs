use anyhow::Context;
use http::Method;

use crate::{
    usage::model_from_body,
    worker_admin_types::{RequestContentLoggingMode, RequestContentLoggingResponse},
};

use super::super::{
    RequestExecutionContext, RequestPromptLog,
    context::{RequestExecutionContextParams, RuntimeServices},
    error_handling::redaction_enabled,
    prepare_request_prompt_log,
    request_assembly::BufferedBridgeRequest,
};

pub(super) struct InitializedRequest {
    pub(super) content_logging_enabled: bool,
    pub(super) raw_content_logging_enabled: bool,
    pub(super) method: Method,
    pub(super) redact_content: bool,
    pub(super) request_ctx: RequestExecutionContext,
}

fn prompt_content_logging(
    transcription: bool,
    request_content_logging: &RequestContentLoggingResponse,
) -> RequestContentLoggingResponse {
    if transcription {
        RequestContentLoggingResponse {
            mode: RequestContentLoggingMode::Off,
            raw_retention_days: request_content_logging.raw_retention_days,
        }
    } else {
        request_content_logging.clone()
    }
}

pub(super) async fn initialize_request(
    request: &BufferedBridgeRequest,
    services: &RuntimeServices,
) -> anyhow::Result<InitializedRequest> {
    let started = std::time::Instant::now();
    // Issue #277 Phase P7: the wall-clock instant is captured before prompt-log
    // preparation and flows into every request-family write of this request.
    let created_at = chrono::Utc::now();
    let request_id =
        uuid::Uuid::parse_str(&request.request_id).unwrap_or_else(|_| uuid::Uuid::new_v4());
    let transcription = crate::audio_transcriptions::is_path(&request.path);
    let request_model = if transcription {
        None
    } else {
        model_from_body(&request.body)
    };
    let (client_key_id, client_key_label, client_key_user_id) = services
        .client_key_identity(request.client_key_hash.as_deref())
        .await?;
    let user_id = client_key_user_id.or(request.user_id.filter(|id| *id > 0));
    let request_content_logging = if let Some(state) = services.admin_state() {
        state.request_content_logging.read().await.clone()
    } else {
        RequestContentLoggingResponse {
            mode: RequestContentLoggingMode::Off,
            raw_retention_days: 3,
        }
    };
    let content_logging_enabled =
        !transcription && request_content_logging.mode.captures_normalized();
    let raw_content_logging_enabled = !transcription && request_content_logging.mode.captures_raw();
    let prompt_logging_policy = prompt_content_logging(transcription, &request_content_logging);
    let redact_content = redaction_enabled(services.admin_state());
    let request_prompt_log = if let Some(state) = services.admin_state() {
        prepare_request_prompt_log(
            state,
            request,
            request.user_id.filter(|id| *id > 0),
            request_model.as_deref(),
            &prompt_logging_policy,
            redact_content,
            created_at,
        )
        .await?
    } else {
        RequestPromptLog::default()
    };
    let method = Method::from_bytes(request.method.as_bytes()).context("invalid method")?;
    Ok(InitializedRequest {
        content_logging_enabled,
        raw_content_logging_enabled,
        method,
        redact_content,
        request_ctx: RequestExecutionContext::new(RequestExecutionContextParams {
            request_id,
            started,
            request_model,
            client_key_id,
            client_key_label,
            user_id,
            owner_worker_id: services.runtime_state.worker_instance_id(),
            request_prompt_log,
        })
        .with_created_at(created_at),
    })
}
