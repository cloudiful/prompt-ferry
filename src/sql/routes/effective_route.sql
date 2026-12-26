WITH selected AS (
    SELECT COALESCE(
        (SELECT p.endpoint_id FROM user_endpoint_settings s
         JOIN provider_endpoints p ON p.endpoint_id = s.endpoint_id
         WHERE s.user_id = $1
           AND ((p.scope = 'user' AND p.owner_user_id = $1)
             OR (p.scope = 'admin' AND p.owner_user_id IS NULL))),
        (SELECT endpoint_id FROM provider_endpoints WHERE scope = 'user' AND owner_user_id = $1 AND enabled = TRUE ORDER BY updated_at DESC LIMIT 1),
        (SELECT endpoint_id FROM provider_endpoints WHERE scope = 'admin' AND owner_user_id IS NULL AND enabled = TRUE ORDER BY updated_at DESC LIMIT 1)
    ) AS endpoint_id
)
SELECT e.endpoint_id AS "route_id!", $1::BIGINT AS "user_id!", e.base_url, e.api_key, e.proxy_url, e.key_lb_enabled, e.native_api, e.provider, e.service_tier
FROM selected s
JOIN provider_endpoints e ON e.endpoint_id = s.endpoint_id
WHERE e.enabled = TRUE
