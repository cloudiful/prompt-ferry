CREATE TABLE wallet_requests (
    request_id uuid PRIMARY KEY,
    user_id bigint NOT NULL,
    price jsonb NOT NULL,
    hold bigint NOT NULL CHECK (hold > 0),
    state text NOT NULL DEFAULT 'held' CHECK (state IN ('held','review','released','settled')),
    detail jsonb,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    updated_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE INDEX wallet_requests_pending ON wallet_requests(state, updated_at) WHERE state IN ('held','review');
CREATE INDEX wallet_requests_user ON wallet_requests(user_id, created_at DESC);
