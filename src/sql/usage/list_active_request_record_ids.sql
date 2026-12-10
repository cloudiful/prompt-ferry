SELECT request_id AS "request_id!", created_at
FROM request_records
WHERE event_kind = 'request'
  AND request_state IN ('received', 'upstream_processing')
  AND request_id IS NOT NULL
