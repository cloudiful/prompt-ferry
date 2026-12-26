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

export function destination(
  e: PublicAccountEndpoint | PublicAccount,
  t: Translate,
) {
  const name = 'name' in e ? e.name : e.endpoint_name
  return [
    name,
    name.toLowerCase() !== e.provider && e.provider,
    e.provider_region,
    t(e.plan === 'chatgpt_subscription' ? 'poolChatPlan' : 'poolApiPlan'),
  ]
    .filter(Boolean)
    .join(' · ')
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
  accounts: PublicAccount[]
  loading: boolean
  busy: boolean
  onAction: (
    action: AccountAction,
    a: PublicAccount,
    trigger: HTMLElement | null,
  ) => void
}
export function AccountTable({
  admin,
  accounts,
  loading,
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
    return admin ? (
      command(a.admin_disabled ? 'poolAllow' : 'poolBlock')
    ) : (
      <>
        {command('edit', blocked)}
        {a.plan === 'chatgpt_subscription' && command('poolLogin', blocked)}
        {a.enabled ? command('poolPause') : command('poolResume', blocked)}
        {command('poolRemove')}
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
  const columns: DataTableColumnDef<PublicAccount>[] = [
    {
      id: 'label',
      header: t('poolLabel'),
      cell: ({ row }) => (
        <strong className="break-all">{row.original.label}</strong>
      ),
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
      id: 'destination',
      header: t('poolDestination'),
      cell: ({ row }) => destination(row.original, t),
    },
    {
      id: 'status',
      header: t('status'),
      cell: ({ row }) => status(row.original, t),
    },
    { id: 'actions', header: '', cell: ({ row }) => trigger(row.original) },
  )
  return (
    <DataTable
      label={t(admin ? 'poolContributions' : 'myUpstreamAccounts')}
      columns={columns}
      data={accounts}
      loading={loading}
      busy={busy}
      getRowId={(a) => a.account_id}
      wrapRow={wrap}
      renderCard={(a) =>
        wrap(
          a,
          <div className="grid gap-1 rounded-md border p-3 wrap-anywhere">
            <div className="flex items-center justify-between gap-2">
              <strong className="break-all">{a.label}</strong>
              {trigger(a)}
            </div>
            {admin && (
              <div>
                {t('poolOwner')}: {a.owner_username}
              </div>
            )}
            <div className="text-muted-foreground">{destination(a, t)}</div>
            {status(a, t)}
          </div>,
        )
      }
    />
  )
}
