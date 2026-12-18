import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
} from 'react'
import { Coins, LoaderCircle, Pencil, RefreshCw, Trash2 } from 'lucide-react'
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
import { Badge } from '@cloudiful/ui/controls'
import {
  TestResultPopover,
  testResultKey,
  type TestResultSurface,
} from '@/components/shared/TestResultPopover'
import { TablePagination } from '@/components/shared/TablePagination'
import {
  DataTable,
  dataTableFeatures,
  type DataTableColumnDef,
} from '@/components/shared/DataTable'
import { Switch } from '@/components/ui/switch'
import { useLocale, type Translate } from '@/lib/i18n'
import {
  modelRouteActionKey,
  type ModelRouteListItemView,
} from '@/models/endpoints'
import {
  modelRouteTargetToggleOriginTarget,
  modelRouteTestCounts,
} from '@/models/endpoints/model-route-item'
import {
  STANDARD_PAGE_SIZE_OPTIONS,
  type TablePageChange,
} from '@/models/pagination'
import { ModelRouteMobileCard } from './ModelRouteMobileCard'
import { ModelRouteTargetsSummary } from './ModelRouteTargetsSummary'
import {
  formatTokenCount,
  routeLimit,
  type RouteLimitKey,
} from '@/lib/route-capabilities'

type ModelRoutesTableProps = {
  first: number
  items: ModelRouteListItemView[]
  loading: boolean
  onDelete: (ruleId: string) => void
  onPricing: (pattern: string, trigger: HTMLButtonElement | null) => void
  onEdit: (ruleId: string, trigger?: HTMLButtonElement | null) => void
  onPageChange: (change: TablePageChange) => void
  onProbe: (ruleId: string, surface: TestResultSurface) => void
  onResultOpenChange: (key: string, open: boolean) => void
  onShowDetails: (ruleId: string, trigger?: HTMLButtonElement | null) => void
  onToggle: (ruleId: string, enabled: boolean) => void
  onToggleTarget: (ruleId: string, targetId: string, enabled: boolean) => void
  openResultKey: string | null
  pendingActions: Readonly<Record<string, string>>
  // The read-only view shows the same routes without the management controls.
  readOnly?: boolean
  rows: number
  total: number
}

type ModelRoutesMenuValue = {
  getTrigger: (ruleId: string) => HTMLButtonElement | null
  onDelete: (ruleId: string) => void
  onPricing: (pattern: string, trigger: HTMLButtonElement | null) => void
  onEdit: (ruleId: string, trigger?: HTMLButtonElement | null) => void
  onProbe: (ruleId: string, surface: TestResultSurface) => void
  onResultOpenChange: (key: string, open: boolean) => void
  onShowDetails: (ruleId: string, trigger?: HTMLButtonElement | null) => void
  onToggle: (ruleId: string, enabled: boolean) => void
  onToggleTarget: (ruleId: string, targetId: string, enabled: boolean) => void
  openResultKey: string | null
  pendingActions: Readonly<Record<string, string>>
  readOnly: boolean
  registerTrigger: (ruleId: string, node: HTMLButtonElement | null) => void
  t: Translate
}

const ModelRoutesMenuContext = createContext<ModelRoutesMenuValue | null>(null)

function useModelRoutesMenu(): ModelRoutesMenuValue {
  const value = useContext(ModelRoutesMenuContext)
  if (!value) throw new Error('ModelRoutesMenuContext is missing')
  return value
}

type ModelRouteMenuItem = typeof ContextMenuItem | typeof DropdownMenuItem

type ModelRouteCell = CellContext<
  typeof dataTableFeatures,
  ModelRouteListItemView,
  unknown
>

function ModelRouteMenuItems({
  Item,
  item,
}: {
  Item: ModelRouteMenuItem
  item: ModelRouteListItemView
}) {
  const menu = useModelRoutesMenu()
  const pending = menu.pendingActions[modelRouteActionKey(item.rule_id)]
  const counts = modelRouteTestCounts(item.test_results)
  const Separator =
    Item === ContextMenuItem ? ContextMenuSeparator : DropdownMenuSeparator
  return (
    <>
      <Item
        disabled={Boolean(pending)}
        onSelect={() =>
          menu.onEdit(item.rule_id, menu.getTrigger(item.rule_id))
        }
      >
        <Pencil aria-hidden="true" className="size-4" />
        {menu.t('edit')}
      </Item>
      <Item
        disabled={Boolean(pending)}
        onSelect={() =>
          menu.onPricing(item.model_pattern, menu.getTrigger(item.rule_id))
        }
      >
        <Coins aria-hidden="true" className="size-4" />
        {menu.t('bwPrices')}
      </Item>
      <Item
        disabled={item.testing}
        onSelect={() => menu.onProbe(item.rule_id, 'desktop')}
      >
        {item.testing ? (
          <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
        ) : (
          <RefreshCw aria-hidden="true" className="size-4" />
        )}
        {menu.t('test')}
      </Item>
      {counts.total ? (
        <Item
          onSelect={() =>
            menu.onShowDetails(item.rule_id, menu.getTrigger(item.rule_id))
          }
        >
          {`${menu.t('modelRouteTestDetails')} ${counts.passed}/${counts.total}`}
        </Item>
      ) : null}
      <Separator />
      <Item
        data-variant="destructive"
        disabled={Boolean(pending)}
        onSelect={() => menu.onDelete(item.rule_id)}
      >
        {pending === 'delete' ? (
          <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
        ) : (
          <Trash2 aria-hidden="true" className="size-4" />
        )}
        {menu.t('delete')}
      </Item>
    </>
  )
}

function ModelRouteRowMenu({
  children,
  item,
}: {
  children: RowContextMenuTriggerProps['children']
  item: ModelRouteListItemView
}) {
  const menu = useModelRoutesMenu()
  return (
    <ContextMenu>
      <RowContextMenuTrigger>{children}</RowContextMenuTrigger>
      <ContextMenuPortal>
        <ContextMenuContent data-theme="dark">
          <ModelRouteMenuItems Item={ContextMenuItem} item={item} />
        </ContextMenuContent>
      </ContextMenuPortal>
    </ContextMenu>
  )
}

function ModelRouteMenuTrigger({ item }: { item: ModelRouteListItemView }) {
  const menu = useModelRoutesMenu()
  const triggerRef = useRef<HTMLButtonElement>(null)
  useEffect(() => {
    menu.registerTrigger(item.rule_id, triggerRef.current)
    return () => menu.registerTrigger(item.rule_id, null)
  }, [item.rule_id, menu.registerTrigger])
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <MenuTriggerButton
          aria-label={`${menu.t('actions')} ${item.model_pattern}`}
          data-theme="dark"
          ref={triggerRef}
        />
      </DropdownMenuTrigger>
      <DropdownMenuPortal>
        <DropdownMenuContent
          data-theme="dark"
          onContextMenu={(event) => event.stopPropagation()}
        >
          <ModelRouteMenuItems Item={DropdownMenuItem} item={item} />
        </DropdownMenuContent>
      </DropdownMenuPortal>
    </DropdownMenu>
  )
}

function ModelRouteStatusCell({ cell }: { cell: ModelRouteCell }) {
  const menu = useModelRoutesMenu()
  const item = cell.row.original
  if (menu.readOnly) {
    return (
      <Badge data-model-route-status={item.enabled ? 'on' : 'off'}>
        {item.enabled ? menu.t('active') : menu.t('disabled')}
      </Badge>
    )
  }
  const pending = menu.pendingActions[modelRouteActionKey(item.rule_id)]
  const counts = modelRouteTestCounts(item.test_results)
  const resultKey = testResultKey('desktop', item.rule_id)
  return (
    <div className="flex items-center gap-2 whitespace-nowrap">
      <Switch
        aria-label={`${menu.t('status')} ${item.model_pattern}`}
        checked={item.enabled}
        disabled={Boolean(pending)}
        onCheckedChange={(enabled) => menu.onToggle(item.rule_id, enabled)}
      />
      {pending === 'toggle' ? (
        <LoaderCircle
          aria-label={menu.t('loading')}
          className="size-4 animate-spin text-muted-foreground"
        />
      ) : null}
      <TestResultPopover
        anchored
        detailLabel={
          counts.total ? `${counts.passed}/${counts.total}` : undefined
        }
        message={item.test_message}
        onOpenChange={(open) => menu.onResultOpenChange(resultKey, open)}
        onSelect={() => menu.onShowDetails(item.rule_id)}
        open={menu.openResultKey === resultKey}
        severity={item.test_severity}
      >
        <span className="inline-flex size-4 items-center justify-center">
          {item.testing ? (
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

function ModelRouteActionsCell({ cell }: { cell: ModelRouteCell }) {
  return (
    <div className="flex justify-end">
      <ModelRouteMenuTrigger item={cell.row.original} />
    </div>
  )
}

function ModelRoutePatternCell({ cell }: { cell: ModelRouteCell }) {
  const menu = useModelRoutesMenu()
  const item = cell.row.original
  return (
    <div className="grid min-w-0 gap-1">
      <span
        aria-label={item.model_pattern}
        className="block max-w-[22rem] truncate font-medium"
        title={item.model_pattern}
      >
        {item.model_pattern}
      </span>
      {menu.readOnly ? (
        <span className="text-xs text-muted-foreground" data-model-route-scope>
          {item.scope_label}
        </span>
      ) : null}
    </div>
  )
}

function ModelRouteLimitCell({
  cell,
  field,
}: {
  cell: ModelRouteCell
  field: RouteLimitKey
}) {
  const menu = useModelRoutesMenu()
  const limit = routeLimit(cell.row.original, field)
  const label = menu.t(
    field === 'context_length' ? 'routeContext' : 'routeOutput',
  )
  if (!limit) {
    const aria = menu.t('routeLimitUnknownAria', { label })
    return (
      <span aria-label={aria} className="text-muted-foreground/60" title={aria}>
        —
      </span>
    )
  }
  const source =
    limit.source === 'manual' ? menu.t('routeManual') : menu.t('routeAuto')
  const aria = menu.t('routeLimitAria', {
    label,
    value: limit.value,
    source,
  })
  return (
    <span
      aria-label={aria}
      className={
        limit.source === 'manual' ? 'text-foreground' : 'text-muted-foreground'
      }
      title={aria}
    >
      {formatTokenCount(limit.value)}
    </span>
  )
}

function ModelRouteEndpointCell({ cell }: { cell: ModelRouteCell }) {
  const menu = useModelRoutesMenu()
  const item = cell.row.original
  const pending = menu.pendingActions[modelRouteActionKey(item.rule_id)]
  return (
    <div className="grid min-w-0 max-w-[28rem] gap-1">
      <ModelRouteTargetsSummary
        onToggleTarget={(targetId, enabled) =>
          menu.onToggleTarget(item.rule_id, targetId, enabled)
        }
        pending={Boolean(pending)}
        pendingTargetId={modelRouteTargetToggleOriginTarget(pending)}
        readOnly={menu.readOnly}
        targets={item.targets}
      />
      {item.owner_label ? (
        <span className="text-xs text-muted-foreground">
          {item.owner_label}
        </span>
      ) : null}
    </div>
  )
}

const modelRouteColumns = (
  t: Translate,
  readOnly: boolean,
  showContext: boolean,
  showOutput: boolean,
): Array<DataTableColumnDef<ModelRouteListItemView>> => {
  const result: Array<DataTableColumnDef<ModelRouteListItemView>> = [
    {
      id: 'model_pattern',
      header: t('modelPattern'),
      cell: (cell) => <ModelRoutePatternCell cell={cell} />,
    },
    {
      id: 'endpoint',
      header: t('endpoint'),
      cell: (cell) => <ModelRouteEndpointCell cell={cell} />,
    },
  ]

  if (showContext) {
    result.push({
      id: 'context_length',
      header: t('routeContext'),
      cell: (cell) => (
        <ModelRouteLimitCell cell={cell} field="context_length" />
      ),
    })
  }
  if (showOutput) {
    result.push({
      id: 'max_completion_tokens',
      header: t('routeOutput'),
      cell: (cell) => (
        <ModelRouteLimitCell cell={cell} field="max_completion_tokens" />
      ),
    })
  }

  result.push({
    id: 'status',
    header: t('status'),
    cell: (cell) => <ModelRouteStatusCell cell={cell} />,
  })

  if (readOnly) return result

  result.push({
    id: 'actions',
    header: () => <span className="sr-only">{t('actions')}</span>,
    cell: (cell) => <ModelRouteActionsCell cell={cell} />,
  })

  return result
}

export function ModelRoutesTable({
  first,
  items,
  loading,
  onDelete,
  onPricing,
  onEdit,
  onPageChange,
  onProbe,
  onResultOpenChange,
  onShowDetails,
  onToggle,
  onToggleTarget,
  openResultKey,
  pendingActions,
  readOnly = false,
  rows,
  total,
}: ModelRoutesTableProps) {
  const { t } = useLocale()
  const triggerRefs = useRef(new Map<string, HTMLButtonElement>())
  const registerTrigger = useCallback(
    (ruleId: string, node: HTMLButtonElement | null) => {
      if (node) triggerRefs.current.set(ruleId, node)
      else triggerRefs.current.delete(ruleId)
    },
    [],
  )
  const getTrigger = useCallback(
    (ruleId: string) => triggerRefs.current.get(ruleId) ?? null,
    [],
  )

  const menuValue: ModelRoutesMenuValue = {
    getTrigger,
    onDelete,
    onPricing,
    onEdit,
    onProbe,
    onResultOpenChange,
    onShowDetails,
    onToggle,
    onToggleTarget,
    openResultKey,
    pendingActions,
    readOnly,
    registerTrigger,
    t,
  }

  const showContext =
    loading || items.some((item) => routeLimit(item, 'context_length') !== null)
  const showOutput =
    loading ||
    items.some((item) => routeLimit(item, 'max_completion_tokens') !== null)

  const columns = useMemo(
    () => modelRouteColumns(t, readOnly, showContext, showOutput),
    [readOnly, showContext, showOutput, t],
  )

  return (
    <section className="grid min-w-0 gap-3">
      <ModelRoutesMenuContext.Provider value={menuValue}>
        <DataTable
          columns={columns}
          data={items}
          emptyLabel={t('noModelRoutes')}
          getRowId={(item) => item.rule_id}
          label={t('modelPattern')}
          loading={loading}
          headerAttributes={({ id }) =>
            id === 'context_length' || id === 'max_completion_tokens'
              ? { 'data-numeric': 'true' }
              : {}
          }
          cellAttributes={({ column }) =>
            column.id === 'context_length' ||
            column.id === 'max_completion_tokens'
              ? { 'data-numeric': 'true' }
              : {}
          }
          renderCard={(item) => (
            <ModelRouteMobileCard
              item={item}
              onDelete={onDelete}
              onPricing={onPricing}
              onEdit={onEdit}
              onProbe={onProbe}
              onResultOpenChange={onResultOpenChange}
              onShowDetails={onShowDetails}
              onToggle={onToggle}
              onToggleTarget={onToggleTarget}
              openResultKey={openResultKey}
              pendingActions={pendingActions}
              readOnly={readOnly}
            />
          )}
          rowAttributes={(item) => ({
            'data-model-route-row': item.rule_id,
          })}
          wrapRow={
            readOnly
              ? undefined
              : (item, rowElement) => (
                  <ModelRouteRowMenu item={item}>
                    {rowElement}
                  </ModelRouteRowMenu>
                )
          }
        />
      </ModelRoutesMenuContext.Provider>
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
