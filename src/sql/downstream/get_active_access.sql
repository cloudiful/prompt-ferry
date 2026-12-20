SELECT id,client_id,client_name,redirect_uri,resource,requested_scope,scope,policy,authorized_at,last_used_at,expires_at FROM mcp_downstream_grants
WHERE issuer=$1 AND user_id=$2 AND id=$3 AND access_hash=$4
AND expires_at>now() AND access_until>now()
AND request_hash IS NULL AND code_hash IS NULL
AND access_hash IS NOT NULL AND refresh_hash IS NOT NULL
AND policy IS NOT NULL AND authorized_at IS NOT NULL AND scope <> ''
AND EXISTS (SELECT 1 FROM users u WHERE u.user_id=$2 AND u.is_active)
