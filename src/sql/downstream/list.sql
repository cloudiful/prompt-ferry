SELECT id,client_id,client_name,redirect_uri,resource,expires_at FROM mcp_downstream_grants
WHERE issuer=$1 AND user_id=$2 AND expires_at>now() AND request_hash IS NULL
ORDER BY expires_at DESC
