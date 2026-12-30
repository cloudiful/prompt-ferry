import type { CanonicalQuotaRow } from '@/composables/useCanonicalQuotaWindows'
import { canonicalQuantityCaption } from '@/composables/useCanonicalQuotaWindows'
import { useLocale } from '@/lib/i18n'
import {
  formatCompactResetCountdown,
  knownRemainingPercent,
  progressColor,
  remainingPercent,
  shortWindowLabel,
} from '@/models/endpoints/token-plan-window'

export type TokenPlanQuotaWindowRowProps = {
  label: string
  modelName?: string | null
  muted?: boolean
  nowMs: number
  quantitySuffix?: string
  row: CanonicalQuotaRow
  showModelName?: boolean
}

function isTimeWindow(row: CanonicalQuotaRow): boolean {
  return row.kind !== 'balance' && row.kind !== 'unlimited'
}

export function TokenPlanQuotaWindowRow({
  label,
  modelName,
  muted = false,
  nowMs,
  quantitySuffix,
  row,
  showModelName = false,
}: TokenPlanQuotaWindowRowProps) {
  const { t } = useLocale()
  const adapted = {
    end_at: row.resetAt,
    remaining_percent: row.remainingPercent,
  }
  const remaining = knownRemainingPercent(adapted)
  const resetAt = row.resetAt ? Date.parse(row.resetAt) : Number.NaN
  const resetMs = Number.isFinite(resetAt) ? resetAt - nowMs : null
  const caption = canonicalQuantityCaption(row)
  const accessibleLabel = modelName ? `${modelName} · ${label}` : label

  if (!isTimeWindow(row)) {
    const value =
      row.kind === 'unlimited'
        ? t('tokenPlanNoLimit')
        : caption === null
          ? t('tokenPlanUsageUnknown')
          : `${caption}${quantitySuffix ?? ''}`
    return (
      <div
        className="@container min-w-0"
        data-quota-muted={muted ? 'true' : 'false'}
        data-quota-row={row.sourceId}
      >
        <div className="grid min-w-0 gap-1 @[20rem]:grid-cols-[minmax(7rem,auto)_minmax(0,1fr)] @[20rem]:items-center @[20rem]:gap-3">
          <span
            className="break-words text-muted-foreground"
            title={accessibleLabel}
          >
            {label}
          </span>
          <span
            className={
              muted ? 'break-words text-muted-foreground' : 'break-words'
            }
          >
            {value}
          </span>
        </div>
      </div>
    )
  }

  const percentage = remaining === null ? null : remainingPercent(adapted)
  const resetLabel =
    remaining !== null && resetMs !== null && resetMs > 0
      ? t('quotaResetIn', {
          time: formatCompactResetCountdown(
            resetMs,
            t as unknown as TranslateFn,
          ),
        })
      : null
  const shortLabel =
    shortWindowLabel(
      row.kind,
      row.durationSeconds,
      t as unknown as TranslateFn,
    ) ?? label
  const visibleLabel =
    showModelName && modelName ? `${modelName} · ${shortLabel}` : shortLabel

  return (
    <div
      className="@container min-w-0"
      data-quota-muted={muted ? 'true' : 'false'}
      data-quota-row={row.sourceId}
    >
      <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 tabular-nums">
        <div className="flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-1">
          <span
            className={
              muted
                ? 'min-w-0 break-words text-xs font-medium text-muted-foreground'
                : 'min-w-0 break-words text-xs font-medium text-foreground'
            }
            title={accessibleLabel}
          >
            {visibleLabel}
          </span>
          <span className="whitespace-nowrap">
            {t('quotaRemainingPercent')}{' '}
            <strong className="text-sm font-semibold">
              {percentage === null ? '—' : `${Number(percentage.toFixed(1))}%`}
            </strong>
          </span>
          {caption !== null ? (
            <span className="min-w-0 break-words text-right text-muted-foreground">
              {caption}
              {quantitySuffix ?? ''}
            </span>
          ) : null}
        </div>
        {percentage === null ? (
          <div className="h-1.5 min-w-12 flex-1 rounded-full border border-dashed" />
        ) : (
          <div
            aria-label={`${accessibleLabel} · ${t('quotaRemainingPercent')}`}
            aria-valuemax={100}
            aria-valuemin={0}
            aria-valuenow={percentage}
            className="order-last h-1.5 basis-full overflow-hidden rounded-full bg-muted @[18rem]:order-none @[18rem]:min-w-12 @[18rem]:flex-1"
            role="progressbar"
          >
            <div
              className={
                muted
                  ? 'h-full rounded-full bg-muted-foreground/40'
                  : 'h-full rounded-full'
              }
              data-quota-fill={muted ? 'muted' : 'colored'}
              style={{
                ...(muted ? {} : { backgroundColor: progressColor(adapted) }),
                width: `${percentage}%`,
              }}
            />
          </div>
        )}
        {resetLabel && (
          <span className="ml-auto text-muted-foreground">{resetLabel}</span>
        )}
      </div>
    </div>
  )
}
