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
  ProviderEndpoint,
  PublicAccount,
  PublicAccountEndpoint,
} from '@/generated/admin-api'
import { useLocale, type Translate } from '@/lib/i18n'
import { useAsyncAction } from '@/lib/use-async-action'
import type { AccountAction } from '@/pages/PublicAccountsPage'
import { providerLabelKey } from '@/components/providers/provider-visuals'
import { walletMoney } from '@/components/wallet/money'

export function Earnings({ data }: { data: PublicAccount['earnings'] }) {
  const { t } = useLocale()
  if (!data) return '—'
  return (
    <dl className="grid grid-cols-2 gap-2 tabular-nums sm:grid-cols-4">
      {[
        [t('poolToday'), walletMoney(data.today)],
        [t('thisMonth'), walletMoney(data.month)],
        [t('poolLifetime'), walletMoney(data.total)],
        [t('poolCredits'), data.count],
      ].map(([label, value]) => (
        <div key={label}>
          <dt className="text-muted-foreground">{label}</dt>
          <dd className="break-all text-lg font-semibold">{value}</dd>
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
  return [
    !(e.plan === 'chatgpt_subscription' && /^chatgpt$/i.test(name)) && name,
    poolQualifier(e, t, true),
  ]
    .filter(Boolean)
    .join(' · ')
}

export function poolQualifier(
  e: PublicAccountEndpoint | PublicAccount | ProviderEndpoint | undefined,
  t: Translate,
  includeApi = false,
) {
  if (!e) return ''
  const name = ('name' in e ? e.name : e.endpoint_name).trim()
  const subscription = e.plan === 'chatgpt_subscription'
  const plan = t(subscription ? 'poolChatPlan' : 'poolApiPlan')
  const providerKey = providerLabelKey(e.provider)
  const provider = providerKey && t(providerKey)
  const region =
    e.provider_region &&
    t(e.provider_region === 'cn' ? 'providerRegionCn' : 'providerRegionGlobal')
  return [
    !subscription &&
      provider &&
      !name.toLowerCase().includes(provider.toLowerCase()) &&
      provider,
    region,
    (subscription || includeApi) &&
      name.toLowerCase() !== plan.toLowerCase() &&
      plan,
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
            {command('poolDetails')}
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
    return <strong className="break-all">{a.label}</strong>
  }
  function owner(a: PublicAccount) {
    return a.owner_user_id === userId
      ? `${a.owner_username} (${t('poolMine')})`
      : a.owner_username
  }
  function income(a: PublicAccount) {
    if (!owned.has(a.account_id) || !a.earnings) return '—'
    const amount = walletMoney(a.earnings.total)
    return (
      <button
        type="button"
        className="cursor-pointer break-all text-left font-medium tabular-nums underline decoration-dotted underline-offset-4"
        aria-label={`${a.label} · ${t('poolLifetime')} ${amount} · ${t('poolDetails')}`}
        onClick={(event) => onAction('poolDetails', a, event.currentTarget)}
      >
        {amount}
      </button>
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
      cell: ({ row }) => owner(row.original),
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
      header: t('poolTotalIncome'),
      cell: ({ row }) => income(row.original),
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
                {t('poolOwner')}: {owner(a)}
              </div>
            )}
            <div>
              {t(scopeLabels[a.sharing_scope])} · {status(a, t)}
            </div>
            {owned.has(a.account_id) && (
              <div>
                {t('poolTotalIncome')}: {income(a)}
              </div>
            )}
          </div>,
        )
      }
    />
  )
}
