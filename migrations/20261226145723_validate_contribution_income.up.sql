SET LOCAL lock_timeout = '3s';
ALTER TABLE wallet_ledger VALIDATE CONSTRAINT wallet_ledger_kind;
