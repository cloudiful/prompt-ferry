SELECT EXISTS (
    SELECT 1
    FROM mcp_oauth_states
    WHERE server_id = $1
      AND config_fingerprint = $2
      AND expires_at > NOW()
)
