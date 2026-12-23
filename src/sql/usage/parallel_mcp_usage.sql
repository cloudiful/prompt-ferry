SELECT
    COUNT(*)::BIGINT AS "total_request_count!",
    COUNT(*) FILTER (
        WHERE rr.mcp_provider_usage_count IS NOT NULL
          AND rr.mcp_provider_cost_usd IS NOT NULL
    )::BIGINT AS "reported_request_count!",
    (
        SUM(rr.mcp_provider_cost_usd) FILTER (
            WHERE rr.mcp_provider_usage_count IS NOT NULL
              AND rr.mcp_provider_cost_usd IS NOT NULL
        )
    )::TEXT AS reported_cost_usd
FROM request_records rr
WHERE rr.event_kind = 'request'
  AND rr.request_category = 'mcp'
  AND (
      rr.mcp_server_name IS NOT NULL
      OR rr.mcp_server_id IS NOT NULL
  )
  AND ($1::BIGINT IS NULL OR rr.user_id = $1)
  AND rr.mcp_server_id = $2
