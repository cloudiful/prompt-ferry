DELETE FROM mcp_downstream_grants;
ALTER TABLE mcp_downstream_grants
    ADD COLUMN requested_scope text NOT NULL DEFAULT '',
    ADD COLUMN scope text NOT NULL DEFAULT '',
    ADD COLUMN policy jsonb,
    ADD COLUMN authorized_at timestamptz,
    ADD COLUMN last_used_at timestamptz;
CREATE INDEX mcp_downstream_client_resource
    ON mcp_downstream_grants(issuer, user_id, client_id, resource);
