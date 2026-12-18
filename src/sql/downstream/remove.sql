DELETE FROM mcp_downstream_grants WHERE issuer=$1 AND user_id=$2 AND id=ANY($3)
