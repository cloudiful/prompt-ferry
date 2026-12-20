import type { ComponentProps } from 'react'
import { Alert, EmptyState } from '@cloudiful/ui/feedback'
import { Badge, Button } from '@cloudiful/ui/controls'
import { LoaderCircle, RefreshCw } from 'lucide-react'
import type { McpCatalogResponse, McpServer } from '@/generated/admin-api'
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { isMcpToolAllowed } from '@/lib/mcp'
import { useLocale } from '@/lib/i18n'

type McpToolsDialogProps = {
  canRefresh?: boolean
  catalog: McpCatalogResponse
  error: boolean
  isAdmin: boolean
  loading: boolean
  onCloseAutoFocus?: ComponentProps<typeof DialogContent>['onCloseAutoFocus']
  onOpenChange: (open: boolean) => void
  onRefreshCatalog?: () => void
  onRetry: () => void
  open: boolean
  refreshing?: boolean
  server: McpServer | null
}

export function McpToolsDialog({
  canRefresh = false,
  catalog,
  error,
  isAdmin,
  loading,
  onCloseAutoFocus,
  onOpenChange,
  onRefreshCatalog,
  onRetry,
  open,
  refreshing = false,
  server,
}: McpToolsDialogProps) {
  const { t, locale } = useLocale()
  const tools = catalog.tools
  const status = catalog.catalog_status
  const statusKey =
    status.status === 'ready'
      ? 'mcpCatalogReady'
      : status.status === 'recovering'
        ? 'mcpCatalogRecovering'
        : status.status === 'failed'
          ? 'mcpCatalogFailed'
          : status.status === 'disabled'
            ? 'mcpCatalogDisabled'
            : 'mcpCatalogUnknown'

  return (
    <Dialog onOpenChange={onOpenChange} open={open && server !== null}>
      <DialogContent
        className="max-h-[min(88dvh,44rem)] overflow-hidden sm:max-w-[min(calc(100vw_-_2rem),40rem)]"
        onCloseAutoFocus={onCloseAutoFocus}
      >
        <DialogHeader className="min-w-0 pr-6">
          <DialogTitle className="break-words text-base">
            {t('mcpCatalogTitle')} · {server?.name}
          </DialogTitle>
        </DialogHeader>
        <div
          aria-busy={loading || refreshing}
          className="grid min-h-0 min-w-0 gap-3 overflow-y-auto pr-1"
        >
          <div className="flex min-w-0 flex-wrap items-center justify-between gap-2">
            <span className="flex min-w-0 flex-wrap items-center gap-1.5 text-sm">
              <Badge
                className={
                  status.status === 'failed' ? 'text-destructive' : undefined
                }
                tone={status.status === 'ready' ? 'success' : 'neutral'}
              >
                {t(statusKey)}
              </Badge>
              {status.fetched_at && (
                <span className="text-muted-foreground">
                  {status.tool_count === 1
                    ? t('mcpCatalogToolCountOne')
                    : t('mcpCatalogToolCount', { count: status.tool_count })}
                </span>
              )}
            </span>
            {canRefresh && onRefreshCatalog ? (
              <Button
                className="text-sm"
                disabled={loading || refreshing}
                onClick={onRefreshCatalog}
                type="button"
                variant="outline"
              >
                {refreshing ? (
                  <LoaderCircle aria-hidden="true" className="animate-spin" />
                ) : (
                  <RefreshCw aria-hidden="true" />
                )}
                {t('refreshCatalog')}
              </Button>
            ) : null}
          </div>
          {status.status === 'failed' && !error ? (
            <Alert role="alert" tone="danger">
              {t('mcpCatalogFailed')}
              {status.last_failure ? `：${status.last_failure}` : ''}
            </Alert>
          ) : null}
          <details className="grid gap-1 text-sm">
            <summary className="cursor-pointer font-medium">
              {t('mcpCatalogDiagnostics')}
            </summary>
            <dl className="grid gap-1 whitespace-normal [overflow-wrap:anywhere]">
              <dt className="font-medium">{t('mcpCatalogStatus')}</dt>
              <dd>
                {t('mcpCatalogCounts', {
                  tools: status.tool_count,
                  resources: status.resource_count,
                  prompts: status.prompt_count,
                })}
              </dd>
              <dt className="mt-1 font-medium">{t('mcpCatalogFreshness')}</dt>
              <dd dir="ltr">{status.freshness}</dd>
              <dt className="mt-1 font-medium">{t('mcpCatalogFetchedAt')}</dt>
              <dd>
                {status.fetched_at
                  ? new Date(status.fetched_at).toLocaleString(locale)
                  : '—'}
              </dd>
              {status.backoff_active && (
                <>
                  <dt className="mt-1 font-medium">
                    {t('mcpCatalogBackoffLabel')}
                  </dt>
                  <dd>{t('mcpCatalogBackoff')}</dd>
                </>
              )}
              {status.last_failure && (
                <>
                  <dt className="mt-1 font-medium">
                    {t('mcpCatalogLastFailure')}
                  </dt>
                  <dd className="break-words">{status.last_failure}</dd>
                </>
              )}
            </dl>
          </details>
          {error ? (
            <Alert
              className="flex flex-wrap items-center justify-between gap-2"
              role="alert"
              tone="danger"
            >
              <span>{t('mcpCatalogError')}</span>
              <Button
                className="text-sm"
                disabled={loading}
                onClick={onRetry}
                type="button"
                variant="outline"
              >
                {loading ? (
                  <LoaderCircle aria-hidden="true" className="animate-spin" />
                ) : (
                  <RefreshCw aria-hidden="true" />
                )}
                {t('retry')}
              </Button>
            </Alert>
          ) : loading && tools.length === 0 ? (
            <div
              className="flex items-center gap-2 text-sm text-muted-foreground"
              role="status"
            >
              <LoaderCircle
                aria-hidden="true"
                className="size-4 animate-spin"
              />
              {t('loadingTools')}
            </div>
          ) : tools.length === 0 ? (
            <EmptyState density="compact">{t('mcpNoTools')}</EmptyState>
          ) : (
            <ul className="grid min-w-0 gap-2">
              {tools.map((tool) => {
                const allowed =
                  !isAdmin ||
                  server === null ||
                  isMcpToolAllowed(server, tool.name)
                return (
                  <li
                    className="flex min-w-0 items-start justify-between gap-2 rounded-md border bg-card px-3 py-2"
                    key={tool.name}
                  >
                    <div className="grid min-w-0 flex-1 gap-0.5">
                      <span className="break-words font-mono text-sm font-medium">
                        {tool.name}
                      </span>
                      {isAdmin ? (
                        <>
                          {tool.title ? (
                            <span className="break-words text-xs font-medium">
                              {tool.title}
                            </span>
                          ) : null}
                          {tool.description ? (
                            <p className="line-clamp-2 break-words text-xs text-muted-foreground">
                              {tool.description}
                            </p>
                          ) : null}
                        </>
                      ) : tool.aggregate_names.length > 0 ? (
                        <span className="break-words font-mono text-xs text-muted-foreground">
                          → {tool.aggregate_names.join(', ')}
                        </span>
                      ) : null}
                    </div>
                    {isAdmin ? (
                      <Badge
                        className={
                          allowed
                            ? 'shrink-0'
                            : 'shrink-0 text-muted-foreground'
                        }
                        tone={allowed ? 'success' : 'neutral'}
                      >
                        {allowed ? t('mcpToolAllowed') : t('disabled')}
                      </Badge>
                    ) : null}
                  </li>
                )
              })}
            </ul>
          )}
        </div>
      </DialogContent>
    </Dialog>
  )
}
