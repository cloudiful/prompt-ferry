DELETE FROM mcp_downstream_grants WHERE issuer=$1 AND client_id=$2
AND (access_hash=$3 OR refresh_hash=$3 OR spent @> ARRAY[$3]::text[])
