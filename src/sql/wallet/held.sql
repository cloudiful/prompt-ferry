SELECT price, hold FROM wallet_requests WHERE request_id = $1 AND user_id = $2 AND state='held' FOR UPDATE
