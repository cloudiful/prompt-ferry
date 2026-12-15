import { useState } from 'react'
import { myWallet, userWallet } from '@/generated/admin-api'
import { Link, useSearchParams } from 'react-router'
import { useQuery } from '@tanstack/react-query'
import { useForm } from '@tanstack/react-form'
import { LoaderCircle } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import {
  DataTable,
  type DataTableColumnDef,
} from '@/components/shared/DataTable'
import type {
  WalletLine,
  CostDetail,
  ModelRate,
  BillingUser,
  BillingCase,
  PriceVersion,
} from '@/generated/admin-api'
import {
  myWalletQueryKey,
  userWalletQueryKey,
  billingUsersOptions,
  billingCasesOptions,
  priceHistoryOptions,
} from '@/generated/admin-api/@tanstack/react-query.gen'
import { useLocale } from '@/lib/i18n'
import { useSessionStore } from '@/lib/session'
import { useNotifier } from '@/lib/notifier'
import { useWalletChange, usePriceChange } from '@/lib/billing'

function Pager({
  page,
  next,
  back,
  more,
}: {
  page: number
  next: () => void
  back: () => void
  more: boolean
}) {
  const { t } = useLocale()
  if (!page && !more) return null
  return (
    <div className="flex items-center justify-end gap-3">
      <Button variant="outline" disabled={!page} onClick={back}>
        {t('bwPrev')}
      </Button>
      {page + 1}
      <Button variant="outline" disabled={!more} onClick={next}>
        {t('bwNext')}
      </Button>
    </div>
  )
}
function Rate({ rate: r, cost: c }: { rate: ModelRate; cost?: CostDetail }) {
  const { t } = useLocale()
  const cells = [
    [t('bwInput'), r.input, c?.ordinary_input],
    [t('bwOutput'), r.output, c?.output],
    [t('bwRead'), r.cache_read ?? r.input, c?.cache_read],
    [t('bwWrite'), r.cache_write ?? r.input, c?.cache_write],
  ]
  return (
    <div className="grid gap-1 whitespace-normal text-xs">
      <strong className="break-all text-sm">{r.model}</strong>
      {r.mode === 'per_call' ? (
        <span>
          {t('bwCall')} · {r.per_call === '0' ? t('bwFree') : r.per_call}
        </span>
      ) : (
        <>
          <span>{t('bwTokens')}</span>
          {cells.map(([label, price, count]) => (
            <span key={label}>
              {label} · {count != null ? `${count} × ` : ''}
              {price}
            </span>
          ))}
        </>
      )}
      {c?.amount && (
        <b>
          {t('bwSpent')} ¥{c.amount} · {t('bwCharged')} ¥{c.collected}
        </b>
      )}
      {c?.shortfall && c.shortfall !== '0' && (
        <span className="text-destructive">
          {t('bwShort')} ¥{c.shortfall}
        </span>
      )}
      {c?.reason}
    </div>
  )
}
function Retry({ retry }: { retry: () => Promise<unknown> }) {
  const { t } = useLocale()
  return (
    <Button variant="outline" onClick={retry}>
      {t('bwError')}
    </Button>
  )
}
export function WalletPage({ id }: { id?: number }) {
  const { t } = useLocale(),
    me = useSessionStore((s) => s.me)
  const [pages, setPages] = useState<number[]>([])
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
  const cols: DataTableColumnDef<WalletLine>[] = [
    {
      id: 'time',
      header: t('bwTime'),
      cell: ({ row: { original: r } }) => (
        <div>
          {new Date(r.time).toLocaleString()}
          <div className="text-muted-foreground">
            {r.actor && `${t('bwActor')} #${r.actor}`}
          </div>
        </div>
      ),
    },
    {
      id: 'kind',
      header: t('bwType'),
      cell: ({ row: { original: r } }) =>
        t(
          r.kind === 'credit'
            ? 'bwCredit'
            : r.kind === 'debit'
              ? 'bwDebit'
              : 'bwSpent',
        ),
    },
    {
      id: 'amount',
      header: t('bwAmount'),
      cell: ({ row: { original: r } }) => (
        <div className="tabular-nums">
          <strong>{r.delta}</strong>
          <div className="text-xs text-muted-foreground">
            {r.before} → {r.after}
          </div>
        </div>
      ),
    },
    {
      id: 'detail',
      header: `${t('bwReason')} / ${t('bwCost')}`,
      cell: ({ row: { original: r } }) => (
        <div className="min-w-52 max-w-96 whitespace-normal break-all">
          {r.cost ? (
            <>
              <Rate rate={r.cost.price.rate} cost={r.cost} />
              <small>{r.request}</small>
            </>
          ) : (
            r.reason
          )}
        </div>
      ),
    },
  ]
  if (!data)
    return q.isError ? <Retry retry={q.refetch} /> : <p>{t('loading')}</p>
  const stats = [
    [t('bwBalance'), data.balance],
    [t('bwHeld'), data.reserved],
    [t('bwToday'), data.today],
    [t('bwMonth'), data.month],
    [t('bwAll'), data.consumption],
    [t('bwCredit'), data.credits],
    [t('bwDebit'), data.manual_debits],
  ]
  return (
    <section className="grid min-w-0 gap-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="font-semibold">
          {t('bwStatement')} {id && `#${id}`}
        </h2>
        <span className="text-xs text-muted-foreground">{t('bwZone')}</span>
      </div>
      <dl className="grid grid-cols-2 gap-2 lg:grid-cols-4">
        {stats.map(([name, value]) => (
          <div key={name} className="rounded-lg border bg-card p-3">
            <dt className="text-xs text-muted-foreground">{name}</dt>
            <dd className="break-all font-semibold tabular-nums">¥{value}</dd>
          </div>
        ))}
      </dl>
      {q.isError && <Retry retry={q.refetch} />}
      {id !== undefined && <Adjustment id={id} reset={() => setPages([])} />}
      <DataTable
        columns={cols}
        data={data.lines}
        renderCard={(r) => (
          <article className="grid gap-2 rounded-lg border bg-card p-3 text-sm break-all">
            <div className="flex justify-between">
              <strong>
                {t(
                  r.kind === 'credit'
                    ? 'bwCredit'
                    : r.kind === 'debit'
                      ? 'bwDebit'
                      : 'bwSpent',
                )}{' '}
                · ¥{r.delta}
              </strong>
              <time className="text-xs text-muted-foreground">
                {new Date(r.time).toLocaleString()}
              </time>
            </div>
            <div className="text-xs">
              {t('bwBalance')} · {r.before} → {r.after}
            </div>
            {r.cost ? (
              <>
                <Rate rate={r.cost.price.rate} cost={r.cost} />
                <small>{r.request}</small>
              </>
            ) : (
              <span>
                {r.reason} · {t('bwActor')} #{r.actor}
              </span>
            )}
          </article>
        )}
        label={t('bwStatement')}
        getRowId={(r) => r.id}
      />
      <Pager
        page={pages.length}
        more={data.lines.length === 20}
        next={() => setPages([...pages, Number(data.lines.at(-1)?.id)])}
        back={() => setPages(pages.slice(0, -1))}
      />
    </section>
  )
}
function Adjustment({ id, reset }: { id: number; reset: () => void }) {
  const { t } = useLocale(),
    { notifySuccess, notifyApiError } = useNotifier(),
    action = useWalletChange(id)
  const [failed, setFailed] = useState(false)
  const form = useForm({
    defaultValues: { direction: 'credit', amount: '', reason: '' },
    onSubmit: async ({ value, formApi }) => {
      try {
        const result = await action.submit({ ...value })
        if (result.executed) {
          setFailed(false)
          formApi.reset()
          reset()
          notifySuccess(t('bwSaved'))
        }
      } catch (e) {
        setFailed(true)
        notifyApiError(e)
      }
    },
  })
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault()
        void form.handleSubmit()
      }}
    >
      <fieldset
        disabled={action.pending}
        className="flex flex-wrap items-end gap-3 rounded-lg border p-3 text-sm"
      >
        <form.Field name="direction">
          {(f) => (
            <label>
              {t('bwDirection')}
              <select
                className="block h-9 rounded-md border bg-background px-2"
                value={f.state.value}
                onChange={(e) => f.handleChange(e.target.value)}
              >
                <option value="credit">{t('bwCredit')}</option>
                <option value="debit">{t('bwDebit')}</option>
              </select>
            </label>
          )}
        </form.Field>
        <form.Field name="amount">
          {(f) => (
            <label>
              {t('bwAmount')}
              <Input
                required
                inputMode="decimal"
                pattern="[0-9]+([.][0-9]{1,9})?"
                value={f.state.value}
                onChange={(e) => f.handleChange(e.target.value)}
              />
            </label>
          )}
        </form.Field>
        <form.Field name="reason">
          {(f) => (
            <label className="grow">
              {t('bwReason')}
              <Input
                required
                value={f.state.value}
                onChange={(e) => f.handleChange(e.target.value)}
              />
            </label>
          )}
        </form.Field>
        <Button type="submit" disabled={action.pending}>
          {action.pending && <LoaderCircle className="animate-spin" />}
          {t('bwSubmit')}
        </Button>
        {failed && (
          <span role="alert" className="text-destructive">
            {t('bwRetry')}
          </span>
        )}
      </fieldset>
    </form>
  )
}
function Users() {
  const { t } = useLocale(),
    [page, set] = useState(0)
  const q = useQuery(billingUsersOptions({ query: { offset: page * 20 } }))
  const cols: DataTableColumnDef<BillingUser>[] = [
    {
      id: 'user',
      header: t('user'),
      cell: ({ row: { original: r } }) => (
        <Link className="underline" to={`?user=${r.id}`}>
          {r.login} · #{r.id}
        </Link>
      ),
    },
    {
      id: 'balance',
      header: t('bwBalance'),
      cell: ({ row }) => `¥${row.original.balance}`,
    },
  ]
  if (q.isError) return <Retry retry={q.refetch} />
  return (
    <>
      <DataTable
        columns={cols}
        data={q.data ?? []}
        label={t('bwUsers')}
        loading={q.isPending}
        getRowId={(r) => String(r.id)}
      />
      <Pager
        page={page}
        more={q.data?.length === 20}
        next={() => set(page + 1)}
        back={() => set(page - 1)}
      />
    </>
  )
}
function Cases() {
  const { t } = useLocale(),
    [page, set] = useState(0)
  const q = useQuery(billingCasesOptions({ query: { offset: page * 20 } }))
  const cols: DataTableColumnDef<BillingCase>[] = [
    {
      id: 'user',
      header: t('user'),
      cell: ({ row: { original: r } }) => (
        <Link className="underline" to={`?user=${r.user}`}>
          #{r.user}
        </Link>
      ),
    },
    {
      id: 'state',
      header: t('bwState'),
      cell: ({ row: { original: r } }) => (
        <div>
          {t(
            r.state === 'held'
              ? 'bwActive'
              : r.state === 'review'
                ? 'bwReview'
                : 'bwShort',
          )}{' '}
          · {t('bwHeld')} ¥{r.hold}
          <div>{new Date(r.time).toLocaleString()}</div>
          <small>{r.request}</small>
        </div>
      ),
    },
    {
      id: 'cost',
      header: t('bwCost'),
      cell: ({ row: { original: r } }) => (
        <Rate rate={r.cost.price.rate} cost={r.cost} />
      ),
    },
  ]
  if (q.isError) return <Retry retry={q.refetch} />
  return (
    <>
      <DataTable
        columns={cols}
        data={q.data ?? []}
        label={t('bwCases')}
        renderCard={(r) => (
          <article className="grid gap-2 rounded-lg border bg-card p-3 text-sm break-all">
            <Link className="underline" to={`?user=${r.user}`}>
              #{r.user} ·{' '}
              {t(
                r.state === 'held'
                  ? 'bwActive'
                  : r.state === 'review'
                    ? 'bwReview'
                    : 'bwShort',
              )}{' '}
              · {t('bwHeld')} ¥{r.hold}
            </Link>
            <time>{new Date(r.time).toLocaleString()}</time>
            <Rate rate={r.cost.price.rate} cost={r.cost} />
            <small>{r.request}</small>
          </article>
        )}
        loading={q.isPending}
        getRowId={(r) => r.request}
      />
      <Pager
        page={page}
        more={q.data?.length === 20}
        next={() => set(page + 1)}
        back={() => set(page - 1)}
      />
    </>
  )
}
function Prices({ model }: { model: string }) {
  const { t } = useLocale(),
    { notifySuccess, notifyApiError } = useNotifier(),
    action = usePriceChange(model)
  const [pages, setPages] = useState<number[]>([])
  const q = useQuery(
    priceHistoryOptions({ query: { model, before: pages.at(-1) } }),
  )
  const form = useForm({
    defaultValues: {
      mode: 'per_call',
      per_call: '',
      input: '',
      output: '',
      cache_read: '',
      cache_write: '',
    },
    onSubmit: async ({ value: v }) => {
      const body: ModelRate =
        v.mode === 'tokens'
          ? {
              model,
              mode: 'tokens',
              input: v.input,
              output: v.output,
              cache_read: v.cache_read || null,
              cache_write: v.cache_write || null,
            }
          : {
              model,
              mode: 'per_call',
              per_call: v.mode === 'free' ? '0' : v.per_call,
            }
      try {
        const result = await action.submit(body)
        if (result.executed) {
          setPages([])
          notifySuccess(t('bwSaved'))
        }
      } catch (e) {
        notifyApiError(e)
      }
    },
  })
  const cols: DataTableColumnDef<PriceVersion>[] = [
    {
      id: 'time',
      header: t('bwTime'),
      cell: ({ row: { original: r } }) =>
        `#${r.version} · ${new Date(r.time).toLocaleString()}`,
    },
    {
      id: 'rate',
      header: t('bwHistory'),
      cell: ({ row }) => <Rate rate={row.original.rate} />,
    },
  ]
  const fields = {
    input: 'bwInput',
    output: 'bwOutput',
    cache_read: 'bwRead',
    cache_write: 'bwWrite',
    per_call: 'bwCall',
  } as const
  return (
    <>
      <form
        onSubmit={(e) => {
          e.preventDefault()
          void form.handleSubmit()
        }}
      >
        <fieldset
          disabled={action.pending}
          className="flex flex-wrap items-end gap-3 rounded-lg border p-3 text-sm"
        >
          <form.Field name="mode">
            {(f) => (
              <label>
                {t('bwMode')}
                <select
                  className="block h-9 rounded-md border bg-background px-2"
                  value={f.state.value}
                  onChange={(e) => f.handleChange(e.target.value)}
                >
                  <option value="per_call">{t('bwCall')}</option>
                  <option value="tokens">{t('bwTokens')}</option>
                  <option value="free">{t('bwFree')}</option>
                </select>
              </label>
            )}
          </form.Field>
          <form.Subscribe selector={(s) => s.values.mode}>
            {(mode) => (
              <>
                {(Object.keys(fields) as (keyof typeof fields)[])
                  .filter((k) =>
                    mode === 'tokens'
                      ? k !== 'per_call'
                      : mode === 'per_call' && k === 'per_call',
                  )
                  .map((k) => (
                    <form.Field name={k} key={k}>
                      {(f) => (
                        <label className="w-36">
                          {t(fields[k])}
                          <Input
                            inputMode="decimal"
                            required={!k.startsWith('cache')}
                            pattern={
                              mode === 'tokens'
                                ? '[0-9]+([.][0-9]{1,3})?'
                                : '[0-9]+([.][0-9]{1,9})?'
                            }
                            value={f.state.value}
                            onChange={(e) => f.handleChange(e.target.value)}
                          />
                        </label>
                      )}
                    </form.Field>
                  ))}
                {mode === 'tokens' && (
                  <span className="basis-full text-muted-foreground">
                    {t('bwHint')}
                  </span>
                )}
              </>
            )}
          </form.Subscribe>
          <Button type="submit" disabled={action.pending}>
            {action.pending && <LoaderCircle className="animate-spin" />}
            {t('bwSave')}
          </Button>
        </fieldset>
      </form>
      {q.isError ? (
        <Retry retry={q.refetch} />
      ) : (
        <DataTable
          data={q.data ?? []}
          columns={cols}
          loading={q.isPending}
          label={t('bwHistory')}
          emptyLabel={!pages.length ? t('bwMissing') : undefined}
          getRowId={(r) => r.version}
        />
      )}
      <Pager
        page={pages.length}
        more={q.data?.length === 20}
        next={() => setPages([...pages, Number(q.data?.at(-1)?.version)])}
        back={() => setPages(pages.slice(0, -1))}
      />
    </>
  )
}
function PriceEditor() {
  const { t } = useLocale(),
    [name, set] = useState('')
  return (
    <>
      <label className="max-w-sm text-sm">
        {t('bwModel')}
        <Input value={name} onChange={(e) => set(e.target.value)} />
      </label>
      {name.trim() && <Prices key={name.trim()} model={name.trim()} />}
    </>
  )
}
export function BillingPage() {
  const { t } = useLocale(),
    [search] = useSearchParams(),
    id = Number(search.get('user')),
    tab = search.get('tab')
  return (
    <section className="grid min-w-0 gap-4">
      <nav className="flex flex-wrap gap-2">
        {(
          [
            ['users', 'bwUsers'],
            ['prices', 'bwPrices'],
            ['cases', 'bwCases'],
          ] as const
        ).map(([v, label]) => (
          <Button
            key={v}
            asChild
            variant={(tab ?? 'users') === v ? 'default' : 'outline'}
          >
            <Link to={`?tab=${v}`}>{t(label)}</Link>
          </Button>
        ))}
      </nav>
      {id > 0 ? (
        <WalletPage key={id} id={id} />
      ) : tab === 'prices' ? (
        <PriceEditor />
      ) : tab === 'cases' ? (
        <Cases />
      ) : (
        <Users />
      )}
    </section>
  )
}
