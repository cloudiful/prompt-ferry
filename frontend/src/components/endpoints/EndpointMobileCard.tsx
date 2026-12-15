import { useRef } from 'react'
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
} from '@cloudiful/ui/menu'
import { Badge, Button } from '@cloudiful/ui/controls'
import { QuotaBadges } from '@/components/endpoints/QuotaBadges'
import { ProviderIcon } from '@/components/providers/ProviderIcon'
import { Switch } from '@/components/ui/switch'
import {
  TestResultPopover,
  testResultKey,
  type TestResultSurface,
} from '@/components/shared/TestResultPopover'
import { useLocale } from '@/lib/i18n'
import { isQuotaEligible } from '@/models/endpoints/quota'
import {
  endpointActionKey,
  networkTestKey,
  type EndpointListItemView,
} from '@/models/endpoints'

type EndpointMobileCardProps = {
  item: EndpointListItemView
  onDelete: (endpointId: string) => void
  onEdit: (endpointId: string, trigger?: HTMLButtonElement | null) => void
  onResultOpenChange: (key: string, open: boolean) => void
  onTest: (endpointId: string, surface: TestResultSurface) => void
  onTokenPlanUsage: (
    endpointId: string,
    trigger?: HTMLButtonElement | null,
  ) => void
  onToggle: (endpointId: string, enabled: boolean) => void
  openResultKey: string | null
  pendingActions: Readonly<Record<string, string>>
  // The read-only view shows the same record without the management controls.
  readOnly?: boolean
}

type EndpointCardMenuItem = typeof ContextMenuItem | typeof DropdownMenuItem

export function EndpointMobileCard({
  item,
  onDelete,
  onEdit,
  onResultOpenChange,
  onTest,
  onTokenPlanUsage,
  onToggle,
  openResultKey,
  pendingActions,
  readOnly = false,
}: EndpointMobileCardProps) {
  const { t } = useLocale()
  const triggerRef = useRef<HTMLButtonElement>(null)
  const rowKey = endpointActionKey(item.endpoint_id)
  const probeKey = networkTestKey('endpoint', item.endpoint_id)
  const rowPending = Object.hasOwn(pendingActions, rowKey)
  const rowOrigin = pendingActions[rowKey]
  const probePending = Object.hasOwn(pendingActions, probeKey)
  const resultKey = testResultKey('mobile', item.endpoint_id)

  function renderMenuItems(Item: EndpointCardMenuItem) {
    const Separator =
      Item === ContextMenuItem ? ContextMenuSeparator : DropdownMenuSeparator
    return (
      <>
        <Item
          disabled={rowPending}
          onSelect={() => onEdit(item.endpoint_id, triggerRef.current)}
        >
          <Pencil aria-hidden="true" className="size-4" />
          {t('edit')}
        </Item>
        <Item
          disabled={probePending}
          onSelect={() => onTest(item.endpoint_id, 'mobile')}
        >
          {probePending ? (
            <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
          ) : (
            <RefreshCw aria-hidden="true" className="size-4" />
          )}
          {t('test')}
        </Item>
        {isQuotaEligible(item) ? (
          <Item
            onSelect={() =>
              onTokenPlanUsage(item.endpoint_id, triggerRef.current)
            }
          >
            <Gauge aria-hidden="true" className="size-4" />
            {t('tokenPlanUsage')}
          </Item>
        ) : null}
        <Separator />
        <Item
          data-variant="destructive"
          disabled={rowPending}
          onSelect={() => onDelete(item.endpoint_id)}
        >
          {rowOrigin === 'delete' ? (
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
      data-endpoint-card={item.endpoint_id}
    >
      <div className="flex min-w-0 items-start gap-2">
        <ProviderIcon provider={item.provider} size="md" />
        <div className="min-w-0 flex-1">
          <div
            className="break-words font-semibold"
            data-endpoint-name
            title={item.name}
          >
            {item.name}
          </div>
        </div>
        {readOnly ? null : (
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <MenuTriggerButton
                aria-label={`${t('actions')} ${item.name}`}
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
        )}
      </div>
      <div className="grid min-w-0 gap-2 text-sm">
        {item.owner_label ? (
          <div className="grid gap-0.5">
            <span className="text-xs text-muted-foreground">{t('owner')}</span>
            <span className="break-words" data-endpoint-owner>
              {item.owner_label}
            </span>
          </div>
        ) : null}
        {readOnly ? (
          <div className="grid gap-0.5">
            <span className="text-xs text-muted-foreground">{t('scope')}</span>
            <span className="break-words" data-endpoint-scope>
              {item.scope_label}
            </span>
          </div>
        ) : null}
        <div className="flex items-center gap-2">
          <span className="text-xs text-muted-foreground">{t('status')}</span>
          {readOnly ? (
            <Badge data-endpoint-status={item.enabled ? 'on' : 'off'}>
              {item.enabled ? t('active') : t('disabled')}
            </Badge>
          ) : (
            <>
              <Switch
                aria-label={t('endpointEnabledToggle', { name: item.name })}
                checked={item.enabled}
                disabled={rowPending}
                onCheckedChange={(enabled) =>
                  onToggle(item.endpoint_id, enabled)
                }
              />
              {rowOrigin === 'toggle' ? (
                <LoaderCircle
                  aria-label={t('loading')}
                  className="size-4 animate-spin"
                />
              ) : null}
              <TestResultPopover
                anchored
                message={item.test_message}
                onOpenChange={(open) => onResultOpenChange(resultKey, open)}
                open={openResultKey === resultKey}
                severity={item.test_severity}
              >
                <span className="inline-flex size-4 items-center justify-center">
                  {probePending ? (
                    <LoaderCircle
                      aria-label={t('loading')}
                      className="size-4 animate-spin"
                    />
                  ) : null}
                </span>
              </TestResultPopover>
            </>
          )}
        </div>
        {isQuotaEligible(item) ? (
          <div className="grid min-w-0 gap-1">
            {readOnly ? null : (
              <span className="text-xs text-muted-foreground">
                {t('tokenPlanUsage')}
              </span>
            )}
            {readOnly ? null : (
              <QuotaBadges
                density="card"
                eligible
                endpointId={item.endpoint_id}
              />
            )}
          </div>
        ) : null}
      </div>
      {readOnly && isQuotaEligible(item) ? (
        <div className="grid grid-cols-2 gap-2">
          <Button
            className="text-sm [&_svg]:size-4"
            aria-label={t('tokenPlanUsage')}
            onClick={() => onTokenPlanUsage(item.endpoint_id)}
            type="button"
            variant="outline"
          >
            <Gauge aria-hidden="true" />
            {t('tokenPlanUsage')}
          </Button>
        </div>
      ) : null}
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
