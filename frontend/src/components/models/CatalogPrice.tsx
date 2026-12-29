import type { AvailableModel } from '@/generated/admin-api'
import { useLocale } from '@/lib/i18n'

function decimal(value?: string | null) {
  const [whole, fraction = ''] = (value || '0').split('.')
  return `${whole.replace(/^0+/, '') || '0'}.${fraction.replace(/0+$/, '').padEnd(2, '0')}`
}

function Amount({ value, exact }: { value: string; exact: boolean }) {
  const { t } = useLocale()
  if (!exact && value.startsWith('0.0000')) {
    return (
      <details className="group inline-block font-medium text-foreground">
        <summary className="relative cursor-pointer underline decoration-dotted underline-offset-4">
          <span className="group-open:hidden">
            {'<¥0.01'}
            <span className="sr-only">{t('catalogExact')}</span>
          </span>
          <span className="hidden group-open:inline">¥{value}</span>
        </summary>
      </details>
    )
  }
  return (
    <span className="font-medium text-foreground">
      {value === '0.00' ? t('bwFree') : `¥${value}`}
    </span>
  )
}

export function CatalogPrice({
  model: { rate },
  exact = false,
  unitInHeader = false,
}: {
  model: AvailableModel
  exact?: boolean
  unitInHeader?: boolean
}) {
  const { t } = useLocale()
  const free = <span className="font-medium">{t('bwFree')}</span>
  if (!rate) return exact ? <span>{t('bwMissing')}</span> : free
  if (rate.mode === 'per_hour' || rate.mode === 'per_call') {
    const hourly = rate.mode === 'per_hour'
    const value = decimal(hourly ? rate.per_hour : rate.per_call)
    if (value === '0.00') return free
    return (
      <div className="whitespace-normal tabular-nums wrap-anywhere">
        <Amount value={value} exact={exact} />
        <span className="text-xs text-muted-foreground">
          {' / '}
          {hourly ? t('catalogHour') : t('catalogCall')}
        </span>
      </div>
    )
  }

  const input = decimal(rate.input)
  const output = decimal(rate.output)
  const read = decimal(rate.cache_read ?? rate.input)
  const write = decimal(rate.cache_write ?? rate.input)
  if ([input, output, read, write].every((v) => v === '0.00')) return free

  const item = (label: string, value: string) => (
    <div className="flex flex-wrap items-baseline justify-between gap-x-1">
      {label} <Amount value={value} exact={exact} />
    </div>
  )
  return (
    <div className="grid max-w-sm gap-1 whitespace-normal text-muted-foreground tabular-nums wrap-anywhere">
      {!unitInHeader && <span className="text-xs">{t('catalogMillion')}</span>}
      <div className="grid grid-cols-2 gap-3">
        {item(t('catalogInput'), input)}
        {item(t('bwOutput'), output)}
      </div>
      {(read !== input || write !== input) && (
        <div className="grid grid-cols-2 gap-3 text-xs">
          {read === write ? (
            item(t('catalogCache'), read)
          ) : (
            <>
              {read !== input && item(t('bwRead'), read)}
              {write !== input && (
                <div className="col-start-2">{item(t('bwWrite'), write)}</div>
              )}
            </>
          )}
        </div>
      )}
    </div>
  )
}
