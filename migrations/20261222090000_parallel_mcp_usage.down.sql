ALTER TABLE public.request_records
    DROP CONSTRAINT IF EXISTS ck_request_records_mcp_provider_usage_count,
    DROP CONSTRAINT IF EXISTS ck_request_records_mcp_provider_cost_usd,
    DROP COLUMN IF EXISTS mcp_provider_usage_count,
    DROP COLUMN IF EXISTS mcp_provider_cost_usd;
