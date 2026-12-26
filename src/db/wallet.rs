pub mod settlement;

use anyhow::{Result, ensure};
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

#[derive(Debug)]
pub struct Entry {
    pub entry_id: i64,
    pub user_id: i64,
    pub operation_id: Uuid,
    pub kind: String,
    pub delta: i64,
    pub balance_before: i64,
    pub balance_after: i64,
    pub actor_id: Option<i64>,
    pub reason: String,
    pub request_id: Option<Uuid>,
    pub breakdown: Option<Value>,
    pub created_at: DateTime<Utc>,
    pub account_id: Option<Uuid>,
}

pub struct Totals {
    pub balance: i64,
    pub reserved: i64,
    pub credits: String,
    pub contribution_income: String,
    pub manual_debits: String,
    pub consumption: String,
    pub consumption_today: String,
    pub consumption_month: String,
}

pub async fn totals(pool: &PgPool, user_id: i64) -> Result<Totals> {
    Ok(
        sqlx::query_file_as!(Totals, "src/sql/wallet/totals.sql", user_id)
            .fetch_one(pool)
            .await?,
    )
}

pub async fn page(
    pool: &PgPool,
    user_id: i64,
    before: Option<i64>,
    limit: i64,
) -> Result<Vec<Entry>> {
    ensure!((1..=500).contains(&limit), "invalid wallet page size");
    Ok(
        sqlx::query_file_as!(Entry, "src/sql/wallet/page.sql", user_id, before, limit)
            .fetch_all(pool)
            .await?,
    )
}

pub struct LockedWallet {
    user_id: i64,
    pub balance: i64,
    pub reserved: i64,
}

pub async fn lock(tx: &mut Transaction<'_, Postgres>, user_id: i64) -> Result<LockedWallet> {
    sqlx::query_file!("src/sql/wallet/create.sql", user_id)
        .execute(&mut **tx)
        .await?;
    Ok(
        sqlx::query_file_as!(LockedWallet, "src/sql/wallet/lock.sql", user_id)
            .fetch_one(&mut **tx)
            .await?,
    )
}

pub enum Direction {
    Credit,
    Debit,
}

pub struct Adjustment {
    pub user_id: i64,
    pub operation_id: Uuid,
    pub direction: Direction,
    pub amount: i64,
    pub actor_id: i64,
    pub reason: String,
}

struct Posting<'a> {
    operation_id: Uuid,
    kind: &'static str,
    delta: i64,
    actor_id: Option<i64>,
    reason: &'a str,
    request_id: Option<Uuid>,
    breakdown: Option<&'a Value>,
    income: Option<(Uuid, i64)>,
}

impl LockedWallet {
    async fn post(self, tx: &mut Transaction<'_, Postgres>, p: Posting<'_>) -> Result<Entry> {
        let after = self
            .balance
            .checked_add(p.delta)
            .ok_or_else(|| anyhow::anyhow!("wallet balance overflow"))?;
        if p.kind == "debit" {
            ensure!(after >= self.reserved, "insufficient available balance");
        }
        Ok(sqlx::query_file_as!(
            Entry,
            "src/sql/wallet/post.sql",
            self.user_id,
            after,
            self.balance,
            self.reserved,
            p.operation_id,
            p.kind,
            p.delta,
            p.actor_id,
            p.reason,
            p.request_id,
            p.breakdown,
            p.income.map(|(account, _)| account),
            p.income.map(|(_, source)| source)
        )
        .fetch_one(&mut **tx)
        .await?)
    }

    async fn credit_contribution(
        self,
        tx: &mut Transaction<'_, Postgres>,
        account_id: Uuid,
        debit: &Entry,
    ) -> Result<Entry> {
        ensure!(
            self.user_id != debit.user_id && debit.kind == "consumption" && debit.delta < 0,
            "invalid contribution source"
        );
        self.post(
            tx,
            Posting {
                operation_id: Uuid::new_v4(),
                kind: "contribution_income",
                delta: -debit.delta,
                actor_id: None,
                reason: "contribution",
                request_id: None,
                breakdown: None,
                income: Some((account_id, debit.entry_id)),
            },
        )
        .await
    }

    async fn consume(
        self,
        tx: &mut Transaction<'_, Postgres>,
        request_id: Uuid,
        amount: i64,
        breakdown: &Value,
    ) -> Result<Entry> {
        ensure!(amount > 0, "consumption must be positive");
        self.post(
            tx,
            Posting {
                operation_id: request_id,
                kind: "consumption",
                delta: -amount,
                actor_id: None,
                reason: "inference",
                request_id: Some(request_id),
                breakdown: Some(breakdown),
                income: None,
            },
        )
        .await
    }
}

pub async fn adjust(pool: &PgPool, input: &Adjustment) -> Result<Entry> {
    ensure!(
        input.amount > 0 && !input.reason.trim().is_empty(),
        "invalid wallet adjustment"
    );
    let (kind, delta) = match input.direction {
        Direction::Credit => ("credit", input.amount),
        Direction::Debit => ("debit", -input.amount),
    };
    let mut tx = pool.begin().await?;
    sqlx::query_file!(
        "src/sql/wallet/lock_operation.sql",
        input.operation_id.as_u128() as i64
    )
    .execute(&mut *tx)
    .await?;
    if let Some(entry) =
        sqlx::query_file_as!(Entry, "src/sql/wallet/replay.sql", input.operation_id)
            .fetch_optional(&mut *tx)
            .await?
    {
        ensure!(
            entry.user_id == input.user_id
                && entry.actor_id == Some(input.actor_id)
                && entry.delta == delta
                && entry.reason == input.reason,
            "wallet operation conflict"
        );
        tx.commit().await?;
        return Ok(entry);
    }
    sqlx::query_file!("src/sql/wallet/user.sql", input.user_id)
        .fetch_one(&mut *tx)
        .await?;
    let wallet = lock(&mut tx, input.user_id).await?;
    let entry = wallet
        .post(
            &mut tx,
            Posting {
                operation_id: input.operation_id,
                kind,
                delta,
                actor_id: Some(input.actor_id),
                reason: &input.reason,
                request_id: None,
                breakdown: None,
                income: None,
            },
        )
        .await?;
    tx.commit().await?;
    Ok(entry)
}
