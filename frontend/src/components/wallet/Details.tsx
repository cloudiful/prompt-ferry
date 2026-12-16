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
import { ChargeBreakdown } from './ChargeBreakdown'

function currency(value: string) {
  return value.replace(/^([+-]?)/, '$1¥')
}

function normalized(value?: string | null) {
  return value?.replace(/(\.\d*?)0+$/, '$1').replace(/\.$/, '')
}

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
    <div className="grid gap-2">
      <strong className="text-base">{c.price.rate.model}</strong>
      <ChargeBreakdown cost={c} />
      {reason && <div className="text-destructive">{reason}</div>}
      <div className="grid gap-1 border-t pt-2 tabular-nums empty:hidden">
        {c.amount && (
          <div className="flex justify-between gap-2 font-semibold">
            {t('bwTotal')}
            <span>{currency(c.amount)}</span>
          </div>
        )}
        {c.collected && normalized(c.collected) !== normalized(c.amount) && (
          <div className="flex justify-between gap-2">
            {t('bwCharged')}
            <span>{currency(c.collected)}</span>
          </div>
        )}
        {c.shortfall && normalized(c.shortfall) !== '0' && (
          <div className="flex justify-between gap-2 text-destructive">
            {t('bwShort')}
            <span>{currency(c.shortfall)}</span>
          </div>
        )}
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
        className="max-h-[90dvh] grid-cols-1 gap-3 overflow-y-auto text-sm [overflow-wrap:anywhere] max-sm:p-4 sm:max-w-xl"
      >
        <DialogHeader className="pr-6 text-left">
          <DialogTitle>
            {label} ·{' '}
            {'delta' in r ? currency(r.delta) : `${t('user')} #${r.user}`}
          </DialogTitle>
        </DialogHeader>
        {r.cost && <Breakdown cost={r.cost} />}
        <div className="grid gap-1 text-xs text-muted-foreground">
          <Timestamp value={r.time} />
          {'id' in r ? (
            <>
              <div className="tabular-nums text-foreground">
                {t('bwBalance')} · {currency(r.before)} → {currency(r.after)}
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
            </>
          ) : (
            <div className="text-sm font-medium text-foreground">
              {t('bwHeld')} · {currency(r.hold)}
            </div>
          )}
          {r.request && (
            <div>
              {t('requestId')} · {r.request}
            </div>
          )}
          {r.cost && (
            <div>
              {t('bwPriceVersion')} · #{r.cost.price.version} ·{' '}
              <Timestamp value={r.cost.price.time} />
            </div>
          )}
        </div>
      </DialogContent>
    </Dialog>
  )
}
