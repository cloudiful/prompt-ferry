CREATE TABLE IF NOT EXISTS cache_alert_state (
    conversation_id UUID NOT NULL,
    last_alerted_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    last_cache_rate DOUBLE PRECISION NOT NULL,
    last_turns INTEGER NOT NULL,
    channel TEXT NOT NULL DEFAULT 'dingtalk',
    CONSTRAINT ck_cache_alert_state_channel CHECK (channel IN ('dingtalk', 'smtp')),
    PRIMARY KEY (conversation_id, channel)
);
