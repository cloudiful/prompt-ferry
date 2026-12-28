CREATE TABLE upstream_account_owners (
    account_id UUID PRIMARY KEY,
    endpoint_id UUID NOT NULL REFERENCES provider_endpoints(endpoint_id) ON DELETE CASCADE,
    credential_kind TEXT NOT NULL CHECK (credential_kind IN ('api_key', 'oauth', 'legacy_api_key')),
    credential_id UUID NOT NULL,
    owner_user_id BIGINT REFERENCES users(user_id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT upstream_account_owners_identity CHECK (
        (credential_kind = 'api_key' AND account_id = credential_id)
        OR (credential_kind IN ('oauth', 'legacy_api_key')
            AND credential_id = endpoint_id
            AND account_id <> endpoint_id)
    )
);

CREATE INDEX upstream_account_owners_endpoint ON upstream_account_owners(endpoint_id);
CREATE INDEX upstream_account_owners_owner ON upstream_account_owners(owner_user_id);
CREATE UNIQUE INDEX upstream_account_owners_credential
    ON upstream_account_owners(credential_kind, credential_id);

WITH active_admins AS (
    SELECT user_id, login_name
    FROM users
    WHERE is_admin = TRUE AND is_active = TRUE
),
resolved AS (
    SELECT user_id
    FROM active_admins
    WHERE login_name = 'admin'
    LIMIT 1
),
candidate AS (
    SELECT CASE
        WHEN EXISTS (SELECT 1 FROM resolved) THEN (SELECT user_id FROM resolved)
        WHEN (SELECT count(*) FROM active_admins) = 1 THEN (SELECT min(user_id) FROM active_admins)
        ELSE NULL
    END
)
INSERT INTO upstream_account_owners(
    account_id, endpoint_id, credential_kind, credential_id, owner_user_id, created_at, updated_at
)
SELECT
    k.key_id,
    k.endpoint_id,
    'api_key',
    k.key_id,
    (SELECT * FROM candidate),
    k.created_at,
    k.updated_at
FROM endpoint_api_keys k
JOIN provider_endpoints e ON e.endpoint_id = k.endpoint_id
WHERE e.scope = 'admin'
  AND e.owner_user_id IS NULL
  AND k.key_id <> '00000000-0000-0000-0000-000000000000'::uuid
  AND k.key_id <> k.endpoint_id
  AND NOT EXISTS (SELECT 1 FROM provider_endpoints pe WHERE pe.endpoint_id = k.key_id)
  AND NOT EXISTS (SELECT 1 FROM public_accounts a WHERE a.account_id = k.key_id)
ON CONFLICT DO NOTHING;

WITH active_admins AS (
    SELECT user_id, login_name
    FROM users
    WHERE is_admin = TRUE AND is_active = TRUE
),
resolved AS (
    SELECT user_id
    FROM active_admins
    WHERE login_name = 'admin'
    LIMIT 1
),
candidate AS (
    SELECT CASE
        WHEN EXISTS (SELECT 1 FROM resolved) THEN (SELECT user_id FROM resolved)
        WHEN (SELECT count(*) FROM active_admins) = 1 THEN (SELECT min(user_id) FROM active_admins)
        ELSE NULL
    END
)
INSERT INTO upstream_account_owners(
    account_id, endpoint_id, credential_kind, credential_id, owner_user_id, created_at, updated_at
)
SELECT
    md5('prompt-ferry:legacy-oauth:' || t.endpoint_id::text)::uuid,
    t.endpoint_id,
    'oauth',
    t.endpoint_id,
    (SELECT * FROM candidate),
    t.created_at,
    t.updated_at
FROM endpoint_oauth_tokens t
JOIN provider_endpoints e ON e.endpoint_id = t.endpoint_id
WHERE e.scope = 'admin'
  AND e.owner_user_id IS NULL
  AND NOT EXISTS (
      SELECT 1 FROM provider_endpoints pe
      WHERE pe.endpoint_id = md5('prompt-ferry:legacy-oauth:' || t.endpoint_id::text)::uuid
  )
  AND NOT EXISTS (
      SELECT 1 FROM public_accounts a
      WHERE a.account_id = md5('prompt-ferry:legacy-oauth:' || t.endpoint_id::text)::uuid
  )
ON CONFLICT DO NOTHING;

WITH active_admins AS (
    SELECT user_id, login_name
    FROM users
    WHERE is_admin = TRUE AND is_active = TRUE
),
resolved AS (
    SELECT user_id
    FROM active_admins
    WHERE login_name = 'admin'
    LIMIT 1
),
candidate AS (
    SELECT CASE
        WHEN EXISTS (SELECT 1 FROM resolved) THEN (SELECT user_id FROM resolved)
        WHEN (SELECT count(*) FROM active_admins) = 1 THEN (SELECT min(user_id) FROM active_admins)
        ELSE NULL
    END
)
INSERT INTO upstream_account_owners(
    account_id, endpoint_id, credential_kind, credential_id, owner_user_id, created_at, updated_at
)
SELECT
    md5('prompt-ferry:legacy-api-key:' || e.endpoint_id::text)::uuid,
    e.endpoint_id,
    'legacy_api_key',
    e.endpoint_id,
    (SELECT * FROM candidate),
    e.created_at,
    e.updated_at
FROM provider_endpoints e
WHERE e.scope = 'admin'
  AND e.owner_user_id IS NULL
  AND btrim(e.api_key) <> ''
  AND NOT EXISTS (SELECT 1 FROM endpoint_api_keys k WHERE k.endpoint_id = e.endpoint_id)
  AND NOT EXISTS (
      SELECT 1 FROM provider_endpoints pe
      WHERE pe.endpoint_id = md5('prompt-ferry:legacy-api-key:' || e.endpoint_id::text)::uuid
  )
  AND NOT EXISTS (
      SELECT 1 FROM public_accounts a
      WHERE a.account_id = md5('prompt-ferry:legacy-api-key:' || e.endpoint_id::text)::uuid
  )
ON CONFLICT DO NOTHING;
