mod audio;
mod meter;
pub use audio::AudioDuration;

use anyhow::{Result, bail, ensure};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

pub use meter::{Charge, Meters, Rates, parse_per_million, parse_rmb};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Price {
    pub version_id: i64,
    pub model: String,
    pub actor_id: i64,
    pub created_at: DateTime<Utc>,
    pub rates: Rates,
}

struct Row {
    version_id: i64,
    model: String,
    actor_id: i64,
    created_at: DateTime<Utc>,
    mode: String,
    per_call: Option<i64>,
    per_hour: Option<i64>,
    input: Option<i64>,
    output: Option<i64>,
    cache_read: Option<i64>,
    cache_write: Option<i64>,
}

impl Row {
    fn price(self) -> Result<Price> {
        let rates = match (
            self.mode.as_str(),
            self.per_call,
            self.input,
            self.output,
            self.cache_read,
            self.cache_write,
            self.per_hour,
        ) {
            ("per_hour", None, None, None, None, None, Some(per_hour)) => {
                Rates::PerHour { per_hour }
            }
            ("per_call", Some(per_call), None, None, None, None, None) => {
                Rates::PerCall { per_call }
            }
            ("tokens", None, Some(input), Some(output), cache_read, cache_write, None) => {
                Rates::Tokens {
                    input,
                    output,
                    cache_read,
                    cache_write,
                }
            }
            _ => bail!("invalid stored model price"),
        };
        rates.effective()?;
        Ok(Price {
            version_id: self.version_id,
            model: self.model,
            actor_id: self.actor_id,
            created_at: self.created_at,
            rates,
        })
    }
}

pub async fn current_many(pool: &PgPool, models: &[String]) -> Result<Vec<Price>> {
    sqlx::query_file_as!(Row, "src/sql/pricing/current_many.sql", models)
        .fetch_all(pool)
        .await?
        .into_iter()
        .map(Row::price)
        .collect()
}

pub async fn current(pool: &PgPool, model: &str) -> Result<Option<Price>> {
    sqlx::query_file_as!(Row, "src/sql/pricing/current.sql", model.trim())
        .fetch_optional(pool)
        .await?
        .map(Row::price)
        .transpose()
}

pub async fn history(
    pool: &PgPool,
    model: &str,
    before: Option<i64>,
    limit: i64,
) -> Result<Vec<Price>> {
    ensure!((1..=500).contains(&limit), "invalid price page size");
    sqlx::query_file_as!(
        Row,
        "src/sql/pricing/history.sql",
        model.trim(),
        before,
        limit
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(Row::price)
    .collect()
}

pub async fn save(pool: &PgPool, model: &str, actor_id: i64, rates: Rates) -> Result<Price> {
    let model = model.trim();
    ensure!(!model.is_empty(), "missing public model");
    rates.effective()?;
    let (mode, per_call, input, output, cache_read, cache_write, per_hour) = match rates {
        Rates::PerHour { per_hour } => ("per_hour", None, None, None, None, None, Some(per_hour)),
        Rates::PerCall { per_call } => ("per_call", Some(per_call), None, None, None, None, None),
        Rates::Tokens {
            input,
            output,
            cache_read,
            cache_write,
        } => (
            "tokens",
            None,
            Some(input),
            Some(output),
            cache_read,
            cache_write,
            None,
        ),
    };
    let mut tx = pool.begin().await?;
    sqlx::query_file!("src/sql/pricing/lock.sql", model)
        .execute(&mut *tx)
        .await?;
    let price = sqlx::query_file_as!(
        Row,
        "src/sql/pricing/save.sql",
        model,
        actor_id,
        mode,
        per_call,
        input,
        output,
        cache_read,
        cache_write,
        per_hour
    )
    .fetch_one(&mut *tx)
    .await?
    .price()?;
    tx.commit().await?;
    Ok(price)
}
