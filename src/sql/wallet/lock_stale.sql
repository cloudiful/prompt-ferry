SELECT price, hold, created_at, updated_at < now() - interval '24 hours' AS "expired!"
FROM wallet_requests r
WHERE request_id = $1 AND user_id = $2 AND state = 'held' AND updated_at = $3
  AND NOT EXISTS (
      SELECT 1 FROM request_record_leases l
      WHERE l.request_id = r.request_id AND l.lease_expires_at > now()
  )
FOR UPDATE SKIP LOCKED
