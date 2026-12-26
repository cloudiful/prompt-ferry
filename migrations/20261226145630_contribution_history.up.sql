-- no-transaction
CREATE INDEX CONCURRENTLY wallet_contribution_history
    ON wallet_ledger(user_id, account_id, created_at DESC) INCLUDE (delta)
    WHERE kind = 'contribution_income';
