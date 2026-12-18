UPDATE mcp_downstream_grants g SET
    spent=array_append(spent,$3), code_hash=NULL, state=NULL,
    access_hash=$7, refresh_hash=$8, access_until=now()+interval '10 minutes',
    expires_at=CASE WHEN spent @> ARRAY[$3]::text[] THEN now()
                    WHEN $4::boolean THEN now()+interval '30 days' ELSE expires_at END
WHERE issuer=$1 AND client_id=$2 AND expires_at>now()
AND EXISTS (SELECT 1 FROM users u WHERE u.user_id=g.user_id AND u.is_active)
AND (spent @> ARRAY[$3]::text[] OR (
    ($9::text IS NULL OR resource=$9) AND cardinality(spent)<10000 AND
    (($4 AND code_hash=$3 AND redirect_uri=$5 AND challenge=$6)
     OR (NOT $4 AND refresh_hash=$3))))
RETURNING (expires_at>now()) AS "valid!"
