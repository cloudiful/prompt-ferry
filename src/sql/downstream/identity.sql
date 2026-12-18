SELECT u.user_id FROM mcp_downstream_grants g JOIN users u ON g.user_id=u.user_id
WHERE g.access_hash=$1 AND g.resource=$2 AND u.is_active
AND g.expires_at>now() AND g.access_until>now()
