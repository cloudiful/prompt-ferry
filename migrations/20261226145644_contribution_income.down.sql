SET LOCAL lock_timeout = '3s';
LOCK TABLE wallet_ledger IN ACCESS EXCLUSIVE MODE;
DO $$
BEGIN
    IF EXISTS (SELECT FROM wallet_ledger WHERE kind = 'contribution_income') THEN
        RAISE EXCEPTION 'Cannot remove recorded contribution income';
    END IF;
END $$;
ALTER TABLE wallet_ledger DROP CONSTRAINT wallet_ledger_kind,
    ADD CONSTRAINT wallet_ledger_kind CHECK (
        (kind IN ('credit', 'debit') AND actor_id IS NOT NULL AND request_id IS NULL
            AND breakdown IS NULL AND ((kind = 'credit' AND delta > 0)
                OR (kind = 'debit' AND delta < 0 AND balance_after >= 0)))
        OR (kind = 'consumption' AND delta < 0 AND request_id IS NOT NULL
            AND operation_id = request_id AND breakdown IS NOT NULL)
    ) NOT VALID;
