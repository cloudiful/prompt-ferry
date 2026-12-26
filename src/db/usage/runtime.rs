use anyhow::{Result, anyhow};
use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::db::types::{
    RequestAbortReason, RequestRecordToolCall, RequestRecordToolCallCreate,
    RequestRecordToolCallReplayCandidate, RequestToolCallStatus,
};

#[derive(Clone, Copy, Debug)]
pub struct RequestRecordIdentity {
    pub request_id: Uuid,
    pub created_at: DateTime<Utc>,
}

fn parse_request_tool_call_status(value: &str) -> Result<RequestToolCallStatus> {
    match value {
        "emitted" => Ok(RequestToolCallStatus::Emitted),
        "output_received" => Ok(RequestToolCallStatus::OutputReceived),
        "failed" => Ok(RequestToolCallStatus::Failed),
        "skipped" => Ok(RequestToolCallStatus::Skipped),
        other => Err(anyhow!("unknown request tool call status `{other}`")),
    }
}

pub async fn allocate_conversation_seq(
    pool: &PgPool,
    conversation_id: Uuid,
    minimum_seq: i32,
) -> Result<i32> {
    Ok(sqlx::query_file_scalar!(
        "src/sql/usage/allocate_conversation_seq.sql",
        conversation_id,
        minimum_seq,
    )
    .fetch_one(pool)
    .await?)
}

pub async fn heartbeat_request_record_lease(
    pool: &PgPool,
    request_id: Uuid,
    created_at: DateTime<Utc>,
    owner_worker_id: Option<Uuid>,
    lease_expires_at: DateTime<Utc>,
    last_heartbeat_at: DateTime<Utc>,
) -> Result<u64> {
    // Issue #277 Phase P9: request admission touches the lease pool on every
    // heartbeat; observe the acquire so contention is attributed here.
    let mut connection = crate::db::pool_wait::acquire(pool, "lease_heartbeat").await?;
    let mut tx = sqlx::Connection::begin(&mut *connection).await?;
    let active = sqlx::query_file_scalar!(
        "src/sql/usage/lock_active_request_record.sql",
        request_id,
        created_at,
    )
    .fetch_optional(&mut *tx)
    .await?;
    let affected = if active.is_some() {
        sqlx::query_file!(
            "src/sql/usage/heartbeat_request_record_lease.sql",
            request_id,
            owner_worker_id,
            lease_expires_at,
            last_heartbeat_at,
            created_at,
        )
        .execute(&mut *tx)
        .await?
        .rows_affected()
    } else {
        0
    };
    tx.commit().await?;
    Ok(affected)
}

pub async fn delete_request_record_lease(pool: &PgPool, request_id: Uuid) -> Result<u64> {
    let result = sqlx::query_file!("src/sql/usage/delete_request_record_lease.sql", request_id)
        .execute(pool)
        .await?;
    Ok(result.rows_affected())
}

pub async fn find_active_request_record_identities(
    pool: &PgPool,
    request_id: Uuid,
) -> Result<Vec<RequestRecordIdentity>> {
    Ok(sqlx::query_file_as!(
        RequestRecordIdentity,
        "src/sql/usage/find_active_request_record_identities.sql",
        request_id,
    )
    .fetch_all(pool)
    .await?)
}

pub async fn abort_request_record(
    pool: &PgPool,
    identity: RequestRecordIdentity,
    reason: RequestAbortReason,
    response_started: bool,
    message: &str,
) -> Result<u64> {
    let result = sqlx::query_file!(
        "src/sql/usage/abort_request_record.sql",
        identity.request_id,
        message,
        reason.as_str(),
        response_started,
        identity.created_at,
    )
    .execute(pool)
    .await?;
    Ok(result.rows_affected())
}

pub async fn abort_stale_request_records(pool: &PgPool) -> Result<u64> {
    // Issue #277 Phase P9: the reconcile sweep reads the lease pool; observe
    // the acquire so a saturated pool is visible in the sweep's own log.
    let mut connection = crate::db::pool_wait::acquire(pool, "lease_reconcile").await?;
    let identities = sqlx::query_file_as!(
        RequestRecordIdentity,
        "src/sql/usage/list_stale_request_record_identities.sql",
    )
    .fetch_all(&mut *connection)
    .await?;
    abort_leased_requests(&mut connection, &identities, LeaseFailure::Expired).await
}

pub async fn list_active_request_record_ids(pool: &PgPool) -> Result<Vec<RequestRecordIdentity>> {
    let mut connection = crate::db::pool_wait::acquire(pool, "lease_reconcile").await?;
    Ok(sqlx::query_file_as!(
        RequestRecordIdentity,
        "src/sql/usage/list_active_request_record_ids.sql",
    )
    .fetch_all(&mut *connection)
    .await?)
}

pub async fn abort_request_records_by_ids(
    pool: &PgPool,
    identities: &[RequestRecordIdentity],
    boundary: Option<DateTime<Utc>>,
    lease_seconds: i64,
) -> Result<u64> {
    if identities.is_empty() {
        return Ok(0);
    }
    let mut connection = crate::db::pool_wait::acquire(pool, "lease_reconcile").await?;
    abort_leased_requests(
        &mut connection,
        identities,
        LeaseFailure::ValkeyMissing {
            boundary,
            lease_seconds,
        },
    )
    .await
}

enum LeaseFailure {
    Expired,
    ValkeyMissing {
        boundary: Option<DateTime<Utc>>,
        lease_seconds: i64,
    },
}

async fn abort_leased_requests(
    connection: &mut sqlx::PgConnection,
    identities: &[RequestRecordIdentity],
    failure: LeaseFailure,
) -> Result<u64> {
    let mut affected = 0;
    for identity in identities {
        let mut tx = sqlx::Connection::begin(&mut *connection).await?;
        let active = sqlx::query_file_scalar!(
            "src/sql/usage/lock_active_request_record.sql",
            identity.request_id,
            identity.created_at,
        )
        .fetch_optional(&mut *tx)
        .await?;
        if active.is_some() {
            let query = match failure {
                LeaseFailure::Expired => sqlx::query_file!(
                    "src/sql/usage/abort_stale_request_records.sql",
                    identity.request_id,
                    identity.created_at,
                ),
                LeaseFailure::ValkeyMissing {
                    boundary,
                    lease_seconds,
                } => sqlx::query_file!(
                    "src/sql/usage/abort_request_records_by_ids.sql",
                    identity.request_id,
                    identity.created_at,
                    boundary,
                    lease_seconds,
                ),
            };
            affected += query.execute(&mut *tx).await?.rows_affected();
        }
        tx.commit().await?;
    }
    Ok(affected)
}

pub async fn upsert_request_record_tool_call(
    pool: &PgPool,
    input: RequestRecordToolCallCreate,
) -> Result<RequestRecordToolCall> {
    let row = sqlx::query_file!(
        "src/sql/usage/upsert_request_record_tool_call.sql",
        input.created_at,
        input.parent_event_id,
        input.conversation_id,
        input.call_id,
        input.tool_name,
        input.arguments_json,
        input.arguments_preview,
        input.status as _,
        input.sequence_in_turn,
        input.mcp_request_event_id
    )
    .fetch_one(pool)
    .await?;
    Ok(RequestRecordToolCall {
        tool_call_event_id: row.tool_call_event_id,
        parent_event_id: row.parent_event_id,
        conversation_id: row.conversation_id,
        call_id: row.call_id,
        tool_name: row.tool_name,
        arguments_json: row.arguments_json,
        arguments_preview: row.arguments_preview,
        status: parse_request_tool_call_status(&row.status)?,
        sequence_in_turn: row.sequence_in_turn,
        mcp_request_event_id: row.mcp_request_event_id,
        created_at: row.created_at,
        updated_at: row.updated_at,
    })
}

pub async fn list_request_record_tool_calls(
    pool: &PgPool,
    parent_event_id: i64,
) -> Result<Vec<RequestRecordToolCall>> {
    let rows = sqlx::query_file!(
        "src/sql/usage/list_request_record_tool_calls.sql",
        parent_event_id
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(RequestRecordToolCall {
                tool_call_event_id: row.tool_call_event_id,
                parent_event_id: row.parent_event_id,
                conversation_id: row.conversation_id,
                call_id: row.call_id,
                tool_name: row.tool_name,
                arguments_json: row.arguments_json,
                arguments_preview: row.arguments_preview,
                status: parse_request_tool_call_status(&row.status)?,
                sequence_in_turn: row.sequence_in_turn,
                mcp_request_event_id: row.mcp_request_event_id,
                created_at: row.created_at,
                updated_at: row.updated_at,
            })
        })
        .collect()
}

pub async fn find_request_record_tool_calls_by_call_ids(
    pool: &PgPool,
    call_ids: &[String],
    user_id: Option<i64>,
    endpoint_id: Option<Uuid>,
    conversation_id: Option<Uuid>,
    parent_event_id: Option<i64>,
) -> Result<Vec<RequestRecordToolCallReplayCandidate>> {
    if call_ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query_file!(
        "src/sql/usage/find_request_record_tool_calls_by_call_ids.sql",
        call_ids,
        user_id,
        endpoint_id,
        conversation_id,
        parent_event_id,
    )
    .fetch_all(pool)
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(RequestRecordToolCallReplayCandidate {
                tool_call: RequestRecordToolCall {
                    tool_call_event_id: row.tool_call_event_id,
                    parent_event_id: row.parent_event_id,
                    conversation_id: row.conversation_id,
                    call_id: row.call_id,
                    tool_name: row.tool_name,
                    arguments_json: row.arguments_json,
                    arguments_preview: row.arguments_preview,
                    status: parse_request_tool_call_status(&row.status)?,
                    sequence_in_turn: row.sequence_in_turn,
                    mcp_request_event_id: row.mcp_request_event_id,
                    created_at: row.created_at,
                    updated_at: row.updated_at,
                },
                has_assistant_artifact: row.has_assistant_artifact,
            })
        })
        .collect()
}
