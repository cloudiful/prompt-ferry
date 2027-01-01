use super::{BAD, GATEWAY, Input, LARGE, Result};
use crate::{
    audio_transcriptions::{boundary_from_headers, split_parameters, unquote},
    bridge_wire::{FILE_BODY_LIMIT, FILE_CHUNK, FILE_LIMIT},
};
use bytes::{Buf, Bytes, BytesMut};
use tokio::sync::mpsc;

async fn forward(tx: &mpsc::Sender<Bytes>, data: Bytes) -> Result<()> {
    tx.send_timeout(data, crate::bridge_wire::FILE_PROGRESS_TIMEOUT)
        .await
        .map_err(|err| match err {
            mpsc::error::SendTimeoutError::Timeout(_) => http::StatusCode::GATEWAY_TIMEOUT,
            mpsc::error::SendTimeoutError::Closed(_) => GATEWAY,
        })
}

struct Reader {
    input: Input,
    buffer: BytesMut,
    total: usize,
}

impl Reader {
    async fn more(&mut self) -> Result<()> {
        let chunk = self.input.recv().await?.ok_or(BAD)?;
        self.total += chunk.len();
        if chunk.len() > FILE_CHUNK || self.total > FILE_BODY_LIMIT {
            return Err(LARGE);
        }
        self.buffer.extend_from_slice(&chunk);
        Ok(())
    }

    async fn headers(&mut self) -> Result<(String, Option<String>, String)> {
        let mut offset = 0;
        loop {
            if let Some(pos) = self.buffer[offset..]
                .windows(4)
                .position(|w| w == b"\r\n\r\n")
            {
                let size = offset + pos;
                if size > 8192 {
                    return Err(LARGE);
                }
                let block = self.buffer.split_to(size);
                self.buffer.advance(4);
                return parse_headers(std::str::from_utf8(&block).map_err(|_| BAD)?);
            }
            if self.buffer.len() > 8195 {
                return Err(LARGE);
            }
            offset = self.buffer.len().saturating_sub(3);
            self.more().await?;
        }
    }

    async fn part(
        &mut self,
        marker: &[u8],
        file: Option<&mpsc::Sender<Bytes>>,
    ) -> Result<(Vec<u8>, bool)> {
        let mut value = Vec::new();
        let mut size = 0;
        loop {
            let found = self.buffer.windows(marker.len() + 2).position(|w| {
                w.starts_with(marker) && matches!(&w[marker.len()..], b"--" | b"\r\n")
            });
            let len = found.unwrap_or_else(|| self.buffer.len().saturating_sub(marker.len() + 1));
            if len > 0 {
                let data = self.buffer.split_to(len).freeze();
                size += len;
                if let Some(tx) = file {
                    if size > FILE_LIMIT {
                        return Err(LARGE);
                    }
                    forward(tx, data).await?;
                } else {
                    if size > 64 {
                        return Err(LARGE);
                    }
                    value.extend_from_slice(&data);
                }
            }
            if found.is_some() {
                if size == 0 {
                    return Err(BAD);
                }
                self.buffer.advance(marker.len());
                let end = self.buffer.split_to(2).as_ref() == b"--";
                return Ok((value, end));
            }
            self.more().await?;
        }
    }

    async fn finish(mut self) -> Result<()> {
        while let Some(chunk) = self.input.recv().await? {
            if self.buffer.len() + chunk.len() > 2 {
                return Err(BAD);
            }
            self.buffer.extend_from_slice(&chunk);
        }
        if !matches!(self.buffer.as_ref(), b"" | b"\r\n") {
            return Err(BAD);
        }
        self.input.end.await.map_err(|_| BAD)?;
        Ok(())
    }
}

fn parse_headers(block: &str) -> Result<(String, Option<String>, String)> {
    let mut disposition = None;
    let mut mime = None;
    for line in block.split("\r\n") {
        if line.chars().any(char::is_control) {
            return Err(BAD);
        }
        let (key, value) = line.split_once(':').ok_or(BAD)?;
        match key.to_ascii_lowercase().as_str() {
            "content-disposition" if disposition.is_none() => disposition = Some(value.trim()),
            "content-type" if mime.is_none() && value.is_ascii() => {
                let media = value.split(';').next().ok_or(BAD)?.trim();
                let (kind, subtype) = media.split_once('/').ok_or(BAD)?;
                if [kind, subtype].iter().any(|token| {
                    token.is_empty()
                        || !token
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"!#$&^_.+-".contains(&b))
                }) {
                    return Err(BAD);
                }
                mime = Some(value.trim())
            }
            _ => return Err(BAD),
        }
    }
    let mut params = split_parameters(disposition.ok_or(BAD)?)
        .map_err(|_| BAD)?
        .into_iter();
    if !params
        .next()
        .is_some_and(|s| s.eq_ignore_ascii_case("form-data"))
    {
        return Err(BAD);
    }
    let mut name = None;
    let mut filename = None;
    for param in params {
        let (key, value) = param.split_once('=').ok_or(BAD)?;
        let value = unquote(value.trim()).filter(|s| !s.is_empty()).ok_or(BAD)?;
        match key.trim().to_ascii_lowercase().as_str() {
            "name" if name.is_none() => name = Some(value),
            "filename" if filename.is_none() => {
                filename = Some(value.replace('\\', "\\\\").replace('"', "\\\""))
            }
            _ => return Err(BAD),
        }
    }
    Ok((
        name.ok_or(BAD)?,
        filename,
        mime.unwrap_or("application/octet-stream").to_owned(),
    ))
}

pub(super) async fn pump(
    input: Input,
    headers: &[(String, String)],
    boundary: &str,
    tx: mpsc::Sender<Bytes>,
) -> Result<i64> {
    if headers
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("content-type"))
        .count()
        != 1
    {
        return Err(BAD);
    }
    let source = boundary_from_headers(headers).map_err(|_| BAD)?;
    let first = format!("--{source}\r\n");
    let marker = format!("\r\n--{source}");
    let mut reader = Reader {
        input,
        buffer: BytesMut::new(),
        total: 0,
    };
    while reader.buffer.len() < first.len() {
        reader.more().await?;
    }
    if !reader.buffer.starts_with(first.as_bytes()) {
        return Err(BAD);
    }
    reader.buffer.advance(first.len());
    let (mut file, mut purpose, mut anchor, mut seconds) = (false, false, false, None);
    loop {
        let (name, filename, mime) = reader.headers().await?;
        let media = name == "file";
        if media {
            if file {
                return Err(BAD);
            }
            file = true;
            let filename = filename.ok_or(BAD)?;
            let head = format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: {mime}\r\n\r\n"
            );
            forward(&tx, Bytes::from(head)).await?;
        } else if filename.is_some() {
            return Err(BAD);
        }
        let (value, end) = reader.part(marker.as_bytes(), media.then_some(&tx)).await?;
        match name.as_str() {
            "file" => {}
            "purpose" if !purpose && value == b"user_data" => purpose = true,
            "expires_after[anchor]" if !anchor && value == b"created_at" => anchor = true,
            "expires_after[seconds]"
                if seconds.is_none() && value.iter().all(u8::is_ascii_digit) =>
            {
                let ttl = std::str::from_utf8(&value)
                    .ok()
                    .and_then(|v| v.parse::<i64>().ok())
                    .filter(|v| (3600..=2592000).contains(v))
                    .ok_or(BAD)?;
                seconds = Some(ttl);
            }
            _ => return Err(BAD),
        }
        if end {
            break;
        }
    }
    if !file || !purpose {
        return Err(BAD);
    }
    reader.finish().await?;
    let ttl = seconds.unwrap_or(86400);
    let field = |name: &str, value: &str| {
        format!(
            "\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}"
        )
    };
    let tail = [
        field("purpose", "user_data"),
        field("expires_after[anchor]", "created_at"),
        field("expires_after[seconds]", &ttl.to_string()),
        format!("\r\n--{boundary}--\r\n"),
    ]
    .concat();
    forward(&tx, Bytes::from(tail)).await?;
    Ok(ttl)
}
