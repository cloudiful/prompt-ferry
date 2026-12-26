import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuPortal,
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuPortal,
  DropdownMenuTrigger,
  MenuTriggerButton,
  RowContextMenuTrigger,
  type RowContextMenuTriggerProps,
} from '@cloudiful/ui/menu'
import {
  DataTable,
  type DataTableColumnDef,
} from '@/components/shared/DataTable'
import type {
  PublicAccount,
  PublicAccountEndpoint,
} from '@/generated/admin-api'
import { useLocale, type Translate } from '@/lib/i18n'
import { useAsyncAction } from '@/lib/use-async-action'
import type { AccountAction } from '@/pages/PublicAccountsPage'
import { providerLabelKey } from '@/components/providers/provider-visuals'
import { walletMoney } from '@/components/wallet/money'

export function Earnings({
  data,
  compact = false,
}: {
  data: PublicAccount['earnings']
  compact?: boolean
}) {
  const { t } = useLocale()
  if (!data) return '—'
  if (compact && data.count === 0) return walletMoney(data.total)
  return (
    <dl
      className={
        compact
          ? 'grid grid-cols-2 gap-x-3 gap-y-1 text-xs tabular-nums'
          : 'grid grid-cols-2 gap-2 tabular-nums sm:grid-cols-4'
      }
    >
      {[
        [t('poolToday'), walletMoney(data.today)],
        [t('thisMonth'), walletMoney(data.month)],
        [t('poolLifetime'), walletMoney(data.total)],
        [t('poolCredits'), data.count],
      ].map(([label, value]) => (
        <div
          key={label}
          className={compact ? 'flex flex-wrap gap-x-1' : undefined}
        >
          <dt className="text-muted-foreground">{label}</dt>
          <dd
            className={
              compact
                ? 'break-all font-medium'
                : 'break-all text-lg font-semibold'
            }
          >
            {value}
          </dd>
        </div>
      ))}
    </dl>
  )
}

export function destination(
  e: PublicAccountEndpoint | PublicAccount,
  t: Translate,
) {
  const name = ('name' in e ? e.name : e.endpoint_name).trim()
  const subscription = e.plan === 'chatgpt_subscription'
  const plan = t(subscription ? 'poolChatPlan' : 'poolApiPlan')
  const providerKey = providerLabelKey(e.provider)
  const provider = providerKey && t(providerKey)
  const region =
    e.provider_region &&
    t(e.provider_region === 'cn' ? 'providerRegionCn' : 'providerRegionGlobal')
  return [
    !(subscription && /^chatgpt$/i.test(name)) && name,
    !subscription &&
      provider &&
      !name.toLowerCase().includes(provider.toLowerCase()) &&
      provider,
    region,
    name.toLowerCase() !== plan.toLowerCase() && plan,
  ]
    .filter(Boolean)
    .join(' · ')
}

export const scopeLabels = {
  private: 'poolPrivate',
  members: 'poolMembers',
  public: 'poolPublic',
} as const

export function OwnerAccess({ account }: { account: PublicAccount }) {
  const { t } = useLocale()
  return (
    <p className="wrap-anywhere">
      {t('poolScope')}: <strong>{t(scopeLabels[account.sharing_scope])}</strong>
      {account.sharing_scope === 'members' && (
        <span className="block whitespace-pre-wrap">
          {account.member_usernames?.join('\n')}
        </span>
      )}
    </p>
  )
}

export function accountMenuButton(a: PublicAccount) {
  const buttons = document.querySelectorAll<HTMLElement>(
    `[data-account-menu="${CSS.escape(a.account_id)}"]`,
  )
  return Array.from(buttons).find((b) => b.offsetWidth > 0) ?? null
}

function status(a: PublicAccount, t: Translate) {
  const states = []
  if (a.admin_disabled) states.push(t('poolBlocked'))
  if (!a.enabled) states.push(t('poolPaused'))
  if (!a.endpoint_open) states.push(t('poolClosed'))
  if (!a.endpoint_enabled) states.push(t('poolDisabled'))
  if (a.plan === 'chatgpt_subscription' && a.oauth_state !== 'valid')
    states.push(
      t(
        a.oauth_state === 'expired'
          ? 'poolExpired'
          : a.oauth_state === 'invalidated'
            ? 'poolInvalid'
            : 'poolNeedsLogin',
      ),
    )
  return states.length ? states.join(' · ') : t('poolActive')
}

type Props = {
  admin: boolean
  owned: ReadonlySet<string>
  accounts: PublicAccount[]
  userId: number
  busy: boolean
  onAction: (
    action: AccountAction,
    a: PublicAccount,
    trigger: HTMLElement | null,
  ) => void
}
export function AccountTable({
  admin,
  owned,
  accounts,
  userId,
  busy,
  onAction,
}: Props) {
  const { t } = useLocale()
  const guard = useAsyncAction()
  function items(
    a: PublicAccount,
    Item: typeof DropdownMenuItem | typeof ContextMenuItem,
  ) {
    const blocked = a.admin_disabled || !a.endpoint_enabled || !a.endpoint_open
    const command = (action: AccountAction, disabled = false) => (
      <Item
        disabled={disabled || guard.isPending(`public-account:${a.account_id}`)}
        onSelect={() => {
          onAction(action, a, accountMenuButton(a))
        }}
      >
        {t(
          action === 'poolLogin' && a.oauth_state === 'valid'
            ? 'poolRelogin'
            : action,
        )}
      </Item>
    )
    return (
      <>
        {owned.has(a.account_id) && (
          <>
            {command('edit', blocked)}
            {a.plan === 'chatgpt_subscription' && command('poolLogin', blocked)}
            {a.enabled ? command('poolPause') : command('poolResume', blocked)}
            {command('poolRemove')}
          </>
        )}
        {admin && command(a.admin_disabled ? 'poolAllow' : 'poolBlock')}
      </>
    )
  }
  function trigger(a: PublicAccount) {
    return (
      <DropdownMenu modal={false}>
        <DropdownMenuTrigger asChild>
          <MenuTriggerButton
            data-account-menu={a.account_id}
            data-theme="dark"
            aria-label={`${t('actions')} ${a.label}`}
            disabled={guard.isPending(`public-account:${a.account_id}`)}
          />
        </DropdownMenuTrigger>
        <DropdownMenuPortal>
          <DropdownMenuContent
            data-theme="dark"
            onContextMenu={(e) => e.stopPropagation()}
          >
            {items(a, DropdownMenuItem)}
          </DropdownMenuContent>
        </DropdownMenuPortal>
      </DropdownMenu>
    )
  }
  function wrap(
    a: PublicAccount,
    children: RowContextMenuTriggerProps['children'],
  ) {
    return (
      <ContextMenu key={a.account_id} modal={false}>
        <RowContextMenuTrigger>{children}</RowContextMenuTrigger>
        <ContextMenuPortal>
          <ContextMenuContent data-theme="dark">
            {items(a, ContextMenuItem)}
          </ContextMenuContent>
        </ContextMenuPortal>
      </ContextMenu>
    )
  }
  function label(a: PublicAccount) {
    return (
      <div className="flex flex-wrap items-baseline gap-x-2">
        <strong className="break-all">{a.label}</strong>
        {admin && a.owner_user_id === userId && <span>{t('poolMine')}</span>}
        {owned.has(a.account_id) && (
          <span className="text-xs text-muted-foreground">
            #{a.account_id.slice(0, 8)}
          </span>
        )}
      </div>
    )
  }
  const columns: DataTableColumnDef<PublicAccount>[] = [
    {
      id: 'label',
      header: t('poolLabel'),
      cell: ({ row }) => label(row.original),
    },
  ]
  if (admin)
    columns.push({
      id: 'owner',
      header: t('poolOwner'),
      cell: ({ row }) => row.original.owner_username,
    })
  columns.push(
    {
      id: 'scope',
      header: t('poolScope'),
      cell: ({ row }) => t(scopeLabels[row.original.sharing_scope]),
    },
    {
      id: 'status',
      header: t('status'),
      cell: ({ row }) => status(row.original, t),
    },
  )
  if (accounts.some((a) => owned.has(a.account_id)))
    columns.push({
      id: 'earnings',
      header: t('contributionIncome'),
      cell: ({ row }) =>
        owned.has(row.original.account_id) ? (
          <Earnings data={row.original.earnings} compact />
        ) : (
          '—'
        ),
    })
  columns.push({
    id: 'actions',
    header: '',
    cell: ({ row }) => trigger(row.original),
  })
  return (
    <DataTable
      label={t(admin ? 'poolContributions' : 'myAccounts')}
      columns={columns}
      data={accounts}
      busy={busy}
      getRowId={(a) => a.account_id}
      wrapRow={wrap}
      renderCard={(a) =>
        wrap(
          a,
          <div className="grid gap-1 rounded-md border p-3 wrap-anywhere">
            <div className="flex items-center justify-between gap-2">
              {label(a)}
              {trigger(a)}
            </div>
            {admin && (
              <div>
                {t('poolOwner')}: {a.owner_username}
              </div>
            )}

            <div>
              {t(scopeLabels[a.sharing_scope])} · {status(a, t)}
            </div>
            {owned.has(a.account_id) && <Earnings data={a.earnings} compact />}
          </div>,
        )
      }
    />
  )
}
