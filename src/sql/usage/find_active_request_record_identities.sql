SELECT request_id AS "request_id!", created_at
FROM request_records
WHERE request_id = $1
  AND event_kind = 'request'
  AND request_state IN ('received', 'upstream_processing')
