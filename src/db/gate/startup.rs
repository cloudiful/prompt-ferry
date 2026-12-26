use std::{io::ErrorKind, time::Duration};

use anyhow::{Result, anyhow};
use sqlx::{ConnectOptions, PgConnection, migrate::MigrateError, postgres::PgConnectOptions};
use tokio::time::{Instant, sleep, timeout_at};

use crate::db::connection::POSTGRES_CONNECT_TIMEOUT;

struct Diagnostic {
    reason: &'static str,
    sqlstate: Option<String>,
    transient: bool,
}

impl Diagnostic {
    fn driver(error: &sqlx::Error) -> Self {
        let sqlstate = error
            .as_database_error()
            .and_then(|db| db.code())
            .filter(|code| {
                code.len() == 5
                    && code
                        .bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
            })
            .map(|code| code.into_owned());
        let (reason, transient) = match error {
            sqlx::Error::Io(io) => match io.kind() {
                ErrorKind::ConnectionRefused => ("connection_refused", true),
                ErrorKind::ConnectionReset => ("connection_reset", true),
                ErrorKind::ConnectionAborted => ("connection_aborted", true),
                ErrorKind::BrokenPipe | ErrorKind::UnexpectedEof => ("connection_closed", true),
                ErrorKind::TimedOut => ("timeout", true),
                _ => ("io", false),
            },
            sqlx::Error::Database(_) => match sqlstate.as_deref() {
                Some("57P03") => ("cannot_connect_now", true),
                Some("57P01" | "57P02") => ("server_shutdown", true),
                Some("08006" | "08003") => ("connection_lost", true),
                Some("28P01" | "28000") => ("authentication", false),
                Some("3D000") => ("database_not_found", false),
                Some("42501") => ("insufficient_privilege", false),
                _ => ("database", false),
            },
            sqlx::Error::Configuration(_) | sqlx::Error::InvalidArgument(_) => {
                ("configuration", false)
            }
            sqlx::Error::Tls(_) => ("tls", false),
            sqlx::Error::Protocol(_) => ("protocol", false),
            sqlx::Error::PoolTimedOut => ("pool_timeout", false),
            _ => ("driver", false),
        };
        Self {
            reason,
            sqlstate,
            transient,
        }
    }

    fn failure(&self, stage: &'static str) -> anyhow::Error {
        anyhow!(
            "node gate database operation failed: stage={stage} reason={} sqlstate={}",
            self.reason,
            self.sqlstate.as_deref().unwrap_or("none")
        )
    }
}

pub(super) fn driver(stage: &'static str) -> impl FnOnce(sqlx::Error) -> anyhow::Error {
    move |error| Diagnostic::driver(&error).failure(stage)
}

pub(super) fn native(stage: &'static str) -> impl FnOnce(sea_orm::DbErr) -> anyhow::Error {
    use sea_orm::{DbErr, RuntimeErr};
    move |error| match error {
        DbErr::Query(RuntimeErr::SqlxError(err))
        | DbErr::Exec(RuntimeErr::SqlxError(err))
        | DbErr::Conn(RuntimeErr::SqlxError(err)) => Diagnostic::driver(&err).failure(stage),
        _ => anyhow!("node gate database operation failed: stage={stage} reason=orm"),
    }
}

pub(super) fn migration(error: MigrateError) -> anyhow::Error {
    match error {
        MigrateError::ExecuteMigration(error, version) => Diagnostic::driver(&error)
            .failure("migration")
            .context(format!("migration_version={version}")),
        MigrateError::Execute(error) => Diagnostic::driver(&error).failure("migration"),
        MigrateError::VersionMissing(version)
        | MigrateError::VersionMismatch(version)
        | MigrateError::Dirty(version)
        | MigrateError::VersionNotPresent(version)
        | MigrateError::VersionTooOld(version, _)
        | MigrateError::VersionTooNew(version, _) => {
            anyhow!("stage=migration reason=history migration_version={version}")
        }
        _ => anyhow!("stage=migration reason=migrator"),
    }
    .context("node gate migration failed; operator intervention required")
}

pub(super) async fn connect(url: &str, deadline: Instant) -> Result<PgConnection> {
    let deadline = deadline.min(Instant::now() + Duration::from_secs(20));
    let options = url
        .parse::<PgConnectOptions>()
        .map_err(driver("configure"))?
        .disable_statement_logging();
    let mut delay = Duration::from_millis(250);
    let mut attempt = 0u32;
    loop {
        let now = Instant::now();
        if now >= deadline {
            return Err(anyhow!("stage=connect reason=deadline attempt={attempt}"));
        }
        attempt += 1;
        let diagnostic = match timeout_at(
            deadline.min(now + POSTGRES_CONNECT_TIMEOUT),
            options.connect(),
        )
        .await
        {
            Ok(Ok(connection)) => return Ok(connection),
            Ok(Err(error)) => Diagnostic::driver(&error),
            Err(_) => Diagnostic {
                reason: "timeout",
                sqlstate: None,
                transient: true,
            },
        };
        if !diagnostic.transient || Instant::now() + delay >= deadline {
            return Err(diagnostic
                .failure("connect")
                .context(format!("PostgreSQL connection failed attempt={attempt}")));
        }
        tracing::warn!(
            stage = "connect",
            reason = diagnostic.reason,
            sqlstate = diagnostic.sqlstate.as_deref(),
            attempt,
            retry_ms = delay.as_millis() as u64,
            "PostgreSQL unavailable; retrying before node gate claim"
        );
        sleep(delay).await;
        delay = (delay * 2).min(Duration::from_secs(2));
    }
}
