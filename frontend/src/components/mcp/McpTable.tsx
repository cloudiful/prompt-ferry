import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
} from 'react'
import { KeyRound, LoaderCircle, Pencil, RefreshCw, Trash2 } from 'lucide-react'
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuPortal,
  ContextMenuSeparator,
  DropdownMenu,
  DropdownMenuSeparator,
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
import {
  TestResultPopover,
  testResultKey,
  type TestResultSurface,
} from '@/components/shared/TestResultPopover'
import { TablePagination } from '@/components/shared/TablePagination'
import { Switch } from '@/components/ui/switch'
import { useLocale, type Translate } from '@/lib/i18n'
import {
  STANDARD_PAGE_SIZE_OPTIONS,
  type TablePageChange,
} from '@/models/pagination'
import { mcpActionKey, mcpTestKey } from '@/lib/mcp'
import { useSessionStore } from '@/lib/session'
import type { McpServer } from '@/generated/admin-api'
import type { McpServerListItemView } from '@/models'

type McpTableProps = {
  busy: boolean
  first: number
  items: McpServerListItemView[]
  onDelete: (server: McpServer) => void
  onEdit: (server: McpServer, trigger?: HTMLButtonElement | null) => void
  onOAuth?: (server: McpServer, trigger?: HTMLButtonElement | null) => void
  onPageChange: (change: TablePageChange) => void
  onResultOpenChange: (key: string, open: boolean) => void
  onTest: (server: McpServer, surface: TestResultSurface) => void
  onToggle: (server: McpServer) => void
  openResultKey: string | null
  pendingActions: Readonly<Record<string, string>>
  rows: number
  total: number
}

type McpMenuValue = {
  getTrigger: (serverId: string) => HTMLButtonElement | null
  onDelete: (server: McpServer) => void
  onEdit: (server: McpServer, trigger?: HTMLButtonElement | null) => void
  onOAuth?: (server: McpServer, trigger?: HTMLButtonElement | null) => void
  onResultOpenChange: (key: string, open: boolean) => void
  onTest: (server: McpServer, surface: TestResultSurface) => void
  onToggle: (server: McpServer) => void
  openResultKey: string | null
  pendingActions: Readonly<Record<string, string>>
  registerTrigger: (serverId: string, node: HTMLButtonElement | null) => void
  t: Translate
}

const McpMenuContext = createContext<McpMenuValue | null>(null)

function useMcpMenu(): McpMenuValue {
  const value = useContext(McpMenuContext)
  if (!value) throw new Error('McpMenuContext is missing')
  return value
}

type McpMenuItem = typeof ContextMenuItem | typeof DropdownMenuItem

type McpCell = CellContext<
  typeof dataTableFeatures,
  McpServerListItemView,
  unknown
>

function useServerAccess(server: McpServer) {
  const me = useSessionStore((state) => state.me)
  const owner = me != null && server.owner_user_id === me.user_id
  return {
    configure: !!me?.is_admin && (server.owner_user_id == null || owner),
    oauth: owner && server.scope === 'user' && server.auth_mode === 'oauth',
  }
}

function McpMenuItems({
  Item,
  item,
}: {
  Item: McpMenuItem
  item: McpServerListItemView
}) {
  const menu = useMcpMenu()
  const action = menu.pendingActions[mcpActionKey(item.server_id)]
  const testing = Object.hasOwn(menu.pendingActions, mcpTestKey(item.server_id))
  const Separator =
    Item === ContextMenuItem ? ContextMenuSeparator : DropdownMenuSeparator
  const { configure, oauth } = useServerAccess(item.server)
  return (
    <>
      {configure && (
        <>
          <Item
            disabled={Boolean(action)}
            onSelect={() =>
              menu.onEdit(item.server, menu.getTrigger(item.server_id))
            }
          >
            <Pencil aria-hidden="true" className="size-4" />
            {menu.t('edit')}
          </Item>
          <Item
            disabled={testing}
            onSelect={() => menu.onTest(item.server, 'desktop')}
          >
            {testing ? (
              <LoaderCircle
                aria-hidden="true"
                className="size-4 animate-spin"
              />
            ) : (
              <RefreshCw aria-hidden="true" className="size-4" />
            )}
            {menu.t('refreshCatalog')}
          </Item>
        </>
      )}
      {oauth ? (
        <Item
          disabled={Boolean(action)}
          onSelect={() =>
            menu.onOAuth?.(item.server, menu.getTrigger(item.server_id))
          }
        >
          <KeyRound aria-hidden="true" className="size-4" />
          {menu.t('oauthManage')}
        </Item>
      ) : null}
      {configure && (
        <>
          <Separator />
          <Item
            data-variant="destructive"
            disabled={Boolean(action)}
            onSelect={() => menu.onDelete(item.server)}
          >
            {action === 'delete' ? (
              <LoaderCircle
                aria-hidden="true"
                className="size-4 animate-spin"
              />
            ) : (
              <Trash2 aria-hidden="true" className="size-4" />
            )}
            {menu.t('delete')}
          </Item>
        </>
      )}
    </>
  )
}

function McpRowMenu({
  children,
  item,
}: {
  children: RowContextMenuTriggerProps['children']
  item: McpServerListItemView
}) {
  const access = useServerAccess(item.server)
  if (!access.configure && !access.oauth) return children
  return (
    <ContextMenu>
      <RowContextMenuTrigger>{children}</RowContextMenuTrigger>
      <ContextMenuPortal>
        <ContextMenuContent data-theme="dark">
          <McpMenuItems Item={ContextMenuItem} item={item} />
        </ContextMenuContent>
      </ContextMenuPortal>
    </ContextMenu>
  )
}

function McpMenuTrigger({ item }: { item: McpServerListItemView }) {
  const menu = useMcpMenu()
  const triggerRef = useRef<HTMLButtonElement>(null)
  useEffect(() => {
    menu.registerTrigger(item.server_id, triggerRef.current)
    return () => menu.registerTrigger(item.server_id, null)
  }, [item.server_id, menu.registerTrigger])
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <MenuTriggerButton
          aria-label={`${menu.t('actions')} ${item.name}`}
          data-theme="dark"
          ref={triggerRef}
        />
      </DropdownMenuTrigger>
      <DropdownMenuPortal>
        <DropdownMenuContent
          data-theme="dark"
          onContextMenu={(event) => event.stopPropagation()}
        >
          <McpMenuItems Item={DropdownMenuItem} item={item} />
        </DropdownMenuContent>
      </DropdownMenuPortal>
    </DropdownMenu>
  )
}

function McpStatusCell({ cell }: { cell: McpCell }) {
  const menu = useMcpMenu()
  const item = cell.row.original
  const action = menu.pendingActions[mcpActionKey(item.server_id)]
  const testing = Object.hasOwn(menu.pendingActions, mcpTestKey(item.server_id))
  const resultKey = testResultKey('desktop', item.server_id)
  if (!useServerAccess(item.server).configure)
    return <span>{menu.t(item.enabled ? 'active' : 'disabled')}</span>
  return (
    <div className="flex items-center gap-2 whitespace-nowrap">
      <Switch
        aria-label={menu.t('status')}
        checked={item.enabled}
        disabled={Boolean(action)}
        onCheckedChange={() => menu.onToggle(item.server)}
      />
      {action === 'toggle' ? (
        <LoaderCircle
          aria-label={menu.t('loading')}
          className="size-4 animate-spin text-muted-foreground"
        />
      ) : null}
      <TestResultPopover
        anchored
        message={item.test_message}
        onOpenChange={(open) => menu.onResultOpenChange(resultKey, open)}
        open={menu.openResultKey === resultKey}
        severity={
          item.test_ok === null ? null : item.test_ok ? 'success' : 'error'
        }
      >
        <span className="inline-flex size-4 items-center justify-center">
          {testing ? (
            <LoaderCircle
              aria-label={menu.t('loading')}
              className="size-4 animate-spin"
            />
          ) : null}
        </span>
      </TestResultPopover>
    </div>
  )
}

function McpNameCell({ cell }: { cell: McpCell }) {
  const item = cell.row.original
  return (
    <div className="grid min-w-0 max-w-[36rem] gap-1">
      <span className="block min-w-0 truncate font-semibold" title={item.name}>
        {item.name}
      </span>
      <span
        className="block min-w-0 truncate text-xs text-muted-foreground"
        title={item.endpoint_label}
      >
        {item.endpoint_label}
      </span>
    </div>
  )
}

function McpActionsCell({ cell }: { cell: McpCell }) {
  const access = useServerAccess(cell.row.original.server)
  if (!access.configure && !access.oauth) return null
  return (
    <div className="flex justify-end">
      <McpMenuTrigger item={cell.row.original} />
    </div>
  )
}

const mcpColumns = (
  t: Translate,
): Array<DataTableColumnDef<McpServerListItemView>> => [
  {
    id: 'name',
    header: t('name'),
    cell: (cell) => <McpNameCell cell={cell} />,
  },
  {
    id: 'status',
    header: t('status'),
    cell: (cell) => <McpStatusCell cell={cell} />,
  },
  {
    id: 'actions',
    header: () => <span className="sr-only">{t('actions')}</span>,
    cell: (cell) => <McpActionsCell cell={cell} />,
  },
]

export function McpTable({
  busy,
  first,
  items,
  onDelete,
  onEdit,
  onOAuth,
  onPageChange,
  onResultOpenChange,
  onTest,
  onToggle,
  openResultKey,
  pendingActions,
  rows,
  total,
}: McpTableProps) {
  const { t } = useLocale()
  const triggerRefs = useRef(new Map<string, HTMLButtonElement>())
  const registerTrigger = useCallback(
    (serverId: string, node: HTMLButtonElement | null) => {
      if (node) triggerRefs.current.set(serverId, node)
      else triggerRefs.current.delete(serverId)
    },
    [],
  )
  const getTrigger = useCallback(
    (serverId: string) => triggerRefs.current.get(serverId) ?? null,
    [],
  )

  const menuValue: McpMenuValue = {
    getTrigger,
    onDelete,
    onEdit,
    onOAuth,
    onResultOpenChange,
    onTest,
    onToggle,
    openResultKey,
    pendingActions,
    registerTrigger,
    t,
  }

  const columns = useMemo(() => mcpColumns(t), [t])

  return (
    <section aria-busy={busy} className="grid min-w-0 gap-3">
      <McpMenuContext.Provider value={menuValue}>
        <DataTable
          columns={columns}
          data={items}
          emptyLabel={t('noMcpServer')}
          getRowId={(item) => item.server_id}
          label={t('mcp')}
          loading={busy}
          rowAttributes={(item) => ({ 'data-mcp-server-row': item.server_id })}
          wrapRow={(item, rowElement) => (
            <McpRowMenu item={item}>{rowElement}</McpRowMenu>
          )}
        />
      </McpMenuContext.Provider>
      <TablePagination
        first={first}
        onChange={onPageChange}
        pageSizeOptions={STANDARD_PAGE_SIZE_OPTIONS}
        rows={rows}
        total={total}
      />
    </section>
  )
}
