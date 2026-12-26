WITH periods AS (
    SELECT date_trunc('day', statement_timestamp(), 'Asia/Shanghai') AS today,
           date_trunc('month', statement_timestamp(), 'Asia/Shanghai') AS month_start
)
SELECT account_id AS "account_id?",
       COALESCE(sum(delta), 0)::text AS "total!",
       COALESCE(sum(delta) FILTER (WHERE created_at >= today), 0)::text AS "today!",
       COALESCE(sum(delta) FILTER (WHERE created_at >= month_start), 0)::text AS "month!",
       count(*) AS "count!"
FROM wallet_ledger CROSS JOIN periods
WHERE user_id = $1 AND kind = 'contribution_income'
GROUP BY GROUPING SETS ((account_id), ())
