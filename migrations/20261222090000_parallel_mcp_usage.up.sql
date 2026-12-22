ALTER TABLE public.request_records
    ADD COLUMN mcp_provider_usage_count BIGINT,
    ADD COLUMN mcp_provider_cost_usd NUMERIC;

ALTER TABLE public.request_records
    ADD CONSTRAINT ck_request_records_mcp_provider_usage_count
    CHECK (
        mcp_provider_usage_count IS NULL
        OR (mcp_provider_usage_count >= 0 AND mcp_provider_usage_count <= 1000000)
    );

ALTER TABLE public.request_records
    ADD CONSTRAINT ck_request_records_mcp_provider_cost_usd
    CHECK (
        mcp_provider_cost_usd IS NULL
        OR (mcp_provider_cost_usd >= 0 AND mcp_provider_cost_usd <= 1000000)
    );
