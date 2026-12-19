CREATE TABLE IF NOT EXISTS openrouter_catalog_sources (
    source text PRIMARY KEY,
    catalog jsonb NOT NULL,
    fetched_at timestamp with time zone NOT NULL,
    updated_at timestamp with time zone NOT NULL DEFAULT CURRENT_TIMESTAMP
);
