SELECT * FROM wallet_ledger WHERE operation_id = $1 AND kind <> 'consumption'
