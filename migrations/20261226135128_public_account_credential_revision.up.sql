ALTER TABLE public_accounts ADD COLUMN credential_revision UUID NOT NULL DEFAULT gen_random_uuid();
