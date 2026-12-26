SELECT e.endpoint_id,
       COALESCE((SELECT jsonb_agg(k ORDER BY k.position, k.created_at)
                 FROM endpoint_api_keys k
                 WHERE k.endpoint_id = e.endpoint_id), '[]'::jsonb) AS "keys!: sqlx::types::Json<Vec<EndpointApiKey>>",
       EXISTS (SELECT 1 FROM endpoint_oauth_tokens t
               WHERE t.endpoint_id = e.endpoint_id AND t.refresh_token IS NOT NULL) AS "has_oauth_token!"
FROM provider_endpoints e
WHERE e.endpoint_id = ANY($1)
