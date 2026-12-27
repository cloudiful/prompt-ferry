import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
} from 'react'
import {
  Activity,
  Copy,
  KeyRound,
  LoaderCircle,
  Pencil,
  RefreshCw,
  Trash2,
  Wrench,
} from 'lucide-react'
import { Badge } from '@cloudiful/ui/controls'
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
import { McpUsageCell } from '@/components/mcp/McpUsageCell'
import { useLocale, type Translate } from '@/lib/i18n'
import { copyText } from '@/lib/clipboard'
import {
  canManageMcpOAuth,
  oauthLabel,
  renewalLabel,
  useMcpOAuthStatus,
} from '@/lib/mcp-oauth'
import {
  mcpAccessAddress,
  mcpActionKey,
  mcpProviderUsageSupported,
  mcpTestKey,
} from '@/lib/mcp'
import { useNotifier } from '@/lib/notifier'
import {
  STANDARD_PAGE_SIZE_OPTIONS,
  type TablePageChange,
} from '@/models/pagination'
import { useSessionStore } from '@/lib/session'
import type { McpServer, MeResponse } from '@/generated/admin-api'
import type { McpServerListItemView } from '@/models'

type McpTableProps = {
  busy: boolean
  first: number
  items: McpServerListItemView[]
  onDelete: (server: McpServer) => void
  onEdit: (server: McpServer, trigger?: HTMLButtonElement | null) => void
  onOAuth?: (server: McpServer, trigger?: HTMLButtonElement | null) => void
  onPageChange: (change: TablePageChange) => void
  onRefreshCatalog?: (server: McpServer) => void
  onResultOpenChange: (key: string, open: boolean) => void
  onTest: (server: McpServer, surface: TestResultSurface) => void
  onToggle: (server: McpServer) => void
  onUsage?: (server: McpServer, trigger?: HTMLButtonElement | null) => void
  onViewTools: (server: McpServer, trigger?: HTMLButtonElement | null) => void
  openResultKey: string | null
  pendingActions: Readonly<Record<string, string>>
  rows: number
  total: number
}

type McpMenuValue = {
  getTrigger: (serverId: string) => HTMLButtonElement | null
  isAdmin: boolean
  onDelete: (server: McpServer) => void
  onEdit: (server: McpServer, trigger?: HTMLButtonElement | null) => void
  onOAuth?: (server: McpServer, trigger?: HTMLButtonElement | null) => void
  onRefreshCatalog?: (server: McpServer) => void
  onResultOpenChange: (key: string, open: boolean) => void
  onTest: (server: McpServer, surface: TestResultSurface) => void
  onToggle: (server: McpServer) => void
  onUsage?: (server: McpServer, trigger?: HTMLButtonElement | null) => void
  onViewTools: (server: McpServer, trigger?: HTMLButtonElement | null) => void
  openResultKey: string | null
  pendingActions: Readonly<Record<string, string>>
  registerTrigger: (
    serverId: string,
    node: HTMLButtonElement | null,
  ) => () => void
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

function serverAccess(server: McpServer, me: MeResponse | null) {
  const owner = me != null && server.owner_user_id === me.user_id
  const callable =
    me != null &&
    server.enabled &&
    (server.scope === 'user'
      ? server.owner_user_id === me.user_id
      : server.owner_user_id == null)
  const personal = server.scope === 'user' || server.owner_user_id != null
  const canManageCredentials = personal ? owner : me?.is_admin === true
  return {
    callable,
    configure: me?.is_admin === true && (server.owner_user_id == null || owner),
    oauth: canManageMcpOAuth(server, me),
    usage: canManageCredentials && mcpProviderUsageSupported(server),
  }
}

function useServerAccess(server: McpServer) {
  const me = useSessionStore((state) => state.me)
  return serverAccess(server, me)
}

function McpMenuItems({
  Item,
  item,
  surface,
}: {
  Item: McpMenuItem
  item: McpServerListItemView
  surface: TestResultSurface
}) {
  const menu = useMcpMenu()
  const { notifyError, notifySuccess } = useNotifier()
  const action = menu.pendingActions[mcpActionKey(item.server_id)]
  const catalogAction = menu.pendingActions[mcpTestKey(item.server_id)]
  const testing = catalogAction === 'test'
  const refreshingCatalog = catalogAction === 'refresh-catalog'
  const catalogBusy = catalogAction !== undefined
  const Separator =
    Item === ContextMenuItem ? ContextMenuSeparator : DropdownMenuSeparator
  const { callable, configure, oauth, usage } = useServerAccess(item.server)
  const address = mcpAccessAddress(window.location.origin, item.name)

  async function copyAccessAddress(): Promise<void> {
    try {
      await copyText(address.url)
      notifySuccess(menu.t('copyDone'))
    } catch {
      notifyError(menu.t('copyFailed'))
    }
  }

  return (
    <>
      {callable ? (
        <>
          <Item
            onSelect={() =>
              menu.onViewTools(item.server, menu.getTrigger(item.server_id))
            }
          >
            <Wrench aria-hidden="true" className="size-4" />
            {menu.t('mcpServerTools')}
          </Item>
          <Item onSelect={() => void copyAccessAddress()}>
            <Copy aria-hidden="true" className="size-4" />
            {address.kind === 'aggregate'
              ? menu.t('mcpAggregateCopy')
              : menu.t('mcpCopyAddress')}
          </Item>
        </>
      ) : null}
      {callable && (configure || oauth || usage) ? <Separator /> : null}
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
            disabled={catalogBusy}
            onSelect={() => menu.onTest(item.server, surface)}
          >
            {testing ? (
              <LoaderCircle
                aria-hidden="true"
                className="size-4 animate-spin"
              />
            ) : (
              <Activity aria-hidden="true" className="size-4" />
            )}
            {menu.t('test')}
          </Item>
          {item.enabled && menu.onRefreshCatalog && (
            <Item
              disabled={catalogBusy}
              onSelect={() => menu.onRefreshCatalog?.(item.server)}
            >
              {refreshingCatalog ? (
                <LoaderCircle
                  aria-hidden="true"
                  className="size-4 animate-spin"
                />
              ) : (
                <RefreshCw aria-hidden="true" className="size-4" />
              )}
              {menu.t('refreshCatalog')}
            </Item>
          )}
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
      {usage ? (
        <Item
          disabled={Boolean(action)}
          onSelect={() =>
            menu.onUsage?.(item.server, menu.getTrigger(item.server_id))
          }
        >
          <Activity aria-hidden="true" className="size-4" />
          {menu.t('mcpProviderUsageAction')}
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
  surface = 'desktop',
}: {
  children: RowContextMenuTriggerProps['children']
  item: McpServerListItemView
  surface?: TestResultSurface
}) {
  const access = useServerAccess(item.server)
  if (!access.callable && !access.configure && !access.oauth && !access.usage)
    return children
  return (
    <ContextMenu>
      <RowContextMenuTrigger>{children}</RowContextMenuTrigger>
      <ContextMenuPortal>
        <ContextMenuContent data-theme="dark">
          <McpMenuItems Item={ContextMenuItem} item={item} surface={surface} />
        </ContextMenuContent>
      </ContextMenuPortal>
    </ContextMenu>
  )
}

function McpMenuTrigger({
  item,
  surface = 'desktop',
}: {
  item: McpServerListItemView
  surface?: TestResultSurface
}) {
  const menu = useMcpMenu()
  const triggerRef = useRef<HTMLButtonElement>(null)
  useEffect(() => {
    return menu.registerTrigger(item.server_id, triggerRef.current)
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
          <McpMenuItems Item={DropdownMenuItem} item={item} surface={surface} />
        </DropdownMenuContent>
      </DropdownMenuPortal>
    </DropdownMenu>
  )
}

function McpStatusField({
  item,
  surface,
}: {
  item: McpServerListItemView
  surface: TestResultSurface
}) {
  const menu = useMcpMenu()
  const action = menu.pendingActions[mcpActionKey(item.server_id)]
  const testing = Object.hasOwn(menu.pendingActions, mcpTestKey(item.server_id))
  const resultKey = testResultKey(surface, item.server_id)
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

function OAuthSummary({ server }: { server: McpServer }) {
  const { t, locale } = useLocale()
  const query = useMcpOAuthStatus(server)
  const health = query.isSuccess ? query.data?.renewal : null
  const warning =
    health?.reauth_required || health?.consecutive_failures || query.isError
  return (
    <span
      className={`basis-full whitespace-normal text-xs ${warning ? 'text-destructive' : 'text-muted-foreground'}`}
    >
      OAuth · {oauthLabel(query, t)}
      {health &&
        !health.reauth_required &&
        ` · ${renewalLabel(health, t)}${health.next_refresh_at ? `: ${new Date(health.next_refresh_at).toLocaleString(locale)}` : ''}`}
    </span>
  )
}

function McpNameContent({ item }: { item: McpServerListItemView }) {
  const { oauth } = useServerAccess(item.server)
  return (
    <div className="flex min-w-0 max-w-[36rem] flex-wrap items-center gap-1.5">
      <span
        className="min-w-0 max-w-full truncate font-semibold"
        title={item.name}
      >
        {item.name}
      </span>
      <Badge className="shrink-0 px-1.5 py-0 text-[11px] font-normal">
        {item.scope_label}
      </Badge>
      {oauth && <OAuthSummary server={item.server} />}
    </div>
  )
}

function McpCatalogField({ item }: { item: McpServerListItemView }) {
  const menu = useMcpMenu()
  const statusKey =
    item.catalog_status === 'ready'
      ? 'mcpCatalogReady'
      : item.catalog_status === 'recovering'
        ? 'mcpCatalogRecovering'
        : item.catalog_status === 'failed'
          ? 'mcpCatalogFailed'
          : item.catalog_status === 'disabled'
            ? 'mcpCatalogDisabled'
            : 'mcpCatalogUnknown'
  return (
    <span className="flex min-w-0 flex-wrap items-center gap-1.5 whitespace-nowrap">
      <Badge
        className={
          item.catalog_status === 'failed' ? 'text-destructive' : undefined
        }
        tone={item.catalog_status === 'ready' ? 'success' : 'neutral'}
      >
        {menu.t(statusKey)}
      </Badge>
      {item.catalog_fetched_at !== null && (
        <span className="text-xs text-muted-foreground">
          {item.catalog_tool_count === 1
            ? menu.t('mcpCatalogToolCountOne')
            : menu.t('mcpCatalogToolCount', {
                count: item.catalog_tool_count,
              })}
        </span>
      )}
    </span>
  )
}

function McpCatalogCell({ cell }: { cell: McpCell }) {
  return <McpCatalogField item={cell.row.original} />
}

function McpNameCell({ cell }: { cell: McpCell }) {
  return <McpNameContent item={cell.row.original} />
}

function McpUsageField({ item }: { item: McpServerListItemView }) {
  const menu = useMcpMenu()
  const access = useServerAccess(item.server)
  if (!access.usage) return null
  return (
    <McpUsageCell
      onOpen={(server, trigger) => menu.onUsage?.(server, trigger)}
      server={item.server}
    />
  )
}

function McpUsageTableCell({ cell }: { cell: McpCell }) {
  return <McpUsageField item={cell.row.original} />
}

function McpStatusCell({ cell }: { cell: McpCell }) {
  return <McpStatusField item={cell.row.original} surface="desktop" />
}

function McpActionsCell({ cell }: { cell: McpCell }) {
  const access = useServerAccess(cell.row.original.server)
  if (!access.callable && !access.configure && !access.oauth && !access.usage)
    return null
  return (
    <div className="flex justify-end">
      <McpMenuTrigger item={cell.row.original} />
    </div>
  )
}

function McpCard({ item }: { item: McpServerListItemView }) {
  const menu = useMcpMenu()
  const access = useServerAccess(item.server)
  const showMenuTrigger =
    access.callable || access.configure || access.oauth || access.usage
  return (
    <McpRowMenu item={item} surface="mobile">
      <article
        className="grid min-w-0 gap-2 rounded-lg border bg-card p-3"
        data-mcp-server-card={item.server_id}
      >
        <div className="flex min-w-0 items-start gap-2">
          <div className="min-w-0 flex-1">
            <McpNameContent item={item} />
          </div>
          {showMenuTrigger ? (
            <McpMenuTrigger item={item} surface="mobile" />
          ) : null}
        </div>
        {access.usage ? (
          <div className="flex min-w-0 items-center gap-2 text-xs">
            <span className="shrink-0 text-muted-foreground">
              {menu.t('mcpProviderUsageColumn')}
            </span>
            <McpUsageCell
              onOpen={(server, trigger) => menu.onUsage?.(server, trigger)}
              server={item.server}
            />
          </div>
        ) : null}
        {menu.isAdmin ? (
          <div className="flex items-center gap-2 text-xs">
            <span className="text-muted-foreground">{menu.t('status')}</span>
            <McpStatusField item={item} surface="mobile" />
          </div>
        ) : null}
        {menu.isAdmin ? (
          <div className="flex items-center gap-2 text-xs">
            <span className="text-muted-foreground">
              {menu.t('mcpCatalogStatus')}
            </span>
            <McpCatalogField item={item} />
          </div>
        ) : null}
      </article>
    </McpRowMenu>
  )
}

function mcpColumns(
  t: Translate,
  isAdmin: boolean,
  showActions: boolean,
  showUsage: boolean,
): Array<DataTableColumnDef<McpServerListItemView>> {
  const columns: Array<DataTableColumnDef<McpServerListItemView>> = [
    {
      id: 'name',
      header: t('name'),
      cell: (cell) => <McpNameCell cell={cell} />,
    },
  ]
  if (showUsage) {
    columns.push({
      id: 'usage',
      header: t('mcpProviderUsageColumn'),
      cell: (cell) => <McpUsageTableCell cell={cell} />,
    })
  }
  if (isAdmin) {
    columns.push({
      id: 'status',
      header: t('status'),
      cell: (cell) => <McpStatusCell cell={cell} />,
    })
    columns.push({
      id: 'catalog',
      header: t('mcpCatalogStatus'),
      cell: (cell) => <McpCatalogCell cell={cell} />,
    })
  }
  if (showActions) {
    columns.push({
      id: 'actions',
      header: () => <span className="sr-only">{t('actions')}</span>,
      cell: (cell) => <McpActionsCell cell={cell} />,
    })
  }
  return columns
}

export function McpTable({
  busy,
  first,
  items,
  onDelete,
  onEdit,
  onOAuth,
  onPageChange,
  onRefreshCatalog,
  onResultOpenChange,
  onTest,
  onToggle,
  onUsage,
  onViewTools,
  openResultKey,
  pendingActions,
  rows,
  total,
}: McpTableProps) {
  const { t } = useLocale()
  const me = useSessionStore((state) => state.me)
  const isAdmin = me?.is_admin === true
  const triggerRefs = useRef(new Map<string, Set<HTMLButtonElement>>())
  const registerTrigger = useCallback(
    (serverId: string, node: HTMLButtonElement | null) => {
      if (!node) return () => {}
      const nodes = triggerRefs.current.get(serverId) ?? new Set()
      nodes.add(node)
      triggerRefs.current.set(serverId, nodes)
      return () => {
        const current = triggerRefs.current.get(serverId)
        if (!current) return
        current.delete(node)
        if (current.size === 0) triggerRefs.current.delete(serverId)
      }
    },
    [],
  )
  const getTrigger = useCallback((serverId: string) => {
    const nodes = triggerRefs.current.get(serverId)
    if (!nodes) return null
    const visible = [...nodes].find(
      (node) => node.isConnected && node.getClientRects().length > 0,
    )
    return visible ?? [...nodes].find((node) => node.isConnected) ?? null
  }, [])
  const showActions = items.some((item) => {
    const access = serverAccess(item.server, me)
    return access.callable || access.configure || access.oauth || access.usage
  })
  const showUsage = items.some((item) => serverAccess(item.server, me).usage)

  const menuValue: McpMenuValue = {
    getTrigger,
    isAdmin,
    onDelete,
    onEdit,
    onOAuth,
    onRefreshCatalog,
    onResultOpenChange,
    onTest,
    onToggle,
    onUsage,
    onViewTools,
    openResultKey,
    pendingActions,
    registerTrigger,
    t,
  }
  const columns = useMemo(
    () => mcpColumns(t, isAdmin, showActions, showUsage),
    [isAdmin, showActions, showUsage, t],
  )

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
          renderCard={(item) => <McpCard item={item} />}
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
