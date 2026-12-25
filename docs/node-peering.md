# Node peering

Use peers to serve clients on a network that cannot reach the database directly. Start with a working [database node](../README.md). Give every node its own persistent data directory and identity, but the same private `PROMPT_FERRY__MASTER_SECRET`. Never clone a running node's identity.

## Connect three nodes

```text
Dial direction:  entry  <── bridge ──> database node
Request route:   entry  ──> bridge ──> database node
```

Only the bridge needs outbound access to both endpoints. Once authenticated, each link carries traffic in either direction.

- **Entry and bridge:** leave `PROMPT_FERRY__DATABASE_URL` empty. Neither connects to PostgreSQL or Valkey. The stock Compose service sets a database URL explicitly, so changing only the host URL in `.env` does not make it a peer-only node.
- **Database node:** set `PROMPT_FERRY__DATABASE_URL` and provide shared Valkey. This node executes requests. Do not link two database nodes directly.
- **Entry and database node:** set `PROMPT_FERRY__PEERS=[]` to accept connections without dialing.
- **Bridge:** set `PROMPT_FERRY__PEERS` to the following JSON array, replacing the example hosts. In `.env`, put the array on one line inside single quotes.

```json
[
  {"url":"wss://entry.example.org/_internal/node","transport":"auto"},
  {"url":"wss://db.example.org/_internal/node","transport":"http_polling"}
]
```

A single ingress can also distinguish peers by path prefix. A path prefix is kept on the outbound link and placed in front of the node endpoint path (`/main` becomes `/main/_internal/node`):

```json
[
  {"url":"wss://ingress.example.org:20240/main","transport":"auto"},
  {"url":"wss://ingress.example.org:20240/sub","transport":"http_polling"}
]
```

For a direct WebSocket-only link, skip the bridge and use this array on the entry instead:

```json
[{"url":"wss://db.example.org/_internal/node","transport":"websocket"}]
```

A route can span at most **two hops (three distinct nodes)**. A loop or a fourth node cannot extend the route. Check that the entry has a route to the intended database node, not just a live link to the bridge.

## Choose a transport

- `auto` (default) tries WebSocket and can fall back to HTTP polling after repeated failures.
- `websocket` requires a working upgrade and a long-lived connection.
- `http_polling` avoids upgrades when an intermediary cannot support them.

Use `wss://` even for polling: the node derives HTTPS from it. Use `ws://` (HTTP) only inside a protected network. Do not include credentials, query strings or fragments. A path is optional: it is treated as a prefix in front of `/_internal/node`, so `/main` reaches `/main/_internal/node`, `/main/_internal/node/challenge` and so on. Restrict peer ingress to trusted networks and follow the [TLS guidance](../SECURITY.md).

## Configure the proxy

The peer endpoints use the node listener (default port `8787`). Forward peer authentication headers and responses unchanged. Disable caching and allow long-lived requests.

| Path | Allow |
| --- | --- |
| `/_internal/node/challenge` | GET for authentication |
| `/_internal/node` | GET with upgrade for WebSocket; POST for HTTP polling |

When a peer URL has a path prefix, prefix both paths the same way (for example `/main/_internal/node/challenge` and `/main/_internal/node`). A node still serves the unprefixed paths, so the proxy strips the prefix before forwarding, or otherwise maps `/main/_internal/node` to the node's `/_internal/node`.

For `auto`, allow both transports. Match the TLS certificate to the advertised host.

## Diagnose a missing route

1. Check both ends of each link for connection errors. Verify DNS, TLS, the challenge path and proxy methods before changing transports.
2. If authentication fails, verify the shared secret without logging it. Check peer protocol, envelope and bridge wire compatibility; the application version alone does not determine admission.
3. Check the active transport (`websocket`, `http_polling` or `reconnecting`) and the route on each node. If the bridge is connected only to the entry, restore its database link first.

A missing route can return HTTP 503. Reconnection restores connectivity, not interrupted streams. **Do not assume user requests are replayed or safe to retry.** Check the original request's outcome before submitting it again.
