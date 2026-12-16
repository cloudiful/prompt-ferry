SELECT DISTINCT ON (model) *
FROM model_prices
WHERE model = ANY($1::text[])
ORDER BY model, version_id DESC
