import {
  useEffect,
  useRef,
  type ComponentProps,
  type ReactNode,
  type RefObject,
} from 'react'
import { Badge, Button } from '@cloudiful/ui/controls'
import { ChevronRight } from 'lucide-react'
import type {
  ProviderEndpoint,
  PublicAccount,
  PublicAccountEndpoint,
  PublicAccountPoolResponse,
} from '@/generated/admin-api'
import { EndpointsTable } from '@/components/endpoints/EndpointsTable'
import { useLocale } from '@/lib/i18n'
import type { EndpointListItemView } from '@/models/endpoints'
import { AccountTable, poolQualifier } from './AccountTable'

type Props = {
  table: Omit<ComponentProps<typeof EndpointsTable>, 'renderName'>
  active: string | null
  activate: (id: string | null) => void
  fallback: RefObject<HTMLButtonElement | null>
  userId: number
  personal?: PublicAccountPoolResponse
  moderation?: PublicAccountPoolResponse
  nodes?: ProviderEndpoint[]
  available: PublicAccountEndpoint[]
  busy: boolean
  incomplete: boolean
  manage: (id: string, name: string) => ReactNode
  toggle: (endpoint: PublicAccountEndpoint) => ReactNode
  add: (id: string) => ReactNode
  onAction: ComponentProps<typeof AccountTable>['onAction']
}

export function AccountPools({
  table,
  active,
  activate,
  fallback,
  userId,
  personal,
  moderation,
  nodes,
  available,
  busy,
  incomplete,
  manage,
  toggle,
  add,
  onAction,
}: Props) {
  const { t } = useLocale()
  const opener = useRef<HTMLButtonElement | null>(null)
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
  const items = [...table.items].sort(
    (a, b) => Number(mine.has(b.endpoint_id)) - Number(mine.has(a.endpoint_id)),
  )
  const visible = new Set(items.map((item) => item.endpoint_id))
  const shortcuts = [...mine].filter(([id]) => !visible.has(id))
  const item = items.find((row) => row.endpoint_id === active)
  const node = nodes?.find((row) => row.endpoint_id === active)
  const settings = moderation?.endpoints.find(
    (row) => row.endpoint_id === active,
  )
  const destination = available.find((row) => row.endpoint_id === active)
  const personalRows = active ? (mine.get(active) ?? []) : []
  const disabled =
    (item?.enabled ??
      settings?.enabled ??
      personalRows[0]?.endpoint_enabled) === false
  const accounts = [
    ...personalRows,
    ...(moderation?.accounts ?? []).filter(
      (a) =>
        a.endpoint_id === active &&
        a.owner_user_id !== userId &&
        !owned.has(a.account_id),
    ),
  ]
  const name = item?.name ?? personalRows[0]?.endpoint_name
  useEffect(() => {
    if (active) fallback.current?.focus()
  }, [active, fallback])
  useEffect(() => {
    if (active && !name && !incomplete && !table.loading) activate(null)
  }, [active, name, incomplete, table.loading, activate])
  function close() {
    activate(null)
    if (opener.current?.isConnected) opener.current.focus()
    else if (active)
      Array.from(
        document.querySelectorAll<HTMLButtonElement>(
          `button[data-account-node="${CSS.escape(active)}"]`,
        ),
      )
        .find((button) => button.offsetWidth > 0)
        ?.focus()
  }
  function renderName({
    endpoint_id: id,
    name,
  }: Pick<EndpointListItemView, 'endpoint_id' | 'name'>) {
    const count = mine.get(id)?.length
    const expanded = active === id
    return (
      <button
        type="button"
        data-account-node={id}
        aria-expanded={expanded}
        aria-label={`${name} · ${t('nodeAccounts')}`}
        className="flex max-w-full cursor-pointer flex-wrap items-center gap-x-2 gap-y-1 rounded px-1 text-left wrap-anywhere hover:underline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-current"
        onClick={(event) => {
          if (expanded) return close()
          opener.current = event.currentTarget
          activate(id)
        }}
      >
        <span className="font-semibold" data-endpoint-name>
          {name}
        </span>
        {count && (
          <Badge tone="info">
            {t('poolMine')} {count}
          </Badge>
        )}
        <span className="inline-flex items-center text-xs text-muted-foreground">
          {t('nodeAccounts')}
          <ChevronRight
            aria-hidden
            className={`size-4 ${expanded ? 'rotate-90' : ''}`}
          />
        </span>
      </button>
    )
  }
  return (
    <>
      {!!shortcuts.length && (
        <div className="flex min-w-0 flex-wrap gap-3">
          {shortcuts.map(([id, rows]) => (
            <div key={id} className="min-w-0">
              {renderName({ endpoint_id: id, name: rows[0].endpoint_name })}
            </div>
          ))}
        </div>
      )}
      {active && name && (
        <section
          className="grid min-w-0 gap-4 rounded-md border p-3"
          aria-label={name}
        >
          <div className="flex min-w-0 items-center justify-between gap-3">
            <h2 className="flex min-w-0 flex-wrap items-baseline gap-2 wrap-anywhere">
              <strong>{name}</strong>
              <span className="text-xs text-muted-foreground">
                {poolQualifier(
                  settings ?? destination ?? accounts[0] ?? node,
                  t,
                )}
              </span>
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
            </h2>
            <Button ref={fallback} variant="outline" onClick={close}>
              {t('collapseAccounts')}
            </Button>
          </div>
          {(destination || !table.readOnly || settings) && (
            <div className="flex flex-wrap gap-2">
              {destination && add(active)}
              {!table.readOnly && manage(active, name)}
              {settings && toggle(settings)}
            </div>
          )}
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
            !incomplete &&
            (destination || settings) && (
              <span className="text-muted-foreground">
                {t('poolNoAccounts')}
              </span>
            )
          )}
        </section>
      )}
      <EndpointsTable
        {...table}
        items={items}
        renderName={renderName}
        onPage={(change) => {
          activate(null)
          table.onPage(change)
        }}
      />
    </>
  )
}
