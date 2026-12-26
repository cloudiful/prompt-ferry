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
import { AccountTable, destination } from './AccountTable'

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
      <summary className="cursor-pointer rounded-md p-3 wrap-anywhere focus-visible:outline-2">
        <strong>
          {endpoint || first ? destination(endpoint ?? first, t) : node?.name}
        </strong>{' '}
        {mine > 0 && (
          <Badge tone="info">
            {t('myAccounts')}: {mine}
          </Badge>
        )}{' '}
        <span className="text-xs text-muted-foreground">
          {[
            open !== undefined &&
              t(open ? 'poolAccepting' : 'poolNotAccepting'),
            enabled === false && t('poolDisabled'),
            admin &&
              options.moderation &&
              accounts.length > 0 &&
              `${t('poolContributions')}: ${accounts.length}`,
            node &&
              (node.scope === 'user'
                ? `${t('scopeUser')} · ${t('owner')} ${node.owner_user_id}`
                : t('scopeAdmin')),
            node && `${t('apiKeys')}: ${node.api_keys?.length ?? 0}`,
            node?.has_oauth_token && 'ChatGPT',
          ]
            .filter(Boolean)
            .join(' · ')}
        </span>
      </summary>
      {expanded && (
        <div className="grid min-w-0 gap-3 px-3 pb-3">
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
