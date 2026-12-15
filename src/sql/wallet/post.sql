WITH updated AS (
    UPDATE wallets SET balance = $2
    WHERE user_id = $1 AND balance = $3 AND reserved = $4
    RETURNING user_id
)
INSERT INTO wallet_ledger(user_id, balance_after, balance_before, operation_id, kind, delta, actor_id, reason, request_id, breakdown)
SELECT user_id, $2, $3, $5, $6, $7, $8, $9, $10, $11 FROM updated
RETURNING *
