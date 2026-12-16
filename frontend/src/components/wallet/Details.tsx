import { ChevronRight } from 'lucide-react'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from '@/components/ui/dialog'
import type {
  WalletLine,
  BillingCase,
  ModelRate,
  CostDetail,
} from '@/generated/admin-api'
import { useLocale } from '@/lib/i18n'
import { Timestamp } from './Shared'

export function Rate({ rate, cost }: { rate: ModelRate; cost?: CostDetail }) {
  const { t } = useLocale()
  if (rate.mode === 'per_hour')
    return (
      <span className="tabular-nums">
        {cost?.audio_seconds != null &&
          `${cost.audio_seconds} ${t('bwSeconds')} · `}
        {rate.per_hour} {t('bwHour')}
      </span>
    )
  if (rate.mode === 'per_call')
    return (
      <span>
        {rate.per_call === '0'
          ? t('bwFree')
          : `${rate.per_call} ${t('bwCall')}`}
      </span>
    )
  const rates = [
    [t('bwInput'), rate.input, cost?.ordinary_input],
    [t('bwOutput'), rate.output, cost?.output],
    [t('bwRead'), rate.cache_read ?? rate.input, cost?.cache_read],
    [t('bwWrite'), rate.cache_write ?? rate.input, cost?.cache_write],
  ]
  return (
    <div className="grid gap-1 text-sm">
      <span className="text-xs text-muted-foreground">{t('bwTokens')}</span>
      <dl className="flex flex-wrap gap-x-5 gap-y-2">
        {rates.map(([label, price, count]) => (
          <div key={label}>
            <dt className="text-xs text-muted-foreground">{label}</dt>
            <dd className="font-medium tabular-nums">
              {count != null && `${count} × `}
              {price}
            </dd>
          </div>
        ))}
      </dl>
    </div>
  )
}
function Breakdown({ cost: c }: { cost: CostDetail }) {
  const { t } = useLocale()
  const reason =
    c.reason === 'missing_audio_duration'
      ? t('bwMissingAudio')
      : c.reason === 'invalid_audio_duration'
        ? t('bwInvalidAudio')
        : c.reason === 'conflicting_audio_duration'
          ? t('bwAudioConflict')
          : c.reason === 'audio_charge_overflow'
            ? t('bwOverflow')
            : c.reason === 'missing_usage'
              ? t('bwNoUsage')
              : c.reason === 'invalid_usage'
                ? t('bwBadUsage')
                : c.reason === 'expired'
                  ? t('bwExpired')
                  : c.reason
  return (
    <div className="grid gap-3 border-t pt-3">
      <div>
        <strong>{c.price.rate.model}</strong> · #{c.price.version}{' '}
        <Timestamp value={c.price.time} />
      </div>
      <Rate rate={c.price.rate} cost={c} />
      <div className="flex flex-wrap gap-x-4">
        {c.amount && (
          <span>
            {t('bwSpent')} ¥{c.amount}
          </span>
        )}
        {c.collected && (
          <span>
            {t('bwCharged')} ¥{c.collected}
          </span>
        )}
        {c.shortfall && c.shortfall !== '0' && (
          <span className="text-destructive">
            {t('bwShort')} ¥{c.shortfall}
          </span>
        )}
        {reason}
      </div>
    </div>
  )
}
export function Details({
  item: r,
  label,
}: {
  item: WalletLine | BillingCase
  label: string
}) {
  const { t } = useLocale()
  return (
    <Dialog>
      <DialogTrigger asChild>
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label={`${t('viewDetails')} · ${label} · ${'id' in r ? r.id : r.request}`}
        >
          <ChevronRight />
        </Button>
      </DialogTrigger>
      <DialogContent
        aria-describedby={undefined}
        className="max-h-[90dvh] overflow-y-auto break-all text-sm"
      >
        <DialogHeader>
          <DialogTitle>
            {label} · {'delta' in r ? `¥${r.delta}` : `${t('user')} #${r.user}`}
          </DialogTitle>
        </DialogHeader>
        <Timestamp value={r.time} />
        {'id' in r ? (
          <div className="grid gap-2">
            <div>
              {t('bwBalance')} · ¥{r.before} → ¥{r.after}
            </div>
            <div>
              {t('bwEntry')} · {r.id}
            </div>
            {r.actor && (
              <div>
                {t('bwActor')} · #{r.actor}
              </div>
            )}
            {r.reason && (
              <div className="whitespace-pre-wrap">
                {t('bwReason')} ·{' '}
                {r.kind === 'consumption' && r.reason === 'inference'
                  ? t('bwInference')
                  : r.reason}
              </div>
            )}
          </div>
        ) : (
          <div>
            {t('bwHeld')} · ¥{r.hold}
          </div>
        )}
        {r.request && (
          <div>
            {t('requestId')} · {r.request}
          </div>
        )}
        {r.cost && <Breakdown cost={r.cost} />}
      </DialogContent>
    </Dialog>
  )
}
