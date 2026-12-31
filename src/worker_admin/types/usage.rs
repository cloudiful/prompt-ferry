use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::db;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RequestRecordSummaryQuery {
    pub days: Option<i64>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum RequestRecordOverviewRange {
    #[serde(rename = "24h")]
    Last24h,
    #[serde(rename = "7d")]
    Last7d,
    #[serde(rename = "30d")]
    Last30d,
    #[serde(rename = "month")]
    CurrentMonth,
    Custom,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RequestRecordOverviewQuery {
    #[param(inline)]
    pub request_category: Option<db::RequestCategoryFilter>,
    /// AI distribution grouping: `model` (default) or `upstream`. Ignored for
    /// the MCP category, whose distribution is always by MCP server.
    #[param(inline)]
    pub perspective: Option<db::RequestRecordOverviewPerspective>,
    /// Which MCP records the overview covers: `service`, `gateway`, or `all`.
    /// Omitted means `all`, which keeps the historical behaviour.
    #[param(inline)]
    pub mcp_scope: Option<db::RequestRecordMcpScope>,
    pub range: Option<RequestRecordOverviewRange>,
    pub start: Option<chrono::DateTime<chrono::Utc>>,
    pub end: Option<chrono::DateTime<chrono::Utc>>,
    pub user: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RequestRecordsQuery {
    #[param(inline)]
    pub request_category: Option<db::RequestCategoryFilter>,
    /// Which MCP records the page covers: `service`, `gateway`, or `all`.
    /// Omitted means `all`, which keeps the historical behaviour.
    #[param(inline)]
    pub mcp_scope: Option<db::RequestRecordMcpScope>,
    pub range: Option<RequestRecordOverviewRange>,
    pub first: Option<i64>,
    pub rows: Option<i64>,
    pub sort_field: Option<String>,
    pub sort_order: Option<i64>,
    pub search: Option<String>,
    pub date: Option<String>,
    pub start: Option<chrono::DateTime<chrono::Utc>>,
    pub end: Option<chrono::DateTime<chrono::Utc>>,
    pub client_key_id: Option<i64>,
    pub user: Option<String>,
    pub model: Option<String>,
    pub endpoint_id: Option<Uuid>,
    pub mcp_server_id: Option<Uuid>,
    pub mcp_bearer_token_slot: Option<i16>,
    pub request_state: Option<db::RequestRecordState>,
    pub redaction_applied: Option<bool>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RequestRecordFacetsQuery {
    #[param(inline)]
    pub request_category: Option<db::RequestCategoryFilter>,
    /// Which MCP records the facets cover: `service`, `gateway`, or `all`.
    /// Omitted means `all`, which keeps the historical behaviour.
    #[param(inline)]
    pub mcp_scope: Option<db::RequestRecordMcpScope>,
    pub range: Option<RequestRecordOverviewRange>,
    pub start: Option<chrono::DateTime<chrono::Utc>>,
    pub end: Option<chrono::DateTime<chrono::Utc>>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum UsageClearScope {
    CurrentUser,
    AllUsers,
    TargetUser,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RequestRecordsClearRequest {
    pub scope: Option<UsageClearScope>,
    pub user_id: Option<i64>,
    pub start_at: Option<chrono::DateTime<chrono::Utc>>,
    pub end_at: Option<chrono::DateTime<chrono::Utc>>,
    pub delete_all: Option<bool>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RequestRecordSeriesQuery {
    #[param(inline)]
    pub request_category: Option<db::RequestCategoryFilter>,
    pub bucket: Option<String>,
    pub limit: Option<i64>,
    pub start: Option<chrono::DateTime<chrono::Utc>>,
    pub end: Option<chrono::DateTime<chrono::Utc>>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RequestRecordPruneResponse {
    /// Whole expired chunks removed by this prune. Their rows are not counted
    /// as row deletes.
    pub chunks_dropped: u64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RequestRecordsClearResponse {
    /// Bounded rows deleted by the scoped statement; rows carried away by
    /// dropped chunks are excluded and reported in `chunks_dropped`.
    pub deleted: u64,
    pub deleted_prompt_blocks: u64,
    /// Whole history chunks dropped before the current UTC day. Only a
    /// full-history clear drops chunks.
    pub chunks_dropped: u64,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RequestRecordFullQuery {
    /// Page size for `messages`. Optional, defaults to 10, clamped to 1..=100.
    pub limit: Option<i64>,
    /// Zero-based offset into the ordered `messages`. Optional, defaults to 0.
    pub offset: Option<i64>,
    /// Opaque cursor alias for `offset` (stringified offset). When present
    /// and parseable it takes precedence over `offset` for forward compat.
    pub cursor: Option<String>,
    /// Message order: `desc` (newest first, default) or `asc` (oldest first).
    pub order: Option<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct RequestRecordFullMessage {
    pub role: String,
    pub block_hash: String,
    pub preview_text: String,
    pub content_json: serde_json::Value,
    pub same_as_turn: Option<i32>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RequestRecordFullResponse {
    pub conversation_id: Option<uuid::Uuid>,
    pub record_id: i64,
    pub conversation_source: String,
    pub client_installation_id: Option<String>,
    pub session_header_id: Option<String>,
    pub session_parent_id: Option<String>,
    pub normalized_item_count: Option<i32>,
    pub request_storage_mode: String,
    pub request_raw_json: Option<serde_json::Value>,
    pub request_has_previous_response_id: bool,
    pub request_previous_response_id: Option<String>,
    pub request_previous_response_parent_found: Option<bool>,
    pub messages: Vec<RequestRecordFullMessage>,
    pub rendered_text: String,
    /// Total number of stored messages before pagination.
    pub total_messages: i64,
    /// True when more messages remain beyond the current page.
    pub has_more: bool,
    /// Opaque cursor (stringified next offset) for the next page, if any.
    pub next_cursor: Option<String>,
    /// Effective page size after fail-safe defaults.
    pub limit: i64,
    /// Effective offset after fail-safe defaults.
    pub offset: i64,
    /// Effective order (`asc` or `desc`, default `desc`).
    pub order: String,
}

pub type UsageSummaryQuery = RequestRecordSummaryQuery;
pub type UsageEventsQuery = RequestRecordsQuery;
pub type UsageClearRequest = RequestRecordsClearRequest;
pub type UsageSeriesQuery = RequestRecordSeriesQuery;
pub type UsageRequestFullQuery = RequestRecordFullQuery;
pub type UsagePruneResponse = RequestRecordPruneResponse;
pub type UsageClearResponse = RequestRecordsClearResponse;
pub type UsageRequestFullMessage = RequestRecordFullMessage;
pub type UsageRequestFullResponse = RequestRecordFullResponse;
