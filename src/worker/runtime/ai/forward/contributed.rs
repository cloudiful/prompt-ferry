use super::{ResponseForwardContext, non_stream::read_response_limited};
use crate::worker::runtime::error_handling::PassthroughSseFilter;
use futures::{StreamExt, stream::FusedStream};
use serde_json::Value;
use std::io;

pub(super) async fn filter_response(
    response: reqwest::Response,
    is_sse: bool,
    context: &ResponseForwardContext<'_>,
) -> anyhow::Result<Option<(reqwest::Response, &'static str)>> {
    let limit = context.services.response_limits.max_upstream_response_bytes;
    let status = response.status();
    let (body, content_type) = if is_sse {
        (stream_body(response, limit), "text/event-stream")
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
    if !success(&value, false) {
        return None;
    }
    if format == Some("text") {
        return Some((
            value["text"].as_str()?.as_bytes().to_vec(),
            "text/plain; charset=utf-8",
        ));
    }
    Some((serde_json::to_vec(&value).ok()?, "application/json"))
}

fn stream_body(response: reqwest::Response, mut remaining: usize) -> reqwest::Body {
    reqwest::Body::wrap_stream(async_stream::stream! {
        let mut upstream = response.bytes_stream().fuse();
        let mut filter = PassthroughSseFilter::new();
        loop {
            let events = match upstream.next().await {
                Some(Ok(chunk)) if chunk.len() <= remaining => {
                    remaining -= chunk.len();
                    filter.push_chunk(&chunk)
                }
                Some(_) => {
                    yield Err(io::Error::other("upstream stream failed"));
                    break;
                }
                None => filter.finish(),
            }.unwrap_or_else(|never| match never {});
            for event in events {
                match safe_event(&event) {
                    Ok(Some(bytes)) => yield Ok(bytes),
                    Ok(None) => (),
                    Err(()) => {
                        yield Err(io::Error::other("upstream stream failed"));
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

fn safe_event(event: &[u8]) -> Result<Option<Vec<u8>>, ()> {
    let text = std::str::from_utf8(event)
        .map_err(|_| ())?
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
        return Err(());
    }
    if data.is_empty() {
        return Ok(None);
    }
    let payload = data.join("\n");
    if payload.trim() == "[DONE]" {
        return Ok(Some(b"data: [DONE]\n\n".to_vec()));
    }
    let value: Value = serde_json::from_str(&payload).map_err(|_| ())?;
    if !success(&value, true) {
        return Err(());
    }
    let mut output = String::new();
    if let Some(name) = name.filter(|name| Some(*name) == value["type"].as_str()) {
        output.push_str(&format!("event: {name}\n"));
    }
    output.push_str(&format!("data: {value}\n\n"));
    Ok(Some(output.into_bytes()))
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

fn success(value: &Value, streaming: bool) -> bool {
    if failure(value)
        || failure(&value["response"])
        || failure(&value["message"])
        || failure(&value["item"])
        || failure(&value["delta"])
        || value["message"].is_string()
        || value["msg"].is_string()
        || [
            &value["output"],
            &value["response"]["output"],
            &value["data"],
        ]
        .into_iter()
        .filter_map(Value::as_array)
        .flatten()
        .any(failure)
    {
        return false;
    }
    if let Some(choices) = value["choices"].as_array() {
        return !choices.iter().any(|choice| {
            failure(choice) || failure(&choice["delta"]) || failure(&choice["message"])
        });
    }
    if streaming {
        return value["type"].as_str().is_some_and(|kind| {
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
        }) || value["usage"].is_object();
    }
    value["output"].is_array()
        || value["content"].is_array()
        || value["data"].is_array()
        || value["text"].is_string()
}
