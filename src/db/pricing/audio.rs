use serde::{Deserialize, Deserializer};
use serde_json::value::RawValue;

#[derive(Default, Deserialize)]
struct AudioResponse<'a> {
    #[serde(default, borrow, deserialize_with = "present")]
    duration: Option<&'a RawValue>,
    #[serde(borrow)]
    usage: Option<&'a RawValue>,
    error: Option<serde::de::IgnoredAny>,
    #[serde(rename = "type")]
    kind: Option<String>,
    status: Option<String>,
    base_resp: Option<BaseResponse>,
}

#[derive(Deserialize)]
struct BaseResponse {
    status_code: i64,
}

#[derive(Deserialize)]
struct AudioUsage<'a> {
    #[serde(rename = "type")]
    kind: Option<String>,
    #[serde(borrow)]
    seconds: Option<&'a RawValue>,
}

fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<&'de RawValue>, D::Error> {
    <&RawValue>::deserialize(d).map(Some)
}

fn micros(value: &RawValue) -> Option<i64> {
    let text = value.get();
    let (mantissa, exponent) = match text.split_once(['e', 'E']) {
        Some((m, e)) => (m, e.parse::<i32>().ok()?),
        None => (text, 0),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    if !whole.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let places = i32::try_from(whole.len())
        .ok()?
        .checked_add(exponent)?
        .checked_add(6)?;
    if places < 0 || places > 19 + i32::try_from(mantissa.len()).ok()? {
        return None;
    }
    let mut digits = whole.bytes().chain(fraction.bytes());
    let mut n = 0i64;
    for _ in 0..places {
        n = n
            .checked_mul(10)?
            .checked_add(i64::from(digits.next().unwrap_or(b'0') - b'0'))?;
    }
    if digits.next().is_some_and(|b| b >= b'5') {
        n = n.checked_add(1)?;
    }
    (n > 0).then_some(n)
}

#[derive(Clone, Copy, Default)]
pub enum AudioDuration {
    #[default]
    Missing,
    Invalid,
    Conflict,
    Failed,
    Micros(i64),
}

impl AudioDuration {
    pub fn from_response(body: &[u8]) -> Self {
        if !body.trim_ascii_start().starts_with(b"{") {
            return Self::Invalid;
        }
        let Ok(response) = serde_json::from_slice::<AudioResponse>(body) else {
            return Self::Invalid;
        };
        if response.error.is_some()
            || response.base_resp.is_some_and(|r| r.status_code != 0)
            || matches!(
                response.kind.as_deref(),
                Some("error" | "response.failed" | "response.incomplete")
            )
            || matches!(response.status.as_deref(), Some("failed" | "incomplete"))
        {
            return Self::Failed;
        }
        let mut duration = Self::Missing;
        if let Some(raw) = response.duration {
            let Some(n) = micros(raw) else {
                return Self::Invalid;
            };
            duration = Self::Micros(n);
        }
        if let Some(raw) = response.usage {
            if !raw.get().starts_with('{') {
                return Self::Invalid;
            }
            let Ok(usage) = serde_json::from_str::<AudioUsage>(raw.get()) else {
                return Self::Invalid;
            };
            if usage.kind.as_deref() != Some("duration") {
                return duration;
            }
            let Some(n) = usage.seconds.and_then(micros) else {
                return Self::Invalid;
            };
            if matches!(duration, Self::Micros(other) if other != n) {
                return Self::Conflict;
            }
            duration = Self::Micros(n);
        }
        duration
    }
}
