UPDATE mcp_downstream_grants SET request_hash=NULL, session_hash=NULL, code_hash=$5,
policy=$6::jsonb, scope=COALESCE($7::text,''),
authorized_at=CASE WHEN $5::text IS NULL THEN NULL ELSE now() END,
expires_at=CASE WHEN $5::text IS NULL THEN now() ELSE now()+interval '60 seconds' END
WHERE issuer=$1 AND request_hash=$2 AND session_hash=$3 AND user_id=$4 AND expires_at>now()
AND ($5::text IS NULL OR ($6::jsonb IS NOT NULL AND $7::text IS NOT NULL AND $7::text <> ''))
AND EXISTS(SELECT 1 FROM users WHERE user_id=$4 AND is_active)
RETURNING redirect_uri,state,resource
