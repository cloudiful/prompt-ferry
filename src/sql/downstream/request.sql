INSERT INTO mcp_downstream_grants(id,issuer,client_id,client_name,redirect_uri,resource,state,challenge,request_hash,requested_scope)
SELECT $1,issuer,client_id,client_name,$4,$5,$6,$7,$8,$9 FROM mcp_public_clients
WHERE issuer=$2 AND client_id=$3 AND $4=ANY(callbacks) AND expires_at>now()
AND (SELECT count(*) FROM mcp_downstream_grants WHERE request_hash IS NOT NULL)<20000
AND (SELECT count(*) FROM mcp_downstream_grants WHERE client_id=$3 AND request_hash IS NOT NULL)<200
