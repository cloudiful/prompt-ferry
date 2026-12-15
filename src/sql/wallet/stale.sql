SELECT user_id, request_id FROM wallet_requests r
WHERE state='held' AND updated_at < now() - interval '24 hours'
AND NOT EXISTS (SELECT 1 FROM request_record_leases l WHERE l.request_id=r.request_id AND l.lease_expires_at > now())
ORDER BY updated_at LIMIT 100
