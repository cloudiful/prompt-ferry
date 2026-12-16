INSERT INTO model_prices(model, actor_id, mode, per_call, input, output, cache_read, cache_write, per_hour)
VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
RETURNING *
