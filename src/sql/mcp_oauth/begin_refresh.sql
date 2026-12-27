UPDATE mcp_oauth_credentials c SET refresh_started_at = now()
WHERE c.server_id = $1 AND c.owner_user_id = $2 AND c.connection_id = $3 AND c.generation = $4
  AND c.config_fingerprint = $5 AND c.refresh_started_at IS NULL
  AND (c.refresh_error IS NULL OR c.next_refresh_at <= now())
  AND (NOT $7 OR (c.renewal_enabled AND c.expires_at IS NOT NULL AND c.next_refresh_at <= now()))
  AND EXISTS (SELECT FROM mcp_oauth_eligible e WHERE e.server_id = c.server_id AND e.owner_user_id = c.owner_user_id)
  AND EXISTS (SELECT FROM mcp_oauth_leases l WHERE l.server_id = c.server_id AND l.owner_user_id = c.owner_user_id
      AND l.connection_id = c.connection_id AND l.generation = c.generation AND l.lease_owner = $6 AND l.expires_at > clock_timestamp())
