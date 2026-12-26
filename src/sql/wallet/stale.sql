WITH pending AS MATERIALIZED (
    SELECT user_id, request_id, updated_at, created_at
    FROM wallet_requests r
    WHERE state = 'held'
      AND (updated_at, request_id) > (COALESCE($1::timestamptz, '-infinity'), $2)
      AND updated_at < greatest($3::timestamptz, now() - interval '24 hours')
      AND NOT EXISTS (
          SELECT 1 FROM request_record_leases l
          WHERE l.request_id = r.request_id AND l.lease_expires_at > now()
      )
    ORDER BY updated_at, request_id
    LIMIT 100
)
SELECT user_id AS "user_id!", request_id AS "request_id!", updated_at AS "updated_at!",
       (updated_at < now() - interval '24 hours' OR EXISTS (
           SELECT 1 FROM request_records rr
           WHERE rr.request_id = p.request_id AND rr.event_kind = 'request'
             AND rr.created_at BETWEEN p.created_at - interval '24 hours' AND p.created_at + interval '24 hours'
             AND rr.request_state = 'aborted' AND rr.user_id = p.user_id
             AND rr.abort_reason IN ('valkey_lease_missing', 'worker_lease_expired')
             AND rr.abort_response_started IS NULL AND rr.ok IS FALSE AND rr.status IS NULL
             AND rr.duration_ms IS NULL AND rr.input_tokens IS NULL AND rr.output_tokens IS NULL
             AND rr.total_tokens IS NULL AND rr.cached_tokens IS NULL
             AND rr.cache_read_tokens IS NULL AND rr.cache_write_tokens IS NULL
       )) AS "candidate!"
FROM pending p
ORDER BY updated_at, request_id
