import { useRef } from 'react'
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
} from '@cloudiful/ui/menu'
import { Badge } from '@cloudiful/ui/controls'
import {
  TestResultPopover,
  testResultKey,
  type TestResultSurface,
} from '@/components/shared/TestResultPopover'
import { Switch } from '@/components/ui/switch'
import { useLocale } from '@/lib/i18n'
import {
  modelRouteActionKey,
  type ModelRouteListItemView,
} from '@/models/endpoints'
import {
  modelRouteTargetToggleOriginTarget,
  modelRouteTestCounts,
} from '@/models/endpoints/model-route-item'
import { ModelRouteTargetsSummary } from './ModelRouteTargetsSummary'
import { RouteLimitsSummary } from './RouteCapabilities'

type ModelRouteMobileCardProps = {
  item: ModelRouteListItemView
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
  // The read-only view shows the same route without the management controls.
  readOnly?: boolean
}

type ModelRouteCardMenuItem = typeof ContextMenuItem | typeof DropdownMenuItem

export function ModelRouteMobileCard({
  item,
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
  readOnly = false,
}: ModelRouteMobileCardProps) {
  const { t } = useLocale()
  const triggerRef = useRef<HTMLButtonElement>(null)
  const writeKey = modelRouteActionKey(item.rule_id)
  const pending = pendingActions[writeKey]
  const counts = modelRouteTestCounts(item.test_results)
  const resultKey = testResultKey('mobile', item.rule_id)

  function renderMenuItems(Item: ModelRouteCardMenuItem) {
    const Separator =
      Item === ContextMenuItem ? ContextMenuSeparator : DropdownMenuSeparator
    return (
      <>
        <Item
          disabled={Boolean(pending)}
          onSelect={() => onEdit(item.rule_id, triggerRef.current)}
        >
          <Pencil aria-hidden="true" className="size-4" />
          {t('edit')}
        </Item>
        <Item
          disabled={Boolean(pending)}
          onSelect={() => onPricing(item.model_pattern, triggerRef.current)}
        >
          <Coins aria-hidden="true" className="size-4" />
          {t('bwPrices')}
        </Item>
        <Item
          disabled={item.testing}
          onSelect={() => onProbe(item.rule_id, 'mobile')}
        >
          {item.testing ? (
            <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
          ) : (
            <RefreshCw aria-hidden="true" className="size-4" />
          )}
          {t('test')}
        </Item>
        {counts.total ? (
          <Item
            onSelect={() => onShowDetails(item.rule_id, triggerRef.current)}
          >
            {`${t('modelRouteTestDetails')} ${counts.passed}/${counts.total}`}
          </Item>
        ) : null}
        <Separator />
        <Item
          data-variant="destructive"
          disabled={Boolean(pending)}
          onSelect={() => onDelete(item.rule_id)}
        >
          {pending === 'delete' ? (
            <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
          ) : (
            <Trash2 aria-hidden="true" className="size-4" />
          )}
          {t('delete')}
        </Item>
      </>
    )
  }

  const card = (
    <article
      className="grid min-w-0 gap-3 rounded-xl border bg-card p-3"
      data-model-route-card={item.rule_id}
    >
      <div className="flex min-w-0 items-start gap-2">
        <div className="grid min-w-0 flex-1 gap-1">
          <div
            className="min-w-0 break-words font-semibold"
            aria-label={item.model_pattern}
            title={item.model_pattern}
          >
            {item.model_pattern}
          </div>
          <RouteLimitsSummary
            inherited={item.inherited}
            original={item.original}
          />
          {readOnly ? (
            <span
              className="text-xs text-muted-foreground"
              data-model-route-scope
            >
              {item.scope_label}
            </span>
          ) : null}
        </div>
        <div className="flex shrink-0 items-center gap-1.5">
          {readOnly ? (
            <Badge data-model-route-status={item.enabled ? 'on' : 'off'}>
              {item.enabled ? t('active') : t('disabled')}
            </Badge>
          ) : (
            <>
              <Switch
                aria-label={`${t('status')} ${item.model_pattern}`}
                checked={item.enabled}
                disabled={Boolean(pending)}
                onCheckedChange={(enabled) => onToggle(item.rule_id, enabled)}
              />
              {pending === 'toggle' ? (
                <LoaderCircle
                  aria-label={t('loading')}
                  className="size-4 animate-spin text-muted-foreground"
                />
              ) : null}
              <TestResultPopover
                anchored
                detailLabel={
                  counts.total ? `${counts.passed}/${counts.total}` : undefined
                }
                message={item.test_message}
                onOpenChange={(open) => onResultOpenChange(resultKey, open)}
                onSelect={() => onShowDetails(item.rule_id)}
                open={openResultKey === resultKey}
                severity={item.test_severity}
              >
                <span className="inline-flex size-4 items-center justify-center">
                  {item.testing ? (
                    <LoaderCircle
                      aria-label={t('loading')}
                      className="size-4 animate-spin"
                    />
                  ) : null}
                </span>
              </TestResultPopover>
              <DropdownMenu>
                <DropdownMenuTrigger asChild>
                  <MenuTriggerButton
                    aria-label={`${t('actions')} ${item.model_pattern}`}
                    data-theme="dark"
                    ref={triggerRef}
                  />
                </DropdownMenuTrigger>
                <DropdownMenuPortal>
                  <DropdownMenuContent
                    data-theme="dark"
                    onContextMenu={(event) => event.stopPropagation()}
                  >
                    {renderMenuItems(DropdownMenuItem)}
                  </DropdownMenuContent>
                </DropdownMenuPortal>
              </DropdownMenu>
            </>
          )}
        </div>
      </div>
      <div className="grid min-w-0 gap-1">
        <span className="text-xs font-medium text-muted-foreground">
          {t('endpoint')}
        </span>
        <ModelRouteTargetsSummary
          onToggleTarget={(targetId, enabled) =>
            onToggleTarget(item.rule_id, targetId, enabled)
          }
          pending={Boolean(pending)}
          pendingTargetId={modelRouteTargetToggleOriginTarget(pending)}
          readOnly={readOnly}
          targets={item.targets}
        />
        {item.owner_label ? (
          <span className="text-xs text-muted-foreground">
            {item.owner_label}
          </span>
        ) : null}
      </div>
    </article>
  )

  if (readOnly) return card

  return (
    <ContextMenu>
      <RowContextMenuTrigger>{card}</RowContextMenuTrigger>
      <ContextMenuPortal>
        <ContextMenuContent data-theme="dark">
          {renderMenuItems(ContextMenuItem)}
        </ContextMenuContent>
      </ContextMenuPortal>
    </ContextMenu>
  )
}
