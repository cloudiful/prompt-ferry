use super::{ResponseForwardContext, non_stream::read_response_limited};
use crate::worker::runtime::error_handling::PassthroughSseFilter;
use futures::{StreamExt, stream::FusedStream};
use serde_json::Value;
use std::{io, time::Instant};

pub(super) async fn filter_response(
    response: reqwest::Response,
    is_sse: bool,
    context: &ResponseForwardContext<'_>,
) -> anyhow::Result<Option<(reqwest::Response, &'static str)>> {
    let limit = context.services.response_limits.max_upstream_response_bytes;
    let status = response.status();
    let (body, content_type) = if is_sse {
        (
            stream_body(response, limit, context.request.request_id.clone()),
            "text/event-stream",
        )
    } else {
        let Ok(body) = read_response_limited(response, limit).await else {
            return Ok(None);
        };
        let request = context.request;
        let format = if crate::audio_transcriptions::is_path(&request.path) {
            let Ok(parsed) = crate::audio_transcriptions::parse(&request.headers, &request.body)
            else {
                return Ok(None);
            };
            parsed.response_format.map(|(name, _)| name)
        } else {
            None
        };
        let Some((bytes, content_type)) = buffered_output(body, format) else {
            return Ok(None);
        };
        (reqwest::Body::from(bytes), content_type)
    };
    Ok(Some((
        http::Response::builder().status(status).body(body)?.into(),
        content_type,
    )))
}

fn buffered_output(body: Vec<u8>, format: Option<&str>) -> Option<(Vec<u8>, &'static str)> {
    if let Some(kind @ ("srt" | "vtt")) = format {
        let text = std::str::from_utf8(&body)
            .ok()?
            .trim_start_matches('\u{feff}');
        let mut lines = text.lines().filter(|line| !line.trim().is_empty());
        let content_type = match (kind, lines.next()?) {
            ("vtt", "WEBVTT") => "text/vtt; charset=utf-8",
            ("srt", index) if index.parse::<u32>().is_ok() => "application/x-subrip",
            _ => return None,
        };
        let line = lines.next()?;
        let timing = if kind == "vtt" && line.parse::<u32>().is_ok() {
            lines.next()?
        } else {
            line
        };
        let (start, end) = timing.split_once(" --> ")?;
        if ![start, end].iter().all(|stamp| {
            stamp.contains(':')
                && stamp
                    .bytes()
                    .all(|c| c.is_ascii_digit() || matches!(c, b':' | b',' | b'.'))
        }) {
            return None;
        }
        return Some((body, content_type));
    }
    let value: Value = serde_json::from_slice(&body).ok()?;
    validate_output(&value, false).ok()?;
    if format == Some("text") {
        return Some((
            value["text"].as_str()?.as_bytes().to_vec(),
            "text/plain; charset=utf-8",
        ));
    }
    Some((serde_json::to_vec(&value).ok()?, "application/json"))
}

struct StreamProgress {
    request_id: String,
    last_chunk: Option<Instant>,
    last_event: Option<(&'static str, Instant)>,
}

impl StreamProgress {
    fn failed(&self, reason: &'static str) -> io::Error {
        tracing::warn!(
            request_id = %self.request_id,
            reason,
            last_chunk_age_ms = self.last_chunk.map(|at| at.elapsed().as_millis() as u64),
            last_event_type = self.last_event.map_or("none", |(kind, _)| kind),
            last_event_age_ms = self.last_event.map(|(_, at)| at.elapsed().as_millis() as u64),
            "contributed upstream SSE failed"
        );
        io::Error::other("upstream stream failed")
    }
}

fn stream_body(
    response: reqwest::Response,
    mut remaining: usize,
    request_id: String,
) -> reqwest::Body {
    reqwest::Body::wrap_stream(async_stream::stream! {
        let mut progress = StreamProgress { request_id, last_chunk: None, last_event: None };
        let mut upstream = response.bytes_stream().fuse();
        let mut filter = PassthroughSseFilter::new();
        loop {
            let events = match upstream.next().await {
                Some(Ok(chunk)) => {
                    progress.last_chunk = Some(Instant::now());
                    if chunk.len() > remaining {
                        yield Err(progress.failed("byte_limit"));
                        return;
                    }
                    remaining -= chunk.len();
                    filter.push_chunk(&chunk)
                }
                Some(Err(error)) => {
                    let reason = if error.is_timeout() { "upstream_timeout" } else { "upstream_read" };
                    yield Err(progress.failed(reason));
                    return;
                }
                None => filter.finish(),
            }.unwrap_or_else(|never| match never {});
            for event in events {
                match safe_event(&event) {
                    Ok(Some((bytes, kind))) => {
                        progress.last_event = Some((kind, Instant::now()));
                        yield Ok(bytes);
                    }
                    Ok(None) => (),
                    Err(reason) => {
                        yield Err(progress.failed(reason));
                        return;
                    }
                }
            }
            if filter.is_done() || upstream.is_terminated() {
                break;
            }
        }
    })
}

fn safe_event(event: &[u8]) -> Result<Option<(Vec<u8>, &'static str)>, &'static str> {
    let text = std::str::from_utf8(event)
        .map_err(|_| "invalid_utf8")?
        .trim_start_matches('\u{feff}');
    let mut data = Vec::new();
    let mut name = None;
    for line in text.split(['\r', '\n']) {
        if let Some(field) = line.strip_prefix("event:") {
            name = Some(field.trim());
        } else if let Some(field) = line.strip_prefix("data:") {
            data.push(field.trim_start());
        }
    }
    if name.is_some_and(failure_type) {
        return Err("upstream_failure");
    }
    if data.is_empty() {
        return Ok(None);
    }
    let payload = data.join("\n");
    if payload.trim() == "[DONE]" {
        return Ok(Some((b"data: [DONE]\n\n".to_vec(), "done")));
    }
    let value: Value = serde_json::from_str(&payload).map_err(|_| "invalid_json")?;
    validate_output(&value, true)?;
    let mut output = String::new();
    if let Some(name) = name.filter(|name| Some(*name) == value["type"].as_str()) {
        output.push_str(&format!("event: {name}\n"));
    }
    output.push_str(&format!("data: {value}\n\n"));
    let kind = match value["type"].as_str() {
        Some("response.created") => "response.created",
        Some("response.in_progress") => "response.in_progress",
        Some("response.output_item.added") => "response.output_item.added",
        Some("response.content_part.added") => "response.content_part.added",
        Some("response.output_text.delta") => "response.output_text.delta",
        Some("response.output_text.done") => "response.output_text.done",
        Some("response.output_item.done") => "response.output_item.done",
        Some("response.completed") => "response.completed",
        Some("message_start") => "message_start",
        Some("message_delta") => "message_delta",
        Some("message_stop") => "message_stop",
        Some("content_block_start") => "content_block_start",
        Some("content_block_delta") => "content_block_delta",
        Some("content_block_stop") => "content_block_stop",
        Some("ping") => "ping",
        None if value["choices"].is_array() => "choices",
        None if value["usage"].is_object() => "usage",
        _ => "unknown",
    };
    Ok(Some((output.into_bytes(), kind)))
}

fn failure_type(kind: &str) -> bool {
    kind.ends_with("error") || kind.ends_with("failed") || kind == "response.incomplete"
}

fn failure(value: &Value) -> bool {
    !value["error"].is_null()
        || !value["errors"].is_null()
        || value["success"] == false
        || value["type"].as_str().is_some_and(failure_type)
        || matches!(
            value["status"].as_str(),
            Some("failed" | "error" | "incomplete")
        )
        || value["finish_reason"] == "error"
        || value["code"]
            .as_i64()
            .is_some_and(|code| !matches!(code, 0 | 200))
        || value["code"]
            .as_str()
            .is_some_and(|code| !matches!(code, "0" | "200"))
        || value
            .pointer("/base_resp/status_code")
            .is_some_and(|code| code != 0)
}

fn validate_output(value: &Value, streaming: bool) -> Result<(), &'static str> {
    if failure(value)
        || failure(&value["response"])
        || failure(&value["message"])
        || failure(&value["item"])
        || failure(&value["delta"])
        || [
            &value["output"],
            &value["response"]["output"],
            &value["data"],
        ]
        .into_iter()
        .filter_map(Value::as_array)
        .flatten()
        .any(failure)
        || value["choices"].as_array().is_some_and(|choices| {
            choices.iter().any(|choice| {
                failure(choice) || failure(&choice["delta"]) || failure(&choice["message"])
            })
        })
    {
        return Err("upstream_failure");
    }
    if value["message"].is_string() || value["msg"].is_string() {
        return Err("unsupported_event");
    }
    if value["choices"].is_array() {
        return Ok(());
    }
    let supported = if streaming {
        value["type"].as_str().is_some_and(|kind| {
            kind.starts_with("response.")
                || matches!(
                    kind,
                    "message_start"
                        | "message_delta"
                        | "message_stop"
                        | "content_block_start"
                        | "content_block_delta"
                        | "content_block_stop"
                        | "ping"
                )
        }) || value["usage"].is_object()
    } else {
        value["output"].is_array()
            || value["content"].is_array()
            || value["data"].is_array()
            || value["text"].is_string()
    };
    supported.then_some(()).ok_or("unsupported_event")
}
