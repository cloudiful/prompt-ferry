UPDATE mcp_oauth_credentials c SET renewal_enabled = $5
FROM mcp_servers s, users viewer, users grantor
WHERE c.server_id = $1 AND c.owner_user_id = $2 AND c.connection_id = $3 AND c.config_fingerprint = $4
  AND s.server_id = c.server_id AND s.auth_mode = 'oauth' AND s.transport = 'http'
  AND viewer.user_id = $6 AND viewer.is_active AND grantor.user_id = c.owner_user_id AND grantor.is_active
  AND ((s.scope = 'user' AND s.owner_user_id = viewer.user_id AND c.owner_user_id = viewer.user_id)
    OR (s.scope = 'admin' AND s.owner_user_id IS NULL AND viewer.is_admin AND grantor.is_admin
        AND NOT EXISTS (SELECT FROM mcp_oauth_credentials other WHERE other.server_id = c.server_id AND other.owner_user_id <> c.owner_user_id)))
