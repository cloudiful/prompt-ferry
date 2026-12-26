SELECT entry_id, user_id, operation_id, kind, delta, balance_before, balance_after,
       actor_id, reason, request_id, breakdown, created_at, account_id
FROM wallet_ledger
WHERE user_id = $1 AND ($2::bigint IS NULL OR entry_id < $2)
ORDER BY entry_id DESC LIMIT $3
