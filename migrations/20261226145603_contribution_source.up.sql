-- no-transaction
CREATE UNIQUE INDEX CONCURRENTLY wallet_contribution_source
    ON wallet_ledger(source_entry_id) WHERE source_entry_id IS NOT NULL;
