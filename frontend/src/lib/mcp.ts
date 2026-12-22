import type { QueryClient } from '@tanstack/react-query'
import type {
  McpCatalogResponse,
  McpServer,
  McpServerPageResponse,
  McpTestResponse,
} from '@/generated/admin-api'
import {
  getMcpOauthStatusQueryKey,
  listMcpServersOptions,
  listMcpServersQueryKey,
} from '@/generated/admin-api/@tanstack/react-query.gen'
import { recordActionKey } from '@/stores/record-action-types'

export const MCP_KEY_PREFIX = 'mcp'
export const MCP_TEST_KEY_PREFIX = 'mcptest'
export const MCP_TIMEOUT_MIN_MS = 100
export const MCP_TIMEOUT_MAX_MS = 300000
export const MCP_DEFAULT_TIMEOUT_MS = 30000
export const MCP_FIRECRAWL_DEFAULT_TIMEOUT_MS = 300000

export function defaultMcpTimeoutMs(providerKind: string | null | undefined): number {
  return providerKind === 'firecrawl'
    ? MCP_FIRECRAWL_DEFAULT_TIMEOUT_MS
    : MCP_DEFAULT_TIMEOUT_MS
}

export function isValidMcpTimeout(value: number): boolean {
  return (
    Number.isInteger(value) &&
    value >= MCP_TIMEOUT_MIN_MS &&
    value <= MCP_TIMEOUT_MAX_MS
  )
}

export function mcpProviderUsageSupported(
  server: Pick<McpServer, 'provider_kind'>,
): boolean {
  return (
    server.provider_kind === 'firecrawl' || server.provider_kind === 'context7'
  )
}

export function isMcpSharedServer(
  server: Pick<McpServer, 'scope' | 'owner_user_id'>,
): boolean {
  return server.scope === 'admin' && (server.owner_user_id ?? null) === null
}

export const MCP_PROTOCOL_VERSION_AUTO = 'auto'
export const MCP_PROTOCOL_VERSIONS = [
  '2026-07-28',
  '2025-11-25',
  '2025-06-18',
  '2025-03-26',
  '2024-11-05',
] as const

export const EMPTY_MCP_CATALOG: McpCatalogResponse = {
  tools: [],
  resources: [],
  prompts: [],
  catalog_status: {
    status: 'unknown',
    freshness: 'missing',
    fetched_at: null,
    tool_count: 0,
    resource_count: 0,
    prompt_count: 0,
    last_failure: null,
    backoff_active: false,
    omitted: false,
  },
}

export type McpAccessAddress = {
  kind: 'named' | 'aggregate'
  path: string
  url: string
}

const MCP_NAMED_PATH_SEGMENT = /^[A-Za-z0-9._~-]{1,255}$/

export function mcpAccessAddress(
  origin: string,
  name: string,
): McpAccessAddress {
  const base = origin.endsWith('/') ? origin.slice(0, -1) : origin
  if (
    name === '' ||
    name === '.' ||
    name === '..' ||
    !MCP_NAMED_PATH_SEGMENT.test(name)
  ) {
    return {
      kind: 'aggregate',
      path: '/mcp',
      url: `${base}/mcp`,
    }
  }
  return {
    kind: 'named',
    path: `/mcp/${name}`,
    url: `${base}/mcp/${name}`,
  }
}

export function isMcpToolAllowed(
  server: Pick<
    McpServer,
    'tool_filter_mode' | 'allowed_tools' | 'disabled_tools'
  >,
  name: string,
): boolean {
  const values = (input: unknown): Set<string> =>
    new Set(
      Array.isArray(input)
        ? input.filter((item): item is string => typeof item === 'string')
        : [],
    )
  return server.tool_filter_mode === 'whitelist'
    ? values(server.allowed_tools).has(name)
    : !values(server.disabled_tools).has(name)
}

export function mcpActionKey(serverId: string | null): string {
  return recordActionKey(MCP_KEY_PREFIX, serverId)
}

export function mcpTestKey(serverId: string): string {
  return `${MCP_TEST_KEY_PREFIX}:${serverId}`
}

export function mcpOAuthStatusQueryKey(serverId: string) {
  return getMcpOauthStatusQueryKey({ path: { server_id: serverId } })
}

export function mcpLastPageFirst(total: number, rows: number): number {
  return total > 0 && rows > 0 ? Math.floor((total - 1) / rows) * rows : 0
}

export function mcpCatalogFromTest(
  result: McpTestResponse,
): McpCatalogResponse {
  return {
    tools: result.tools,
    resources: result.resources,
    prompts: result.prompts,
    catalog_status: {
      status: result.ok ? 'ready' : 'failed',
      freshness: 'missing',
      fetched_at: null,
      tool_count: result.tool_count,
      resource_count: result.resource_count,
      prompt_count: result.prompt_count,
      last_failure: null,
      backoff_active: false,
      omitted: false,
    },
  }
}

export async function refreshMcpServerPage(
  queryClient: QueryClient,
  first: number,
  rows: number,
): Promise<McpServerPageResponse> {
  const currentPageKey = listMcpServersQueryKey({ query: { first, rows } })
  await queryClient.cancelQueries({ queryKey: currentPageKey, exact: true })
  await queryClient.invalidateQueries({
    queryKey: listMcpServersQueryKey(),
    refetchType: 'none',
  })

  let requestedFirst = first
  while (true) {
    const page = await queryClient.fetchQuery(
      listMcpServersOptions({ query: { first: requestedFirst, rows } }),
    )
    const pageRows = page.rows > 0 ? page.rows : rows
    if (
      pageRows > 0 &&
      page.servers.length === 0 &&
      requestedFirst >= page.total
    ) {
      const correctedFirst = mcpLastPageFirst(page.total, pageRows)
      if (correctedFirst !== requestedFirst) {
        requestedFirst = correctedFirst
        continue
      }
    }
    return page
  }
}
