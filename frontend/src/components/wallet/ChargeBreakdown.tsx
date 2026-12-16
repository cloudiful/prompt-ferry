import type { CostDetail } from '@/generated/admin-api'
import { useLocale } from '@/lib/i18n'

function unitPrice(value?: string | null) {
  if (!value) return '—'
  const [whole, fraction = ''] = value.split('.')
  return `${whole}.${fraction.replace(/0+$/, '').padEnd(2, '0')}`
}

function tokenFee(count: number, price?: string | null) {
  if (!price || !/^\d+(\.\d{1,3})?$/.test(price)) return '—'
  const [whole, fraction = ''] = price.split('.')
  const nanos = BigInt(count) * BigInt(whole + fraction.padEnd(3, '0'))
  const digits = nanos.toString().padStart(10, '0')
  return `¥${digits.slice(0, -9)}.${digits.slice(-9)}`.replace(/\.?0+$/, '')
}

export function ChargeBreakdown({ cost }: { cost: CostDetail }) {
  const { t, locale } = useLocale()
  const rate = cost.price.rate
  if (rate.mode === 'per_hour' || rate.mode === 'per_call') {
    const audio = rate.mode === 'per_hour'
    const usage = audio
      ? cost.audio_seconds != null
        ? `${cost.audio_seconds} ${t('bwSeconds')}`
        : '—'
      : cost.amount != null
        ? `1 ${t('catalogCall')}`
        : '—'
    return (
      <div className="flex flex-wrap justify-between gap-2 tabular-nums">
        <span>
          {t('bwUsage')} · {usage}
        </span>
        <span>
          {unitPrice(audio ? rate.per_hour : rate.per_call)}{' '}
          {audio ? t('bwHour') : t('bwCall')}
        </span>
      </div>
    )
  }
  if (rate.mode !== 'tokens') return null
  const rows = (
    [
      [t('bwInput'), cost.ordinary_input, rate.input],
      [t('bwOutput'), cost.output, rate.output],
      [t('bwRead'), cost.cache_read, rate.cache_read ?? rate.input],
      [t('bwWrite'), cost.cache_write, rate.cache_write ?? rate.input],
    ] as const
  ).filter(([, count]) => count !== 0)
  if (!rows.length) return null
  return (
    <table className="w-full table-fixed text-right tabular-nums">
      <thead className="text-xs text-muted-foreground">
        <tr className="border-b [&>th]:pb-2 [&>th]:font-medium">
          <th className="w-[26%] text-left sm:w-[22%]">{t('bwItem')}</th>
          <th className="hidden w-[21%] sm:table-cell">{t('bwUsage')}</th>
          <th className="w-[38%] px-2 sm:w-[30%]">
            <span className="block sm:hidden">{t('bwUsage')}</span>
            {t('bwUnitPrice')}
          </th>
          <th>{t('bwFee')}</th>
        </tr>
      </thead>
      <tbody>
        {rows.map(([label, count, price]) => {
          const safe = count != null && count > 0 && Number.isSafeInteger(count)
          const usage = safe ? count.toLocaleString(locale) : '—'
          return (
            <tr key={label} className="[&>*]:py-1.5">
              <th scope="row" className="text-left font-normal">
                {label}
              </th>
              <td className="hidden sm:table-cell">{usage}</td>
              <td className="px-2">
                <span className="block sm:hidden">{usage}</span>
                <span className="max-sm:text-xs max-sm:text-muted-foreground">
                  {unitPrice(price)}
                </span>
              </td>
              <td className="font-medium">
                {safe ? tokenFee(count, price) : '—'}
              </td>
            </tr>
          )
        })}
      </tbody>
    </table>
  )
}
