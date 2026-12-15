SELECT * FROM model_prices
WHERE model = $1 AND ($2::bigint IS NULL OR version_id < $2)
ORDER BY version_id DESC LIMIT $3
