import {
  createContext,
  useContext,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from 'react'
import { LoaderCircle } from 'lucide-react'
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
import {
  DataTable,
  dataTableFeatures,
  type DataTableColumnDef,
} from '@/components/shared/DataTable'
import { TablePagination } from '@/components/shared/TablePagination'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Switch } from '@/components/ui/switch'
import type { PendingActions } from '@/lib/async-action'
import { useLocale, type Translate } from '@/lib/i18n'
import { useThemeMode, type ThemeMode } from '@/lib/theme'
import { clientKeyActionKey } from '@/models/api-keys'
import type { ApiKeyItemView, ApiKeysWorkspaceView } from '@/models/api-keys'
import {
  STANDARD_PAGE_SIZE_OPTIONS,
  type TablePageChange,
} from '@/models/pagination'

type ApiKeysTableProps = {
  first: number
  loading: boolean
  onCopyKeySecret: (keyId: string) => void
  onDeleteKey: (keyId: string) => void
  onPage: (change: TablePageChange) => void
  onRenameKey: (keyId: string, label: string) => Promise<boolean>
  onToggleKey: (keyId: string) => void
  onToggleKeySecret: (keyId: string) => void
  pendingActions: PendingActions
  rows: number
  total: number
  workspace: ApiKeysWorkspaceView
}

type ApiKeysMenuValue = {
  commitLabel: (item: ApiKeyItemView) => Promise<void>
  draftLabel: (item: ApiKeyItemView) => string
  mode: ThemeMode
  onCopyKeySecret: (keyId: string) => void
  onDeleteKey: (keyId: string) => void
  onToggleKey: (keyId: string) => void
  onToggleKeySecret: (keyId: string) => void
  pendingActions: PendingActions
  t: Translate
  updateDraft: (keyId: string, value: string) => void
}

const ApiKeysMenuContext = createContext<ApiKeysMenuValue | null>(null)

function useApiKeysMenu(): ApiKeysMenuValue {
  const value = useContext(ApiKeysMenuContext)
  if (!value) throw new Error('ApiKeysMenuContext is missing')
  return value
}

type ApiKeyMenuItem = typeof ContextMenuItem | typeof DropdownMenuItem

type ApiKeyCell = CellContext<typeof dataTableFeatures, ApiKeyItemView, unknown>

function ApiKeyMenuItems({
  Item,
  item,
}: {
  Item: ApiKeyMenuItem
  item: ApiKeyItemView
}) {
  const menu = useApiKeysMenu()
  const pending = menu.pendingActions[clientKeyActionKey(item.key_id)] ?? null
  return (
    <Item
      data-variant="destructive"
      disabled={pending !== null}
      onSelect={() => menu.onDeleteKey(item.key_id)}
    >
      {pending === 'delete' && (
        <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
      )}
      {menu.t('delete')}
    </Item>
  )
}

function ApiKeyRowMenu({
  children,
  item,
}: {
  children: RowContextMenuTriggerProps['children']
  item: ApiKeyItemView
}) {
  const menu = useApiKeysMenu()
  return (
    <ContextMenu>
      <RowContextMenuTrigger>{children}</RowContextMenuTrigger>
      <ContextMenuPortal>
        <ContextMenuContent data-theme={menu.mode}>
          <ApiKeyMenuItems Item={ContextMenuItem} item={item} />
        </ContextMenuContent>
      </ContextMenuPortal>
    </ContextMenu>
  )
}

function ApiKeyMenuTrigger({ item }: { item: ApiKeyItemView }) {
  const menu = useApiKeysMenu()
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <MenuTriggerButton
          aria-label={`${menu.t('actions')} ${item.label}`}
          data-theme={menu.mode}
        />
      </DropdownMenuTrigger>
      <DropdownMenuPortal>
        <DropdownMenuContent
          data-theme={menu.mode}
          onContextMenu={(event) => event.stopPropagation()}
        >
          <ApiKeyMenuItems Item={DropdownMenuItem} item={item} />
        </DropdownMenuContent>
      </DropdownMenuPortal>
    </DropdownMenu>
  )
}

function ApiKeyLabelField({
  item,
  mobile = false,
}: {
  item: ApiKeyItemView
  mobile?: boolean
}) {
  const menu = useApiKeysMenu()
  const pending = menu.pendingActions[clientKeyActionKey(item.key_id)] ?? null
  return (
    <div className="flex min-w-0 items-center gap-2">
      <Input
        aria-label={menu.t('name')}
        className={mobile ? 'min-w-0 flex-1' : 'w-48 max-w-full'}
        disabled={pending !== null}
        onBlur={() => void menu.commitLabel(item)}
        onChange={(event) =>
          menu.updateDraft(item.key_id, event.currentTarget.value)
        }
        onKeyDown={(event) => {
          if (event.key === 'Enter') {
            event.preventDefault()
            void menu.commitLabel(item)
          }
        }}
        title={item.label}
        value={menu.draftLabel(item)}
      />
      {pending === 'save' && (
        <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
      )}
    </div>
  )
}

function ApiKeyStatusField({ item }: { item: ApiKeyItemView }) {
  const menu = useApiKeysMenu()
  const pending = menu.pendingActions[clientKeyActionKey(item.key_id)] ?? null
  return (
    <div className="flex items-center gap-2">
      <Switch
        aria-label={menu.t('status')}
        checked={item.enabled}
        disabled={pending !== null}
        onCheckedChange={() => menu.onToggleKey(item.key_id)}
      />
      {pending === 'toggle' && (
        <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
      )}
    </div>
  )
}

function ApiKeySecretField({ item }: { item: ApiKeyItemView }) {
  const menu = useApiKeysMenu()
  if (!item.secret)
    return <span className="text-xs text-muted-foreground">-</span>

  return (
    <div className="flex min-w-0 flex-wrap items-center gap-2">
      {item.visible_secret && (
        <span className="max-w-72 overflow-x-auto rounded-md bg-muted px-2 py-1.5 font-mono text-xs">
          {item.secret}
        </span>
      )}
      <Button
        aria-label={menu.t(item.visible_secret ? 'hideSecret' : 'showSecret')}
        onClick={() => menu.onToggleKeySecret(item.key_id)}
        size="sm"
        type="button"
        variant="ghost"
      >
        {menu.t(item.visible_secret ? 'hideSecret' : 'showSecret')}
      </Button>
      <Button
        aria-label={menu.t('copy')}
        onClick={() => menu.onCopyKeySecret(item.key_id)}
        size="sm"
        type="button"
        variant="ghost"
      >
        {menu.t('copy')}
      </Button>
    </div>
  )
}

function ApiKeyLabelCell({ cell }: { cell: ApiKeyCell }) {
  return <ApiKeyLabelField item={cell.row.original} />
}

function ApiKeyStatusCell({ cell }: { cell: ApiKeyCell }) {
  return <ApiKeyStatusField item={cell.row.original} />
}

function ApiKeySecretCell({ cell }: { cell: ApiKeyCell }) {
  return <ApiKeySecretField item={cell.row.original} />
}

function ApiKeyActionsCell({ cell }: { cell: ApiKeyCell }) {
  return (
    <div className="flex justify-end">
      <ApiKeyMenuTrigger item={cell.row.original} />
    </div>
  )
}

const apiKeyColumns = (
  t: Translate,
): Array<DataTableColumnDef<ApiKeyItemView>> => [
  {
    id: 'label',
    header: t('name'),
    cell: (cell) => <ApiKeyLabelCell cell={cell} />,
  },
  {
    id: 'status',
    header: t('status'),
    cell: (cell) => <ApiKeyStatusCell cell={cell} />,
  },
  {
    id: 'secret',
    header: t('apiKey'),
    cell: (cell) => <ApiKeySecretCell cell={cell} />,
  },
  {
    id: 'actions',
    header: () => <span className="sr-only">{t('actions')}</span>,
    cell: (cell) => <ApiKeyActionsCell cell={cell} />,
  },
]

function ApiKeyCard({ item }: { item: ApiKeyItemView }) {
  const menu = useApiKeysMenu()
  return (
    <ApiKeyRowMenu item={item}>
      <article
        className="grid min-w-0 gap-3 rounded-lg border bg-card p-3"
        data-key-row={item.key_id}
      >
        <div className="flex min-w-0 items-start gap-2">
          <div className="min-w-0 flex-1">
            <ApiKeyLabelField item={item} mobile />
          </div>
          <ApiKeyMenuTrigger item={item} />
        </div>
        <div className="flex items-center justify-between gap-3">
          <span className="text-xs font-semibold text-muted-foreground">
            {menu.t('active')}
          </span>
          <ApiKeyStatusField item={item} />
        </div>
        <ApiKeySecretField item={item} />
      </article>
    </ApiKeyRowMenu>
  )
}

export function ApiKeysTable({
  first,
  loading,
  onCopyKeySecret,
  onDeleteKey,
  onPage,
  onRenameKey,
  onToggleKey,
  onToggleKeySecret,
  pendingActions,
  rows,
  total,
  workspace,
}: ApiKeysTableProps) {
  const { t } = useLocale()
  const { mode } = useThemeMode()
  const [drafts, setDrafts] = useState<Record<string, string>>({})
  const callbacks = useRef({
    onCopyKeySecret,
    onDeleteKey,
    onRenameKey,
    onToggleKey,
    onToggleKeySecret,
  })
  callbacks.current = {
    onCopyKeySecret,
    onDeleteKey,
    onRenameKey,
    onToggleKey,
    onToggleKeySecret,
  }

  function draftLabel(item: ApiKeyItemView): string {
    return drafts[item.key_id] ?? item.label
  }

  function updateDraft(keyId: string, value: string): void {
    setDrafts((current) => ({ ...current, [keyId]: value }))
  }

  function clearDraft(keyId: string): void {
    setDrafts((current) => {
      const next = { ...current }
      delete next[keyId]
      return next
    })
  }

  async function commitLabel(item: ApiKeyItemView): Promise<void> {
    const draft = drafts[item.key_id]
    if (draft === undefined) return
    const label = draft.trim()
    if (!label || label === item.label) {
      clearDraft(item.key_id)
      return
    }
    if (await callbacks.current.onRenameKey(item.key_id, label))
      clearDraft(item.key_id)
  }

  const menuValue: ApiKeysMenuValue = {
    commitLabel,
    draftLabel,
    mode,
    onCopyKeySecret,
    onDeleteKey,
    onToggleKey,
    onToggleKeySecret,
    pendingActions,
    t,
    updateDraft,
  }

  const columns = useMemo(() => apiKeyColumns(t), [t])

  return (
    <section className="grid min-w-0 max-w-full gap-3">
      {loading && workspace.key_items.length === 0 ? (
        <div aria-label={t('loading')} className="grid gap-2" role="status">
          <div className="h-9 animate-pulse rounded-md bg-muted" />
          <div className="h-9 animate-pulse rounded-md bg-muted" />
        </div>
      ) : !workspace.has_keys ? (
        <div className="rounded-xl border bg-card px-4 py-6 text-sm text-muted-foreground">
          {t('noClientKeys')}
        </div>
      ) : (
        <ApiKeysMenuContext.Provider value={menuValue}>
          <DataTable
            columns={columns}
            data={workspace.key_items}
            getRowId={(item) => item.key_id}
            label={t('apiKeys')}
            renderCard={(item) => <ApiKeyCard item={item} />}
            rowAttributes={(item) => ({ 'data-key-row': item.key_id })}
            wrapRow={(item, rowElement) => (
              <ApiKeyRowMenu item={item}>{rowElement}</ApiKeyRowMenu>
            )}
          />
        </ApiKeysMenuContext.Provider>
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
