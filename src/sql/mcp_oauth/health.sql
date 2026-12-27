SELECT renewal_enabled, last_refreshed_at, next_refresh_at, refresh_failures, refresh_error,
    refresh_started_at
FROM mcp_oauth_credentials
WHERE server_id = $1 AND owner_user_id = $2 AND connection_id = $3 AND generation = $4
