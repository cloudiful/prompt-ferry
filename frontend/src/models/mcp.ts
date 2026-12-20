import type { McpServer, McpTestResponse } from '../generated/admin-api'

export type McpServerListItemView = {
  server: McpServer
  server_id: string
  name: string
  enabled: boolean
  scope: 'admin' | 'user'
  scope_label: string
  auth_mode: string
  owner_user_id: number | null
  test_message: string
  test_ok: boolean | null
  catalog_status: string
  catalog_tool_count: number
  catalog_resource_count: number
  catalog_prompt_count: number
  catalog_fetched_at: string | null
  catalog_last_failure: string | null
  catalog_backoff_active: boolean
}

export type McpServerWorkspaceView = {
  total_count: number
  list_items: McpServerListItemView[]
}

type McpViewLabels = {
  mcpScopePersonal: string
  mcpScopePublic: string
}

export function createMcpServerListItemView(
  server: McpServer,
  options: {
    labels: McpViewLabels
    testResult?: McpTestResponse | null
  },
): McpServerListItemView {
  const scope = server.scope === 'user' ? 'user' : 'admin'
  return {
    server,
    server_id: server.server_id,
    name: server.name,
    enabled: server.enabled,
    scope,
    scope_label:
      scope === 'admin'
        ? options.labels.mcpScopePublic
        : options.labels.mcpScopePersonal,
    auth_mode: server.auth_mode,
    owner_user_id: server.owner_user_id ?? null,
    test_message: options.testResult?.message || '-',
    test_ok: options.testResult?.ok ?? null,
    catalog_status: server.catalog_status.status,
    catalog_tool_count: server.catalog_status.tool_count,
    catalog_resource_count: server.catalog_status.resource_count,
    catalog_prompt_count: server.catalog_status.prompt_count,
    catalog_fetched_at: server.catalog_status.fetched_at ?? null,
    catalog_last_failure: server.catalog_status.last_failure ?? null,
    catalog_backoff_active: server.catalog_status.backoff_active,
  }
}

export function createMcpWorkspaceView(
  servers: McpServer[],
  options: {
    labels: McpViewLabels
    testResults: Record<string, McpTestResponse>
    total?: number
  },
): McpServerWorkspaceView {
  return {
    total_count: options.total ?? servers.length,
    list_items: servers.map((server) =>
      createMcpServerListItemView(server, {
        labels: options.labels,
        testResult: options.testResults[server.server_id] ?? null,
      }),
    ),
  }
}

export function canDisableMcpBearerToken(
  tokens: readonly { enabled: boolean; token: string }[],
  index: number,
): boolean {
  const token = tokens[index]
  if (!token || !token.enabled || token.token.trim() === '') return true
  return tokens.some(
    (candidate, candidateIndex) =>
      candidateIndex !== index &&
      candidate.enabled &&
      candidate.token.trim() !== '',
  )
}

export function canRemoveMcpBearerToken(
  tokens: readonly { enabled: boolean; token: string }[],
  index: number,
): boolean {
  const token = tokens[index]
  if (!token || token.token.trim() === '') return true
  const hasOtherNonEmptyToken = tokens.some(
    (candidate, candidateIndex) =>
      candidateIndex !== index && candidate.token.trim() !== '',
  )
  return (
    !hasOtherNonEmptyToken ||
    tokens.some(
      (candidate, candidateIndex) =>
        candidateIndex !== index &&
        candidate.enabled &&
        candidate.token.trim() !== '',
    )
  )
}
