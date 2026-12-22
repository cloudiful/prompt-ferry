SELECT scope,
    owner_user_id,
    auth_mode,
    transport,
    url,
    proxy_url,
    provider_kind
FROM mcp_servers
WHERE server_id = $1
FOR UPDATE
