UPDATE mcp_oauth_credentials c
SET refresh_started_at = NULL, refresh_error = $6, refresh_failures = refresh_failures + 1,
    next_refresh_at = CASE WHEN $7::bigint IS NOT NULL THEN now() + interval '1 second' *
        greatest($7, least(3600, 60 * (1 << least(refresh_failures, 6)))) END
WHERE c.server_id = $1 AND c.owner_user_id = $2 AND c.connection_id = $3 AND c.generation = $4
  AND c.refresh_started_at IS NOT NULL
  AND EXISTS (SELECT FROM mcp_oauth_leases l WHERE l.server_id = c.server_id AND l.owner_user_id = c.owner_user_id
      AND l.connection_id = c.connection_id AND l.generation = c.generation AND l.lease_owner = $5 AND l.expires_at > clock_timestamp())
