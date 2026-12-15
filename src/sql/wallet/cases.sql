SELECT user_id, request_id, state, created_at, price, detail, hold
FROM wallet_requests
WHERE state IN ('held','review') OR (detail->>'shortfall')::bigint > 0
ORDER BY created_at DESC, request_id DESC LIMIT 20 OFFSET $1
