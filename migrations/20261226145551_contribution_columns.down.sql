SET LOCAL lock_timeout = '3s';
ALTER TABLE wallet_ledger
    DROP COLUMN source_entry_id,
    DROP COLUMN account_id;
