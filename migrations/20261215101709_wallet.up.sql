CREATE TABLE wallets (
    user_id bigint PRIMARY KEY,
    balance bigint NOT NULL DEFAULT 0,
    reserved bigint NOT NULL DEFAULT 0 CHECK (reserved >= 0)
);

CREATE TABLE wallet_ledger (
    entry_id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    user_id bigint NOT NULL,
    operation_id uuid NOT NULL,
    kind text NOT NULL,
    delta bigint NOT NULL,
    balance_before bigint NOT NULL,
    balance_after bigint NOT NULL CHECK (balance_after = balance_before + delta),
    actor_id bigint,
    reason text NOT NULL CHECK (btrim(reason) <> ''),
    request_id uuid UNIQUE,
    breakdown jsonb,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CHECK ((kind IN ('credit', 'debit') AND actor_id IS NOT NULL AND request_id IS NULL
            AND breakdown IS NULL AND ((kind = 'credit' AND delta > 0)
                OR (kind = 'debit' AND delta < 0 AND balance_after >= 0)))
        OR (kind = 'consumption' AND delta < 0 AND request_id IS NOT NULL
            AND operation_id = request_id AND breakdown IS NOT NULL))
);
CREATE UNIQUE INDEX wallet_manual_operation ON wallet_ledger(operation_id) WHERE kind <> 'consumption';
CREATE INDEX wallet_statement ON wallet_ledger(user_id, entry_id DESC);

CREATE FUNCTION reject_wallet_ledger_change() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'wallet ledger is append-only';
END;
$$;
CREATE TRIGGER wallet_ledger_immutable BEFORE UPDATE OR DELETE OR TRUNCATE ON wallet_ledger
FOR EACH STATEMENT EXECUTE FUNCTION reject_wallet_ledger_change();
