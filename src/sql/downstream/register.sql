INSERT INTO mcp_public_clients(client_id,issuer,client_name,callbacks)
SELECT $1,$2,$3,$4 WHERE (SELECT count(*) FROM mcp_public_clients) < 10000
