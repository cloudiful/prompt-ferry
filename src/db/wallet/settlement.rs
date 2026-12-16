use super::{PgPool, Result, Uuid, lock};
use crate::{
    db::pricing::{self, Price, Rates},
    usage::TokenUsage,
};
use serde_json::{Value, json};

pub enum Admission {
    Free,
    Denied,
    Unsupported,
    Held(i64, sqlx::Transaction<'static, sqlx::Postgres>),
}

pub async fn restricted_realtime_price(pool: &PgPool, model: &str) -> Result<Option<Price>> {
    anyhow::ensure!(!model.trim().is_empty(), "missing public model");
    match pricing::current(pool, model).await? {
        Some(price)
            if matches!(price.rates, Rates::PerHour { .. }) || !price.rates.is_free()? =>
        {
            Ok(Some(price))
        }
        _ => Ok(None),
    }
}

pub async fn admit(
    pool: &PgPool,
    request_id: Uuid,
    user: Option<i64>,
    model: &str,
    json_transcription: bool,
) -> Result<Admission> {
    anyhow::ensure!(!model.trim().is_empty(), "missing public model");
    let Some(price) = pricing::current(pool, model).await? else {
        return Ok(Admission::Free);
    };
    if matches!(price.rates, Rates::PerHour { .. }) && !json_transcription {
        return Ok(Admission::Unsupported);
    }
    if price.rates.is_free()? {
        return Ok(Admission::Free);
    }
    let Some(user) = user.filter(|u| *u > 0) else {
        return Ok(Admission::Denied);
    };
    let mut tx = pool.begin().await?;
    let wallet = lock(&mut tx, user).await?;
    let available = wallet.balance.saturating_sub(wallet.reserved);
    let hold = match price.rates {
        Rates::PerCall { per_call } => per_call,
        Rates::Tokens { .. } | Rates::PerHour { .. } => available.min(100_000_000),
    };
    if available <= 0 || hold > available {
        return Ok(Admission::Denied);
    }
    let snapshot = serde_json::to_value(price)?;
    sqlx::query_file!("src/sql/wallet/admit.sql", request_id, user, snapshot, hold)
        .execute(&mut *tx)
        .await?;
    sqlx::query_file!("src/sql/wallet/reserve.sql", user, wallet.reserved + hold)
        .execute(&mut *tx)
        .await?;
    Ok(Admission::Held(user, tx))
}

#[derive(Default, Clone)]
pub struct Outcome {
    pub success: bool,
    pub terminal_failure: bool,
    pub invalid_meters: bool,
    pub usage: TokenUsage,
    pub native: Value,
    pub audio: pricing::AudioDuration,
}

pub async fn finish(
    pool: &PgPool,
    request_id: Uuid,
    user: i64,
    outcome: Option<&Outcome>,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let mut wallet = lock(&mut tx, user).await?;
    let Some(row) = sqlx::query_file!("src/sql/wallet/held.sql", request_id, user)
        .fetch_optional(&mut *tx)
        .await?
    else {
        return Ok(());
    };
    let price: Price = serde_json::from_value(row.price)?;
    wallet.reserved -= row.hold;
    sqlx::query_file!("src/sql/wallet/reserve.sql", user, wallet.reserved)
        .execute(&mut *tx)
        .await?;
    let mut state = "review";
    let mut detail = json!({"price":price,"reason":"expired"});
    if let Some(result) = outcome {
        use pricing::AudioDuration;
        let hourly = matches!(price.rates, Rates::PerHour { .. });
        let success = result.success
            && !result.terminal_failure
            && !(hourly && matches!(result.audio, AudioDuration::Failed));
        detail =
            json!({"price":price,"success":success,"usage":result.usage,"native":result.native});
        if result.invalid_meters && matches!(price.rates, Rates::Tokens { .. }) {
            detail["reason"] = json!("invalid_usage");
        } else if !success
            && (hourly
                || matches!(price.rates, Rates::PerCall { .. })
                || result.usage == TokenUsage::default())
        {
            state = "released";
        } else {
            if hourly && let AudioDuration::Micros(us) = result.audio {
                detail["audio_seconds"] =
                    json!(format!("{}.{:06}", us / 1_000_000, us % 1_000_000));
            }
            match price.rates.calculate(&result.usage, result.audio) {
                Ok(Some(charge)) => {
                    state = "settled";
                    let limit = wallet
                        .balance
                        .saturating_sub(wallet.reserved)
                        .saturating_add(1_000_000_000)
                        .max(0);
                    let amount = charge.amount.min(limit);
                    detail["shortfall"] = json!(charge.amount - amount);
                    detail["collected"] = json!(amount);
                    detail["charge"] = json!(charge);
                    if amount > 0 {
                        wallet.consume(&mut tx, request_id, amount, &detail).await?;
                    }
                }
                Ok(None) if hourly => {
                    detail["reason"] = json!(match result.audio {
                        AudioDuration::Missing => "missing_audio_duration",
                        AudioDuration::Conflict => "conflicting_audio_duration",
                        _ => "invalid_audio_duration",
                    })
                }
                Err(_) if hourly => detail["reason"] = json!("audio_charge_overflow"),
                Ok(None) => detail["reason"] = json!("missing_usage"),
                Err(_) => detail["reason"] = json!("invalid_usage"),
            }
        }
    }
    sqlx::query_file!("src/sql/wallet/finish.sql", request_id, state, detail)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn expire(pool: &PgPool) -> Result<()> {
    let mut first_error = None;
    for row in sqlx::query_file!("src/sql/wallet/stale.sql")
        .fetch_all(pool)
        .await?
    {
        if let Err(error) = finish(pool, row.request_id, row.user_id, None).await {
            let row_error = match error.downcast_ref::<sqlx::Error>() {
                Some(sqlx::Error::Database(db)) => db
                    .code()
                    .is_some_and(|code| code.starts_with("22") || code.starts_with("23")),
                _ => error.is::<serde_json::Error>(),
            };
            if !row_error {
                return Err(error);
            }
            first_error.get_or_insert(error);
        }
    }
    first_error.map_or(Ok(()), Err)
}
