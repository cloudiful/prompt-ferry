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
  catalog: McpCatalogResponse
  error: boolean
  isAdmin: boolean
  loading: boolean
  onCloseAutoFocus?: ComponentProps<typeof DialogContent>['onCloseAutoFocus']
  onOpenChange: (open: boolean) => void
  onRetry: () => void
  open: boolean
  server: McpServer | null
}

export function McpToolsDialog({
  catalog,
  error,
  isAdmin,
  loading,
  onCloseAutoFocus,
  onOpenChange,
  onRetry,
  open,
  server,
}: McpToolsDialogProps) {
  const { t } = useLocale()
  const tools = catalog.tools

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
          aria-busy={loading}
          className="grid min-h-0 min-w-0 gap-3 overflow-y-auto pr-1"
        >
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
