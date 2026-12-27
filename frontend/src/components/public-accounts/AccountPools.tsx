import {
  useLayoutEffect,
  type ComponentProps,
  type ReactNode,
  type RefObject,
} from 'react'
import { Badge, Button, Select } from '@cloudiful/ui/controls'
import { EmptyState, LoadingState } from '@cloudiful/ui/feedback'
import { ArrowLeft, ChevronRight } from 'lucide-react'
import type {
  PublicAccount,
  PublicAccountEndpoint,
  PublicAccountPoolResponse,
} from '@/generated/admin-api'
import { EndpointsTable } from '@/components/endpoints/EndpointsTable'
import { useLocale } from '@/lib/i18n'
import { AccountTable, poolQualifier } from './AccountTable'

type Props = {
  table: Omit<ComponentProps<typeof EndpointsTable>, 'renderName'>
  active: string | null
  openNode: (id: string, other?: boolean) => void
  backToNodes: () => void
  restoreList: () => void
  fallback: RefObject<HTMLButtonElement | null>
  userId: number
  personal?: PublicAccountPoolResponse
  moderation?: PublicAccountPoolResponse
  destination?: PublicAccountEndpoint
  busy: boolean
  incomplete: boolean
  manage: ReactNode
  income: ReactNode
  toggle: (endpoint: PublicAccountEndpoint) => ReactNode
  add: (endpoint: PublicAccountEndpoint) => ReactNode
  onAction: ComponentProps<typeof AccountTable>['onAction']
}

export function AccountPools({
  table,
  active,
  openNode,
  backToNodes,
  restoreList,
  fallback,
  userId,
  personal,
  moderation,
  destination,
  busy,
  incomplete,
  manage,
  income,
  toggle,
  add,
  onAction,
}: Props) {
  const { t } = useLocale()
  const mine = new Map<string, PublicAccount[]>()
  const owned = new Set<string>()
  for (const account of personal?.accounts ?? []) {
    if (account.owner_user_id !== userId || owned.has(account.account_id))
      continue
    owned.add(account.account_id)
    const group = mine.get(account.endpoint_id) ?? []
    group.push(account)
    mine.set(account.endpoint_id, group)
  }
  useLayoutEffect(() => {
    if (active) fallback.current?.focus({ preventScroll: true })
  }, [active, fallback])
  useLayoutEffect(() => {
    if (!active && !table.loading && !incomplete) restoreList()
  }, [active, table.loading, incomplete, restoreList])
  if (!active) {
    const items = [...table.items].sort(
      (a, b) =>
        Number(mine.has(b.endpoint_id)) - Number(mine.has(a.endpoint_id)),
    )
    const visible = new Set(items.map((item) => item.endpoint_id))
    const others = [...mine].filter(([id]) => !visible.has(id))
    return (
      <>
        {(income || (!table.loading && others.length > 0)) && (
          <div className="flex min-w-0 flex-wrap items-center justify-between gap-2">
            {!table.loading && others.length > 0 && (
              <Select
                data-other-nodes
                className="min-w-0 max-w-full"
                aria-label={t('otherOwnedNodes')}
                value=""
                onChange={(event) => openNode(event.target.value, true)}
              >
                <option value="" disabled>
                  {t('otherOwnedNodes')}
                </option>
                {others.map(([id, rows]) => (
                  <option key={id} value={id}>
                    {rows[0].endpoint_name}
                  </option>
                ))}
              </Select>
            )}
            {income}
          </div>
        )}
        <EndpointsTable
          {...table}
          items={items}
          renderName={({ name, endpoint_id: id }) => (
            <button
              type="button"
              data-account-node={id}
              aria-label={name}
              onClick={() => openNode(id)}
              className="flex max-w-full cursor-pointer flex-wrap items-center gap-x-2 gap-y-1 rounded px-1 text-left wrap-anywhere hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-current"
            >
              <span className="font-semibold" data-endpoint-name>
                {name}
              </span>
              {mine.has(id) && (
                <Badge tone="info">
                  {t('poolMine')} {mine.get(id)?.length}
                </Badge>
              )}
              <ChevronRight
                className="size-4 text-muted-foreground"
                aria-hidden
              />
            </button>
          )}
        />
      </>
    )
  }
  const item = table.items.find((row) => row.endpoint_id === active)
  const settings = moderation?.endpoints.find(
    (row) => row.endpoint_id === active,
  )
  const personalRows = mine.get(active) ?? []
  const accounts = [
    ...personalRows,
    ...(moderation?.accounts ?? []).filter(
      (a) =>
        a.endpoint_id === active &&
        a.owner_user_id !== userId &&
        !owned.has(a.account_id),
    ),
  ]
  const name =
    item?.name ??
    settings?.name ??
    destination?.name ??
    accounts[0]?.endpoint_name
  const disabled =
    (item?.enabled ??
      settings?.enabled ??
      personalRows[0]?.endpoint_enabled) === false
  const qualifier = poolQualifier(settings ?? destination ?? accounts[0], t)
  return (
    <>
      <div>
        <Button ref={fallback} variant="outline" onClick={backToNodes}>
          <ArrowLeft aria-hidden className="size-4" />
          {t('backToNodes')}
        </Button>
      </div>
      {!name ? (
        table.loading ? (
          <LoadingState>{t('loading')}</LoadingState>
        ) : (
          !incomplete && <EmptyState>{t('upstreamNodeNotFound')}</EmptyState>
        )
      ) : (
        <>
          <div className="flex min-w-0 flex-wrap items-center justify-between gap-3">
            <div className="flex min-w-0 flex-wrap items-center gap-2 wrap-anywhere">
              <h2 className="text-lg font-semibold">{name}</h2>
              {qualifier && (
                <span className="text-muted-foreground">{qualifier}</span>
              )}
              {!incomplete && (
                <Badge tone={destination ? 'info' : 'neutral'}>
                  {t(
                    destination
                      ? 'poolAccepting'
                      : disabled
                        ? 'poolDisabled'
                        : 'poolNotAvailable',
                  )}
                </Badge>
              )}
            </div>
            {(manage || settings) && (
              <div className="flex flex-wrap gap-2">
                {manage}
                {settings && toggle(settings)}
              </div>
            )}
          </div>
          <section className="grid min-w-0 gap-3 border-t pt-4">
            <div className="flex items-center justify-between gap-2">
              <h3 className="font-semibold">
                {t('nodeAccounts')} · {accounts.length}
              </h3>
              {destination && add(destination)}
            </div>
            {accounts.length ? (
              <AccountTable
                admin={!table.readOnly}
                userId={userId}
                owned={owned}
                accounts={accounts}
                busy={busy}
                onAction={onAction}
              />
            ) : (
              !incomplete && <EmptyState>{t('poolNoAccounts')}</EmptyState>
            )}
          </section>
        </>
      )}
    </>
  )
}
