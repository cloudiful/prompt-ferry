SELECT user_id, balance, reserved FROM wallets WHERE user_id = $1 FOR UPDATE
