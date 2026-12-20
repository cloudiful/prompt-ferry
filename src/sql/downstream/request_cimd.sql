INSERT INTO mcp_downstream_grants(id,issuer,client_id,client_name,redirect_uri,resource,state,challenge,request_hash,requested_scope)
SELECT $1::uuid,$2::text,$3::text,$4::text,$5::text,$6::text,$7::text,$8::text,$9::text,$10::text
WHERE (SELECT count(*) FROM mcp_downstream_grants WHERE request_hash IS NOT NULL)<20000
AND (SELECT count(*) FROM mcp_downstream_grants WHERE client_id=$3 AND request_hash IS NOT NULL)<200
