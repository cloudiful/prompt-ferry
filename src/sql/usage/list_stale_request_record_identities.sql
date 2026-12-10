SELECT rr.request_id AS "request_id!", rr.created_at
FROM request_records rr
JOIN request_record_leases lease ON lease.request_id = rr.request_id
WHERE rr.event_kind = 'request'
  AND rr.request_state IN ('received', 'upstream_processing')
  AND rr.request_id IS NOT NULL
  AND lease.lease_expires_at <= NOW()
