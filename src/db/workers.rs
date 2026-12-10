use anyhow::Result;
#[cfg(test)]
use chrono::{DateTime, Duration, Utc};

use sqlx::PgPool;
use uuid::Uuid;

pub const WORKER_OFFLINE_AFTER_SECONDS: i64 = crate::node_registry::LEASE.as_secs() as i64;

#[cfg(test)]
fn is_worker_live(
    stopped_at: Option<DateTime<Utc>>,
    last_heartbeat_at: DateTime<Utc>,
    db_now: DateTime<Utc>,
) -> bool {
    stopped_at.is_none()
        && last_heartbeat_at >= db_now - Duration::seconds(WORKER_OFFLINE_AFTER_SECONDS)
}

pub async fn count_live_legacy_workers(pool: &PgPool, excluding: Option<Uuid>) -> Result<i64> {
    match sqlx::query_file_scalar!(
        "src/sql/workers/count_live_workers.sql",
        WORKER_OFFLINE_AFTER_SECONDS,
        excluding
    )
    .fetch_one(pool)
    .await
    {
        Ok(count) => Ok(count.unwrap_or(0)),
        Err(sqlx::Error::Database(err)) if err.code().as_deref() == Some("42P01") => Ok(0),
        Err(err) => Err(err.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn liveness_follows_the_database_clock_and_the_stopped_flag() {
        let now = Utc::now();
        assert!(is_worker_live(
            None,
            now - Duration::seconds(WORKER_OFFLINE_AFTER_SECONDS - 1),
            now
        ));
        assert!(!is_worker_live(
            None,
            now - Duration::seconds(WORKER_OFFLINE_AFTER_SECONDS + 1),
            now
        ));
        assert!(!is_worker_live(Some(now), now, now));
    }
}
