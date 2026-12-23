use futures::StreamExt;
use reqwest::StatusCode;

use super::super::{
    errors::respond_with_client_error, images::ImagesStreamCollector,
    request_support::ai_route_usage_log,
};
use super::{
    ResponseForwardContext, forwarded_response_headers, non_stream::send_json_response_with_headers,
};
use crate::{db, openai_compat::CompatError, usage::UsageCapture};

pub(super) async fn forward_images_response(
    response: reqwest::Response,
    context: ResponseForwardContext<'_>,
) -> anyhow::Result<()> {
    let route_ctx = context.route_ctx;
    let request = context.request;
    let request_ctx = context.request_ctx;
    let services = context.services;
    let status = response.status();
    let response_headers = forwarded_response_headers(response.headers());
    let mut stream = response.bytes_stream();
    let mut collector =
        ImagesStreamCollector::new(services.response_limits.max_upstream_response_bytes);
    let mut capture = UsageCapture::new(true, request_ctx.request_model.clone());
    capture.set_response_text_capture_limit(1);

    while let Some(chunk) = stream.next().await {
        let chunk = match chunk {
            Ok(chunk) => chunk,
            Err(_) => {
                return Box::pin(respond_with_client_error(
                    services,
                    request,
                    request_ctx,
                    route_ctx,
                    CompatError::new(
                        StatusCode::BAD_GATEWAY,
                        "images_upstream_stream_error",
                        "failed reading upstream image response",
                    ),
                ))
                .await;
            }
        };
        if let Err(err) = collector.push(&chunk) {
            return Box::pin(respond_with_client_error(
                services,
                request,
                request_ctx,
                route_ctx,
                err.into_compat_error(),
            ))
            .await;
        }
        let _ = capture.observe_chunk(&chunk);
    }

    let result = match collector.finish() {
        Ok(result) => result,
        Err(err) => {
            return Box::pin(respond_with_client_error(
                services,
                request,
                request_ctx,
                route_ctx,
                err.into_compat_error(),
            ))
            .await;
        }
    };
    let _ = capture.finish();
    services.observe_payment(&capture);
    Box::pin(services.payment_success()).await;

    let body = serde_json::to_vec(&serde_json::json!({
        "created": request_ctx.created_at.timestamp(),
        "data": [{"b64_json": result}],
    }))?;
    send_json_response_with_headers(
        services,
        &request.request_id,
        status.as_u16(),
        body,
        response_headers,
    )
    .await?;
    if let Some(feedback) = &context.attempt_feedback {
        feedback.completed_success();
    }
    let _ = Box::pin(
        services.record_usage_event(
            ai_route_usage_log(request_ctx, request, route_ctx)
                .with_upstream_redaction(
                    context.upstream_restore_session.is_some(),
                    context.upstream_redacted_request_json.clone(),
                    context.upstream_restore_session.clone(),
                )
                .with_state(
                    db::UsageEventKind::Request,
                    db::RequestRecordState::Completed,
                )
                .with_model(capture.model.clone())
                .with_status(
                    Some(status.as_u16() as i32),
                    Some(true),
                    Some(request_ctx.elapsed_ms()),
                    None,
                )
                .with_usage(capture.usage.clone())
                .with_response(
                    capture.response_id.clone(),
                    capture.provider_conversation_key.clone().or_else(|| {
                        request_ctx
                            .request_prompt_log
                            .request_conversation_key
                            .clone()
                    }),
                    None,
                    None,
                ),
        ),
    )
    .await;
    Ok(())
}
