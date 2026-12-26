SET LOCAL lock_timeout = '3s';
DO $$
DECLARE
    kind_check name;
BEGIN
    SELECT c.conname INTO STRICT kind_check
    FROM pg_constraint c
    JOIN pg_attribute a ON a.attrelid = c.conrelid AND a.attnum = ANY(c.conkey)
    WHERE c.conrelid = 'wallet_ledger'::regclass AND c.contype = 'c' AND a.attname = 'kind';
    EXECUTE format('ALTER TABLE wallet_ledger DROP CONSTRAINT %I', kind_check);
END $$;
ALTER TABLE wallet_ledger ADD CONSTRAINT wallet_ledger_kind CHECK (
    (account_id IS NULL AND source_entry_id IS NULL AND (
        (kind IN ('credit', 'debit') AND actor_id IS NOT NULL AND request_id IS NULL
            AND breakdown IS NULL AND ((kind = 'credit' AND delta > 0)
                OR (kind = 'debit' AND delta < 0 AND balance_after >= 0)))
        OR (kind = 'consumption' AND delta < 0 AND request_id IS NOT NULL
            AND operation_id = request_id AND breakdown IS NOT NULL)))
    OR (kind = 'contribution_income' AND delta > 0 AND account_id IS NOT NULL
        AND source_entry_id IS NOT NULL AND actor_id IS NULL
        AND request_id IS NULL AND breakdown IS NULL)
) NOT VALID;
