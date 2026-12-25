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
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import type { Locale } from '@/i18n'
import { useLocale, type Translate } from '@/lib/i18n'
import { useDisplayTimeZone } from '@/lib/display-timezone'
import {
  mcpLocalUsageCoverage,
  mcpProviderUsageErrorLabel,
  mcpProviderUsageIdentity,
  mcpProviderUsageQueryOptions,
  mcpProviderUsageValue,
} from '@/lib/mcp'
import { useSessionStore } from '@/lib/session'
import {
  formatUsageCount,
  formatUsageInstant,
  formatUsagePercent,
  formatUsageUsd,
} from '@/lib/usage-format'

type McpProviderUsageDialogProps = {
  onCloseAutoFocus?: ComponentProps<typeof DialogContent>['onCloseAutoFocus']
  onOpenChange: (open: boolean) => void
  open: boolean
  server: McpServer | null
}

export function McpProviderUsageDialog({
  onCloseAutoFocus,
  onOpenChange,
  open,
  server,
}: McpProviderUsageDialogProps) {
  return (
    <Dialog onOpenChange={onOpenChange} open={open && server !== null}>
      <DialogContent
        aria-describedby={undefined}
        className="max-h-[min(88dvh,46rem)] overflow-hidden sm:max-w-[min(calc(100vw_-_2rem),44rem)]"
        onCloseAutoFocus={onCloseAutoFocus}
      >
        {open && server !== null ? (
          <UsageDialogContent server={server} />
        ) : null}
      </DialogContent>
    </Dialog>
  )
}

function UsageDialogContent({ server }: { server: McpServer }) {
  const { locale, t } = useLocale()
  const timeZone = useDisplayTimeZone()
  const me = useSessionStore((state) => state.me)
  const identity = mcpProviderUsageIdentity(me)
  const enabled = server.server_id !== '' && identity !== null
  const usageQuery = useQuery({
    ...mcpProviderUsageQueryOptions(server, identity),
    enabled,
  })
  const data = usageQuery.data
  const fetching = enabled && usageQuery.isFetching

  return (
    <>
      <DialogHeader className="min-w-0 pr-6">
        <DialogTitle className="break-words text-base">
          {t('mcpProviderUsageTitle')} · {server.name}
        </DialogTitle>
      </DialogHeader>
      <div
        aria-busy={fetching}
        className="grid min-h-0 min-w-0 gap-3 overflow-y-auto pr-1"
      >
        <div className="flex min-w-0 flex-wrap items-center justify-between gap-2">
          <Badge className="shrink-0">
            {server.provider_kind ?? 'generic'}
          </Badge>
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
          <Alert density="compact" role="alert" tone="danger">
            <div className="flex min-w-0 flex-wrap items-center justify-between gap-2">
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
            </div>
          </Alert>
        ) : null}

        {enabled && usageQuery.isPending ? (
          <div
            className="flex items-center gap-2 text-sm text-muted-foreground"
            role="status"
          >
            <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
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
    </>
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
  locale: Locale
  onRetry: () => void
  refreshing: boolean
  t: Translate
  timeZone: string
}) {
  if (data.mode === 'oauth_local' || data.mode === 'local') {
    const parallel = data.provider_kind === 'parallel'
    const localUsage = parallel ? mcpLocalUsageCoverage(data) : null
    return (
      <div
        className="grid min-w-0 gap-3"
        data-mcp-provider-usage-mode={data.mode}
      >
        <Alert density="compact">
          {parallel
            ? t('mcpProviderUsageParallelLocalNote')
            : t('mcpProviderUsageLocalNote')}
        </Alert>
        <div
          className={
            parallel
              ? 'grid min-w-0 gap-2 sm:grid-cols-3'
              : 'grid min-w-0 gap-2'
          }
        >
          <section className="grid gap-1 rounded-md border bg-card p-3">
            <span className="text-xs text-muted-foreground">
              {t('mcpProviderUsageLocalCalls')}
            </span>
            <strong className="tabular-nums">
              {formatUsageCount(data.local_request_count, locale)}
            </strong>
          </section>
          {parallel && localUsage ? (
            <>
              <section
                className="grid gap-1 rounded-md border bg-card p-3"
                data-mcp-provider-usage-cost
              >
                <span className="text-xs text-muted-foreground">
                  {t('mcpProviderUsageReportedCost')}
                </span>
                <strong className="tabular-nums">
                  {formatUsageUsd(localUsage.costUsd)}
                </strong>
              </section>
              <section
                className="grid gap-1 rounded-md border bg-card p-3"
                data-mcp-provider-usage-coverage={localUsage.coverage}
              >
                <span className="text-xs text-muted-foreground">
                  {t('mcpProviderUsageCostCoverage')}
                </span>
                <strong className="tabular-nums">
                  {localUsage.coverage === 'empty'
                    ? '-'
                    : `${formatUsageCount(localUsage.reportedCount, locale)} / ${formatUsageCount(localUsage.totalCount, locale)}`}
                </strong>
              </section>
            </>
          ) : null}
        </div>
        {parallel && localUsage ? (
          localUsage.coverage === 'missing' ? (
            <Alert density="compact">{t('mcpProviderUsageCostMissing')}</Alert>
          ) : localUsage.coverage === 'partial' ? (
            <Alert density="compact">
              {t('mcpProviderUsageCostPartial', {
                reported: formatUsageCount(localUsage.reportedCount, locale),
                total: formatUsageCount(localUsage.totalCount, locale),
              })}
            </Alert>
          ) : localUsage.coverage === 'complete' ? (
            <p className="text-xs text-muted-foreground">
              {t('mcpProviderUsageCostComplete', {
                total: formatUsageCount(localUsage.totalCount, locale),
              })}
            </p>
          ) : null
        ) : null}
        <DashboardLink dashboardUrl={data.dashboard_url} t={t} />
      </div>
    )
  }
  if (data.mode === 'unavailable') {
    return (
      <div
        className="grid min-w-0 gap-3"
        data-mcp-provider-usage-mode="unavailable"
      >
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
  const unit =
    data.unit ?? (data.provider_kind === 'firecrawl' ? 'credits' : 'requests')
  return (
    <div
      className="grid min-w-0 gap-3"
      data-mcp-provider-usage-mode="provider_slots"
    >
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

function firecrawlProgress(
  slot: McpProviderUsageSlot,
): { plan: number; ratio: number; remaining: number } | null {
  const remaining = slot.remaining_credits
  const plan = slot.plan_credits
  if (
    remaining == null ||
    !Number.isFinite(remaining) ||
    remaining < 0 ||
    plan == null ||
    !Number.isFinite(plan) ||
    plan <= 0
  ) {
    return null
  }
  return {
    plan,
    ratio: Math.min(1, Math.max(0, remaining / plan)),
    remaining,
  }
}

function CreditsProgress({
  plan,
  ratio,
  remaining,
  slotLabel,
  t,
}: {
  plan: number
  ratio: number
  remaining: number
  slotLabel: string
  t: Translate
}) {
  return (
    <div className="grid min-w-0 gap-1">
      <div className="flex items-center justify-between gap-2 text-xs">
        <span className="text-muted-foreground">
          {t('mcpProviderUsageRemainingShare')}
        </span>
        <span className="tabular-nums">{formatUsagePercent(ratio)}</span>
      </div>
      <div
        aria-label={t('mcpProviderUsageProgressLabel', { label: slotLabel })}
        aria-valuemax={plan}
        aria-valuemin={0}
        aria-valuenow={Math.min(remaining, plan)}
        className="h-2 overflow-hidden rounded-full bg-muted"
        role="progressbar"
      >
        <div
          className="h-full rounded-full bg-primary"
          style={{ width: `${ratio * 100}%` }}
        />
      </div>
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
  locale: Locale
  onRetry: () => void
  refreshing: boolean
  slot: McpProviderUsageSlot
  t: Translate
  timeZone: string
  unit: string
}) {
  const progress = unit === 'credits' ? firecrawlProgress(slot) : null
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
        <>
          <dl className="grid min-w-0 grid-cols-1 gap-2 text-xs sm:grid-cols-3">
            {unit === 'credits' ? (
              <>
                <Metric
                  label={t('mcpProviderUsageRemainingCredits')}
                  value={mcpProviderUsageValue(slot.remaining_credits, locale)}
                />
                <Metric
                  label={t('mcpProviderUsagePlanCredits')}
                  value={mcpProviderUsageValue(slot.plan_credits, locale)}
                />
              </>
            ) : (
              <>
                <Metric
                  label={t('mcpProviderUsageMonthlyRequests')}
                  value={mcpProviderUsageValue(slot.requests, locale)}
                />
                <Metric
                  label={t('mcpProviderUsageIncludedInPlan')}
                  value={mcpProviderUsageValue(slot.included_in_plan, locale)}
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
          {progress ? (
            <CreditsProgress
              plan={progress.plan}
              ratio={progress.ratio}
              remaining={progress.remaining}
              slotLabel={slot.label}
              t={t}
            />
          ) : null}
        </>
      ) : (
        <Alert density="compact" role="alert" tone="danger">
          <div className="flex min-w-0 flex-wrap items-center justify-between gap-2">
            <span className="inline-flex flex-wrap items-center gap-2">
              {mcpProviderUsageErrorLabel(slot.error_code, t)}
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
          </div>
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
