import { Badge } from '@cloudiful/ui/controls'
import type { TokenPlanQuotaStatus } from '@/generated/admin-api'
import { useDisplayTimeZone } from '@/lib/display-timezone'
import { useLocale } from '@/lib/i18n'
import { formatDateTime } from '@/format/datetime-core'

export type TokenPlanKeyQuotaStatusProps = {
  hasModelError: boolean
  status: TokenPlanQuotaStatus | null
}

export function TokenPlanKeyQuotaStatus({
  hasModelError,
  status,
}: TokenPlanKeyQuotaStatusProps) {
  const { locale, t } = useLocale()
  const timeZone = useDisplayTimeZone()
  const state = status?.state ?? 'unknown'
  const hints: string[] = []
  if (state !== 'unknown') hints.push(t('tokenPlanDefaultTextScope'))
  if (status?.refresh_failed && !hasModelError)
    hints.push(t('quotaRefreshFailedCached'))
  if (status?.cooldown_until) {
    hints.push(
      t('quotaRetryAt', {
        time: formatDateTime(
          status.cooldown_until,
          locale,
          { dateStyle: 'medium', timeStyle: 'short' },
          timeZone.effective,
        ),
      }),
    )
  }
  if (state === 'unknown') {
    return hints.length ? (
      <span className="text-amber-700 dark:text-amber-300">
        {hints.join(' · ')}
      </span>
    ) : null
  }
  const label =
    state === 'available'
      ? t('tokenPlanAvailable')
      : state === 'exhausted'
        ? t('tokenPlanUnavailable')
        : state === 'cooling'
          ? t('tokenPlanQuotaCooling')
          : state === 'rate_limited'
            ? t('tokenPlanRateLimited')
            : t('tokenPlanUpstreamUnavailable')
  const tone =
    state === 'available'
      ? 'text-emerald-700 dark:text-emerald-300'
      : state === 'exhausted'
        ? 'text-red-700 dark:text-red-300'
        : 'text-muted-foreground'

  return (
    <Badge
      className={tone}
      data-quota-key-status={state}
      title={hints.join(' · ')}
    >
      {label}
    </Badge>
  )
}
