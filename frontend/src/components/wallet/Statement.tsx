import { useMemo, useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { useNavigate } from 'react-router'
import type { HeaderPathItem } from '@cloudiful/ui'
import {
  DataTable,
  type DataTableColumnDef,
} from '@/components/shared/DataTable'
import { Badge } from '@/components/ui/badge'
import { usePageHeaderPath } from '@/components/layout/HeaderPathContext'
import {
  myWallet,
  userWallet,
  type WalletView,
  type WalletLine,
} from '@/generated/admin-api'
import {
  myPublicAccountsOptions,
  myWalletQueryKey,
  userWalletQueryKey,
} from '@/generated/admin-api/@tanstack/react-query.gen'
import { useLocale } from '@/lib/i18n'
import { useSessionStore } from '@/lib/session'
import { walletMoney } from './money'
import { Adjustment } from './Adjustment'
import { Details } from './Details'
import { Earnings } from './Earnings'
import { Loading, Pager, pageSize, Retry, Timestamp } from './Shared'

function Summary({
  data: d,
  personal,
}: {
  data: WalletView
  personal: boolean
}) {
  const { t } = useLocale()
  const epoch = useSessionStore((s) => s.epoch)
  const options = myPublicAccountsOptions()
  const income = useQuery({
    ...options,
    queryKey: [{ ...options.queryKey[0], tags: [`session:${epoch}`] }],
    enabled: personal,
    select: ({ earnings, accounts }) => ({
      earnings,
      includesDeleted:
        earnings &&
        accounts.every((account) => account.earnings) &&
        earnings.count >
          accounts.reduce(
            (sum, account) => sum + (account.earnings?.count ?? 0),
            0,
          ),
    }),
  })
  const earnings = personal && income.data?.earnings
  return (
    <section className="grid min-w-0 gap-4 rounded-xl border bg-card p-4 tabular-nums sm:p-5">
      <div className="grid gap-4 sm:grid-cols-2 sm:items-center">
        <div className="grid gap-1">
          <div className="flex flex-wrap items-baseline gap-x-3 text-sm">
            {t('bwBalance')}
            <span className="text-xs text-muted-foreground">{t('bwZone')}</span>
          </div>
          <strong className="break-all text-3xl tracking-tight">
            {walletMoney(d.balance)}
          </strong>
          <span className="break-all text-xs text-muted-foreground">
            {t('bwHeld')} {walletMoney(d.reserved)}
          </span>
        </div>
        <dl className="grid grid-cols-2 gap-3">
          {[
            [t('bwToday'), d.today],
            [t('bwMonth'), d.month],
          ].map(([label, value]) => (
            <div key={label}>
              <dt className="text-xs text-muted-foreground">{label}</dt>
              <dd className="break-all text-lg font-medium">
                {walletMoney(value)}
              </dd>
            </div>
          ))}
        </dl>
      </div>
      {personal && (
        <section className="grid gap-3 border-t pt-3 text-sm">
          <div className="flex flex-wrap items-baseline gap-x-3">
            <h2 className="font-medium">{t('contributionIncome')}</h2>
            {income.data?.includesDeleted && (
              <span className="text-xs text-muted-foreground">
                {t('poolIncludesDeleted')}
              </span>
            )}
          </div>
          {income.isPending && <span role="status">{t('loading')}</span>}
          {income.isError && <Retry retry={income.refetch} />}
          {earnings ? (
            <Earnings data={earnings} />
          ) : (
            income.isSuccess && (
              <span className="text-muted-foreground">{t('noData')}</span>
            )
          )}
        </section>
      )}
      <details className="border-t pt-3 text-sm">
        <summary className="w-fit cursor-pointer text-muted-foreground hover:text-foreground">
          {t('bwTotals')}
        </summary>
        <dl
          className={`mt-3 grid gap-2 ${earnings ? 'sm:grid-cols-3' : 'sm:grid-cols-4'}`}
        >
          {[
            [t('bwCredit'), d.credits],
            ...(earnings
              ? []
              : [[t('contributionIncome'), d.contribution_income]]),
            [t('bwDebit'), d.manual_debits],
            [t('bwAll'), d.consumption],
          ].map(([label, value]) => (
            <div className="flex justify-between gap-2 sm:block" key={label}>
              <dt className="shrink-0 text-muted-foreground">{label}</dt>
              <dd className="break-all font-medium">{walletMoney(value)}</dd>
            </div>
          ))}
        </dl>
      </details>
    </section>
  )
}
function StatementTable({ lines }: { lines: WalletLine[] }) {
  const { t } = useLocale()
  function kind(r: WalletLine) {
    if (r.kind === 'contribution_income') return t('contributionIncome')
    if (r.kind === 'credit') return t('bwCredit')
    if (r.kind === 'debit') return t('bwDebit')
    return t('bwSpent')
  }
  const amount = (r: WalletLine) => (
    <strong className="break-all tabular-nums">
      {walletMoney(r.delta, 'delta')}
    </strong>
  )
  const type = (r: WalletLine) => (
    <div className="flex min-w-0 flex-wrap items-center gap-2">
      <Badge
        variant={
          r.kind === 'credit' || r.kind === 'contribution_income'
            ? 'secondary'
            : 'outline'
        }
      >
        {kind(r)}
      </Badge>
      {r.kind === 'contribution_income' && r.account_id && (
        <span className="text-xs text-muted-foreground">
          #{r.account_id.slice(0, 8)}
        </span>
      )}
      {r.kind !== 'contribution_income' && r.cost && (
        <span className="max-w-full break-all whitespace-normal">
          {r.cost.price.rate.model}
        </span>
      )}
    </div>
  )
  const cols: DataTableColumnDef<WalletLine>[] = [
    { id: 'type', header: t('type'), cell: ({ row }) => type(row.original) },
    {
      id: 'amount',
      header: t('bwNet'),
      cell: ({ row }) => amount(row.original),
    },
    {
      id: 'balance',
      header: t('bwBalance'),
      cell: ({ row }) => (
        <span className="tabular-nums">{walletMoney(row.original.after)}</span>
      ),
    },
    {
      id: 'time',
      header: t('time'),
      cell: ({ row }) => <Timestamp value={row.original.time} />,
    },
    {
      id: 'details',
      header: '',
      cell: ({ row }) => (
        <Details item={row.original} label={kind(row.original)} />
      ),
    },
  ]
  return (
    <DataTable
      data={lines}
      columns={cols}
      label={t('bwStatement')}
      getRowId={(r) => r.id}
      renderCard={(r) => (
        <article className="flex items-center gap-2 rounded-lg border bg-card p-3 text-sm">
          <div className="grid min-w-0 flex-1 gap-2">
            {type(r)}
            <div className="flex flex-wrap justify-between gap-x-3">
              {amount(r)}
              <span className="break-all text-xs text-muted-foreground">
                {t('bwBalance')} {walletMoney(r.after)}
              </span>
            </div>
            <Timestamp value={r.time} />
          </div>
          <Details item={r} label={kind(r)} />
        </article>
      )}
    />
  )
}
export function Statement({ id }: { id?: number }) {
  const { t } = useLocale()
  const me = useSessionStore((s) => s.me)
  const navigate = useNavigate()
  const [pages, setPages] = useState<number[]>([])
  const pathItems = useMemo<readonly HeaderPathItem[] | null>(
    () =>
      id === undefined
        ? null
        : [
            {
              key: 'balances',
              label: t('bwUsers'),
              onSelect: () => navigate('?tab=users'),
            },
            { key: 'user', label: `${t('user')} #${id}` },
          ],
    [id, navigate, t],
  )
  usePageHeaderPath(pathItems)
  const query = { before: pages.at(-1) }
  const key =
    id === undefined
      ? myWalletQueryKey({ query })
      : userWalletQueryKey({ path: { id }, query })
  const q = useQuery({
    queryKey: [...key, me?.user_id],
    queryFn: ({ signal }) =>
      id === undefined
        ? myWallet({ query, signal, throwOnError: true, responseStyle: 'data' })
        : userWallet({
            path: { id },
            query,
            signal,
            throwOnError: true,
            responseStyle: 'data',
          }),
  })
  const data = q.data
  return (
    <section className="grid min-w-0 gap-4">
      {id !== undefined && data && (
        <div className="flex flex-wrap items-center justify-end gap-2">
          <Adjustment id={id} reset={() => setPages([])} />
        </div>
      )}
      {q.isPending && <Loading />}
      {q.isError && <Retry retry={q.refetch} />}
      {data && (
        <>
          <Summary data={data} personal={id === undefined} />
          <h2 className="text-sm font-medium">{t('bwStatement')}</h2>
          <StatementTable lines={data.lines} />
          <Pager
            page={pages.length}
            more={data.lines.length === pageSize}
            next={() => setPages([...pages, Number(data.lines.at(-1)?.id)])}
            back={() => setPages(pages.slice(0, -1))}
          />
        </>
      )}
    </section>
  )
}
