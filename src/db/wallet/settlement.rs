use super::{DateTime, LockedWallet, PgPool, Postgres, Result, Transaction, Utc, Uuid, lock};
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

#[derive(Clone, Copy)]
pub struct Contributor {
    pub account_id: Uuid,
    pub owner_user_id: i64,
}

#[derive(Default, Clone)]
pub struct Outcome {
    pub contributor: Option<Contributor>,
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
    let Some(row) = sqlx::query_file!("src/sql/wallet/held.sql", request_id, user)
        .fetch_optional(&mut *tx)
        .await?
    else {
        return Ok(());
    };
    let price: Price = serde_json::from_value(row.price)?;
    let contributor = outcome.and_then(|result| result.contributor);
    let mut charge = None;
    let mut state = "review";
    let mut detail = json!({"price":price,"reason":"expired"});
    if contributor.is_some_and(|c| c.owner_user_id == user) {
        state = "released";
        detail = json!({"price":price,"reason":"own_account"});
    } else if let Some(result) = outcome {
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
                Ok(Some(calculated)) => {
                    state = "settled";
                    charge = Some(calculated);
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
    let recipient = contributor
        .filter(|owner| owner.owner_user_id > 0 && charge.as_ref().is_some_and(|c| c.amount > 0));
    let (mut wallet, income) = match recipient {
        Some(c) if c.owner_user_id < user => {
            let owner = lock(&mut tx, c.owner_user_id).await?;
            (lock(&mut tx, user).await?, Some((owner, c.account_id)))
        }
        Some(c) => {
            let payer = lock(&mut tx, user).await?;
            (
                payer,
                Some((lock(&mut tx, c.owner_user_id).await?, c.account_id)),
            )
        }
        None => (lock(&mut tx, user).await?, None),
    };
    unreserve(&mut tx, &mut wallet, row.hold).await?;
    if let Some(charge) = charge {
        let limit = wallet
            .balance
            .saturating_sub(wallet.reserved)
            .saturating_add(if contributor.is_some() {
                0
            } else {
                1_000_000_000
            })
            .max(0);
        let amount = charge.amount.min(limit);
        detail["shortfall"] = json!(charge.amount - amount);
        detail["collected"] = json!(amount);
        detail["charge"] = json!(charge);
        if amount > 0 {
            let debit = wallet.consume(&mut tx, request_id, amount, &detail).await?;
            if let Some((owner, account_id)) = income {
                owner
                    .credit_contribution(&mut tx, account_id, &debit)
                    .await?;
            }
        }
    }
    sqlx::query_file!("src/sql/wallet/finish.sql", request_id, state, detail)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

async fn unreserve(
    tx: &mut Transaction<'_, Postgres>,
    wallet: &mut LockedWallet,
    hold: i64,
) -> Result<()> {
    wallet.reserved -= hold;
    sqlx::query_file!(
        "src/sql/wallet/reserve.sql",
        wallet.user_id,
        wallet.reserved
    )
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub async fn execution_boundary(pool: &PgPool) -> Result<DateTime<Utc>> {
    Ok(sqlx::query_file_scalar!(
        "src/sql/wallet/execution_boundary.sql",
        crate::db::gate::SESSION_BARRIER_KEY
    )
    .fetch_one(pool)
    .await?)
}

async fn recover(
    pool: &PgPool,
    request_id: Uuid,
    user: i64,
    updated_at: DateTime<Utc>,
    boundary: Option<DateTime<Utc>>,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let Some(row) = sqlx::query_file!(
        "src/sql/wallet/lock_stale.sql",
        request_id,
        user,
        updated_at
    )
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(());
    };
    let records = if boundary.is_some_and(|cutoff| row.created_at < cutoff && updated_at < cutoff) {
        sqlx::query_file!(
            "src/sql/wallet/recovery.sql",
            request_id,
            row.created_at - chrono::Duration::hours(24),
            row.created_at + chrono::Duration::hours(24),
            user
        )
        .fetch_all(&mut *tx)
        .await?
    } else {
        Vec::new()
    };
    let (state, reason) = if let [record] = records.as_slice()
        && let Some(reason) = record.reason.as_deref()
    {
        ("released", reason)
    } else if row.expired {
        ("review", "expired")
    } else {
        return Ok(());
    };
    let detail = json!({"price":row.price,"reason":reason});
    let mut wallet = lock(&mut tx, user).await?;
    unreserve(&mut tx, &mut wallet, row.hold).await?;
    sqlx::query_file!("src/sql/wallet/finish.sql", request_id, state, detail)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

#[derive(Default)]
pub struct RecoveryCursor(Option<DateTime<Utc>>, Uuid);

pub async fn expire(
    pool: &PgPool,
    cursor: &mut RecoveryCursor,
    boundary: Option<DateTime<Utc>>,
) -> Result<()> {
    let mut first_error = None;
    let rows = sqlx::query_file!("src/sql/wallet/stale.sql", cursor.0, cursor.1, boundary)
        .fetch_all(pool)
        .await?;
    let full = rows.len() == 100;
    for row in rows {
        *cursor = RecoveryCursor(Some(row.updated_at), row.request_id);
        if !row.candidate {
            continue;
        }
        if let Err(error) =
            recover(pool, row.request_id, row.user_id, row.updated_at, boundary).await
        {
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
    if !full {
        *cursor = RecoveryCursor::default();
    }
    first_error.map_or(Ok(()), Err)
}
