ALTER TABLE public_accounts
    ADD COLUMN sharing_scope TEXT NOT NULL DEFAULT 'public',
    ADD COLUMN member_user_ids BIGINT[] NOT NULL DEFAULT '{}';
ALTER TABLE public_accounts ALTER COLUMN sharing_scope SET DEFAULT 'private';
