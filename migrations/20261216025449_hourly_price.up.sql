ALTER TABLE model_prices
    ADD COLUMN per_hour bigint CHECK (per_hour >= 0),
    DROP CONSTRAINT model_prices_check,
    ADD CONSTRAINT model_prices_check CHECK (
        (mode = 'per_hour' AND per_hour IS NOT NULL AND per_call IS NULL AND input IS NULL
            AND output IS NULL AND cache_read IS NULL AND cache_write IS NULL)
        OR (mode = 'per_call' AND per_hour IS NULL AND per_call IS NOT NULL AND input IS NULL
            AND output IS NULL AND cache_read IS NULL AND cache_write IS NULL)
        OR (mode = 'tokens' AND per_hour IS NULL AND per_call IS NULL AND input IS NOT NULL AND output IS NOT NULL)
    );
