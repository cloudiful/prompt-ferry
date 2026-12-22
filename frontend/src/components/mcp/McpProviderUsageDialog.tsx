import type { ComponentProps } from 'react'
import { useQuery } from '@tanstack/react-query'
import { Alert } from '@cloudiful/ui/feedback'
import { Badge, Button } from '@cloudiful/ui/controls'
import { ExternalLink, LoaderCircle, RefreshCw } from 'lucide-react'
import type {
  McpProviderUsageResponse,
  McpProviderUsageSlot,
  McpServer,
} from '@/generated/admin-api'
import { getMcpProviderUsage } from '@/generated/admin-api'
import { getMcpProviderUsageQueryKey } from '@/generated/admin-api/@tanstack/react-query.gen'
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { formatNumber } from '@/format/datetime-core'
import { useLocale, type Translate } from '@/lib/i18n'
import { useDisplayTimeZone } from '@/lib/display-timezone'
import { formatUsageCount, formatUsageInstant } from '@/lib/usage-format'

type McpProviderUsageDialogProps = {
  onCloseAutoFocus?: ComponentProps<typeof DialogContent>['onCloseAutoFocus']
  onOpenChange: (open: boolean) => void
  open: boolean
  server: McpServer | null
}

function formatProviderValue(value: number | null | undefined, locale: 'zh-CN' | 'en-US') {
  if (value == null || !Number.isFinite(value)) return '-'
  return formatNumber(value, locale, { maximumFractionDigits: 2 })
}

function slotErrorLabel(code: string | null | undefined, t: Translate): string {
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

export function McpProviderUsageDialog({
  onCloseAutoFocus,
  onOpenChange,
  open,
  server,
}: McpProviderUsageDialogProps) {
  const { locale, t } = useLocale()
  const timeZone = useDisplayTimeZone()
  const serverId = server?.server_id ?? ''
  const updatedAt = server?.updated_at ?? ''
  const providerKind = server?.provider_kind ?? ''
  const authMode = server?.auth_mode ?? ''
  const enabled = open && server !== null && serverId !== ''
  const usageQuery = useQuery({
    queryKey: [
      ...getMcpProviderUsageQueryKey({ path: { server_id: serverId } }),
      updatedAt,
      providerKind,
      authMode,
    ],
    queryFn: () =>
      getMcpProviderUsage({
        path: { server_id: serverId },
        throwOnError: true,
      }),
    enabled,
    retry: false,
    refetchOnWindowFocus: false,
    staleTime: 0,
    gcTime: 0,
  })
  const data = usageQuery.data
  const fetching = enabled && usageQuery.isFetching

  return (
    <Dialog onOpenChange={onOpenChange} open={open && server !== null}>
      <DialogContent
        aria-describedby={undefined}
        className="max-h-[min(88dvh,46rem)] overflow-hidden sm:max-w-[min(calc(100vw_-_2rem),44rem)]"
        onCloseAutoFocus={onCloseAutoFocus}
      >
        <DialogHeader className="min-w-0 pr-6">
          <DialogTitle className="break-words text-base">
            {t('mcpProviderUsageTitle')} · {server?.name}
          </DialogTitle>
        </DialogHeader>
        <div
          aria-busy={fetching}
          className="grid min-h-0 min-w-0 gap-3 overflow-y-auto pr-1"
        >
          <div className="flex min-w-0 flex-wrap items-center justify-between gap-2">
            <Badge className="shrink-0">{server?.provider_kind ?? 'generic'}</Badge>
            <Button
              className="text-sm [&_svg]:size-4"
              disabled={!enabled || fetching}
              onClick={() => void usageQuery.refetch()}
              type="button"
              variant="outline"
            >
              {fetching ? (
                <LoaderCircle aria-hidden="true" className="animate-spin" />
              ) : (
                <RefreshCw aria-hidden="true" />
              )}
              {t('mcpProviderUsageRefresh')}
            </Button>
          </div>

          {usageQuery.isError ? (
            <Alert
              className="flex flex-wrap items-center justify-between gap-2"
              density="compact"
              role="alert"
              tone="danger"
            >
              <span>{t('mcpProviderUsageError')}</span>
              <Button
                className="text-sm"
                disabled={fetching}
                onClick={() => void usageQuery.refetch()}
                type="button"
                variant="outline"
              >
                {fetching ? (
                  <LoaderCircle aria-hidden="true" className="animate-spin" />
                ) : (
                  <RefreshCw aria-hidden="true" />
                )}
                {t('mcpProviderUsageRetry')}
              </Button>
            </Alert>
          ) : enabled && usageQuery.isPending ? (
            <div
              className="flex items-center gap-2 text-sm text-muted-foreground"
              role="status"
            >
              <LoaderCircle
                aria-hidden="true"
                className="size-4 animate-spin"
              />
              {t('mcpProviderUsageLoading')}
            </div>
          ) : data ? (
            <UsageBody
              data={data}
              locale={locale}
              onRetry={() => void usageQuery.refetch()}
              refreshing={fetching}
              t={t}
              timeZone={timeZone.effective}
            />
          ) : null}
        </div>
      </DialogContent>
    </Dialog>
  )
}

function DashboardLink({
  dashboardUrl,
  t,
}: {
  dashboardUrl: string | null | undefined
  t: Translate
}) {
  if (!dashboardUrl) return null
  return (
    <div className="flex min-w-0 flex-wrap items-center gap-2 text-xs">
      <span className="text-muted-foreground">
        {t('mcpProviderUsageDashboard')}:
      </span>
      <a
        className="inline-flex items-center gap-1 font-medium text-primary underline underline-offset-2"
        href={dashboardUrl}
        rel="noopener noreferrer"
        target="_blank"
      >
        {t('mcpProviderUsageOpenDashboard')}
        <ExternalLink aria-hidden="true" className="size-3.5" />
      </a>
    </div>
  )
}

function UsageBody({
  data,
  locale,
  onRetry,
  refreshing,
  t,
  timeZone,
}: {
  data: McpProviderUsageResponse
  locale: 'zh-CN' | 'en-US'
  onRetry: () => void
  refreshing: boolean
  t: Translate
  timeZone: string
}) {
  if (data.mode === 'oauth_local') {
    return (
      <div className="grid min-w-0 gap-3" data-mcp-provider-usage-mode="oauth_local">
        <Alert density="compact">{t('mcpProviderUsageOAuthHint')}</Alert>
        <section className="grid gap-1 rounded-md border bg-card p-3">
          <span className="text-xs text-muted-foreground">
            {t('mcpProviderUsageLocalCalls')}
          </span>
          <strong className="tabular-nums">
            {formatUsageCount(data.local_request_count, locale)}
          </strong>
        </section>
        <DashboardLink dashboardUrl={data.dashboard_url} t={t} />
      </div>
    )
  }
  if (data.mode === 'unavailable') {
    return (
      <div className="grid min-w-0 gap-3" data-mcp-provider-usage-mode="unavailable">
        <Alert density="compact">{t('mcpProviderUsageUnavailable')}</Alert>
        <DashboardLink dashboardUrl={data.dashboard_url} t={t} />
      </div>
    )
  }
  const note =
    data.provider_kind === 'firecrawl'
      ? t('mcpProviderUsageFirecrawlNote')
      : data.provider_kind === 'context7'
        ? t('mcpProviderUsageContext7Note')
        : null
  const unit = data.unit ?? (data.provider_kind === 'firecrawl' ? 'credits' : 'requests')
  return (
    <div className="grid min-w-0 gap-3" data-mcp-provider-usage-mode="provider_slots">
      {note ? <p className="text-xs text-muted-foreground">{note}</p> : null}
      {data.slots.length === 0 ? (
        <Alert density="compact">{t('mcpProviderUsageNoEnabledKeys')}</Alert>
      ) : (
        <div className="grid min-w-0 gap-2">
          {data.slots.map((slot) => (
            <UsageSlot
              key={`${slot.slot}:${slot.label}`}
              locale={locale}
              onRetry={onRetry}
              refreshing={refreshing}
              slot={slot}
              t={t}
              timeZone={timeZone}
              unit={unit}
            />
          ))}
        </div>
      )}
      <DashboardLink dashboardUrl={data.dashboard_url} t={t} />
    </div>
  )
}

function UsageSlot({
  locale,
  onRetry,
  refreshing,
  slot,
  t,
  timeZone,
  unit,
}: {
  locale: 'zh-CN' | 'en-US'
  onRetry: () => void
  refreshing: boolean
  slot: McpProviderUsageSlot
  t: Translate
  timeZone: string
  unit: string
}) {
  return (
    <section
      className="grid min-w-0 gap-2 rounded-md border bg-card p-3"
      data-mcp-provider-usage-slot={slot.slot}
    >
      <div className="flex min-w-0 flex-wrap items-center justify-between gap-2">
        <span className="font-medium">
          {t('mcpProviderUsageSlot', { label: slot.label })}
        </span>
        <Badge tone={slot.status === 'ok' ? 'success' : 'neutral'}>
          {slot.label}
        </Badge>
      </div>
      {slot.status === 'ok' ? (
        <dl className="grid min-w-0 grid-cols-1 gap-2 text-xs sm:grid-cols-3">
          {unit === 'credits' ? (
            <>
              <Metric
                label={t('mcpProviderUsageRemainingCredits')}
                value={formatProviderValue(slot.remaining_credits, locale)}
              />
              <Metric
                label={t('mcpProviderUsagePlanCredits')}
                value={formatProviderValue(slot.plan_credits, locale)}
              />
            </>
          ) : (
            <>
              <Metric
                label={t('mcpProviderUsageMonthlyRequests')}
                value={formatProviderValue(slot.requests, locale)}
              />
              <Metric
                label={t('mcpProviderUsageIncludedInPlan')}
                value={formatProviderValue(slot.included_in_plan, locale)}
              />
            </>
          )}
          <Metric
            label={t('mcpProviderUsageResetsAt')}
            value={
              slot.resets_at
                ? formatUsageInstant(slot.resets_at, locale, timeZone)
                : '-'
            }
          />
        </dl>
      ) : (
        <Alert
          className="flex flex-wrap items-center justify-between gap-2"
          density="compact"
          role="alert"
          tone="danger"
        >
          <span className="inline-flex flex-wrap items-center gap-2">
            {slotErrorLabel(slot.error_code, t)}
            {slot.retryable ? (
              <span className="text-muted-foreground">
                · {t('mcpProviderUsageSlotRetryHint')}
              </span>
            ) : null}
          </span>
          {slot.retryable ? (
            <Button
              className="text-sm"
              disabled={refreshing}
              onClick={onRetry}
              type="button"
              variant="outline"
            >
              {refreshing ? (
                <LoaderCircle aria-hidden="true" className="animate-spin" />
              ) : (
                <RefreshCw aria-hidden="true" />
              )}
              {t('mcpProviderUsageRetry')}
            </Button>
          ) : null}
        </Alert>
      )}
    </section>
  )
}

function Metric({ label, value }: { label: string; value: string }) {
  return (
    <div className="grid min-w-0 gap-0.5">
      <dt className="text-muted-foreground">{label}</dt>
      <dd className="break-words font-semibold tabular-nums">{value}</dd>
    </div>
  )
}
