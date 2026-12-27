import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
} from 'react'
import { Gauge, LoaderCircle, Pencil, RefreshCw, Trash2 } from 'lucide-react'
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
import { Badge, Button } from '@cloudiful/ui/controls'
import { Switch } from '@/components/ui/switch'
import { TablePagination } from '@/components/shared/TablePagination'
import {
  DataTable,
  dataTableFeatures,
  type DataTableColumnDef,
} from '@/components/shared/DataTable'
import { EndpointMobileCard } from '@/components/endpoints/EndpointMobileCard'
import { QuotaBadges } from '@/components/endpoints/QuotaBadges'
import { ProviderIcon } from '@/components/providers/ProviderIcon'
import {
  TestResultPopover,
  testResultKey,
  type TestResultSurface,
} from '@/components/shared/TestResultPopover'
import { useLocale, type Translate } from '@/lib/i18n'
import type { TablePageChange } from '@/models/pagination'
import { STANDARD_PAGE_SIZE_OPTIONS } from '@/models/pagination'
import { isQuotaEligible } from '@/models/endpoints/quota'
import {
  endpointActionKey,
  networkTestKey,
  type EndpointListItemView,
} from '@/models/endpoints'

type EndpointsTableProps = {
  first: number
  renderName: (item: EndpointListItemView) => React.ReactNode
  items: EndpointListItemView[]
  loading: boolean
  onDelete: (endpointId: string) => void
  onEdit: (endpointId: string, trigger?: HTMLButtonElement | null) => void
  onPage: (change: TablePageChange) => void
  onResultOpenChange: (key: string, open: boolean) => void
  onTest: (endpointId: string, surface: TestResultSurface) => void
  onTokenPlanUsage: (
    endpointId: string,
    trigger?: HTMLButtonElement | null,
  ) => void
  onToggle: (endpointId: string, enabled: boolean) => void
  openResultKey: string | null
  pendingActions: Readonly<Record<string, string>>
  // The read-only view shows the same rows without the management controls.
  readOnly?: boolean
  rows: number
  total: number
}

type EndpointsMenuValue = {
  renderName: EndpointsTableProps['renderName']
  getTrigger: (endpointId: string) => HTMLButtonElement | null
  onDelete: (endpointId: string) => void
  onEdit: (endpointId: string, trigger?: HTMLButtonElement | null) => void
  onResultOpenChange: (key: string, open: boolean) => void
  onTest: (endpointId: string, surface: TestResultSurface) => void
  onTokenPlanUsage: (
    endpointId: string,
    trigger?: HTMLButtonElement | null,
  ) => void
  onToggle: (endpointId: string, enabled: boolean) => void
  registerTrigger: (endpointId: string, node: HTMLButtonElement | null) => void
  openResultKey: string | null
  pendingActions: Readonly<Record<string, string>>
  readOnly: boolean
  t: Translate
}

const EndpointsMenuContext = createContext<EndpointsMenuValue | null>(null)

function useEndpointsMenu(): EndpointsMenuValue {
  const value = useContext(EndpointsMenuContext)
  if (!value) throw new Error('EndpointsMenuContext is missing')
  return value
}

type EndpointMenuItem = typeof ContextMenuItem | typeof DropdownMenuItem

type EndpointCell = CellContext<
  typeof dataTableFeatures,
  EndpointListItemView,
  unknown
>

function EndpointMenuItems({
  Item,
  item,
}: {
  Item: EndpointMenuItem
  item: EndpointListItemView
}) {
  const menu = useEndpointsMenu()
  const rowKey = endpointActionKey(item.endpoint_id)
  const probeKey = networkTestKey('endpoint', item.endpoint_id)
  const rowPending = Object.hasOwn(menu.pendingActions, rowKey)
  const rowOrigin = menu.pendingActions[rowKey]
  const probePending = Object.hasOwn(menu.pendingActions, probeKey)
  const Separator =
    Item === ContextMenuItem ? ContextMenuSeparator : DropdownMenuSeparator
  return (
    <>
      <Item
        disabled={rowPending}
        onSelect={() =>
          menu.onEdit(item.endpoint_id, menu.getTrigger(item.endpoint_id))
        }
      >
        <Pencil aria-hidden="true" className="size-4" />
        {menu.t('edit')}
      </Item>
      <Item
        disabled={probePending}
        onSelect={() => menu.onTest(item.endpoint_id, 'desktop')}
      >
        {probePending ? (
          <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
        ) : (
          <RefreshCw aria-hidden="true" className="size-4" />
        )}
        {menu.t('test')}
      </Item>
      {isQuotaEligible(item) ? (
        <Item
          onSelect={() =>
            menu.onTokenPlanUsage(
              item.endpoint_id,
              menu.getTrigger(item.endpoint_id),
            )
          }
        >
          <Gauge aria-hidden="true" className="size-4" />
          {menu.t('tokenPlanUsage')}
        </Item>
      ) : null}
      <Separator />
      <Item
        data-variant="destructive"
        disabled={rowPending}
        onSelect={() => menu.onDelete(item.endpoint_id)}
      >
        {rowOrigin === 'delete' ? (
          <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
        ) : (
          <Trash2 aria-hidden="true" className="size-4" />
        )}
        {menu.t('delete')}
      </Item>
    </>
  )
}

function EndpointRowMenu({
  children,
  item,
}: {
  children: RowContextMenuTriggerProps['children']
  item: EndpointListItemView
}) {
  return (
    <ContextMenu>
      <RowContextMenuTrigger>{children}</RowContextMenuTrigger>
      <ContextMenuPortal>
        <ContextMenuContent data-theme="dark">
          <EndpointMenuItems Item={ContextMenuItem} item={item} />
        </ContextMenuContent>
      </ContextMenuPortal>
    </ContextMenu>
  )
}

function EndpointMenuTrigger({ item }: { item: EndpointListItemView }) {
  const menu = useEndpointsMenu()
  const triggerRef = useRef<HTMLButtonElement>(null)
  const { registerTrigger } = menu
  useEffect(() => {
    registerTrigger(item.endpoint_id, triggerRef.current)
    return () => registerTrigger(item.endpoint_id, null)
  }, [item.endpoint_id, registerTrigger])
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
          <EndpointMenuItems Item={DropdownMenuItem} item={item} />
        </DropdownMenuContent>
      </DropdownMenuPortal>
    </DropdownMenu>
  )
}

function EndpointStatusCell({ cell }: { cell: EndpointCell }) {
  const menu = useEndpointsMenu()
  const item = cell.row.original
  if (menu.readOnly) {
    return (
      <Badge data-endpoint-status={item.enabled ? 'on' : 'off'}>
        {item.enabled ? menu.t('active') : menu.t('disabled')}
      </Badge>
    )
  }
  const rowKey = endpointActionKey(item.endpoint_id)
  const probeKey = networkTestKey('endpoint', item.endpoint_id)
  const rowPending = Object.hasOwn(menu.pendingActions, rowKey)
  const rowOrigin = menu.pendingActions[rowKey]
  const probePending = Object.hasOwn(menu.pendingActions, probeKey)
  const resultKey = testResultKey('desktop', item.endpoint_id)
  return (
    <div className="flex items-center gap-2">
      <Switch
        aria-label={menu.t('endpointEnabledToggle', { name: item.name })}
        checked={item.enabled}
        disabled={rowPending}
        onCheckedChange={(enabled) => menu.onToggle(item.endpoint_id, enabled)}
      />
      {rowOrigin === 'toggle' ? (
        <LoaderCircle
          aria-label={menu.t('loading')}
          className="size-4 animate-spin"
        />
      ) : null}
      <TestResultPopover
        anchored
        message={item.test_message}
        onOpenChange={(open) => menu.onResultOpenChange(resultKey, open)}
        open={menu.openResultKey === resultKey}
        severity={item.test_severity}
      >
        <span className="inline-flex size-4 items-center justify-center">
          {probePending ? (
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

function EndpointActionsCell({ cell }: { cell: EndpointCell }) {
  return (
    <div className="flex justify-end">
      <EndpointMenuTrigger item={cell.row.original} />
    </div>
  )
}

function EndpointNameCell({ cell }: { cell: EndpointCell }) {
  const menu = useEndpointsMenu()
  const item = cell.row.original
  return (
    <div className="flex min-w-0 items-start gap-2">
      <ProviderIcon provider={item.provider} />
      <div className="min-w-0">
        {menu.renderName(item)}
        {item.owner_label ? (
          <div className="text-xs text-muted-foreground" data-endpoint-owner>
            {item.owner_label}
          </div>
        ) : null}
        {menu.readOnly ? (
          <div className="text-xs text-muted-foreground" data-endpoint-scope>
            {item.scope_label}
          </div>
        ) : null}
      </div>
    </div>
  )
}

function EndpointQuotaCell({ cell }: { cell: EndpointCell }) {
  const menu = useEndpointsMenu()
  const item = cell.row.original
  if (!isQuotaEligible(item)) return null
  if (menu.readOnly) {
    // The read-only view never reads the administrator token-plan
    // usage surface, so the cached catalog quota is opened instead.
    return (
      <Button
        className="text-sm [&_svg]:size-4"
        aria-label={menu.t('tokenPlanUsage')}
        onClick={() => menu.onTokenPlanUsage(item.endpoint_id)}
        type="button"
        variant="outline"
      >
        <Gauge aria-hidden="true" />
        {menu.t('tokenPlanUsage')}
      </Button>
    )
  }
  return <QuotaBadges density="table" eligible endpointId={item.endpoint_id} />
}

const endpointColumns = (
  t: Translate,
  readOnly: boolean,
  showQuotaColumn: boolean,
): Array<DataTableColumnDef<EndpointListItemView>> => {
  const result: Array<DataTableColumnDef<EndpointListItemView>> = [
    {
      id: 'endpoint',
      header: t('endpoint'),
      cell: (cell) => <EndpointNameCell cell={cell} />,
    },
    {
      id: 'status',
      header: t('status'),
      cell: (cell) => <EndpointStatusCell cell={cell} />,
    },
  ]

  if (showQuotaColumn) {
    result.push({
      id: 'quota',
      header: t('tokenPlanUsageColumn'),
      cell: (cell) => <EndpointQuotaCell cell={cell} />,
    })
  }

  if (readOnly) return result

  result.push({
    id: 'actions',
    header: () => <span className="sr-only">{t('actions')}</span>,
    cell: (cell) => <EndpointActionsCell cell={cell} />,
  })

  return result
}

export function EndpointsTable({
  first,
  renderName,
  items,
  loading,
  onDelete,
  onEdit,
  onPage,
  onResultOpenChange,
  onTest,
  onTokenPlanUsage,
  onToggle,
  openResultKey,
  pendingActions,
  readOnly = false,
  rows,
  total,
}: EndpointsTableProps) {
  const { t } = useLocale()
  const showQuotaColumn = items.some(isQuotaEligible)
  const triggerRefs = useRef(new Map<string, HTMLButtonElement>())
  const registerTrigger = useCallback(
    (endpointId: string, node: HTMLButtonElement | null) => {
      if (node) triggerRefs.current.set(endpointId, node)
      else triggerRefs.current.delete(endpointId)
    },
    [],
  )
  const getTrigger = useCallback(
    (endpointId: string) => triggerRefs.current.get(endpointId) ?? null,
    [],
  )

  const menuValue: EndpointsMenuValue = {
    getTrigger,
    renderName,
    onDelete,
    onEdit,
    onResultOpenChange,
    onTest,
    onTokenPlanUsage,
    onToggle,
    openResultKey,
    pendingActions,
    readOnly,
    registerTrigger,
    t,
  }

  const columns = useMemo(
    () => endpointColumns(t, readOnly, showQuotaColumn),
    [readOnly, showQuotaColumn, t],
  )

  return (
    <section className="grid min-w-0 gap-3" aria-label={t('endpoint')}>
      <EndpointsMenuContext.Provider value={menuValue}>
        <DataTable
          columns={columns}
          data={items}
          emptyLabel={t('noData')}
          getRowId={(item) => item.endpoint_id}
          label={t('endpoint')}
          loading={loading}
          renderCard={(item) => (
            <EndpointMobileCard
              title={renderName(item)}
              item={item}
              onDelete={onDelete}
              onEdit={onEdit}
              onResultOpenChange={onResultOpenChange}
              onTest={onTest}
              onTokenPlanUsage={onTokenPlanUsage}
              onToggle={onToggle}
              openResultKey={openResultKey}
              pendingActions={pendingActions}
              readOnly={readOnly}
            />
          )}
          rowAttributes={(item) => ({
            'data-endpoint-row': item.endpoint_id,
          })}
          wrapRow={
            readOnly
              ? undefined
              : (item, rowElement) => (
                  <EndpointRowMenu item={item}>{rowElement}</EndpointRowMenu>
                )
          }
        />
      </EndpointsMenuContext.Provider>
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
