UPDATE mcp_downstream_grants SET user_id=$1, session_hash=$2
WHERE issuer=$3 AND request_hash=$4 AND expires_at>now()
AND (session_hash IS NULL OR (session_hash=$2 AND user_id=$1))
RETURNING id,client_id,client_name,redirect_uri,resource,expires_at
