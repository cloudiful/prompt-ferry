SELECT u.user_id, u.login_name, COALESCE(w.balance,0) AS "balance!"
FROM users u LEFT JOIN wallets w USING (user_id)
ORDER BY u.user_id LIMIT 20 OFFSET $1
