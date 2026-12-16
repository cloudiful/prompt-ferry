use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

use crate::usage::TokenUsage;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum Rates {
    PerHour {
        per_hour: i64,
    },
    PerCall {
        per_call: i64,
    },
    Tokens {
        input: i64,
        output: i64,
        cache_read: Option<i64>,
        cache_write: Option<i64>,
    },
}

#[derive(Debug, Serialize)]
pub struct Meters {
    pub ordinary_input: i64,
    pub output: i64,
    pub cache_read: i64,
    pub cache_write: i64,
}

#[derive(Debug, Serialize)]
pub struct Charge {
    pub amount: i64,
    pub meters: Option<Meters>,
}

fn parse_decimal(text: &str, digits: usize) -> Result<i64> {
    let (whole, fraction) = match text.split_once('.') {
        Some((whole, fraction)) => {
            ensure!(!fraction.is_empty(), "missing fractional digits");
            (whole, fraction)
        }
        None => (text, ""),
    };
    ensure!(
        !whole.is_empty()
            && fraction.len() <= digits
            && whole
                .bytes()
                .chain(fraction.bytes())
                .all(|b| b.is_ascii_digit()),
        "invalid RMB precision or amount"
    );
    Ok(format!("{whole}{fraction:0<digits$}").parse()?)
}

pub fn parse_rmb(text: &str) -> Result<i64> {
    parse_decimal(text, 9)
}

pub fn parse_per_million(text: &str) -> Result<i64> {
    parse_decimal(text, 3)
}

impl Rates {
    pub(super) fn effective(self) -> Result<[i64; 4]> {
        let rates = match self {
            Self::PerHour { per_hour } => [per_hour, 0, 0, 0],
            Self::PerCall { per_call } => [per_call, 0, 0, 0],
            Self::Tokens {
                input,
                output,
                cache_read,
                cache_write,
            } => [
                input,
                output,
                cache_read.unwrap_or(input),
                cache_write.unwrap_or(input),
            ],
        };
        ensure!(rates.iter().all(|rate| *rate >= 0), "negative model price");
        Ok(rates)
    }

    pub fn is_free(self) -> Result<bool> {
        Ok(self.effective()? == [0; 4])
    }

    pub fn calculate(
        self,
        usage: &TokenUsage,
        audio: super::AudioDuration,
    ) -> Result<Option<Charge>> {
        let rates = self.effective()?;
        if let Self::PerHour { per_hour } = self {
            let super::AudioDuration::Micros(us) = audio else {
                return Ok(None);
            };
            ensure!(us > 0, "invalid duration");
            let amount = (i128::from(us) * i128::from(per_hour) + 1_800_000_000) / 3_600_000_000;
            return Ok(Some(Charge {
                amount: i64::try_from(amount)?.max(i64::from(per_hour > 0)),
                meters: None,
            }));
        }
        if matches!(self, Self::PerCall { .. }) || rates == [0; 4] {
            return Ok(Some(Charge {
                amount: rates[0],
                meters: None,
            }));
        }
        let (Some(input), Some(output)) = (usage.input_tokens, usage.output_tokens) else {
            return Ok(None);
        };
        let cache_read = usage
            .cache_read_tokens
            .or(usage.cached_tokens)
            .unwrap_or_default();
        let cache_write = usage.cache_write_tokens.unwrap_or_default();
        ensure!(
            [input, output, cache_read, cache_write]
                .iter()
                .all(|n| *n >= 0),
            "negative token count"
        );
        let ordinary_input = input
            .checked_sub(cache_read)
            .and_then(|n| n.checked_sub(cache_write))
            .filter(|n| *n >= 0)
            .ok_or_else(|| anyhow::anyhow!("cache exceeds inclusive input"))?;
        let counts = [ordinary_input, output, cache_read, cache_write];
        let amount = counts
            .into_iter()
            .zip(rates)
            .try_fold(0i128, |sum, (count, rate)| {
                sum.checked_add(i128::from(count) * i128::from(rate))
            })
            .ok_or_else(|| anyhow::anyhow!("charge overflow"))?;
        Ok(Some(Charge {
            amount: i64::try_from(amount)?,
            meters: Some(Meters {
                ordinary_input,
                output,
                cache_read,
                cache_write,
            }),
        }))
    }
}
