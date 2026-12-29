import type { PublicAccount } from '@/generated/admin-api'
import { useLocale } from '@/lib/i18n'
import { walletMoney } from './money'

export function Earnings({ data }: { data: PublicAccount['earnings'] }) {
  const { t } = useLocale()
  if (!data) return '—'
  return (
    <dl className="grid grid-cols-2 gap-3 tabular-nums sm:grid-cols-4">
      {[
        [t('poolToday'), walletMoney(data.today)],
        [t('thisMonth'), walletMoney(data.month)],
        [t('poolLifetime'), walletMoney(data.total)],
        [t('poolCredits'), data.count],
      ].map(([label, value]) => (
        <div key={label}>
          <dt className="text-xs text-muted-foreground">{label}</dt>
          <dd className="break-all text-lg font-medium">{value}</dd>
        </div>
      ))}
    </dl>
  )
}
