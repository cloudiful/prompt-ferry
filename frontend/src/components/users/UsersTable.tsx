import { Link } from 'react-router'
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type RefObject,
} from 'react'
import { KeyRound, LoaderCircle, Save, Trash2 } from 'lucide-react'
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
import type { CellContext } from '@tanstack/react-table'
import type { User, UserUpdate } from '@/generated/admin-api'
import {
  DataTable,
  dataTableFeatures,
  type DataTableColumnDef,
} from '@/components/shared/DataTable'
import { TablePagination } from '@/components/shared/TablePagination'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { Input } from '@/components/ui/input'
import type { PendingActions } from '@/lib/async-action'
import { useLocale, type Translate } from '@/lib/i18n'
import { userActionKey } from '@/models/users'
import {
  STANDARD_PAGE_SIZE_OPTIONS,
  type TablePageChange,
} from '@/models/pagination'

type UserDraft = Pick<User, 'display_name' | 'is_admin' | 'is_active'>

type UsersTableProps = {
  first: number
  loading: boolean
  onDeleteUser: (user: User) => void
  onOpenResetPassword: (user: User, trigger?: HTMLButtonElement | null) => void
  onPage: (change: TablePageChange) => void
  onSaveUser: (userId: number, body: UserUpdate) => Promise<boolean>
  pendingActions: PendingActions
  rows: number
  total: number
  users: User[]
}

type UsersMenuValue = {
  getTrigger: (userId: number) => HTMLButtonElement | null
  onDeleteUser: (user: User) => void
  onOpenResetPassword: (user: User, trigger?: HTMLButtonElement | null) => void
  onSaveUser: (user: User) => void
  pendingActions: PendingActions
  registerTrigger: (userId: number, node: HTMLButtonElement | null) => void
  t: Translate
  updateDraft: <K extends keyof UserDraft>(
    user: User,
    field: K,
    value: UserDraft[K],
  ) => void
  valuesFor: (user: User) => UserDraft
}

const UsersMenuContext = createContext<UsersMenuValue | null>(null)

function useUsersMenu(): UsersMenuValue {
  const value = useContext(UsersMenuContext)
  if (!value) throw new Error('UsersMenuContext is missing')
  return value
}

type UserMenuItem = typeof ContextMenuItem | typeof DropdownMenuItem

type UserCell = CellContext<typeof dataTableFeatures, User, unknown>

function UserMenuItems({
  Item,
  getTrigger,
  item,
}: {
  Item: UserMenuItem
  getTrigger?: () => HTMLButtonElement | null
  item: User
}) {
  const menu = useUsersMenu()
  const pending = menu.pendingActions[userActionKey(item.user_id)] ?? null
  const resolveTrigger = getTrigger ?? (() => menu.getTrigger(item.user_id))
  return (
    <>
      <Item
        disabled={pending !== null}
        onSelect={() => menu.onOpenResetPassword(item, resolveTrigger())}
      >
        {pending === 'reset' ? (
          <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
        ) : (
          <KeyRound aria-hidden="true" />
        )}
        {menu.t('resetPassword')}
      </Item>
      <Item
        data-variant="destructive"
        disabled={pending !== null}
        onSelect={() => menu.onDeleteUser(item)}
      >
        {pending === 'delete' ? (
          <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
        ) : (
          <Trash2 aria-hidden="true" />
        )}
        {menu.t('delete')}
      </Item>
    </>
  )
}

function UserRowMenu({
  children,
  getTrigger,
  item,
}: {
  children: RowContextMenuTriggerProps['children']
  getTrigger?: () => HTMLButtonElement | null
  item: User
}) {
  const menu = useUsersMenu()
  return (
    <ContextMenu>
      <RowContextMenuTrigger>{children}</RowContextMenuTrigger>
      <ContextMenuPortal>
        <ContextMenuContent data-theme="dark">
          <UserMenuItems
            Item={ContextMenuItem}
            getTrigger={getTrigger}
            item={item}
          />
        </ContextMenuContent>
      </ContextMenuPortal>
    </ContextMenu>
  )
}

function UserMenuTrigger({
  getTrigger,
  item,
  register = true,
  triggerRef: externalTriggerRef,
}: {
  getTrigger?: () => HTMLButtonElement | null
  item: User
  register?: boolean
  triggerRef?: RefObject<HTMLButtonElement | null>
}) {
  const menu = useUsersMenu()
  const localTriggerRef = useRef<HTMLButtonElement>(null)
  const triggerRef = externalTriggerRef ?? localTriggerRef
  useEffect(() => {
    if (!register) return
    menu.registerTrigger(item.user_id, triggerRef.current)
    return () => menu.registerTrigger(item.user_id, null)
  }, [item.user_id, menu.registerTrigger, register, triggerRef])
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <MenuTriggerButton
          aria-label={`${menu.t('actions')} ${item.login_name}`}
          data-theme="dark"
          ref={triggerRef}
        />
      </DropdownMenuTrigger>
      <DropdownMenuPortal>
        <DropdownMenuContent
          data-theme="dark"
          onContextMenu={(event) => event.stopPropagation()}
        >
          <UserMenuItems
            Item={DropdownMenuItem}
            getTrigger={getTrigger ?? (() => triggerRef.current)}
            item={item}
          />
        </DropdownMenuContent>
      </DropdownMenuPortal>
    </DropdownMenu>
  )
}

function UserDisplayNameField({
  item,
  mobile = false,
}: {
  item: User
  mobile?: boolean
}) {
  const menu = useUsersMenu()
  const pending = menu.pendingActions[userActionKey(item.user_id)] ?? null
  return (
    <Input
      aria-label={menu.t('displayName')}
      className={mobile ? 'min-w-0' : 'min-w-32'}
      disabled={pending !== null}
      onChange={(event) =>
        menu.updateDraft(item, 'display_name', event.currentTarget.value)
      }
      title={menu.valuesFor(item).display_name}
      value={menu.valuesFor(item).display_name}
    />
  )
}

function UserAdminField({ item }: { item: User }) {
  const menu = useUsersMenu()
  const pending = menu.pendingActions[userActionKey(item.user_id)] ?? null
  return (
    <Checkbox
      aria-label={menu.t('userAdminToggle', { name: item.login_name })}
      checked={menu.valuesFor(item).is_admin}
      disabled={pending !== null}
      onCheckedChange={(checked) =>
        menu.updateDraft(item, 'is_admin', checked === true)
      }
    />
  )
}

function UserActiveField({ item }: { item: User }) {
  const menu = useUsersMenu()
  const pending = menu.pendingActions[userActionKey(item.user_id)] ?? null
  return (
    <Checkbox
      aria-label={menu.t('userActiveToggle', { name: item.login_name })}
      checked={menu.valuesFor(item).is_active}
      disabled={pending !== null}
      onCheckedChange={(checked) =>
        menu.updateDraft(item, 'is_active', checked === true)
      }
    />
  )
}

function UserSaveButton({ item, mobile }: { item: User; mobile: boolean }) {
  const menu = useUsersMenu()
  const pending = menu.pendingActions[userActionKey(item.user_id)] ?? null
  return (
    <Button
      aria-label={menu.t('save')}
      className={mobile ? 'min-w-0' : ''}
      disabled={pending !== null}
      onClick={() => menu.onSaveUser(item)}
      size="sm"
      type="button"
      variant="ghost"
    >
      {pending === 'save' ? (
        <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
      ) : (
        <Save aria-hidden="true" />
      )}
      {mobile && <span>{menu.t('save')}</span>}
    </Button>
  )
}

function UserLoginCell({ cell }: { cell: UserCell }) {
  return (
    <div
      className="max-w-64 whitespace-normal break-all font-semibold break-all"
      data-user-login={cell.row.original.user_id}
      title={cell.row.original.login_name}
    >
      <Link
        className="underline"
        to={`/billing?user=${cell.row.original.user_id}`}
      >
        {cell.row.original.login_name}
      </Link>
    </div>
  )
}

function UserDisplayNameCell({ cell }: { cell: UserCell }) {
  return <UserDisplayNameField item={cell.row.original} />
}

function UserAdminCell({ cell }: { cell: UserCell }) {
  return <UserAdminField item={cell.row.original} />
}

function UserActiveCell({ cell }: { cell: UserCell }) {
  return <UserActiveField item={cell.row.original} />
}

function UserActionsCell({ cell }: { cell: UserCell }) {
  const item = cell.row.original
  return (
    <div
      className="flex flex-wrap items-center justify-end gap-1"
      data-user-actions={item.user_id}
    >
      <UserSaveButton item={item} mobile={false} />
      <UserMenuTrigger item={item} />
    </div>
  )
}

const userColumns = (t: Translate): Array<DataTableColumnDef<User>> => [
  {
    id: 'login_name',
    header: t('user'),
    cell: (cell) => <UserLoginCell cell={cell} />,
  },
  {
    id: 'display_name',
    header: t('displayName'),
    cell: (cell) => <UserDisplayNameCell cell={cell} />,
  },
  {
    id: 'is_admin',
    header: t('adminShort'),
    cell: (cell) => <UserAdminCell cell={cell} />,
  },
  {
    id: 'is_active',
    header: t('active'),
    cell: (cell) => <UserActiveCell cell={cell} />,
  },
  {
    id: 'actions',
    header: () => <span className="sr-only">{t('actions')}</span>,
    cell: (cell) => <UserActionsCell cell={cell} />,
  },
]

function UserCard({ item }: { item: User }) {
  const menu = useUsersMenu()
  const triggerRef = useRef<HTMLButtonElement>(null)
  return (
    <UserRowMenu getTrigger={() => triggerRef.current} item={item}>
      <article
        className="grid min-w-0 gap-3 rounded-lg border bg-card p-3"
        data-user-row={item.user_id}
      >
        <div className="flex min-w-0 items-start justify-between gap-2">
          <div className="grid min-w-0 gap-1">
            <div
              className="break-all text-sm font-semibold"
              data-user-login={item.user_id}
            >
              <Link className="underline" to={`/billing?user=${item.user_id}`}>
                {item.login_name}
              </Link>
            </div>
            <div className="text-xs text-muted-foreground">
              {menu.t('id')} {item.user_id}
            </div>
          </div>
          <UserMenuTrigger
            getTrigger={() => triggerRef.current}
            item={item}
            register={false}
            triggerRef={triggerRef}
          />
        </div>
        <div className="grid gap-2">
          <UserDisplayNameField item={item} mobile />
          <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
            <label className="inline-flex min-h-8 items-center gap-2 text-xs">
              <UserAdminField item={item} />
              {menu.t('adminShort')}
            </label>
            <label className="inline-flex min-h-8 items-center gap-2 text-xs">
              <UserActiveField item={item} />
              {menu.t('active')}
            </label>
          </div>
        </div>
        <div
          className="flex flex-wrap items-center justify-end gap-1"
          data-user-actions={item.user_id}
        >
          <UserSaveButton item={item} mobile />
        </div>
      </article>
    </UserRowMenu>
  )
}

export function UsersTable({
  first,
  loading,
  onDeleteUser,
  onOpenResetPassword,
  onPage,
  onSaveUser,
  pendingActions,
  rows,
  total,
  users,
}: UsersTableProps) {
  const { t } = useLocale()
  const [drafts, setDrafts] = useState<Record<number, UserDraft>>({})
  const triggerRefs = useRef(new Map<number, HTMLButtonElement>())
  const registerTrigger = useCallback(
    (userId: number, node: HTMLButtonElement | null) => {
      if (node) triggerRefs.current.set(userId, node)
      else triggerRefs.current.delete(userId)
    },
    [],
  )
  const getTrigger = useCallback(
    (userId: number) => triggerRefs.current.get(userId) ?? null,
    [],
  )
  const callbacks = useRef({ onDeleteUser, onOpenResetPassword, onSaveUser })
  callbacks.current = { onDeleteUser, onOpenResetPassword, onSaveUser }

  function valuesFor(user: User): UserDraft {
    return (
      drafts[user.user_id] ?? {
        display_name: user.display_name,
        is_admin: user.is_admin,
        is_active: user.is_active,
      }
    )
  }

  function updateDraft<K extends keyof UserDraft>(
    user: User,
    field: K,
    value: UserDraft[K],
  ): void {
    setDrafts((current) => ({
      ...current,
      [user.user_id]: {
        ...(current[user.user_id] ?? {
          display_name: user.display_name,
          is_admin: user.is_admin,
          is_active: user.is_active,
        }),
        [field]: value,
      },
    }))
  }

  async function save(user: User): Promise<void> {
    const values = valuesFor(user)
    const saved = await callbacks.current.onSaveUser(user.user_id, {
      display_name: values.display_name,
      is_admin: values.is_admin,
      is_active: values.is_active,
    })
    if (saved) {
      setDrafts((current) => {
        const next = { ...current }
        delete next[user.user_id]
        return next
      })
    }
  }

  const menuValue: UsersMenuValue = {
    getTrigger,
    onDeleteUser,
    onOpenResetPassword,
    onSaveUser: (user: User) => void save(user),
    pendingActions,
    registerTrigger,
    t,
    updateDraft,
    valuesFor,
  }

  const columns = useMemo(() => userColumns(t), [t])

  return (
    <section className="grid min-w-0 max-w-full gap-3">
      {loading && users.length === 0 ? (
        <div aria-label={t('loading')} className="grid gap-2" role="status">
          <div className="h-9 animate-pulse rounded-md bg-muted" />
          <div className="h-9 animate-pulse rounded-md bg-muted" />
        </div>
      ) : users.length === 0 ? (
        <div className="rounded-xl border bg-card px-4 py-6 text-sm text-muted-foreground">
          {t('noUser')}
        </div>
      ) : (
        <UsersMenuContext.Provider value={menuValue}>
          <DataTable
            columns={columns}
            data={users}
            getRowId={(user) => String(user.user_id)}
            label={t('user')}
            renderCard={(user) => <UserCard item={user} />}
            rowAttributes={(user) => ({ 'data-user-row': user.user_id })}
            wrapRow={(user, rowElement) => (
              <UserRowMenu item={user}>{rowElement}</UserRowMenu>
            )}
          />
        </UsersMenuContext.Provider>
      )}
      <TablePagination
        first={first}
        onChange={onPage}
        pageSizeOptions={STANDARD_PAGE_SIZE_OPTIONS}
        rows={rows}
        total={total}
      />
    </section>
  )
}
