DROP VIEW mcp_oauth_eligible;
ALTER TABLE mcp_oauth_credentials
    DROP COLUMN renewal_enabled,
    DROP COLUMN last_refreshed_at,
    DROP COLUMN next_refresh_at,
    DROP COLUMN refresh_failures,
    DROP COLUMN refresh_error,
    DROP COLUMN refresh_started_at;
