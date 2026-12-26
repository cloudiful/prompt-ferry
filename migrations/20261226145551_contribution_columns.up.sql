SET LOCAL lock_timeout = '3s';
ALTER TABLE wallet_ledger
    ADD COLUMN account_id uuid,
    ADD COLUMN source_entry_id bigint;
