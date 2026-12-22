-- Issue #277 Phase P7: request metadata only. The four content columns moved
-- to `request_record_content`, keyed by the same `(event_id, created_at)`.
-- `created_at` arrives as a bind parameter (the in-memory request record owns
-- it) because it is both the partition key and part of every arbiter.
-- `created_at` is returned with the canonical `event_id` so the caller can
-- reuse it without a second lookup across the daily partitions.
INSERT INTO request_records(
    created_at, event_kind, request_category, request_state, request_id, user_id, client_key_label, request_user_agent, endpoint_id, endpoint_key_id, endpoint_key_label, model_route_rule_id, mcp_server_id, mcp_server_name, mcp_protocol_method, mcp_operation_name, path,
    http_request_content_encoding, http_request_compressed, http_request_compressed_bytes, http_request_decompressed_bytes, http_request_compression_ratio,
    model, status, ok, duration_ms, ttft_ms,
    input_tokens, output_tokens, total_tokens, cached_tokens, cache_read_tokens,
    cache_write_tokens, conversation_id, parent_event_id, conversation_seq, conversation_source,
    storage_sanitized, storage_sanitized_nul_count,
    redaction_applied, redaction_findings_count, redaction_replacements_count, redaction_types_json, redaction_fields_json,
    client_installation_id, normalized_item_count, normalized_chain_hash,
    normalized_first_ref_hash, normalized_last_ref_hash, request_storage_mode,
    request_has_previous_response_id,
    request_previous_response_id, request_previous_response_parent_found,
    request_conversation_key, request_conversation_parent_found,
    upstream_redaction_enabled,
    provider_response_id, provider_conversation_key, base_checkpoint_event_id,
    error_code, error_message,
    failure_family, mcp_bearer_token_slot, route_selection_reason, owner_worker_id,
    lease_expires_at, last_heartbeat_at, response_capture_truncated,
    client_key_id, requested_model, upstream_model,
    applied_thinking_effort_override, session_header_id, session_parent_id,
    mcp_provider_usage_count, mcp_provider_cost_usd
)
VALUES (
    $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16,
    $17, $18, $19, $20, $21, $22, $23, $24, $25, $26, $27, $28, $29, $30,
    $31, $32, $33, $34, $35, $36, $37, $38, $39, $40, $41, $42, $43, $44,
    $45, $46, $47, $48, $49, $50, $51, $52, $53, $54, $55, $56, $57, $58,
    $59, $60, $61, $62, $63, $64, $65, $66, $67, $68, $69, $70, $71, $72,
    $73, $74, $75, $76::TEXT::NUMERIC
)
ON CONFLICT (request_id, created_at) WHERE event_kind = 'request'
DO UPDATE SET
    request_state = CASE
        WHEN request_records.request_state = 'aborted' THEN request_records.request_state
        ELSE EXCLUDED.request_state
    END,
    user_id = COALESCE(EXCLUDED.user_id, request_records.user_id),
    client_key_label = COALESCE(EXCLUDED.client_key_label, request_records.client_key_label),
    request_user_agent = COALESCE(EXCLUDED.request_user_agent, request_records.request_user_agent),
    endpoint_id = COALESCE(EXCLUDED.endpoint_id, request_records.endpoint_id),
    endpoint_key_id = COALESCE(EXCLUDED.endpoint_key_id, request_records.endpoint_key_id),
    endpoint_key_label = COALESCE(EXCLUDED.endpoint_key_label, request_records.endpoint_key_label),
    model_route_rule_id = COALESCE(EXCLUDED.model_route_rule_id, request_records.model_route_rule_id),
    mcp_server_id = COALESCE(EXCLUDED.mcp_server_id, request_records.mcp_server_id),
    mcp_server_name = COALESCE(EXCLUDED.mcp_server_name, request_records.mcp_server_name),
    mcp_protocol_method = COALESCE(EXCLUDED.mcp_protocol_method, request_records.mcp_protocol_method),
    mcp_operation_name = COALESCE(EXCLUDED.mcp_operation_name, request_records.mcp_operation_name),
    path = EXCLUDED.path,
    http_request_content_encoding = COALESCE(EXCLUDED.http_request_content_encoding, request_records.http_request_content_encoding),
    http_request_compressed = EXCLUDED.http_request_compressed,
    http_request_compressed_bytes = COALESCE(EXCLUDED.http_request_compressed_bytes, request_records.http_request_compressed_bytes),
    http_request_decompressed_bytes = COALESCE(EXCLUDED.http_request_decompressed_bytes, request_records.http_request_decompressed_bytes),
    http_request_compression_ratio = COALESCE(EXCLUDED.http_request_compression_ratio, request_records.http_request_compression_ratio),
    model = COALESCE(EXCLUDED.model, request_records.model),
    status = COALESCE(EXCLUDED.status, request_records.status),
    ok = COALESCE(EXCLUDED.ok, request_records.ok),
    duration_ms = COALESCE(EXCLUDED.duration_ms, request_records.duration_ms),
    ttft_ms = COALESCE(EXCLUDED.ttft_ms, request_records.ttft_ms),
    input_tokens = COALESCE(EXCLUDED.input_tokens, request_records.input_tokens),
    output_tokens = COALESCE(EXCLUDED.output_tokens, request_records.output_tokens),
    total_tokens = COALESCE(EXCLUDED.total_tokens, request_records.total_tokens),
    cached_tokens = COALESCE(EXCLUDED.cached_tokens, request_records.cached_tokens),
    cache_read_tokens = COALESCE(EXCLUDED.cache_read_tokens, request_records.cache_read_tokens),
    cache_write_tokens = COALESCE(EXCLUDED.cache_write_tokens, request_records.cache_write_tokens),
    conversation_id = COALESCE(EXCLUDED.conversation_id, request_records.conversation_id),
    parent_event_id = COALESCE(EXCLUDED.parent_event_id, request_records.parent_event_id),
    conversation_seq = COALESCE(EXCLUDED.conversation_seq, request_records.conversation_seq),
    conversation_source = COALESCE(NULLIF(EXCLUDED.conversation_source, ''), request_records.conversation_source),
    storage_sanitized = EXCLUDED.storage_sanitized,
    storage_sanitized_nul_count = EXCLUDED.storage_sanitized_nul_count,
    redaction_applied = request_records.redaction_applied OR EXCLUDED.redaction_applied,
    redaction_findings_count = GREATEST(request_records.redaction_findings_count, EXCLUDED.redaction_findings_count),
    redaction_replacements_count = GREATEST(request_records.redaction_replacements_count, EXCLUDED.redaction_replacements_count),
    redaction_types_json = CASE
        WHEN request_records.redaction_types_json IS NULL THEN EXCLUDED.redaction_types_json
        WHEN EXCLUDED.redaction_types_json IS NULL THEN request_records.redaction_types_json
        ELSE (
            SELECT jsonb_agg(DISTINCT value ORDER BY value)
            FROM jsonb_array_elements_text(request_records.redaction_types_json || EXCLUDED.redaction_types_json) AS value
        )
    END,
    redaction_fields_json = CASE
        WHEN request_records.redaction_fields_json IS NULL THEN EXCLUDED.redaction_fields_json
        WHEN EXCLUDED.redaction_fields_json IS NULL THEN request_records.redaction_fields_json
        ELSE (
            SELECT jsonb_agg(DISTINCT value ORDER BY value)
            FROM jsonb_array_elements_text(request_records.redaction_fields_json || EXCLUDED.redaction_fields_json) AS value
        )
    END,
    client_installation_id = COALESCE(EXCLUDED.client_installation_id, request_records.client_installation_id),
    normalized_item_count = COALESCE(EXCLUDED.normalized_item_count, request_records.normalized_item_count),
    normalized_chain_hash = COALESCE(EXCLUDED.normalized_chain_hash, request_records.normalized_chain_hash),
    normalized_first_ref_hash = COALESCE(EXCLUDED.normalized_first_ref_hash, request_records.normalized_first_ref_hash),
    normalized_last_ref_hash = COALESCE(EXCLUDED.normalized_last_ref_hash, request_records.normalized_last_ref_hash),
    request_storage_mode = COALESCE(NULLIF(EXCLUDED.request_storage_mode, ''), request_records.request_storage_mode),
    request_has_previous_response_id = EXCLUDED.request_has_previous_response_id,
    request_previous_response_id = COALESCE(EXCLUDED.request_previous_response_id, request_records.request_previous_response_id),
    request_previous_response_parent_found = COALESCE(EXCLUDED.request_previous_response_parent_found, request_records.request_previous_response_parent_found),
    request_conversation_key = COALESCE(EXCLUDED.request_conversation_key, request_records.request_conversation_key),
    request_conversation_parent_found = COALESCE(EXCLUDED.request_conversation_parent_found, request_records.request_conversation_parent_found),
    upstream_redaction_enabled = request_records.upstream_redaction_enabled OR EXCLUDED.upstream_redaction_enabled,
    provider_response_id = COALESCE(EXCLUDED.provider_response_id, request_records.provider_response_id),
    provider_conversation_key = COALESCE(EXCLUDED.provider_conversation_key, request_records.provider_conversation_key),
    base_checkpoint_event_id = COALESCE(EXCLUDED.base_checkpoint_event_id, request_records.base_checkpoint_event_id),
    error_code = COALESCE(EXCLUDED.error_code, request_records.error_code),
    error_message = COALESCE(EXCLUDED.error_message, request_records.error_message),
    failure_family = COALESCE(EXCLUDED.failure_family, request_records.failure_family),
    mcp_bearer_token_slot = COALESCE(EXCLUDED.mcp_bearer_token_slot, request_records.mcp_bearer_token_slot),
    route_selection_reason = COALESCE(EXCLUDED.route_selection_reason, request_records.route_selection_reason),
    owner_worker_id = COALESCE(EXCLUDED.owner_worker_id, request_records.owner_worker_id),
    lease_expires_at = COALESCE(EXCLUDED.lease_expires_at, request_records.lease_expires_at),
    last_heartbeat_at = COALESCE(EXCLUDED.last_heartbeat_at, request_records.last_heartbeat_at),
    response_capture_truncated = request_records.response_capture_truncated OR EXCLUDED.response_capture_truncated,
    client_key_id = COALESCE(EXCLUDED.client_key_id, request_records.client_key_id),
    requested_model = COALESCE(EXCLUDED.requested_model, request_records.requested_model),
    upstream_model = COALESCE(EXCLUDED.upstream_model, request_records.upstream_model),
    applied_thinking_effort_override = COALESCE(EXCLUDED.applied_thinking_effort_override, request_records.applied_thinking_effort_override),
    session_header_id = COALESCE(EXCLUDED.session_header_id, request_records.session_header_id),
    session_parent_id = COALESCE(EXCLUDED.session_parent_id, request_records.session_parent_id),
    mcp_provider_usage_count = COALESCE(EXCLUDED.mcp_provider_usage_count, request_records.mcp_provider_usage_count),
    mcp_provider_cost_usd = COALESCE(EXCLUDED.mcp_provider_cost_usd, request_records.mcp_provider_cost_usd),
    updated_at = NOW()
RETURNING event_id, created_at
