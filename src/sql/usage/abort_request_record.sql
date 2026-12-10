WITH active AS (
    SELECT event_id, request_id, request_state
    FROM request_records
    WHERE request_id = $1
      AND created_at = $5
      AND event_kind = 'request'
      AND request_state IN ('received', 'upstream_processing')
    FOR UPDATE
), cleaned AS (
    DELETE FROM request_record_leases lease
    USING active
    WHERE lease.request_id = active.request_id
)
UPDATE request_records rr
SET
    request_state = 'aborted',
    ok = FALSE,
    error_code = COALESCE(error_code, 'request_aborted'),
    error_message = COALESCE(error_message, $2),
    abort_reason = $3,
    abort_from_state = active.request_state,
    abort_response_started = $4,
    updated_at = NOW()
FROM active
WHERE rr.event_id = active.event_id
  AND rr.request_id = $1
  AND rr.created_at = $5
  AND rr.event_kind = 'request'
  AND rr.request_state IN ('received', 'upstream_processing')
