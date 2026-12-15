UPDATE wallet_requests SET state=$2, detail=$3, updated_at=clock_timestamp() WHERE request_id=$1
