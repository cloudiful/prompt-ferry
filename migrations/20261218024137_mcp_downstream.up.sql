CREATE TABLE mcp_public_clients (
    client_id text PRIMARY KEY,
    issuer text NOT NULL,
    client_name text NOT NULL,
    callbacks text[] NOT NULL,
    expires_at timestamptz NOT NULL DEFAULT now() + interval '90 days'
);
CREATE TABLE mcp_downstream_grants (
    id uuid PRIMARY KEY,
    issuer text NOT NULL,
    client_id text NOT NULL,
    client_name text NOT NULL,
    redirect_uri text NOT NULL,
    resource text NOT NULL,
    state text,
    challenge text NOT NULL,
    request_hash text UNIQUE,
    session_hash text,
    user_id bigint,
    code_hash text UNIQUE,
    access_hash text UNIQUE,
    access_until timestamptz,
    refresh_hash text UNIQUE,
    spent text[] NOT NULL DEFAULT '{}',
    expires_at timestamptz NOT NULL DEFAULT now() + interval '5 minutes'
);
CREATE INDEX mcp_downstream_owner ON mcp_downstream_grants(user_id);
CREATE INDEX mcp_downstream_expiry ON mcp_downstream_grants(expires_at);
CREATE INDEX mcp_downstream_spent ON mcp_downstream_grants USING gin(spent);
