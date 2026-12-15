CREATE TABLE model_prices (
    version_id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    model text COLLATE "C" NOT NULL CHECK (model <> '' AND model = btrim(model)),
    actor_id bigint NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    mode text NOT NULL,
    per_call bigint CHECK (per_call >= 0),
    input bigint CHECK (input >= 0),
    output bigint CHECK (output >= 0),
    cache_read bigint CHECK (cache_read >= 0),
    cache_write bigint CHECK (cache_write >= 0),
    CHECK ((mode = 'per_call' AND per_call IS NOT NULL AND input IS NULL AND output IS NULL
            AND cache_read IS NULL AND cache_write IS NULL)
        OR (mode = 'tokens' AND per_call IS NULL AND input IS NOT NULL AND output IS NOT NULL))
);
CREATE INDEX model_price_history ON model_prices(model, version_id DESC);

CREATE FUNCTION reject_model_price_change() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'model prices are append-only';
END;
$$;
CREATE TRIGGER model_prices_immutable BEFORE UPDATE OR DELETE OR TRUNCATE ON model_prices
FOR EACH STATEMENT EXECUTE FUNCTION reject_model_price_change();
