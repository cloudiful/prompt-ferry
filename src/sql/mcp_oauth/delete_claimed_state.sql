DELETE FROM mcp_oauth_states
WHERE state_key_hash = $1
  AND server_id = $2
  AND owner_user_id = $3
  AND session_binding_hash = $4
  AND connection_id = $5
  AND config_fingerprint = $6
