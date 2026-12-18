WITH expired AS (DELETE FROM mcp_public_clients WHERE expires_at <= now())
DELETE FROM mcp_downstream_grants WHERE expires_at <= now()
