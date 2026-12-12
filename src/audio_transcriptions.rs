use reqwest::StatusCode;

use crate::openai_compat::CompatError;

pub const PATH: &str = "/v1/audio/transcriptions";
pub const FILE_LIMIT_BYTES: usize = 25 * 1024 * 1024;
pub const BODY_LIMIT_BYTES: usize = 26 * 1024 * 1024;

const HEADER_BLOCK_LIMIT_BYTES: usize = 32 * 1024;
const METADATA_LIMIT_BYTES: usize = 1024 * 1024;
const BOUNDARY_LIMIT_BYTES: usize = 70;

pub fn is_path(path: &str) -> bool {
    path == PATH
}

pub fn worker_body_limit(path: &str) -> usize {
    if is_path(path) {
        BODY_LIMIT_BYTES
    } else {
        crate::bridge_wire::PUBLIC_API_BODY_LIMIT_BYTES
    }
}

pub struct ParsedTranscription<'a> {
    pub boundary: std::borrow::Cow<'a, str>,
    pub model: &'a str,
    pub file: &'a [u8],
    pub model_range: (usize, usize),
    pub text_fragments: Vec<&'a str>,
    pub metadata_bytes: usize,
}

fn content_type(headers: &[(String, String)]) -> Option<&str> {
    headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        .map(|(_, value)| value.as_str())
}

fn boundary_from_headers<'a>(
    headers: &'a [(String, String)],
) -> Result<std::borrow::Cow<'a, str>, CompatError> {
    let content_type = content_type(headers)
        .ok_or_else(|| invalid("a multipart/form-data Content-Type header is required"))?;
    let (media_type, parameters) = match content_type.split_once(';') {
        Some((media_type, parameters)) => (media_type.trim(), parameters),
        None => (content_type.trim(), ""),
    };
    if !media_type.eq_ignore_ascii_case("multipart/form-data") {
        return Err(invalid(
            "Content-Type must be multipart/form-data for this endpoint",
        ));
    }
    let mut boundary = None;
    for parameter in split_parameters(parameters)? {
        let Some((name, value)) = parameter.split_once('=') else {
            continue;
        };
        if !name.trim().eq_ignore_ascii_case("boundary") {
            continue;
        }
        let value =
            unquote_cow(value.trim()).ok_or_else(|| invalid("invalid multipart boundary"))?;
        if boundary.replace(value).is_some() {
            return Err(invalid("duplicate multipart boundary parameter"));
        }
    }
    let boundary = boundary.ok_or_else(|| {
        invalid("multipart/form-data Content-Type must declare exactly one boundary")
    })?;
    if !valid_boundary(&boundary) {
        return Err(invalid("invalid multipart boundary"));
    }
    Ok(boundary)
}

fn is_bcharsnospace(byte: u8) -> bool {
    matches!(
        byte,
        b'0'..=b'9'
            | b'A'..=b'Z'
            | b'a'..=b'z'
            | b'\''
            | b'('
            | b')'
            | b'+'
            | b'_'
            | b','
            | b'-'
            | b'.'
            | b'/'
            | b':'
            | b'='
            | b'?'
    )
}

fn valid_boundary(boundary: &str) -> bool {
    let bytes = boundary.as_bytes();
    if bytes.is_empty() || bytes.len() > BOUNDARY_LIMIT_BYTES {
        return false;
    }
    let last = bytes.len() - 1;
    if !bytes[..last]
        .iter()
        .copied()
        .all(|byte| byte == b' ' || is_bcharsnospace(byte))
    {
        return false;
    }
    is_bcharsnospace(bytes[last])
}

fn split_parameters(input: &str) -> Result<Vec<&str>, CompatError> {
    let mut parameters = Vec::new();
    let bytes = input.as_bytes();
    let mut start = 0usize;
    let mut quoted = false;
    let mut escaped = false;
    for (index, byte) in bytes.iter().copied().enumerate() {
        if quoted {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                quoted = false;
            }
            continue;
        }
        match byte {
            b'"' => quoted = true,
            b';' => {
                parameters.push(input[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    if quoted || escaped {
        return Err(invalid("malformed quoted parameter"));
    }
    parameters.push(input[start..].trim());
    Ok(parameters)
}

fn unquote(value: &str) -> Option<String> {
    unquote_cow(value).map(std::borrow::Cow::into_owned)
}

fn unquote_cow(value: &str) -> Option<std::borrow::Cow<'_, str>> {
    if !value.starts_with('"') {
        if value.contains('"') {
            return None;
        }
        return Some(std::borrow::Cow::Borrowed(value));
    }
    if !value.ends_with('"') || value.len() < 2 {
        return None;
    }
    let inner = &value[1..value.len() - 1];
    let mut output = String::with_capacity(inner.len());
    let mut escaped = false;
    for character in inner.chars() {
        if escaped {
            output.push(character);
            escaped = false;
        } else if character == '\\' {
            escaped = true;
        } else if character == '"' {
            return None;
        } else {
            output.push(character);
        }
    }
    if escaped {
        return None;
    }
    Some(std::borrow::Cow::Owned(output))
}

pub fn parse<'a>(
    headers: &'a [(String, String)],
    body: &'a [u8],
) -> Result<ParsedTranscription<'a>, CompatError> {
    let boundary = boundary_from_headers(headers)?;
    if body.len() > BODY_LIMIT_BYTES {
        return Err(too_large("multipart body exceeds the transcription limit"));
    }
    let first_delimiter = format!("--{boundary}");
    let delimiter = format!("\r\n--{boundary}");
    if !body.starts_with(first_delimiter.as_bytes()) {
        return Err(invalid(
            "multipart body must start with the declared boundary",
        ));
    }

    let mut file: Option<&[u8]> = None;
    let mut model: Option<(&str, (usize, usize))> = None;
    let mut stream: Option<&str> = None;
    let mut response_format: Option<&str> = None;
    let mut prompt_seen = false;
    let mut text_fragments = Vec::new();
    let mut metadata_bytes = 0usize;
    let mut position = first_delimiter.len();

    loop {
        let (close, after_suffix) = parse_delimiter_suffix(body, position)?;
        if close {
            if !body[after_suffix..]
                .iter()
                .all(|byte| matches!(byte, b'\r' | b'\n' | b' ' | b'\t'))
            {
                return Err(invalid(
                    "unexpected bytes after the closing multipart boundary",
                ));
            }
            break;
        }
        let header_start = after_suffix;
        let header_end = find_double_crlf(body, header_start).ok_or_else(|| {
            invalid("multipart part header block is not terminated by a blank line")
        })?;
        let header_block = &body[header_start..header_end];
        if header_block.len() > HEADER_BLOCK_LIMIT_BYTES {
            return Err(too_large("multipart part header block is too large"));
        }
        metadata_bytes = metadata_bytes.saturating_add(header_block.len());
        let name = part_name(header_block)?;
        let value_start = header_end + 4;
        let (delimiter_start, _close) =
            find_next_delimiter(body, value_start, delimiter.as_bytes())?;
        let value = &body[value_start..delimiter_start];

        match name.as_deref() {
            Some("file") => {
                if file.replace(value).is_some() {
                    return Err(invalid("duplicate `file` part"));
                }
                if value.is_empty() {
                    return Err(invalid("the `file` part must not be empty"));
                }
                if value.len() > FILE_LIMIT_BYTES {
                    return Err(too_large("the `file` part exceeds the transcription limit"));
                }
            }
            Some("model") => {
                if model.is_some() {
                    return Err(invalid("duplicate `model` part"));
                }
                let text = std::str::from_utf8(value)
                    .map_err(|_| invalid("the `model` part must be valid UTF-8"))?;
                if text.trim().is_empty() {
                    return Err(invalid("the `model` part must not be empty"));
                }
                metadata_bytes = metadata_bytes.saturating_add(value.len());
                model = Some((text, (value_start, value_start + value.len())));
                text_fragments.push(text);
            }
            Some("stream") => {
                if stream.is_some() {
                    return Err(invalid("duplicate `stream` part"));
                }
                let text = std::str::from_utf8(value)
                    .map_err(|_| invalid("the `stream` part must be valid UTF-8"))?;
                metadata_bytes = metadata_bytes.saturating_add(value.len());
                stream = Some(text);
                text_fragments.push(text);
            }
            Some("response_format") => {
                if response_format.is_some() {
                    return Err(invalid("duplicate `response_format` part"));
                }
                let text = std::str::from_utf8(value)
                    .map_err(|_| invalid("the `response_format` part must be valid UTF-8"))?;
                metadata_bytes = metadata_bytes.saturating_add(value.len());
                response_format = Some(text);
                text_fragments.push(text);
            }
            Some("prompt") => {
                if prompt_seen {
                    return Err(invalid("duplicate `prompt` part"));
                }
                prompt_seen = true;
                let text = std::str::from_utf8(value)
                    .map_err(|_| invalid("the `prompt` part must be valid UTF-8"))?;
                metadata_bytes = metadata_bytes.saturating_add(value.len());
                text_fragments.push(text);
            }
            _ => {
                let text = std::str::from_utf8(value)
                    .map_err(|_| invalid("non-file multipart parts must be valid UTF-8 text"))?;
                metadata_bytes = metadata_bytes.saturating_add(value.len());
                text_fragments.push(text);
            }
        }
        if metadata_bytes > METADATA_LIMIT_BYTES {
            return Err(too_large(
                "multipart headers and non-file text metadata exceed the limit",
            ));
        }
        position = delimiter_start + delimiter.len();
    }

    let Some((model, model_range)) = model else {
        return Err(invalid("exactly one non-empty `model` part is required"));
    };
    let Some(file) = file else {
        return Err(invalid("exactly one `file` part is required"));
    };
    match stream {
        None => {}
        Some(value) if value.trim().eq_ignore_ascii_case("false") => {}
        Some(value) if value.trim().eq_ignore_ascii_case("true") => {
            return Err(CompatError::new(
                StatusCode::BAD_REQUEST,
                "unsupported_feature",
                "streaming transcription responses are not supported",
            ));
        }
        Some(_) => {
            return Err(invalid(
                "the `stream` part must be absent or the literal false",
            ));
        }
    }
    let _ = response_format;

    Ok(ParsedTranscription {
        boundary,
        model,
        file,
        model_range,
        text_fragments,
        metadata_bytes,
    })
}

pub fn rewrite_model_value(
    body: &[u8],
    parsed: &ParsedTranscription<'_>,
    model: &str,
) -> Result<Vec<u8>, CompatError> {
    if model.trim().is_empty() {
        return Err(invalid("the upstream model override must not be empty"));
    }
    if model.contains('\0')
        || model.contains('\r')
        || model.contains('\n')
        || model.contains(&format!("--{}", parsed.boundary))
    {
        return Err(invalid(
            "the upstream model override contains an unsafe multipart value",
        ));
    }
    let (start, end) = parsed.model_range;
    let removed = end.saturating_sub(start);
    let new_body_len = body
        .len()
        .checked_sub(removed)
        .and_then(|len| len.checked_add(model.len()))
        .ok_or_else(|| too_large("the rewritten transcription body exceeds the limit"))?;
    if new_body_len > BODY_LIMIT_BYTES {
        return Err(too_large(
            "the rewritten transcription body exceeds the limit",
        ));
    }
    let new_metadata_len = parsed
        .metadata_bytes
        .checked_sub(removed)
        .and_then(|len| len.checked_add(model.len()))
        .ok_or_else(|| too_large("the rewritten transcription metadata exceeds the limit"))?;
    if new_metadata_len > METADATA_LIMIT_BYTES {
        return Err(too_large(
            "the rewritten transcription metadata exceeds the limit",
        ));
    }
    let mut rewritten = Vec::with_capacity(new_body_len);
    rewritten.extend_from_slice(&body[..start]);
    rewritten.extend_from_slice(model.as_bytes());
    rewritten.extend_from_slice(&body[end..]);
    Ok(rewritten)
}

fn parse_delimiter_suffix(body: &[u8], position: usize) -> Result<(bool, usize), CompatError> {
    if body
        .get(position..)
        .is_some_and(|rest| rest.starts_with(b"--"))
    {
        let mut cursor = position + 2;
        while matches!(body.get(cursor), Some(b' ' | b'\t')) {
            cursor += 1;
        }
        if cursor == body.len() {
            return Ok((true, cursor));
        }
        if body
            .get(cursor..)
            .is_some_and(|rest| rest.starts_with(b"\r\n"))
        {
            return Ok((true, cursor + 2));
        }
        return Err(invalid("invalid closing multipart boundary"));
    }
    let mut cursor = position;
    while matches!(body.get(cursor), Some(b' ' | b'\t')) {
        cursor += 1;
    }
    if body
        .get(cursor..)
        .is_some_and(|rest| rest.starts_with(b"\r\n"))
    {
        return Ok((false, cursor + 2));
    }
    Err(invalid("invalid multipart boundary delimiter"))
}

fn find_next_delimiter(
    body: &[u8],
    from: usize,
    delimiter: &[u8],
) -> Result<(usize, bool), CompatError> {
    let mut search = from;
    while let Some(relative) = find_subslice(&body[search..], delimiter) {
        let absolute = search + relative;
        let after = absolute + delimiter.len();
        if parse_delimiter_suffix(body, after).is_ok() {
            return Ok((absolute, false));
        }
        search = absolute + 1;
    }
    Err(invalid(
        "multipart body is not terminated by a closing boundary",
    ))
}

fn find_double_crlf(body: &[u8], from: usize) -> Option<usize> {
    find_subslice(&body[from..], b"\r\n\r\n").map(|relative| from + relative)
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn part_name(header_block: &[u8]) -> Result<Option<String>, CompatError> {
    let text = std::str::from_utf8(header_block)
        .map_err(|_| invalid("multipart part headers must be valid UTF-8"))?;
    let mut disposition = None;
    let mut content_disposition_seen = false;
    for line in text.split("\r\n") {
        if line.is_empty() {
            continue;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            return Err(invalid("folded multipart part headers are not supported"));
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err(invalid("malformed multipart part header"));
        };
        if name.trim().eq_ignore_ascii_case("content-disposition") {
            if content_disposition_seen {
                return Err(invalid("duplicate Content-Disposition header"));
            }
            content_disposition_seen = true;
            disposition = Some(value.trim());
        }
    }
    let Some(disposition) = disposition else {
        return Err(invalid(
            "multipart part is missing a Content-Disposition header",
        ));
    };
    let parts = split_parameters(disposition)?;
    let kind = parts.first().copied().unwrap_or("").trim();
    if !kind.eq_ignore_ascii_case("form-data") {
        return Err(invalid(
            "multipart part Content-Disposition must be form-data",
        ));
    }
    let mut name_value = None;
    for parameter in parts.into_iter().skip(1) {
        let Some((parameter_name, parameter_value)) = parameter.split_once('=') else {
            continue;
        };
        if !parameter_name.trim().eq_ignore_ascii_case("name") {
            continue;
        }
        if name_value.is_some() {
            return Err(invalid("duplicate multipart part name parameter"));
        }
        name_value = unquote(parameter_value.trim());
        if name_value.is_none() {
            return Err(invalid("malformed multipart part name parameter"));
        }
    }
    let Some(name) = name_value else {
        return Err(invalid("multipart part is missing a name parameter"));
    };
    if name.is_empty() {
        return Err(invalid("multipart part name must not be empty"));
    }
    Ok(Some(name))
}

fn invalid(message: &str) -> CompatError {
    CompatError::new(
        StatusCode::BAD_REQUEST,
        "invalid_transcription_request",
        message,
    )
}

fn too_large(message: &str) -> CompatError {
    CompatError::new(StatusCode::PAYLOAD_TOO_LARGE, "request_too_large", message)
}
