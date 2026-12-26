WITH periods AS (
    SELECT date_trunc('day', statement_timestamp(), 'Asia/Shanghai') AS today,
           date_trunc('month', statement_timestamp(), 'Asia/Shanghai') AS month_start
)
SELECT COALESCE((SELECT balance FROM wallets WHERE user_id = $1), 0) AS "balance!",
       COALESCE((SELECT reserved FROM wallets WHERE user_id = $1), 0) AS "reserved!",
       COALESCE(sum(delta) FILTER (WHERE kind = 'credit'), 0)::text AS "credits!",
       COALESCE(sum(delta) FILTER (WHERE kind = 'contribution_income'), 0)::text AS "contribution_income!",
       COALESCE(-sum(delta) FILTER (WHERE kind = 'debit'), 0)::text AS "manual_debits!",
       COALESCE(-sum(delta) FILTER (WHERE kind = 'consumption'), 0)::text AS "consumption!",
       COALESCE(-sum(delta) FILTER (WHERE kind = 'consumption' AND created_at >= today), 0)::text AS "consumption_today!",
       COALESCE(-sum(delta) FILTER (WHERE kind = 'consumption' AND created_at >= month_start), 0)::text AS "consumption_month!"
FROM wallet_ledger CROSS JOIN periods WHERE user_id = $1
