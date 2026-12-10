SELECT event_id
FROM request_records
WHERE request_id = $1
  AND created_at = $2
  AND event_kind = 'request'
  AND request_state IN ('received', 'upstream_processing')
FOR UPDATE
