ALTER TABLE mcp_oauth_credentials
    ADD COLUMN renewal_enabled boolean NOT NULL DEFAULT true,
    ADD COLUMN last_refreshed_at timestamptz,
    ADD COLUMN next_refresh_at timestamptz,
    ADD COLUMN refresh_failures integer NOT NULL DEFAULT 0,
    ADD COLUMN refresh_error text,
    ADD COLUMN refresh_started_at timestamptz;

UPDATE mcp_oauth_credentials
SET next_refresh_at = greatest(updated_at + interval '30 seconds',
    expires_at - least(interval '30 minutes', (expires_at - updated_at) * (0.20 + random() * 0.02)))
WHERE expires_at IS NOT NULL;

CREATE VIEW mcp_oauth_eligible AS
SELECT c.server_id, c.owner_user_id, c.connection_id, c.generation
FROM mcp_oauth_credentials c
JOIN mcp_servers s ON s.server_id = c.server_id
JOIN users u ON u.user_id = c.owner_user_id
WHERE s.enabled AND s.auth_mode = 'oauth' AND s.transport = 'http' AND u.is_active
  AND ((s.scope = 'user' AND s.owner_user_id = c.owner_user_id)
    OR (s.scope = 'admin' AND s.owner_user_id IS NULL AND u.is_admin AND NOT EXISTS (
        SELECT FROM mcp_oauth_credentials other
        WHERE other.server_id = c.server_id AND other.owner_user_id <> c.owner_user_id)));
