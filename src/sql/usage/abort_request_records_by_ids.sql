WITH target AS (
    SELECT event_id, request_id, request_state
    FROM request_records
    WHERE event_kind = 'request'
      AND request_state IN ('received', 'upstream_processing')
      AND request_id = $1
      AND created_at = $2
      AND (
          updated_at < $3
          OR updated_at <= NOW() - $4::bigint * interval '1 second'
          OR EXISTS (
              SELECT 1 FROM request_record_leases
              WHERE request_id = $1 AND lease_expires_at <= NOW()
          )
      )
      AND NOT EXISTS (
          SELECT 1 FROM request_record_leases
          WHERE request_id = $1 AND lease_expires_at > NOW()
      )
    FOR UPDATE
), cleaned AS (
    DELETE FROM request_record_leases lease
    USING target
    WHERE lease.request_id = target.request_id
)
UPDATE request_records rr
SET
    request_state = 'aborted',
    ok = FALSE,
    error_code = COALESCE(rr.error_code, 'request_aborted'),
    error_message = COALESCE(rr.error_message, 'request Valkey lease was missing before completion'),
    abort_reason = 'valkey_lease_missing',
    abort_from_state = target.request_state,
    abort_response_started = NULL,
    updated_at = NOW()
FROM target
WHERE rr.event_id = target.event_id
  AND rr.request_id = $1
  AND rr.created_at = $2
  AND rr.event_kind = 'request'
  AND rr.request_state IN ('received', 'upstream_processing')
