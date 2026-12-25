import type { ReactNode } from 'react'
import { useQuery } from '@tanstack/react-query'
import { LoaderCircle } from 'lucide-react'
import type { McpProviderUsageResponse, McpServer } from '@/generated/admin-api'
import type { Locale } from '@/i18n'
import { useLocale, type Translate } from '@/lib/i18n'
import {
  mcpLocalUsageCoverage,
  mcpProviderUsageErrorLabel,
  mcpProviderUsageIdentity,
  mcpProviderUsageQueryOptions,
  mcpProviderUsageValue,
} from '@/lib/mcp'
import { useSessionStore } from '@/lib/session'
import { formatUsageCount, formatUsageUsd } from '@/lib/usage-format'

function usageSummary(
  data: McpProviderUsageResponse,
  locale: Locale,
  t: Translate,
): string {
  if (data.mode === 'oauth_local' || data.mode === 'local') {
    const count = formatUsageCount(data.local_request_count, locale)
    if (data.provider_kind !== 'parallel') return count
    const local = mcpLocalUsageCoverage(data)
    const cost = formatUsageUsd(local.costUsd)
    if (cost === '-') return count
    const coverage =
      local.coverage === 'empty'
        ? ''
        : ` · ${formatUsageCount(local.reportedCount, locale)}/${formatUsageCount(local.totalCount, locale)}`
    return `${count} · ${cost}${coverage}`
  }
  if (data.mode === 'unavailable') {
    return t('mcpProviderUsageCellUnavailable')
  }
  if (data.mode !== 'provider_slots') return '-'
  if (data.slots.length === 0) {
    return t('mcpProviderUsageCellNoKeys')
  }
  if (data.slots.length > 1) {
    const errors = data.slots.filter((slot) => slot.status !== 'ok').length
    return errors > 0
      ? t('mcpProviderUsageCellKeysWithErrors', {
          count: data.slots.length,
          errors,
        })
      : t('mcpProviderUsageCellKeys', { count: data.slots.length })
  }
  const slot = data.slots[0]
  if (slot.status !== 'ok') {
    return mcpProviderUsageErrorLabel(slot.error_code, t)
  }
  if (data.provider_kind === 'firecrawl') {
    return t('mcpProviderUsageCellRemaining', {
      value: mcpProviderUsageValue(slot.remaining_credits, locale),
    })
  }
  return t('mcpProviderUsageCellRequests', {
    value: mcpProviderUsageValue(slot.requests, locale),
  })
}

export function McpUsageCell({
  onOpen,
  server,
}: {
  onOpen: (server: McpServer, trigger?: HTMLButtonElement | null) => void
  server: McpServer
}) {
  const { locale, t } = useLocale()
  const me = useSessionStore((state) => state.me)
  const identity = mcpProviderUsageIdentity(me)
  const usageQuery = useQuery(mcpProviderUsageQueryOptions(server, identity))
  const label = t('mcpProviderUsageCellLabel', { name: server.name })

  let content: ReactNode
  if (usageQuery.isPending) {
    content = (
      <LoaderCircle
        aria-hidden="true"
        className="size-4 animate-spin text-muted-foreground"
      />
    )
  } else if (usageQuery.isError && usageQuery.data === undefined) {
    content = (
      <span className="text-destructive">{t('mcpProviderUsageCellError')}</span>
    )
  } else if (usageQuery.data) {
    content = usageSummary(usageQuery.data, locale, t)
  } else {
    content = '-'
  }

  return (
    <button
      aria-busy={usageQuery.isFetching}
      aria-label={label}
      className="inline-flex min-h-7 max-w-full items-center gap-1 rounded-sm px-1 py-0.5 text-left text-sm tabular-nums underline-offset-2 hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
      onClick={(event) => onOpen(server, event.currentTarget)}
      title={label}
      type="button"
    >
      {content}
    </button>
  )
}
