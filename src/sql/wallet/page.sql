SELECT * FROM wallet_ledger
WHERE user_id = $1 AND ($2::bigint IS NULL OR entry_id < $2)
ORDER BY entry_id DESC LIMIT $3
