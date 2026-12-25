import type { QueryClient } from '@tanstack/react-query'
import type { Locale } from '@/i18n'
import type { Translate } from '@/lib/i18n'
import { formatNumber } from '@/format/datetime-core'
import type {
  McpCatalogResponse,
  McpProviderUsageResponse,
  McpServer,
  McpServerPageResponse,
  McpTestResponse,
} from '@/generated/admin-api'
import { getMcpProviderUsage } from '@/generated/admin-api'
import {
  getMcpOauthStatusQueryKey,
  getMcpProviderUsageQueryKey,
  listMcpServersOptions,
  listMcpServersQueryKey,
} from '@/generated/admin-api/@tanstack/react-query.gen'
import { recordActionKey } from '@/stores/record-action-types'

export const MCP_KEY_PREFIX = 'mcp'
export const MCP_TEST_KEY_PREFIX = 'mcptest'
export const MCP_PROVIDER_USAGE_STALE_MS = 30_000
export const MCP_PROVIDER_USAGE_GC_MS = 5 * 60_000
export const MCP_PARALLEL_LEGACY_URL =
  'https://mcp.parallel.ai/mcp?login&tools=web_search'

export function isMcpParallelLegacyUrl(
  url: string | null | undefined,
): boolean {
  return (url ?? '').trim() === MCP_PARALLEL_LEGACY_URL
}

export type McpLocalUsageCoverage = 'empty' | 'missing' | 'partial' | 'complete'

export function mcpLocalUsageCoverage(
  data: Pick<
    McpProviderUsageResponse,
    | 'local_request_count'
    | 'local_reported_request_count'
    | 'local_reported_cost_usd'
  >,
): {
  coverage: McpLocalUsageCoverage
  reportedCount: number
  totalCount: number
  costUsd: string | null
} {
  const rawTotal = data.local_request_count
  const totalCount =
    rawTotal != null && Number.isFinite(rawTotal) ? Math.max(0, rawTotal) : 0
  const rawReported = data.local_reported_request_count
  const reportedCount =
    rawReported != null && Number.isFinite(rawReported)
      ? Math.max(0, rawReported)
      : 0
  const costUsd = data.local_reported_cost_usd ?? null
  let coverage: McpLocalUsageCoverage
  if (totalCount === 0) {
    coverage = 'empty'
  } else if (reportedCount === 0 || costUsd == null) {
    coverage = 'missing'
  } else if (reportedCount < totalCount) {
    coverage = 'partial'
  } else {
    coverage = 'complete'
  }
  return { coverage, reportedCount, totalCount, costUsd }
}

export type McpProviderUsageIdentity = {
  isAdmin: boolean
  userId: number
}

export type McpProviderUsageTarget = Pick<
  McpServer,
  'auth_mode' | 'provider_kind' | 'server_id' | 'updated_at'
>

export function mcpProviderUsageIdentity(
  me: { is_admin: boolean; user_id: number } | null,
): McpProviderUsageIdentity | null {
  return me ? { isAdmin: me.is_admin, userId: me.user_id } : null
}

export function mcpProviderUsageQueryKey(
  target: McpProviderUsageTarget | null,
  identity: McpProviderUsageIdentity | null,
) {
  return [
    ...getMcpProviderUsageQueryKey({
      path: { server_id: target?.server_id ?? '' },
    }),
    target?.updated_at ?? '',
    target?.provider_kind ?? '',
    target?.auth_mode ?? '',
    identity?.userId ?? null,
    identity?.isAdmin ?? false,
  ] as const
}

export function mcpProviderUsageQueryOptions(
  target: McpProviderUsageTarget | null,
  identity: McpProviderUsageIdentity | null,
) {
  const serverId = target?.server_id ?? ''
  return {
    queryKey: mcpProviderUsageQueryKey(target, identity),
    queryFn: ({ signal }: { signal: AbortSignal }) =>
      getMcpProviderUsage({
        path: { server_id: serverId },
        signal,
        throwOnError: true,
      }),
    enabled: target !== null && serverId !== '' && identity !== null,
    retry: false,
    retryOnMount: false,
    refetchOnMount: false,
    refetchOnWindowFocus: false,
    refetchInterval: false as const,
    staleTime: MCP_PROVIDER_USAGE_STALE_MS,
    gcTime: MCP_PROVIDER_USAGE_GC_MS,
  }
}

export function mcpProviderUsageSupported(
  server: Pick<McpServer, 'provider_kind'>,
): boolean {
  return (
    server.provider_kind === 'firecrawl' ||
    server.provider_kind === 'context7' ||
    server.provider_kind === 'parallel'
  )
}

export function mcpProviderUsageValue(
  value: number | null | undefined,
  locale: Locale,
): string {
  if (value == null || !Number.isFinite(value)) return '-'
  return formatNumber(value, locale, { maximumFractionDigits: 2 })
}

export function mcpProviderUsageErrorLabel(
  code: string | null | undefined,
  t: Translate,
): string {
  switch (code) {
    case 'timeout':
      return t('mcpProviderUsageErrorTimeout')
    case 'unauthorized':
      return t('mcpProviderUsageErrorUnauthorized')
    case 'rate_limited':
      return t('mcpProviderUsageErrorRateLimited')
    case 'upstream_error':
      return t('mcpProviderUsageErrorUpstream')
    case 'invalid_response':
    case 'provider_rejected':
      return t('mcpProviderUsageErrorInvalid')
    case 'configuration_error':
      return t('mcpProviderUsageErrorConfiguration')
    default:
      return t('mcpProviderUsageErrorRequest')
  }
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
