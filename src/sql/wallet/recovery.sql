SELECT CASE WHEN request_state = 'aborted'
                 AND user_id = $4
                 AND abort_reason IN ('valkey_lease_missing', 'worker_lease_expired')
                 AND abort_response_started IS NULL
                 AND ok IS FALSE AND status IS NULL
                 AND duration_ms IS NULL
                 AND input_tokens IS NULL AND output_tokens IS NULL AND total_tokens IS NULL
                 AND cached_tokens IS NULL AND cache_read_tokens IS NULL AND cache_write_tokens IS NULL
            THEN abort_reason END AS "reason?"
FROM request_records
WHERE request_id = $1 AND event_kind = 'request'
  AND created_at BETWEEN $2 AND $3
LIMIT 2
FOR UPDATE
