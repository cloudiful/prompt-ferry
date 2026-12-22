use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::{
    db::{self, RequestFailureFamily, RouteSelectionReason, UsageEventKind},
    redact_upstream::UpstreamRedactionSession,
    usage::TokenUsage,
};

#[derive(Debug, Clone, Default)]
pub struct UsageRedactionSummary {
    pub applied: bool,
    pub findings_count: i32,
    pub replacements_count: i32,
    pub types: Vec<String>,
    pub fields: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct UsageRequestMetadata {
    pub user_id: Option<i64>,
    /// Issue #277 Phase P7: the request's creation instant, shared by every
    /// record written for the same request id (partition key and arbiter).
    /// `None` falls back to the process clock at `UsageLog` construction.
    pub created_at: Option<DateTime<Utc>>,
    pub client_key_id: Option<i64>,
    pub client_key_label: Option<String>,
    pub request_user_agent: Option<String>,
    pub path: String,
    pub http_request_content_encoding: Option<String>,
    pub http_request_compressed: bool,
    pub http_request_compressed_bytes: Option<i64>,
    pub http_request_decompressed_bytes: Option<i64>,
    pub http_request_compression_ratio: Option<f64>,
    pub conversation_id: Option<uuid::Uuid>,
    pub parent_event_id: Option<i64>,
    pub conversation_seq: Option<i32>,
    pub conversation_source: String,
    pub storage_sanitized: bool,
    pub storage_sanitized_nul_count: i32,
    pub redaction: UsageRedactionSummary,
    pub client_installation_id: Option<String>,
    pub session_header_id: Option<String>,
    pub session_parent_id: Option<String>,
    pub normalized_item_count: Option<i32>,
    pub normalized_chain_hash: Option<String>,
    pub normalized_first_ref_hash: Option<String>,
    pub normalized_last_ref_hash: Option<String>,
    pub request_storage_mode: String,
    pub request_full_json: Option<Value>,
    pub request_delta_json: Option<Value>,
    pub snapshot_prompt_refs_json: Option<Value>,
    pub request_raw_json: Option<Value>,
    pub request_has_previous_response_id: bool,
    pub request_previous_response_id: Option<String>,
    pub request_previous_response_parent_found: Option<bool>,
    pub request_conversation_key: Option<String>,
    pub request_conversation_parent_found: Option<bool>,
    pub base_checkpoint_event_id: Option<i64>,
    pub upstream_redaction_enabled: bool,
    pub upstream_redacted_request_json: Option<Value>,
    pub upstream_restore_session: Option<UpstreamRedactionSession>,
    /// Issue #564 Task 2: this record proves the persisted session must be
    /// dropped (upstream redaction explicitly disabled, or a prior session
    /// dropped by a policy-generation mismatch). A missing session without
    /// this flag is `no_session_available` and must not delete a still-valid
    /// row.
    pub upstream_redaction_reset: bool,
    /// Issue #546: route target `thinking_effort_override` snapshot taken when
    /// the request was routed; `None` means no override.
    pub applied_thinking_effort_override: Option<String>,
    pub owner_worker_id: Option<uuid::Uuid>,
    pub lease_expires_at: Option<DateTime<Utc>>,
    pub last_heartbeat_at: Option<DateTime<Utc>>,
}

impl Default for UsageRequestMetadata {
    fn default() -> Self {
        Self {
            user_id: None,
            created_at: None,
            client_key_id: None,
            client_key_label: None,
            request_user_agent: None,
            path: String::new(),
            http_request_content_encoding: None,
            http_request_compressed: false,
            http_request_compressed_bytes: None,
            http_request_decompressed_bytes: None,
            http_request_compression_ratio: None,
            conversation_id: None,
            parent_event_id: None,
            conversation_seq: None,
            conversation_source: "none".to_string(),
            storage_sanitized: false,
            storage_sanitized_nul_count: 0,
            redaction: UsageRedactionSummary::default(),
            client_installation_id: None,
            session_header_id: None,
            session_parent_id: None,
            normalized_item_count: None,
            normalized_chain_hash: None,
            normalized_first_ref_hash: None,
            normalized_last_ref_hash: None,
            request_storage_mode: "full".to_string(),
            request_full_json: None,
            request_delta_json: None,
            snapshot_prompt_refs_json: None,
            request_raw_json: None,
            request_has_previous_response_id: false,
            request_previous_response_id: None,
            request_previous_response_parent_found: None,
            request_conversation_key: None,
            request_conversation_parent_found: None,
            base_checkpoint_event_id: None,
            upstream_redaction_enabled: false,
            upstream_redacted_request_json: None,
            upstream_restore_session: None,
            upstream_redaction_reset: false,
            applied_thinking_effort_override: None,
            owner_worker_id: None,
            lease_expires_at: None,
            last_heartbeat_at: None,
        }
    }
}

pub struct UsageLog {
    pub event_kind: UsageEventKind,
    pub request_category: db::RequestRecordCategory,
    pub request_state: db::RequestRecordState,
    pub request_id: uuid::Uuid,
    /// Issue #277 Phase P7: wall-clock creation instant of the request, owned by
    /// the worker request context and reused by every record of the turn.
    pub created_at: DateTime<Utc>,
    pub user_id: Option<i64>,
    pub client_key_id: Option<i64>,
    pub client_key_label: Option<String>,
    pub request_user_agent: Option<String>,
    pub endpoint_id: Option<uuid::Uuid>,
    pub endpoint_key_id: Option<uuid::Uuid>,
    pub endpoint_key_label: Option<String>,
    pub model_route_rule_id: Option<uuid::Uuid>,
    pub mcp_server_id: Option<uuid::Uuid>,
    pub mcp_server_name: Option<String>,
    pub mcp_protocol_method: Option<String>,
    pub mcp_operation_name: Option<String>,
    pub path: String,
    pub http_request_content_encoding: Option<String>,
    pub http_request_compressed: bool,
    pub http_request_compressed_bytes: Option<i64>,
    pub http_request_decompressed_bytes: Option<i64>,
    pub http_request_compression_ratio: Option<f64>,
    pub model: Option<String>,
    pub requested_model: Option<String>,
    pub upstream_model: Option<String>,
    pub status: Option<i32>,
    pub ok: Option<bool>,
    pub duration_ms: Option<i64>,
    pub ttft_ms: Option<i64>,
    pub usage: TokenUsage,
    pub conversation_id: Option<uuid::Uuid>,
    pub parent_event_id: Option<i64>,
    pub conversation_seq: Option<i32>,
    pub conversation_source: String,
    pub storage_sanitized: bool,
    pub storage_sanitized_nul_count: i32,
    pub redaction: UsageRedactionSummary,
    pub client_installation_id: Option<String>,
    pub session_header_id: Option<String>,
    pub session_parent_id: Option<String>,
    pub normalized_item_count: Option<i32>,
    pub normalized_chain_hash: Option<String>,
    pub normalized_first_ref_hash: Option<String>,
    pub normalized_last_ref_hash: Option<String>,
    pub request_storage_mode: String,
    /// Boxed: issue #277 Phase P7. `UsageLog` travels by value through the
    /// request futures and `clippy::large_futures` is denied at 16 KiB; boxing
    /// the largest optional payload keeps the P7 `created_at` addition from
    /// pushing those futures over the limit.
    pub request_full_json: Option<Box<Value>>,
    pub request_delta_json: Option<Value>,
    pub snapshot_prompt_refs_json: Option<Value>,
    pub request_raw_json: Option<Value>,
    pub request_has_previous_response_id: bool,
    pub request_previous_response_id: Option<String>,
    pub request_previous_response_parent_found: Option<bool>,
    pub request_conversation_key: Option<String>,
    pub request_conversation_parent_found: Option<bool>,
    pub provider_response_id: Option<String>,
    pub provider_conversation_key: Option<String>,
    pub base_checkpoint_event_id: Option<i64>,
    pub upstream_redaction_enabled: bool,
    pub upstream_redacted_request_json: Option<Value>,
    pub upstream_restore_session: Option<UpstreamRedactionSession>,
    /// Issue #564 Task 2: only this flag authorizes deleting the persisted
    /// conversation redaction session; a missing session by itself is logged
    /// and left alone.
    pub upstream_redaction_reset: bool,
    pub response_prompt: Option<String>,
    pub response_raw_body: Option<String>,
    pub response_capture_truncated: bool,
    pub upstream_error_body: Option<String>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub failure_family: Option<RequestFailureFamily>,
    pub mcp_bearer_token_slot: Option<i16>,
    pub mcp_provider_usage_count: Option<i64>,
    pub mcp_provider_cost_usd: Option<String>,
    pub route_selection_reason: RouteSelectionReason,
    /// Issue #546: route target `thinking_effort_override` snapshot taken when
    /// the request was routed; `None` means no override.
    pub applied_thinking_effort_override: Option<String>,
    pub owner_worker_id: Option<uuid::Uuid>,
    pub lease_expires_at: Option<DateTime<Utc>>,
    pub last_heartbeat_at: Option<DateTime<Utc>>,
    /// The group, ingress and processor of the persisted request record. The
    /// runtime funnel stamps the attribution bound to its link; the legacy
    /// relay and the standalone path leave it absent.
    pub node_attribution: Option<db::NodeAttribution>,
}

impl UsageLog {
    pub fn ai_request(
        request_id: uuid::Uuid,
        metadata: UsageRequestMetadata,
        model: Option<String>,
    ) -> Self {
        Self::base(
            db::UsageEventKind::Request,
            db::RequestRecordCategory::Ai,
            request_id,
            metadata,
            model,
        )
    }

    pub fn mcp_request(
        request_id: uuid::Uuid,
        metadata: UsageRequestMetadata,
        server_name: Option<String>,
        protocol_method: Option<String>,
        operation_name: Option<String>,
    ) -> Self {
        Self::base(
            db::UsageEventKind::Request,
            db::RequestRecordCategory::Mcp,
            request_id,
            metadata,
            None,
        )
        .with_mcp_context(None, server_name, protocol_method, operation_name)
    }

    fn base(
        event_kind: db::UsageEventKind,
        request_category: db::RequestRecordCategory,
        request_id: uuid::Uuid,
        metadata: UsageRequestMetadata,
        model: Option<String>,
    ) -> Self {
        Self {
            event_kind,
            request_category,
            request_state: db::RequestRecordState::Received,
            request_id,
            created_at: metadata.created_at.unwrap_or_else(Utc::now),
            user_id: metadata.user_id,
            client_key_id: metadata.client_key_id,
            client_key_label: metadata.client_key_label,
            request_user_agent: metadata.request_user_agent,
            endpoint_id: None,
            endpoint_key_id: None,
            endpoint_key_label: None,
            model_route_rule_id: None,
            mcp_server_id: None,
            mcp_server_name: None,
            mcp_protocol_method: None,
            mcp_operation_name: None,
            path: metadata.path,
            http_request_content_encoding: metadata.http_request_content_encoding,
            http_request_compressed: metadata.http_request_compressed,
            http_request_compressed_bytes: metadata.http_request_compressed_bytes,
            http_request_decompressed_bytes: metadata.http_request_decompressed_bytes,
            http_request_compression_ratio: metadata.http_request_compression_ratio,
            model: model.clone(),
            requested_model: model,
            upstream_model: None,
            status: None,
            ok: None,
            duration_ms: None,
            ttft_ms: None,
            usage: TokenUsage::default(),
            conversation_id: metadata.conversation_id,
            parent_event_id: metadata.parent_event_id,
            conversation_seq: metadata.conversation_seq,
            conversation_source: metadata.conversation_source,
            storage_sanitized: metadata.storage_sanitized,
            storage_sanitized_nul_count: metadata.storage_sanitized_nul_count,
            redaction: metadata.redaction,
            client_installation_id: metadata.client_installation_id,
            session_header_id: metadata.session_header_id,
            session_parent_id: metadata.session_parent_id,
            normalized_item_count: metadata.normalized_item_count,
            normalized_chain_hash: metadata.normalized_chain_hash,
            normalized_first_ref_hash: metadata.normalized_first_ref_hash,
            normalized_last_ref_hash: metadata.normalized_last_ref_hash,
            request_storage_mode: metadata.request_storage_mode,
            request_full_json: metadata.request_full_json.map(Box::new),
            request_delta_json: metadata.request_delta_json,
            snapshot_prompt_refs_json: metadata.snapshot_prompt_refs_json,
            request_raw_json: metadata.request_raw_json,
            request_has_previous_response_id: metadata.request_has_previous_response_id,
            request_previous_response_id: metadata.request_previous_response_id,
            request_previous_response_parent_found: metadata.request_previous_response_parent_found,
            request_conversation_key: metadata.request_conversation_key,
            request_conversation_parent_found: metadata.request_conversation_parent_found,
            provider_response_id: None,
            provider_conversation_key: None,
            base_checkpoint_event_id: metadata.base_checkpoint_event_id,
            upstream_redaction_enabled: metadata.upstream_redaction_enabled,
            upstream_redacted_request_json: metadata.upstream_redacted_request_json,
            upstream_restore_session: metadata.upstream_restore_session,
            upstream_redaction_reset: metadata.upstream_redaction_reset,
            response_prompt: None,
            response_raw_body: None,
            response_capture_truncated: false,
            upstream_error_body: None,
            error_code: None,
            error_message: None,
            failure_family: None,
            mcp_bearer_token_slot: None,
            mcp_provider_usage_count: None,
            mcp_provider_cost_usd: None,
            route_selection_reason: RouteSelectionReason::Default,
            applied_thinking_effort_override: metadata.applied_thinking_effort_override,
            owner_worker_id: metadata.owner_worker_id,
            lease_expires_at: metadata.lease_expires_at,
            last_heartbeat_at: metadata.last_heartbeat_at,
            node_attribution: None,
        }
    }

    pub fn with_state(
        mut self,
        event_kind: db::UsageEventKind,
        request_state: db::RequestRecordState,
    ) -> Self {
        self.event_kind = event_kind;
        self.request_state = request_state;
        self
    }

    pub fn with_route(
        mut self,
        endpoint_id: Option<uuid::Uuid>,
        model_route_rule_id: Option<uuid::Uuid>,
    ) -> Self {
        self.endpoint_id = endpoint_id;
        self.model_route_rule_id = model_route_rule_id;
        self
    }

    pub fn with_endpoint_key(
        mut self,
        endpoint_key_id: Option<uuid::Uuid>,
        endpoint_key_label: Option<String>,
    ) -> Self {
        self.endpoint_key_id = endpoint_key_id;
        self.endpoint_key_label = endpoint_key_label;
        self
    }

    pub fn with_mcp_context(
        mut self,
        mcp_server_id: Option<uuid::Uuid>,
        mcp_server_name: Option<String>,
        mcp_protocol_method: Option<String>,
        mcp_operation_name: Option<String>,
    ) -> Self {
        self.mcp_server_id = mcp_server_id;
        self.mcp_server_name = mcp_server_name;
        self.mcp_protocol_method = mcp_protocol_method;
        self.mcp_operation_name = mcp_operation_name;
        self
    }

    pub fn with_model(mut self, model: Option<String>) -> Self {
        if model.is_some() {
            self.model = model;
        }
        self
    }

    pub fn with_upstream_model(mut self, model: Option<String>) -> Self {
        if model.is_some() {
            self.upstream_model = model;
        }
        self
    }

    pub fn with_status(
        mut self,
        status: Option<i32>,
        ok: Option<bool>,
        duration_ms: Option<i64>,
        ttft_ms: Option<i64>,
    ) -> Self {
        self.status = status;
        self.ok = ok;
        self.duration_ms = duration_ms;
        self.ttft_ms = ttft_ms;
        self
    }

    pub fn with_usage(mut self, usage: TokenUsage) -> Self {
        self.usage = usage;
        self
    }

    pub fn with_response(
        mut self,
        provider_response_id: Option<String>,
        provider_conversation_key: Option<String>,
        response_prompt: Option<String>,
        response_raw_body: Option<String>,
    ) -> Self {
        self.provider_response_id = provider_response_id;
        self.provider_conversation_key = provider_conversation_key;
        self.response_prompt = response_prompt;
        self.response_raw_body = response_raw_body;
        self
    }

    pub fn with_response_capture_truncated(mut self, truncated: bool) -> Self {
        self.response_capture_truncated = truncated;
        self
    }

    pub fn with_request_raw_json(mut self, request_raw_json: Option<Value>) -> Self {
        self.request_raw_json = request_raw_json;
        self
    }

    pub fn with_upstream_redaction(
        mut self,
        upstream_redaction_enabled: bool,
        upstream_redacted_request_json: Option<Value>,
        upstream_restore_session: Option<UpstreamRedactionSession>,
    ) -> Self {
        self.upstream_redaction_enabled = upstream_redaction_enabled;
        self.upstream_redacted_request_json = upstream_redacted_request_json;
        self.upstream_restore_session = upstream_restore_session;
        self
    }

    /// Issue #564 Task 2: mark this record as proof that the persisted
    /// conversation redaction session must be dropped (upstream redaction
    /// explicitly disabled, or a policy-generation mismatch).
    pub fn with_upstream_redaction_reset(mut self, reset: bool) -> Self {
        self.upstream_redaction_reset = reset;
        self
    }

    pub fn with_error(
        mut self,
        error_code: Option<String>,
        error_message: Option<String>,
        upstream_error_body: Option<String>,
    ) -> Self {
        self.error_code = error_code;
        self.error_message = error_message;
        self.upstream_error_body = upstream_error_body;
        self
    }

    pub fn with_failure_family(mut self, failure_family: Option<RequestFailureFamily>) -> Self {
        self.failure_family = failure_family;
        self
    }

    pub fn with_mcp_token_slot(mut self, mcp_bearer_token_slot: Option<i16>) -> Self {
        self.mcp_bearer_token_slot = mcp_bearer_token_slot;
        self
    }

    pub fn with_mcp_provider_usage(
        mut self,
        mcp_provider_usage_count: Option<i64>,
        mcp_provider_cost_usd: Option<String>,
    ) -> Self {
        self.mcp_provider_usage_count = mcp_provider_usage_count;
        self.mcp_provider_cost_usd = mcp_provider_cost_usd;
        self
    }

    pub fn with_route_selection(mut self, route_selection_reason: RouteSelectionReason) -> Self {
        self.route_selection_reason = route_selection_reason;
        self
    }

    /// Issue #546: attach the route target override snapshot taken at request
    /// time. `None` keeps the column NULL (single-value display).
    pub fn with_applied_thinking_effort_override(
        mut self,
        applied_thinking_effort_override: Option<String>,
    ) -> Self {
        self.applied_thinking_effort_override = applied_thinking_effort_override;
        self
    }

    pub fn with_worker_lease(
        mut self,
        owner_worker_id: Option<uuid::Uuid>,
        lease_expires_at: Option<DateTime<Utc>>,
        last_heartbeat_at: Option<DateTime<Utc>>,
    ) -> Self {
        self.owner_worker_id = owner_worker_id;
        self.lease_expires_at = lease_expires_at;
        self.last_heartbeat_at = last_heartbeat_at;
        self
    }

    pub fn with_node_attribution(mut self, node_attribution: Option<db::NodeAttribution>) -> Self {
        self.node_attribution = node_attribution;
        self
    }
}
