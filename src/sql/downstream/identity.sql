UPDATE mcp_downstream_grants g SET last_used_at=now()
WHERE g.access_hash=$1 AND g.resource=$2 AND g.expires_at>now() AND g.access_until>now()
AND g.policy IS NOT NULL AND g.authorized_at IS NOT NULL AND g.scope <> ''
AND EXISTS (SELECT 1 FROM users u WHERE u.user_id=g.user_id AND u.is_active)
RETURNING g.id AS grant_id, g.user_id, g.policy, g.scope, g.access_hash
