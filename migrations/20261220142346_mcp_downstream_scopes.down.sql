DROP INDEX IF EXISTS mcp_downstream_client_resource;
ALTER TABLE mcp_downstream_grants
    DROP COLUMN IF EXISTS last_used_at,
    DROP COLUMN IF EXISTS authorized_at,
    DROP COLUMN IF EXISTS policy,
    DROP COLUMN IF EXISTS scope,
    DROP COLUMN IF EXISTS requested_scope;
