ALTER TABLE mcp_servers
    DROP CONSTRAINT IF EXISTS ck_mcp_server_provider_kind;

ALTER TABLE mcp_servers
    ADD CONSTRAINT ck_mcp_server_provider_kind
    CHECK (provider_kind IN ('generic', 'minimax', 'context7', 'firecrawl', 'deepseek', 'parallel'));

CREATE OR REPLACE FUNCTION mcp_oauth_revoke_on_config_change()
RETURNS TRIGGER AS $$
BEGIN
    IF NEW.url IS DISTINCT FROM OLD.url
        OR NEW.auth_mode IS DISTINCT FROM OLD.auth_mode
        OR NEW.scope IS DISTINCT FROM OLD.scope
        OR NEW.owner_user_id IS DISTINCT FROM OLD.owner_user_id
        OR NEW.transport IS DISTINCT FROM OLD.transport
        OR NEW.proxy_url IS DISTINCT FROM OLD.proxy_url
        OR NEW.provider_kind IS DISTINCT FROM OLD.provider_kind
    THEN
        DELETE FROM mcp_oauth_states WHERE server_id = OLD.server_id;
        DELETE FROM mcp_oauth_credentials WHERE server_id = OLD.server_id;
        DELETE FROM mcp_oauth_leases WHERE server_id = OLD.server_id;
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;
