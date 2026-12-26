CREATE TABLE public_account_pools (
    endpoint_id UUID PRIMARY KEY,
    binding JSONB NOT NULL
);

CREATE TABLE public_accounts (
    account_id UUID PRIMARY KEY,
    endpoint_id UUID NOT NULL,
    owner_user_id BIGINT NOT NULL,
    binding JSONB NOT NULL,
    label TEXT NOT NULL,
    enabled BOOLEAN NOT NULL,
    admin_disabled BOOLEAN NOT NULL,
    credential JSONB,
    expires_at TIMESTAMPTZ,
    invalidated_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL
);
CREATE INDEX public_accounts_endpoint ON public_accounts(endpoint_id);
CREATE INDEX public_accounts_owner ON public_accounts(owner_user_id);
