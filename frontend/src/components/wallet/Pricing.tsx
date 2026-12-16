import { useState } from 'react'
import { useForm } from '@tanstack/react-form'
import { useQuery } from '@tanstack/react-query'
import { Search } from 'lucide-react'
import { formatApiError } from '@/api'
import {
  DataTable,
  type DataTableColumnDef,
} from '@/components/shared/DataTable'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import type { ModelRate, PriceVersion } from '@/generated/admin-api'
import { priceHistoryOptions } from '@/generated/admin-api/@tanstack/react-query.gen'
import { usePriceChange } from '@/lib/billing'
import { useLocale } from '@/lib/i18n'
import { useNotifier } from '@/lib/notifier'
import { Rate } from './Details'
import {
  EditDialog,
  Loading,
  Pager,
  pageSize,
  Retry,
  Timestamp,
} from './Shared'

const tokenFields = ['input', 'output', 'cache_read', 'cache_write'] as const
const labels = {
  input: 'bwInput',
  output: 'bwOutput',
  cache_read: 'bwRead',
  cache_write: 'bwWrite',
  per_call: 'bwPerCall',
  per_hour: 'bwHour',
} as const
function ChangePrice({
  model,
  current,
  reset,
}: {
  model: string
  current?: ModelRate
  reset: () => void
}) {
  const { t } = useLocale()
  const { notifySuccess } = useNotifier()
  const action = usePriceChange(model)
  const [open, setOpen] = useState(false)
  const [error, setError] = useState('')
  const form = useForm({
    defaultValues: {
      mode: current?.per_call === '0' ? 'free' : (current?.mode ?? 'per_call'),
      per_call: current?.per_call ?? '',
      per_hour: current?.per_hour ?? '',
      input: current?.input ?? '',
      output: current?.output ?? '',
      cache_read: current?.cache_read ?? '',
      cache_write: current?.cache_write ?? '',
    },
    onSubmit: async ({ value: v }) => {
      const body: ModelRate =
        v.mode === 'tokens'
          ? {
              model,
              mode: 'tokens',
              input: v.input,
              output: v.output || '0',
              cache_read: v.cache_read || null,
              cache_write: v.cache_write || null,
            }
          : v.mode === 'per_hour'
            ? { model, mode: 'per_hour', per_hour: v.per_hour }
            : {
                model,
                mode: 'per_call',
                per_call: v.mode === 'free' ? '0' : v.per_call,
              }
      setError('')
      try {
        const outcome = await action.submit(body)
        if (!outcome.executed) return
        setOpen(false)
        reset()
        notifySuccess(t('bwSaved'))
      } catch (e) {
        setError(
          formatApiError(e).endsWith('invalid rates or precision')
            ? t('bwRateError')
            : formatApiError(e),
        )
      }
    },
  })
  const trigger = t(current ? 'bwChange' : 'bwSet')
  return (
    <EditDialog
      trigger={trigger}
      title={`${trigger} · ${model}`}
      submit={t('save')}
      pending={action.pending}
      error={error}
      open={open}
      onOpenChange={(v) => {
        if (v && !error) form.reset()
        setOpen(v)
      }}
      onSubmit={form.handleSubmit}
    >
      <form.Field name="mode">
        {(f) => (
          <div className="grid gap-2">
            <Label htmlFor="price-mode">{t('bwMode')}</Label>
            <Select
              disabled={action.pending}
              value={f.state.value}
              onValueChange={f.handleChange}
            >
              <SelectTrigger className="w-full" id="price-mode">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="per_call">{t('bwCallMode')}</SelectItem>
                <SelectItem value="per_hour">{t('bwHour')}</SelectItem>
                <SelectItem value="tokens">{t('bwTokenMode')}</SelectItem>
                <SelectItem value="free">{t('bwFree')}</SelectItem>
              </SelectContent>
            </Select>
          </div>
        )}
      </form.Field>
      <form.Subscribe selector={(s) => s.values.mode}>
        {(mode) => {
          if (mode === 'free') return null
          const tokens = mode === 'tokens'
          const fields = tokens
            ? tokenFields
            : mode === 'per_hour'
              ? (['per_hour'] as const)
              : (['per_call'] as const)
          return (
            <div className="grid gap-3">
              {tokens && (
                <span className="text-sm font-medium">{t('bwTokens')}</span>
              )}
              <div className={tokens ? 'grid grid-cols-2 gap-3' : 'grid'}>
                {fields.map((k) => (
                  <form.Field key={k} name={k}>
                    {(f) => (
                      <div className="grid min-w-0 gap-2">
                        <Label htmlFor={`rate-${k}`}>{t(labels[k])}</Label>
                        <Input
                          id={`rate-${k}`}
                          required={k !== 'output' && !k.startsWith('cache')}
                          inputMode="decimal"
                          pattern={
                            tokens
                              ? '[0-9]+([.][0-9]{1,3})?'
                              : '[0-9]+([.][0-9]{1,9})?'
                          }
                          value={f.state.value}
                          onChange={(e) => f.handleChange(e.target.value)}
                        />
                      </div>
                    )}
                  </form.Field>
                ))}
              </div>
              {tokens && (
                <small className="text-muted-foreground">{t('bwHint')}</small>
              )}
            </div>
          )
        }}
      </form.Subscribe>
    </EditDialog>
  )
}
function Prices({ model }: { model: string }) {
  const { t } = useLocale()
  const [pages, setPages] = useState<number[]>([])
  const first = useQuery(priceHistoryOptions({ query: { model } }))
  const older = useQuery({
    ...priceHistoryOptions({ query: { model, before: pages.at(-1) } }),
    enabled: pages.length > 0,
  })
  const history = pages.length ? older : first
  const current = first.data?.[0]
  const rows = pages.length ? (older.data ?? []) : (first.data?.slice(1) ?? [])
  const cols: DataTableColumnDef<PriceVersion>[] = [
    {
      id: 'time',
      header: t('time'),
      cell: ({ row }) => (
        <span>
          #{row.original.version} · <Timestamp value={row.original.time} />
        </span>
      ),
    },
    {
      id: 'rate',
      header: t('bwMode'),
      cell: ({ row }) => <Rate rate={row.original.rate} />,
    },
  ]
  if (first.isPending) return <Loading />
  if (first.isError && !first.data) return <Retry retry={first.refetch} />
  return (
    <>
      <section className="grid min-w-0 gap-3 rounded-xl border bg-card p-4 text-sm">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="min-w-0">
            <div className="text-xs text-muted-foreground">
              {t('bwCurrent')}
            </div>
            <h2 className="break-all font-semibold">{model}</h2>
          </div>
          <ChangePrice
            model={model}
            current={current?.rate}
            reset={() => setPages([])}
          />
        </div>
        {current ? (
          <>
            <Rate rate={current.rate} />
            <span className="text-xs text-muted-foreground">
              #{current.version} · <Timestamp value={current.time} />
            </span>
          </>
        ) : (
          <span>{t('bwMissing')}</span>
        )}
      </section>
      {first.isError && <Retry retry={first.refetch} />}
      {!!pages.length && older.isError && <Retry retry={older.refetch} />}
      {!!(rows.length || pages.length) && (
        <details className="min-w-0">
          <summary className="cursor-pointer py-2 text-sm font-medium">
            {t('bwHistory')}
          </summary>
          {history.isPending ? (
            <Loading />
          ) : (
            !history.isError && (
              <div className="grid min-w-0 gap-3">
                <DataTable
                  columns={cols}
                  data={rows}
                  label={t('bwHistory')}
                  getRowId={(r) => r.version}
                  renderCard={(r) => (
                    <article className="grid gap-2 rounded-lg border bg-card p-3 text-sm">
                      <span>
                        #{r.version} · <Timestamp value={r.time} />
                      </span>
                      <Rate rate={r.rate} />
                    </article>
                  )}
                />
                <Pager
                  page={pages.length}
                  more={history.data?.length === pageSize}
                  next={() =>
                    setPages([...pages, Number(rows.at(-1)?.version)])
                  }
                  back={() => setPages(pages.slice(0, -1))}
                />
              </div>
            )
          )}
        </details>
      )}
    </>
  )
}
export function Pricing({ pattern }: { pattern: string }) {
  const { t } = useLocale()
  const wildcard = pattern.includes('*')
  const exact = wildcard ? '' : pattern.trim()
  const [model, setModel] = useState(exact)
  const form = useForm({
    defaultValues: { name: exact },
    onSubmit: ({ value }) => {
      const name = value.name.trim()
      if (name && !name.includes('*')) setModel(name)
    },
  })
  return (
    <>
      <form
        className="flex max-w-xl items-end gap-2"
        onSubmit={(e) => {
          e.preventDefault()
          void form.handleSubmit()
        }}
      >
        <form.Field name="name">
          {(f) => (
            <div className="grid min-w-0 flex-1 gap-2">
              <Label htmlFor="lookup-model">
                {wildcard || f.state.value.includes('*')
                  ? t('bwExact')
                  : t('bwModel')}
              </Label>
              <Input
                id="lookup-model"
                autoFocus
                pattern="[^*]+"
                title={t('bwExact')}
                placeholder={wildcard ? pattern : undefined}
                value={f.state.value}
                required
                onChange={(e) => f.handleChange(e.target.value)}
              />
            </div>
          )}
        </form.Field>
        <form.Subscribe selector={(s) => s.values.name.trim()}>
          {(name) => (
            <Button
              type="submit"
              disabled={!name || name.includes('*') || model === name}
            >
              <Search />
              {t('bwLookup')}
            </Button>
          )}
        </form.Subscribe>
      </form>
      {model && <Prices key={model} model={model} />}
    </>
  )
}
