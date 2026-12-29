import { useState } from 'react'
import { Link, Navigate, useSearchParams } from 'react-router'
import { useQuery } from '@tanstack/react-query'
import { ChevronRight } from 'lucide-react'
import {
  DataTable,
  type DataTableColumnDef,
} from '@/components/shared/DataTable'
import { Button } from '@/components/ui/button'
import { Badge } from '@/components/ui/badge'
import { walletMoney } from '@/components/wallet/money'
import { Details } from '@/components/wallet/Details'
import { UserMenu, UserActions } from '@/components/wallet/UserMenu'
import { Statement } from '@/components/wallet/Statement'
import {
  Loading,
  Pager,
  pageSize,
  Retry,
  Timestamp,
} from '@/components/wallet/Shared'
import type { BillingUser, BillingCase } from '@/generated/admin-api'
import {
  billingUsersOptions,
  billingCasesOptions,
} from '@/generated/admin-api/@tanstack/react-query.gen'
import { useLocale } from '@/lib/i18n'

import { CopyButton } from '@cloudiful/ui/feedback'
import { HeaderActions } from '@/components/layout/HeaderActions'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from '@/components/ui/dialog'
import { useSessionStore } from '@/lib/session'

export function WalletPage() {
  const { t } = useLocale()
  const userId = useSessionStore((state) => state.me?.user_id)
  const epoch = useSessionStore((state) => state.epoch)
  return (
    <>
      {userId !== undefined && Number.isSafeInteger(userId) && (
        <HeaderActions>
          <Dialog key={epoch}>
            <DialogTrigger asChild>
              <Button size="sm">{t('bwTopUp')}</Button>
            </DialogTrigger>
            <DialogContent className="sm:max-w-sm">
              <DialogHeader className="text-left">
                <DialogTitle>{t('bwTopUp')}</DialogTitle>
                <DialogDescription>{t('bwTopUpGuide')}</DialogDescription>
              </DialogHeader>
              <div className="flex flex-wrap items-center justify-between gap-2 text-sm">
                <div className="grid gap-1">
                  {t('bwYourId')}
                  <strong className="select-all font-mono">{userId}</strong>
                </div>
                <CopyButton
                  value={String(userId)}
                  labels={{
                    idle: t('bwCopyId'),
                    copied: t('copyDone'),
                    failed: t('copyFailed'),
                  }}
                />
              </div>
            </DialogContent>
          </Dialog>
        </HeaderActions>
      )}
      <Statement />
    </>
  )
}

function Users() {
  const { t } = useLocale()
  const [page, set] = useState(0)
  const q = useQuery(
    billingUsersOptions({ query: { offset: page * pageSize } }),
  )
  const name = (r: BillingUser) => (
    <span className="break-all whitespace-normal">
      {r.login} <span className="text-muted-foreground">#{r.id}</span>
    </span>
  )
  const cols: DataTableColumnDef<BillingUser>[] = [
    {
      id: 'user',
      header: t('user'),
      cell: ({ row: { original: r } }) => (
        <Link
          className="font-medium underline-offset-4 hover:underline"
          to={`?user=${r.id}`}
        >
          {name(r)}
        </Link>
      ),
    },
    {
      id: 'balance',
      header: t('bwBalance'),
      cell: ({ row }) => (
        <span className="tabular-nums">
          {walletMoney(row.original.balance, 'list')}
        </span>
      ),
    },
    { id: 'actions', header: '', cell: () => <UserActions /> },
  ]
  if (q.isPending) return <Loading />
  if (!q.data) return <Retry retry={q.refetch} />
  return (
    <>
      {q.isError && <Retry retry={q.refetch} />}
      <DataTable
        columns={cols}
        data={q.data}
        wrapRow={(user, row) => <UserMenu user={user}>{row}</UserMenu>}
        label={t('bwUsers')}
        getRowId={(r) => String(r.id)}
        renderCard={(r) => (
          <UserMenu user={r}>
            <article className="flex items-center gap-3 rounded-lg border bg-card p-3 text-sm">
              <Link
                className="flex min-w-0 flex-1 items-center justify-between gap-3"
                to={`?user=${r.id}`}
              >
                <div className="grid min-w-0 gap-1">
                  {name(r)}
                  <strong className="break-all tabular-nums">
                    {walletMoney(r.balance, 'list')}
                  </strong>
                </div>
                <ChevronRight className="size-4 shrink-0" />
              </Link>
              <UserActions />
            </article>
          </UserMenu>
        )}
      />
      <Pager
        page={page}
        more={q.data.length === pageSize}
        next={() => set(page + 1)}
        back={() => set(page - 1)}
      />
    </>
  )
}
function Cases() {
  const { t } = useLocale()
  const [page, set] = useState(0)
  const q = useQuery(
    billingCasesOptions({ query: { offset: page * pageSize } }),
  )
  const state = (r: BillingCase) =>
    t(
      r.state === 'held'
        ? 'bwActive'
        : r.state === 'review'
          ? 'bwReview'
          : 'bwShort',
    )
  const status = (r: BillingCase) => (
    <Badge variant={r.state === 'held' ? 'outline' : 'secondary'}>
      {state(r)}
    </Badge>
  )
  const user = (r: BillingCase) => (
    <Link className="underline underline-offset-4" to={`?user=${r.user}`}>
      #{r.user}
    </Link>
  )
  const amount = (r: BillingCase) => (
    <span className="break-all font-medium tabular-nums">
      ¥{r.state === 'settled' ? r.cost.shortfall : r.hold}
    </span>
  )
  const cols: DataTableColumnDef<BillingCase>[] = [
    {
      id: 'state',
      header: t('status'),
      cell: ({ row }) => status(row.original),
    },
    {
      id: 'model',
      header: t('model'),
      cell: ({ row }) => (
        <span className="break-all whitespace-normal">
          {row.original.cost.price.rate.model}
        </span>
      ),
    },
    { id: 'user', header: t('user'), cell: ({ row }) => user(row.original) },
    {
      id: 'amount',
      header: t('bwAmount'),
      cell: ({ row }) => amount(row.original),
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
        <Details item={row.original} label={state(row.original)} />
      ),
    },
  ]
  if (q.isPending) return <Loading />
  if (q.isError) return <Retry retry={q.refetch} />
  return (
    <>
      <DataTable
        columns={cols}
        data={q.data}
        label={t('bwCases')}
        getRowId={(r) => r.request}
        renderCard={(r) => (
          <article className="flex items-center gap-2 rounded-lg border bg-card p-3 text-sm">
            <div className="grid min-w-0 flex-1 gap-2">
              <div className="flex flex-wrap items-center justify-between gap-1">
                {status(r)}
                {amount(r)}
              </div>
              <div className="break-all">
                {user(r)} · {r.cost.price.rate.model}
              </div>
              <Timestamp value={r.time} />
            </div>
            <Details item={r} label={state(r)} />
          </article>
        )}
      />
      <Pager
        page={page}
        more={q.data.length === pageSize}
        next={() => set(page + 1)}
        back={() => set(page - 1)}
      />
    </>
  )
}
export function BillingPage() {
  const { t } = useLocale()
  const [search] = useSearchParams()
  const id = Number(search.get('user'))
  const tab = id > 0 ? 'users' : (search.get('tab') ?? 'users')
  return (
    <section className="grid min-w-0 gap-4">
      <nav
        aria-label={t('adminBilling')}
        className="flex w-fit max-w-full flex-wrap gap-1 rounded-lg bg-muted p-1"
      >
        {(
          [
            ['users', 'bwUsers'],

            ['cases', 'bwCases'],
          ] as const
        ).map(([v, label]) => (
          <Button
            key={v}
            asChild
            size="sm"
            variant="ghost"
            className={
              tab === v ? 'bg-background shadow-sm' : 'text-muted-foreground'
            }
          >
            <Link
              aria-current={tab === v ? 'page' : undefined}
              to={`?tab=${v}`}
            >
              {t(label)}
            </Link>
          </Button>
        ))}
      </nav>
      {id > 0 ? (
        <Statement key={id} id={id} />
      ) : tab === 'prices' ? (
        <Navigate replace to="/models?view=routes&pricing=" />
      ) : tab === 'cases' ? (
        <Cases />
      ) : (
        <Users />
      )}
    </section>
  )
}
