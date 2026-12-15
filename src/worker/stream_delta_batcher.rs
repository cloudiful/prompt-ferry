use std::time::Duration;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use tokio::time::Instant;

use crate::db::StreamDeltaBatchingSettings;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct TextDelta {
    #[serde(rename = "type")]
    event_type: String,
    item_id: String,
    output_index: u64,
    content_index: u64,
    delta: String,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    sequence_number: Option<u64>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    logprobs: Option<[(); 0]>,
}

fn present<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(PartialEq)]
struct Framing {
    prefix: String,
    ending: &'static str,
}

struct PendingEvent {
    framing: Framing,
    payload: TextDelta,
    original: Option<Vec<u8>>,
    chars: usize,
    deadline: Instant,
}

impl PendingEvent {
    fn accepts(&self, framing: &Framing, next: &TextDelta) -> bool {
        let prev = &self.payload;
        self.framing == *framing
            && prev.event_type == next.event_type
            && prev.item_id == next.item_id
            && prev.output_index == next.output_index
            && prev.content_index == next.content_index
            && prev.logprobs == next.logprobs
            && match (prev.sequence_number, next.sequence_number) {
                (None, None) => true,
                (Some(a), Some(b)) => a < b,
                _ => false,
            }
    }
}

pub struct StreamDeltaBatcher {
    settings: StreamDeltaBatchingSettings,
    pending: Option<PendingEvent>,
}

impl StreamDeltaBatcher {
    pub fn new(settings: StreamDeltaBatchingSettings) -> Self {
        Self {
            settings,
            pending: None,
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.settings.enabled
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.pending.as_ref().map(|pending| pending.deadline)
    }

    pub fn flush_due(&mut self) -> Result<Vec<Vec<u8>>> {
        if !self.is_enabled() {
            return Ok(Vec::new());
        }
        if self
            .pending
            .as_ref()
            .is_some_and(|pending| pending.deadline <= Instant::now())
        {
            return self.flush_pending();
        }
        Ok(Vec::new())
    }

    pub fn push_chunk(&mut self, chunk: Vec<u8>) -> Result<Vec<Vec<u8>>> {
        if !self.is_enabled() {
            return Ok(vec![chunk]);
        }

        let mut output = self.flush_due()?;
        let Some((framing, payload)) = parse_delta(&chunk) else {
            output.extend(self.flush_pending()?);
            output.push(chunk);
            return Ok(output);
        };
        let chars = payload.delta.chars().count();
        let boundary = (self.settings.flush_on_line_break && payload.delta.contains('\n'))
            || (self.settings.flush_on_sentence_end && ends_with_sentence_boundary(&payload.delta));
        if let Some(pending) = self.pending.as_mut()
            && pending.accepts(&framing, &payload)
        {
            pending.payload.delta.push_str(&payload.delta);
            pending.payload.sequence_number = payload.sequence_number;
            pending.chars += chars;
            pending.original = None;
        } else {
            output.extend(self.flush_pending()?);
            self.pending = Some(PendingEvent {
                framing,
                payload,
                chars,
                original: Some(chunk),
                deadline: Instant::now() + self.flush_window(),
            });
        }
        if boundary
            || self.pending.as_ref().is_some_and(|p| {
                p.chars >= self.settings.max_buffer_chars
                    || p.payload.delta.len() >= self.settings.max_buffer_bytes
            })
        {
            output.extend(self.flush_pending()?);
        }
        Ok(output)
    }

    pub fn finish(&mut self) -> Result<Vec<Vec<u8>>> {
        self.flush_pending()
    }

    fn flush_pending(&mut self) -> Result<Vec<Vec<u8>>> {
        let Some(pending) = self.pending.take() else {
            return Ok(Vec::new());
        };
        if let Some(original) = pending.original {
            return Ok(vec![original]);
        }
        let mut bytes = pending.framing.prefix.into_bytes();
        serde_json::to_writer(&mut bytes, &pending.payload)?;
        bytes.extend_from_slice(pending.framing.ending.as_bytes());
        Ok(vec![bytes])
    }

    fn flush_window(&self) -> Duration {
        Duration::from_millis(self.settings.flush_window_ms)
    }
}

fn parse_delta(chunk: &[u8]) -> Option<(Framing, TextDelta)> {
    let text = std::str::from_utf8(chunk).ok()?;
    let (newline, ending) = if text.ends_with("\r\n\r\n") {
        ("\r\n", "\r\n\r\n")
    } else {
        ("\n", "\n\n")
    };
    let record = text.strip_suffix(ending)?;
    let (name, data) = if let Some(named) = record.strip_prefix("event:") {
        let (name, data) = named.split_once(newline)?;
        (Some(name.strip_prefix(' ').unwrap_or(name)), data)
    } else {
        (None, record)
    };
    let data = data.strip_prefix("data:")?;
    let json = data.strip_prefix(' ').unwrap_or(data);
    if !json.starts_with('{') || json.contains(['\r', '\n']) {
        return None;
    }
    let payload: TextDelta = serde_json::from_str(json).ok()?;
    if !matches!(
        payload.event_type.as_str(),
        "response.output_text.delta" | "response.reasoning_text.delta"
    ) || name.is_some_and(|n| n != payload.event_type)
        || payload.item_id.is_empty()
        || payload.delta.is_empty()
    {
        return None;
    }
    Some((
        Framing {
            prefix: record.strip_suffix(json)?.to_owned(),
            ending,
        },
        payload,
    ))
}

#[cfg(test)]
use crate::openai_compat::sse_event;
#[cfg(test)]
use anyhow::Context;
#[cfg(test)]
use serde_json::Value;

#[cfg(test)]
fn parse_sse_json_event(chunk: &[u8]) -> Result<Option<Value>> {
    let text = std::str::from_utf8(chunk).context("stream chunk is not valid utf-8")?;
    let trimmed = text.trim();
    if !trimmed.starts_with("data: ") || trimmed == "data: [DONE]" {
        return Ok(None);
    }
    let payload = trimmed
        .strip_prefix("data: ")
        .context("invalid sse event prefix")?;
    Ok(Some(
        serde_json::from_str(payload).context("invalid responses sse json event")?,
    ))
}

fn ends_with_sentence_boundary(text: &str) -> bool {
    matches!(
        text.chars().next_back(),
        Some('.' | '!' | '?' | '。' | '！' | '？')
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn event_bytes(value: Value) -> Vec<u8> {
        sse_event(&value).unwrap()
    }

    #[test]
    fn disabled_passthrough_keeps_chunk() {
        let mut batcher = StreamDeltaBatcher::new(StreamDeltaBatchingSettings::default());
        let chunk = event_bytes(json!({
            "type": "response.output_text.delta",
            "item_id": "msg_1",
            "output_index": 0,
            "content_index": 0,
            "delta": "hi"
        }));
        let output = batcher.push_chunk(chunk.clone()).unwrap();
        assert_eq!(output, vec![chunk]);
    }

    #[test]
    fn batches_matching_text_delta_events_until_done() {
        let mut batcher = StreamDeltaBatcher::new(StreamDeltaBatchingSettings {
            enabled: true,
            flush_window_ms: 1_000,
            max_buffer_chars: 160,
            max_buffer_bytes: 1024,
            flush_on_line_break: true,
            flush_on_sentence_end: false,
        });
        assert!(
            batcher
                .push_chunk(event_bytes(json!({
                    "type": "response.output_text.delta",
                    "item_id": "msg_1",
                    "output_index": 0,
                    "content_index": 0,
                    "delta": "hel",
                    "sequence_number": 3
                })))
                .unwrap()
                .is_empty()
        );
        let output = batcher
            .push_chunk(event_bytes(json!({
                "type": "response.output_text.delta",
                "item_id": "msg_1",
                "output_index": 0,
                "content_index": 0,
                "delta": "lo",
                "sequence_number": 4
            })))
            .unwrap();
        assert!(output.is_empty());
        let output = batcher
            .push_chunk(event_bytes(json!({
                "type": "response.output_text.done",
                "item_id": "msg_1",
                "output_index": 0,
                "content_index": 0,
                "text": "hello",
                "sequence_number": 5
            })))
            .unwrap();
        assert_eq!(output.len(), 2);
        let merged = parse_sse_json_event(&output[0]).unwrap().unwrap();
        assert_eq!(merged["delta"].as_str(), Some("hello"));
        // Sequence number must follow the most recent merged input so downstream
        // consumers keep a strictly monotonic numbering when chunks are batched.
        assert_eq!(merged["sequence_number"].as_i64(), Some(4));
    }

    #[test]
    fn keeps_sequence_number_when_key_changes_and_continues_monotonic() {
        // A three-shot merge of the same key followed by a key change should
        // leave the merged event carrying the last input's sequence number;
        // the new key should then track its own latest sequence number.
        let mut batcher = StreamDeltaBatcher::new(StreamDeltaBatchingSettings {
            enabled: true,
            flush_window_ms: 1_000,
            max_buffer_chars: 160,
            max_buffer_bytes: 1024,
            flush_on_line_break: true,
            flush_on_sentence_end: false,
        });
        assert!(
            batcher
                .push_chunk(event_bytes(json!({
                    "type": "response.output_text.delta",
                    "item_id": "msg_1",
                    "output_index": 0,
                    "content_index": 0,
                    "delta": "a",
                    "sequence_number": 10
                })))
                .unwrap()
                .is_empty()
        );
        let output = batcher
            .push_chunk(event_bytes(json!({
                "type": "response.output_text.delta",
                "item_id": "msg_1",
                "output_index": 0,
                "content_index": 0,
                "delta": "b",
                "sequence_number": 11
            })))
            .unwrap();
        assert!(output.is_empty());
        let output = batcher
            .push_chunk(event_bytes(json!({
                "type": "response.output_text.delta",
                "item_id": "msg_1",
                "output_index": 0,
                "content_index": 0,
                "delta": "c",
                "sequence_number": 12
            })))
            .unwrap();
        assert!(output.is_empty());
        // Key change flushes the three-shot merged payload carrying seq 12.
        let output = batcher
            .push_chunk(event_bytes(json!({
                "type": "response.output_text.delta",
                "item_id": "msg_2",
                "output_index": 0,
                "content_index": 0,
                "delta": "x",
                "sequence_number": 13
            })))
            .unwrap();
        assert_eq!(output.len(), 1);
        let merged = parse_sse_json_event(&output[0]).unwrap().unwrap();
        assert_eq!(merged["delta"].as_str(), Some("abc"));
        assert_eq!(merged["sequence_number"].as_i64(), Some(12));
        // The new key pending carries its own latest sequence number.
        let output = batcher.finish().unwrap();
        assert_eq!(output.len(), 1);
        let flushed = parse_sse_json_event(&output[0]).unwrap().unwrap();
        assert_eq!(flushed["item_id"].as_str(), Some("msg_2"));
        assert_eq!(flushed["delta"].as_str(), Some("x"));
        assert_eq!(flushed["sequence_number"].as_i64(), Some(13));
    }

    #[test]
    fn flushes_on_line_break() {
        let mut batcher = StreamDeltaBatcher::new(StreamDeltaBatchingSettings {
            enabled: true,
            flush_window_ms: 1_000,
            max_buffer_chars: 160,
            max_buffer_bytes: 1024,
            flush_on_line_break: true,
            flush_on_sentence_end: false,
        });
        let output = batcher
            .push_chunk(event_bytes(json!({
                "type": "response.output_text.delta",
                "item_id": "msg_1",
                "output_index": 0,
                "content_index": 0,
                "delta": "hello\n",
                "sequence_number": 3
            })))
            .unwrap();
        assert_eq!(output.len(), 1);
    }

    #[test]
    fn flushes_when_key_changes() {
        let mut batcher = StreamDeltaBatcher::new(StreamDeltaBatchingSettings {
            enabled: true,
            flush_window_ms: 1_000,
            max_buffer_chars: 160,
            max_buffer_bytes: 1024,
            flush_on_line_break: true,
            flush_on_sentence_end: false,
        });
        assert!(
            batcher
                .push_chunk(event_bytes(json!({
                    "type": "response.output_text.delta",
                    "item_id": "msg_1",
                    "output_index": 0,
                    "content_index": 0,
                    "delta": "hello",
                })))
                .unwrap()
                .is_empty()
        );
        let output = batcher
            .push_chunk(event_bytes(json!({
                "type": "response.output_text.delta",
                "item_id": "msg_2",
                "output_index": 0,
                "content_index": 0,
                "delta": "world",
            })))
            .unwrap();
        assert_eq!(output.len(), 1);
        let flushed = parse_sse_json_event(&output[0]).unwrap().unwrap();
        assert_eq!(flushed["item_id"].as_str(), Some("msg_1"));
        assert_eq!(flushed["delta"].as_str(), Some("hello"));
    }

    #[test]
    fn flushes_on_sentence_boundary_when_enabled() {
        let mut batcher = StreamDeltaBatcher::new(StreamDeltaBatchingSettings {
            enabled: true,
            flush_window_ms: 1_000,
            max_buffer_chars: 160,
            max_buffer_bytes: 1024,
            flush_on_line_break: false,
            flush_on_sentence_end: true,
        });
        let output = batcher
            .push_chunk(event_bytes(json!({
                "type": "response.output_text.delta",
                "item_id": "msg_1",
                "output_index": 0,
                "content_index": 0,
                "delta": "done.",
            })))
            .unwrap();
        assert_eq!(output.len(), 1);
        let flushed = parse_sse_json_event(&output[0]).unwrap().unwrap();
        assert_eq!(flushed["delta"].as_str(), Some("done."));
    }

    #[test]
    fn flushes_before_non_mergeable_event() {
        let mut batcher = StreamDeltaBatcher::new(StreamDeltaBatchingSettings {
            enabled: true,
            flush_window_ms: 1_000,
            max_buffer_chars: 160,
            max_buffer_bytes: 1024,
            flush_on_line_break: true,
            flush_on_sentence_end: false,
        });
        assert!(
            batcher
                .push_chunk(event_bytes(json!({
                    "type": "response.output_text.delta",
                    "item_id": "msg_1",
                    "output_index": 0,
                    "content_index": 0,
                    "delta": "hello",
                })))
                .unwrap()
                .is_empty()
        );
        let output = batcher
            .push_chunk(event_bytes(json!({
                "type": "response.output_item.done",
                "output_index": 0,
                "item": {"id": "msg_1", "type": "message"}
            })))
            .unwrap();
        assert_eq!(output.len(), 2);
        let flushed = parse_sse_json_event(&output[0]).unwrap().unwrap();
        let passthrough = parse_sse_json_event(&output[1]).unwrap().unwrap();
        assert_eq!(flushed["delta"].as_str(), Some("hello"));
        assert_eq!(
            passthrough["type"].as_str(),
            Some("response.output_item.done")
        );
    }
}
