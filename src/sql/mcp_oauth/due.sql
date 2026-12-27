SELECT c.server_id, c.owner_user_id, c.connection_id, c.generation
FROM mcp_oauth_credentials c
JOIN mcp_oauth_eligible e USING (server_id, owner_user_id, connection_id, generation)
WHERE c.renewal_enabled AND c.expires_at IS NOT NULL AND c.next_refresh_at <= now()
    AND c.refresh_started_at IS NULL
ORDER BY c.server_id <= $1, c.server_id
LIMIT 32
