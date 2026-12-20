WITH candidate AS (
    SELECT id, scope, spent @> ARRAY[$3]::text[] AS replayed
    FROM mcp_downstream_grants g
    WHERE issuer=$1 AND client_id=$2 AND expires_at>now()
    AND g.policy IS NOT NULL AND g.authorized_at IS NOT NULL AND g.scope <> ''
    AND EXISTS (SELECT 1 FROM users u WHERE u.user_id=g.user_id AND u.is_active)
    AND (spent @> ARRAY[$3]::text[] OR (
        ($9::text IS NULL OR resource=$9) AND cardinality(spent)<10000 AND
        (($4 AND code_hash=$3 AND redirect_uri=$5 AND challenge=$6)
         OR (NOT $4 AND refresh_hash=$3))))
    FOR UPDATE
),
updated AS (
    UPDATE mcp_downstream_grants g SET
        spent=array_append(g.spent,$3), code_hash=NULL, state=NULL,
        access_hash=$7, refresh_hash=$8, access_until=now()+interval '10 minutes',
        expires_at=CASE WHEN g.spent @> ARRAY[$3]::text[] THEN now()
                        WHEN $4::boolean THEN now()+interval '30 days' ELSE g.expires_at END
    FROM candidate c
    WHERE g.id=c.id AND (c.replayed OR $10::text IS NULL OR c.scope=$10)
    RETURNING (g.expires_at>now()) AS valid, g.scope AS scope, false AS mismatch
)
SELECT valid, scope, mismatch FROM updated
UNION ALL
SELECT false AS valid, NULL::text AS scope, true AS mismatch
FROM candidate c
WHERE $10::text IS NOT NULL AND c.scope IS DISTINCT FROM $10 AND NOT c.replayed
