import { CopyButton } from '@cloudiful/ui/feedback'
import { Dialog, DialogContent, DialogTitle } from '@/components/ui/dialog'
import { copyText } from '@/lib/clipboard'
import { useLocale } from '@/lib/i18n'
import { formatUsageCount, formatUsageUsd } from '@/lib/usage-format'
import {
  parseUsageResponsePayload,
  usageJsonText,
  type UsageDetailView,
} from '@/lib/usage-detail-model'
import { UsageErrorSection } from './detail/UsageErrorSection'
import { UsageJsonSyntax } from './detail/UsageJsonSyntax'

type McpUsageDetailDialogProps = {
  detail: UsageDetailView | null
  detailLoading: boolean
  onOpenChange: (open: boolean) => void
  open: boolean
}

/**
 * The MCP request/response payload detail.
 *
 * The response text is parsed only when it looks like an object or array, and
 * a failed parse keeps the raw text. Both payloads render through the safe
 * element-based JSON view; there is no transcript, context or session block.
 */
export function McpUsageDetailDialog({
  detail,
  detailLoading,
  onOpenChange,
  open,
}: McpUsageDetailDialogProps) {
  const { locale, t } = useLocale()
  const responseValue = parseUsageResponsePayload(
    detail?.response_prompt ?? null,
  )
  const resetKey = `${open ? 'open' : 'closed'}:${detail?.record_id ?? ''}`
  const payloads = [
    { title: t('mcpRequestPayload'), value: detail?.request_raw_json },
    {
      title: t('mcpResponsePayload'),
      value: responseValue,
      loading: detailLoading,
    },
  ]

  return (
    <Dialog onOpenChange={onOpenChange} open={open}>
      <DialogContent
        aria-describedby={undefined}
        className="max-h-[80vh] grid-cols-1 overflow-y-auto sm:max-w-5xl"
      >
        <DialogTitle>{t('requestDetails')}</DialogTitle>
        {detail ? (
          <div className="grid grid-cols-1 gap-3 text-xs">
            <UsageErrorSection detail={detail} resetKey={resetKey} />
            <section
              className="grid grid-cols-1 gap-2 rounded border p-3 sm:grid-cols-2"
              data-mcp-provider-usage
            >
              <h2 className="text-sm font-semibold sm:col-span-2">
                {t('mcpProviderUsage')}
              </h2>
              <div className="grid gap-1">
                <span className="text-muted-foreground">
                  {t('mcpProviderUsageCount')}
                </span>
                <strong className="tabular-nums">
                  {detail.mcp_provider_usage_count != null
                    ? `${formatUsageCount(detail.mcp_provider_usage_count, locale)} ${t('mcpProviderUsageRequests')}`
                    : '-'}
                </strong>
              </div>
              <div className="grid gap-1">
                <span className="text-muted-foreground">
                  {t('mcpProviderUsageCost')}
                </span>
                <strong className="tabular-nums">
                  {formatUsageUsd(detail.mcp_provider_cost_usd)}
                </strong>
              </div>
            </section>
            <div className="grid grid-cols-1 gap-3 lg:grid-cols-2">
              {payloads.map(({ title, value, loading }) => (
                <section
                  key={`${resetKey}:${title}`}
                  className="grid grid-cols-1 content-start gap-2 rounded border p-3"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <h2 className="text-sm font-semibold">{title}</h2>
                    {value != null && (
                      <CopyButton
                        onCopy={() => copyText(usageJsonText(value))}
                        labels={{
                          idle: t('copy'),
                          copied: t('copyDone'),
                          failed: t('copyFailed'),
                        }}
                      />
                    )}
                  </div>
                  {value != null ? (
                    <UsageJsonSyntax value={value} />
                  ) : (
                    <div className="text-xs text-muted-foreground">
                      {loading ? t('loading') : t('contentLoggingOff')}
                    </div>
                  )}
                </section>
              ))}
            </div>
          </div>
        ) : (
          detailLoading && (
            <div className="py-6 text-xs text-muted-foreground">
              {t('loading')}
            </div>
          )
        )}
      </DialogContent>
    </Dialog>
  )
}
