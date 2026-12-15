# prompt-ferry

[简体中文](README.zh-CN.md)

Prompt Ferry is a self-hosted OpenAI-compatible gateway for routing AI requests to upstream providers.

- Manage endpoints, routes and client keys in the browser.
- Track usage and optionally configure model pricing.
- Connect sites over authenticated [peer links](docs/node-peering.md).

## Start a fresh Compose stack

**Existing installation?** Follow [the migration guide](MIGRATING.md) before starting or upgrading services.

Check the repository root first. **If `.env` already exists, stop.** Otherwise, create it and generate two separate values:

```sh
cp -n .env.example .env
openssl rand -hex 32
openssl rand -base64 32
```

1. Set `POSTGRES_PASSWORD` to the hex output. Compose builds its database URL from `POSTGRES_USER`, `POSTGRES_PASSWORD` and `POSTGRES_DB`. Update the separate `PROMPT_FERRY__DATABASE_URL` for host tools to match, keeping the loopback address.
2. Set `PROMPT_FERRY__MASTER_SECRET` to the Base64 output. Keep it private, stable and backed up. Preserve the database, Valkey and gateway data and config volumes, including the node identity.
3. Leave `PROMPT_FERRY__PEERS=[]` for one node. Even a single database node needs PostgreSQL with TimescaleDB and shared Valkey. Compose supplies both services; a blank `PROMPT_FERRY__VALKEY_URL` uses the Compose default on first setup.

```sh
docker compose up -d --wait
curl -fsS http://127.0.0.1:8787/healthz
```

## Sign in and connect a client

Open <http://127.0.0.1:8787> locally. Complete setup with the master secret, then sign in with your account. Configure an upstream endpoint and route, create a managed client key for that route and use the key as the inference API bearer token. **Never send the master secret as a client token.**

Compose publishes ports on loopback. Before remote access, enable HTTPS and preserve the original `Host` and browser `Origin` through the proxy for setup checks. For personal MCP OAuth, set `PROMPT_FERRY__MCP_OAUTH_REDIRECT_BASE` to the canonical public HTTPS origin.

See [security and TLS](SECURITY.md) and [development and contributions](CONTRIBUTING.md).
