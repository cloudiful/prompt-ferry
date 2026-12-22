SELECT credential.owner_user_id,
    COALESCE(account.is_admin AND account.is_active, FALSE) AS active_admin
FROM mcp_oauth_credentials AS credential
JOIN users AS account ON account.user_id = credential.owner_user_id
WHERE credential.server_id = $1
