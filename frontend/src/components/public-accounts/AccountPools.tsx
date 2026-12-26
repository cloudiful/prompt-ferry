import { useState, type ComponentProps, type ReactNode } from 'react'
import { Badge } from '@cloudiful/ui/controls'
import { EmptyState } from '@cloudiful/ui/feedback'
import type {
  ProviderEndpoint,
  PublicAccount,
  PublicAccountEndpoint,
  PublicAccountPoolResponse,
} from '@/generated/admin-api'
import { useLocale } from '@/lib/i18n'
import { ChevronRight } from 'lucide-react'
import { AccountTable, poolQualifier } from './AccountTable'

type Pool = {
  id: string
  available?: PublicAccountEndpoint
  settings?: PublicAccountEndpoint
  node?: ProviderEndpoint
  accounts: PublicAccount[]
  mine: number
}

type Props = {
  admin: boolean
  userId: number
  personal?: PublicAccountPoolResponse
  moderation?: PublicAccountPoolResponse
  nodes?: ProviderEndpoint[]
  busy: boolean
  incomplete: boolean
  platformLink: boolean
  manage: (node: ProviderEndpoint) => ReactNode
  toggle: (endpoint: PublicAccountEndpoint) => ReactNode
  add: (id: string) => ReactNode
  onAction: ComponentProps<typeof AccountTable>['onAction']
}

function groupPools({ personal, moderation, nodes, userId }: Props) {
  const pools = new Map<string, Pool>()
  function get(id: string): Pool {
    const existing = pools.get(id)
    if (existing) return existing
    const group = { id, accounts: [], mine: 0 }
    pools.set(id, group)
    return group
  }
  for (const endpoint of personal?.endpoints ?? [])
    get(endpoint.endpoint_id).available = endpoint
  for (const endpoint of moderation?.endpoints ?? [])
    get(endpoint.endpoint_id).settings = endpoint
  for (const node of nodes ?? []) get(node.endpoint_id).node = node
  const accounts = new Map<string, PublicAccount>()
  for (const account of personal?.accounts ?? []) {
    if (account.owner_user_id === userId)
      accounts.set(account.account_id, account)
  }
  const owned = new Set(accounts.keys())
  for (const account of moderation?.accounts ?? []) {
    if (!owned.has(account.account_id))
      accounts.set(account.account_id, account)
  }
  for (const account of accounts.values()) {
    const pool = get(account.endpoint_id)
    pool.accounts.push(account)
    if (account.owner_user_id === userId) pool.mine++
  }
  for (const pool of pools.values()) {
    if (pool.mine)
      pool.accounts.sort(
        (a, b) =>
          Number(b.owner_user_id === userId) -
          Number(a.owner_user_id === userId),
      )
  }
  const groups = [...pools.values()].sort(
    (a, b) => Number(!!b.mine) - Number(!!a.mine),
  )
  return { groups, owned }
}

function PoolDetails({
  pool,
  owned,
  options,
}: {
  pool: Pool
  owned: Set<string>
  options: Props
}) {
  const { t } = useLocale()
  const {
    admin,
    add,
    toggle,
    manage,
    busy,
    incomplete,
    onAction,
    platformLink,
    userId,
  } = options
  const { available, settings, node, accounts, mine } = pool
  const endpoint = settings ?? available
  const first = accounts[0]
  const open = endpoint?.open ?? first?.endpoint_open
  const enabled = endpoint?.enabled ?? first?.endpoint_enabled ?? node?.enabled
  const [expanded, setExpanded] = useState(platformLink)
  return (
    <details
      className="min-w-0 rounded-md border"
      open={expanded}
      onToggle={(event) => setExpanded(event.currentTarget.open)}
    >
      <summary className="flex cursor-pointer list-none items-center gap-2 rounded-md p-3 wrap-anywhere focus:not-focus-visible:outline-none focus-visible:outline-2 focus-visible:-outline-offset-4 focus-visible:outline-current [&::-webkit-details-marker]:hidden">
        <ChevronRight
          className={`size-4 shrink-0 ${expanded ? 'rotate-90' : ''}`}
          aria-hidden
        />
        <span className="flex min-w-0 flex-1 flex-wrap items-center justify-between gap-2">
          <span className="flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-1">
            <strong>
              {endpoint?.name ?? first?.endpoint_name ?? node?.name}
            </strong>
            <span className="text-xs text-muted-foreground">
              {poolQualifier(endpoint ?? first ?? node, t)}
            </span>
            {node?.scope === 'user' && (
              <span className="text-xs">
                {t('scopeUser')} · {t('owner')} {node.owner_user_id}
              </span>
            )}
          </span>
          <span className="flex flex-wrap items-center gap-2 text-xs">
            {mine > 0 && (
              <Badge tone="info">
                {t('poolMine')} {mine}
              </Badge>
            )}
            {admin && options.moderation && accounts.length > mine && (
              <span className="text-muted-foreground">
                {t('poolContributions')} {accounts.length}
              </span>
            )}
            {admin && open && enabled && (
              <span className="text-muted-foreground">
                {t('poolAccepting')}
              </span>
            )}
            {open === false && (
              <Badge tone="neutral">{t('poolNotAccepting')}</Badge>
            )}
            {enabled === false && (
              <Badge tone="warning">{t('poolDisabled')}</Badge>
            )}
          </span>
        </span>
      </summary>
      {expanded && (
        <div className="grid min-w-0 gap-3 p-3">
          <div className="flex flex-wrap gap-2">
            {available && open && enabled && add(pool.id)}
            {node && manage(node)}
            {settings && toggle(settings)}
          </div>
          {accounts.length ? (
            <AccountTable
              admin={admin}
              userId={userId}
              owned={owned}
              accounts={accounts}
              busy={busy}
              onAction={onAction}
            />
          ) : (
            endpoint &&
            !incomplete && (
              <span className="text-muted-foreground">
                {t('poolNoAccounts')}
              </span>
            )
          )}
        </div>
      )}
    </details>
  )
}

export function AccountPools(options: Props) {
  const { t } = useLocale()
  const { groups, owned } = groupPools(options)
  if (!groups.length && !options.incomplete)
    return (
      <EmptyState>
        {t(options.admin ? 'platformAccountEmpty' : 'poolEmpty')}
      </EmptyState>
    )
  return (
    <div className="grid min-w-0 gap-2">
      {groups.map((pool) => (
        <PoolDetails
          key={pool.id}
          pool={pool}
          owned={owned}
          options={options}
        />
      ))}
    </div>
  )
}
