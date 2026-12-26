SELECT entry_id, user_id, operation_id, kind, delta, balance_before, balance_after,
       actor_id, reason, request_id, breakdown, created_at, account_id
FROM wallet_ledger
WHERE operation_id = $1 AND kind IN ('credit', 'debit')
