SELECT EXISTS (
    SELECT 1
    FROM mcp_oauth_credentials
    WHERE server_id = $1
      AND owner_user_id = $2
      AND connection_id = $3
      AND generation = $4
)
