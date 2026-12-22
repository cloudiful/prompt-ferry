ALTER TABLE mcp_servers
    DROP CONSTRAINT IF EXISTS ck_mcp_server_transport;

ALTER TABLE mcp_servers
    ADD CONSTRAINT ck_mcp_server_transport
    CHECK (transport IN ('http', 'stdio', 'builtin_minimax', 'builtin_deepseek'));

ALTER TABLE mcp_servers
    DROP CONSTRAINT IF EXISTS ck_mcp_server_provider_kind;

ALTER TABLE mcp_servers
    ADD CONSTRAINT ck_mcp_server_provider_kind
    CHECK (provider_kind IN ('generic', 'minimax', 'context7', 'firecrawl', 'deepseek'));
