import { useMemo, type ReactNode } from 'react'
import { formatRequestSpend } from './spend'
import { ProviderIcon } from '@/components/providers/ProviderIcon'
import {
  ArrowDown,
  ArrowUp,
  ChartNoAxesColumn,
  Bot,
  Plug,
  ChevronsUpDown,
} from 'lucide-react'
import { useTable } from '@tanstack/react-table'
import { EmptyState, LoadingState, ErrorState } from '@cloudiful/ui/feedback'
import { DataTableView, ListLayout, TablePagination } from '@cloudiful/ui/table'
import type { RequestRecordListRow } from '@/generated/admin-api'
import {
  dataTableFeatures,
  type DataTableColumnDef,
} from '@/components/shared/DataTable'
import { Button as LocalButton } from '@/components/ui/button'
import { Badge, Button } from '@cloudiful/ui/controls'
import { RequestRecordsStateChips } from '@/components/usage/RequestRecordsStateChips'
import { useDisplayTimeZone } from '@/lib/display-timezone'
import { useLocale } from '@/lib/i18n'
import {
  formatUsageCount,
  formatUsageDate,
  formatUsageInstant,
  formatUsageMs,
  formatUsagePercent,
  formatUsageTokenQuantity,
  formatUsageUsd,
} from '@/lib/usage-format'
import {
  createUsageRecordView,
  formatUsageOutputRate,
  usageOutputRate,
  type UsageRecordView,
} from '@/lib/usage-records'
import { cn } from '@/lib/utils'
import {
  USAGE_PAGE_SIZE_OPTIONS,
  USAGE_SORT_FIELDS,
  usageAriaSort,
  type UsageCategory,
  type UsageSortOrder,
} from '@/lib/usage-model'

type RequestRecordsTableProps = {
  category: UsageCategory
  first: number
  isAdmin: boolean
  loading: boolean
  onRetry?: () => void
  onOpenDetail: (record: RequestRecordListRow) => void
  onPage: (first: number, rows: number) => void
  onSort: (field: string) => void
  records: RequestRecordListRow[]
  rows: number
  sortField: string
  sortOrder: UsageSortOrder
  total: number | undefined
}

const COLUMN_WIDTHS: Record<string, string> = {
  duration_ms: 'text-right tabular-nums whitespace-nowrap',
  spend: 'text-right tabular-nums whitespace-nowrap',
  total_tokens: 'text-right tabular-nums',
  mcp_provider_usage: 'text-right tabular-nums',
  model: 'min-w-[14rem]',
  target: 'min-w-[12rem]',
}

const NOWRAP_COLUMNS = new Set(['request_date', 'created_at'])

const COLUMN_SORT_FIELDS: Record<string, string | undefined> = {
  created_at: USAGE_SORT_FIELDS.created_at,
  client_key: USAGE_SORT_FIELDS.client_key,
  duration_ms: USAGE_SORT_FIELDS.duration_ms,
  mcp_operation: USAGE_SORT_FIELDS.mcp_operation,
  model: USAGE_SORT_FIELDS.model,
  request_date: USAGE_SORT_FIELDS.request_date,
  request_state: USAGE_SORT_FIELDS.request_state,
  target: USAGE_SORT_FIELDS.target,
  total_tokens: USAGE_SORT_FIELDS.total_tokens,
  user: USAGE_SORT_FIELDS.user,
}

function SortHeader({
  field,
  label,
  onSort,
  sortField,
  sortOrder,
}: {
  field: string
  label: string
  onSort: (field: string) => void
  sortField: string
  sortOrder: UsageSortOrder
}) {
  const ariaSort = usageAriaSort({ field: sortField, order: sortOrder }, field)
  const active = ariaSort !== undefined && ariaSort !== 'none'
  return (
    <button
      className="inline-flex items-center gap-1 whitespace-nowrap text-left"
      onClick={() => onSort(field)}
      type="button"
    >
      <span>{label}</span>
      {active ? (
        ariaSort === 'ascending' ? (
          <ArrowUp aria-hidden="true" className="size-3" />
        ) : (
          <ArrowDown aria-hidden="true" className="size-3" />
        )
      ) : (
        <ChevronsUpDown
          aria-hidden="true"
          className="size-3 text-muted-foreground"
        />
      )}
    </button>
  )
}

/**
 * The AI/MCP records table.
 *
 * It renders the rows the parent hands over and reports every intent through a
 * callback: sorting, paging and opening a detail. Nothing is re-sorted,
 * re-paged or cached locally, so a late server response is always the visible
 * order. Date and time are formatted at render time from the current display
 * time zone, while the Date sort keeps the accepted UTC-day contract.
 */
export function RequestRecordsTable({
  category,
  first,
  isAdmin,
  loading,
  onRetry,
  onOpenDetail,
  onPage,
  onSort,
  records,
  rows,
  sortField,
  sortOrder,
  total,
}: RequestRecordsTableProps) {
  const { locale, t } = useLocale()
  const timeZone = useDisplayTimeZone()
  const views = useMemo(() => records.map(createUsageRecordView), [records])
  const state = { field: sortField, order: sortOrder }

  const dateCell = (record: UsageRecordView) =>
    formatUsageDate(record.created_at, locale, timeZone.effective)
  const timeCell = (record: UsageRecordView) =>
    formatUsageInstant(record.created_at, locale, timeZone.effective, {
      hour: '2-digit',
      hour12: false,
      minute: '2-digit',
      second: '2-digit',
    })

  const columns = useMemo<Array<DataTableColumnDef<UsageRecordView>>>(() => {
    const sortable = (id: string, label: string): ReactNode => {
      const field = COLUMN_SORT_FIELDS[id]
      if (!field) return label
      return (
        <SortHeader
          field={field}
          label={label}
          onSort={onSort}
          sortField={sortField}
          sortOrder={sortOrder}
        />
      )
    }

    const identityColumns: Array<DataTableColumnDef<UsageRecordView>> = [
      {
        id: 'details',
        header: '',
        cell: ({ row }) => (
          <Button
            className="shrink-0 p-0 size-6 min-h-6 min-w-6 [&_svg]:size-4"
            aria-label={t('viewDetails')}
            onClick={() => onOpenDetail(row.original)}
            type="button"
            variant="ghost"
          >
            <ChartNoAxesColumn aria-hidden="true" />
          </Button>
        ),
      },
      {
        id: 'request_date',
        header: () => sortable('request_date', t('date')),
        cell: ({ row }) => dateCell(row.original),
      },
      {
        id: 'created_at',
        header: () => sortable('created_at', t('time')),
        cell: ({ row }) => timeCell(row.original),
      },
      ...(isAdmin
        ? [
            {
              id: 'user',
              header: () => sortable('user', t('user')),
              cell: ({ row }: { row: { original: UsageRecordView } }) =>
                row.original.user_key,
            } satisfies DataTableColumnDef<UsageRecordView>,
          ]
        : []),
      {
        id: 'client_key',
        header: () => sortable('client_key', t('clientKey')),
        cell: ({ row }) => row.original.client_key_label || '-',
      },
    ]

    const tailColumns: Array<DataTableColumnDef<UsageRecordView>> = [
      {
        id: 'request_state',
        header: () => sortable('request_state', t('status')),
        cell: ({ row }) => <RequestRecordsStateChips record={row.original} />,
      },
      {
        id: 'duration_ms',
        header: () => sortable('duration_ms', t('totalLatency')),
        cell: ({ row }) => formatUsageMs(row.original.duration_ms),
      },
      {
        id: 'error',
        header: t('error'),
        cell: ({ row }) => (
          <ErrorCell onOpenDetail={onOpenDetail} record={row.original} />
        ),
      },
    ]

    const aiColumns: Array<DataTableColumnDef<UsageRecordView>> = [
      ...identityColumns,
      {
        id: 'model',
        header: () => sortable('model', t('model')),
        cell: ({ row }) => <ModelCell record={row.original} />,
      },
      {
        id: 'target',
        header: () => sortable('target', t('upstream')),
        cell: ({ row }) => <UpstreamCell record={row.original} />,
      },
      ...tailColumns.slice(0, 1),
      {
        id: 'redaction',
        header: t('redaction'),
        cell: ({ row }) =>
          row.original.redaction.applied ? (
            <span className="inline-flex items-center gap-1">
              <Badge>{t('redactionHit')}</Badge>
              <Badge>{String(row.original.redaction.replacements_count)}</Badge>
            </span>
          ) : (
            '-'
          ),
      },
      ...tailColumns.slice(1, 2),
      {
        id: 'total_tokens',
        header: () => sortable('total_tokens', t('tokenCacheSummary')),
        cell: ({ row }) => (
          <span className="whitespace-nowrap">
            {`${formatUsageTokenQuantity(row.original.total_tokens, locale)} · ${formatUsagePercent(row.original.cache_rate)}`}
          </span>
        ),
      },
      {
        id: 'spend',
        header: t('spend'),
        cell: ({ row }) => (
          <span className="whitespace-nowrap tabular-nums">
            {formatRequestSpend(row.original.spend_rmb)}
          </span>
        ),
      },
      {
        id: 'throughput',
        header: `${t('e2eOutputRate')} token/s`,
        cell: ({ row }) => <RateCell record={row.original} />,
      },
      ...tailColumns.slice(2),
    ]

    const mcpColumns: Array<DataTableColumnDef<UsageRecordView>> = [
      ...identityColumns,
      {
        id: 'target',
        header: () => sortable('target', t('mcpServer')),
        cell: ({ row }) => (
          <span className="font-semibold">
            {row.original.mcp_server_name || row.original.upstream_label}
          </span>
        ),
      },
      {
        id: 'mcp_operation',
        header: () => sortable('mcp_operation', t('mcpOperation')),
        cell: ({ row }) => (
          <span className="font-mono">
            {row.original.mcp_operation_name || '-'}
          </span>
        ),
      },
      {
        id: 'mcp_provider_usage',
        header: t('mcpProviderUsage'),
        cell: ({ row }) => {
          const record = row.original
          const parts: string[] = []
          if (record.mcp_provider_usage_count != null) {
            parts.push(
              formatUsageCount(record.mcp_provider_usage_count, locale),
            )
          }
          const cost = formatUsageUsd(record.mcp_provider_cost_usd)
          if (cost !== '-') parts.push(cost)
          return (
            <span className="whitespace-nowrap tabular-nums">
              {parts.length > 0 ? parts.join(' · ') : '-'}
            </span>
          )
        },
      },
      ...tailColumns,
    ]

    if (category !== 'all') return category === 'ai' ? aiColumns : mcpColumns

    return [
      identityColumns[0],
      {
        id: 'type',
        header: t('historyType'),
        cell: ({ row }) => (
          <span className="inline-flex items-center gap-1.5 whitespace-nowrap font-medium">
            {row.original.request_category === 'ai' ? (
              <Bot aria-hidden className="size-4" />
            ) : (
              <Plug aria-hidden className="size-4" />
            )}
            {row.original.request_category.toUpperCase()}
          </span>
        ),
      },
      {
        id: 'target',
        header: () => sortable('target', t('historyTarget')),
        cell: ({ row }) => {
          const record = row.original
          const ai = record.request_category === 'ai'
          return (
            <div className="max-w-72 break-words">
              <div className="flex items-center gap-1.5 font-medium">
                {record.server_provider_kind && (
                  <ProviderIcon provider={record.server_provider_kind} />
                )}
                <span className="min-w-0">
                  {ai
                    ? record.requested_model || record.model || record.path
                    : record.mcp_server_name || record.path}
                </span>
              </div>
              <div className="text-xs text-muted-foreground">
                {ai
                  ? record.endpoint_name
                  : record.mcp_operation_name || record.mcp_protocol_method}
              </div>
            </div>
          )
        },
      },
      tailColumns[0],
      {
        id: 'created_at',
        header: () => sortable('created_at', t('time')),
        cell: ({ row }) => (
          <div className="tabular-nums">
            {timeCell(row.original)}
            <div className="text-xs text-muted-foreground">
              {dateCell(row.original)}
            </div>
          </div>
        ),
      },
      tailColumns[1],
      {
        id: 'spend',
        header: t('spend'),
        cell: ({ row }) =>
          row.original.request_category === 'ai'
            ? formatRequestSpend(row.original.spend_rmb)
            : formatUsageUsd(row.original.mcp_provider_cost_usd),
      },
      ...identityColumns.slice(3),
      tailColumns[2],
    ]
  }, [
    category,
    isAdmin,
    locale,
    onOpenDetail,
    onSort,
    sortField,
    sortOrder,
    t,
    timeZone.effective,
  ])

  const emptyLabel =
    category === 'mcp' ? t('noMcpCallRecords') : t('noRequestRecords')
  const emptyMessage = onRetry ? (
    <ErrorState
      density="compact"
      action={
        <Button type="button" variant="outline" onClick={onRetry}>
          {t('retry')}
        </Button>
      }
    >
      {t('error')}
    </ErrorState>
  ) : (
    <EmptyState density="compact">{emptyLabel}</EmptyState>
  )
  const currentPage = Math.floor(first / rows) + 1

  const table = useTable({
    features: dataTableFeatures,
    columns,
    data: views,
    getRowId: (record) => String(record.record_id),
  })

  const labels = {
    previous: t('paginationPrevious'),
    next: t('paginationNext'),
    pageSize: t('paginationPageSize'),
    page: (page: number) => t('paginationPage', { page }),
    goToPage: (page: number) =>
      t(page === currentPage ? 'paginationPageCurrent' : 'paginationPage', {
        page,
      }),
  }

  return (
    <ListLayout
      pagination={
        <TablePagination
          hideSinglePageNavigation
          hideWhenEmpty
          total={total}
          className="border-t px-3"
          label={t('paginationPageCurrent', { page: currentPage })}
          labels={labels}
          onPageChange={(index) => onPage(index * rows, rows)}
          onPageSizeChange={(size) => onPage(0, size)}
          pageCount={Math.ceil((total ?? 0) / rows)}
          pageIndex={Math.floor(first / rows)}
          pageSize={rows}
          pageSizeOptions={USAGE_PAGE_SIZE_OPTIONS}
        />
      }
    >
      <DataTableView
        fill
        loadingContent={
          <LoadingState density="compact">{t('loading')}</LoadingState>
        }
        busy={loading}
        cellProps={(cell) => ({
          className: `${NOWRAP_COLUMNS.has(cell.column.id) ? 'whitespace-nowrap' : 'whitespace-normal'} ${COLUMN_WIDTHS[cell.column.id] ?? ''}`,
          'data-usage-cell': cell.column.id,
        })}
        emptyContent={emptyMessage}
        headerProps={(header) => {
          const id = header.column.id
          const field = COLUMN_SORT_FIELDS[id]
          return {
            className: `whitespace-nowrap ${COLUMN_WIDTHS[id] ?? ''}`,
            'data-usage-column': id,
            ...(field ? { 'aria-sort': usageAriaSort(state, field) } : {}),
          }
        }}
        label={t('requestRecords')}
        rowProps={(row) => ({
          'data-usage-record-row': row.original.record_id,
        })}
        table={table}
        tableProps={{
          className:
            category === 'all'
              ? 'min-w-[60rem]'
              : category === 'ai'
                ? 'min-w-[76rem]'
                : 'min-w-[72rem]',
        }}
      />
    </ListLayout>
  )
}

const RATE_TONES = {
  slow: 'border-red-200 bg-red-100 text-red-800 dark:border-red-800 dark:bg-red-950/60 dark:text-red-200',
  medium: 'border-border bg-muted text-muted-foreground',
  fast: 'border-emerald-200 bg-emerald-100 text-emerald-800 dark:border-emerald-800 dark:bg-emerald-950/60 dark:text-emerald-200',
} as const

function ModelCell({ record }: { record: UsageRecordView }) {
  const requested = record.requested_model || record.model || '-'
  const upstream = (record.upstream_model || '').trim()
  const showsUpstream = upstream !== '' && upstream !== requested
  return (
    <span className="font-semibold" title={record.model_display}>
      {requested}
      {showsUpstream ? (
        <span className="font-normal text-muted-foreground">
          {` (${upstream})`}
        </span>
      ) : null}
    </span>
  )
}

function RateCell({ record }: { record: UsageRecordView }) {
  const { t } = useLocale()
  const rate = usageOutputRate(record)
  if (rate === null) return <span>-</span>
  const text = formatUsageOutputRate(record)
  const band = rate < 20 ? 'slow' : rate < 50 ? 'medium' : 'fast'
  return (
    <span
      className={cn(
        'inline-flex items-center rounded-full border px-2 py-0.5 text-xs font-medium tabular-nums',
        RATE_TONES[band],
      )}
      data-usage-rate-band={band}
      title={`${t('e2eOutputRate')} ${text} token/s`}
    >
      {text}
    </span>
  )
}

function UpstreamCell({ record }: { record: UsageRecordView }) {
  const { t } = useLocale()
  return (
    <span className="inline-flex items-center gap-1 whitespace-nowrap">
      <span className="font-semibold">{record.upstream_label}</span>
      <Badge className="border-border/70 font-normal text-muted-foreground">
        {t('session')} {record.session_short_id}
      </Badge>
      {record.conversation_seq ? (
        <Badge className="border-border/70 font-normal text-muted-foreground">
          #{record.conversation_seq}
        </Badge>
      ) : null}
      {record.is_first_turn ? <Badge>{t('firstTurn')}</Badge> : null}
    </span>
  )
}

function ErrorCell({
  onOpenDetail,
  record,
}: {
  onOpenDetail: (record: RequestRecordListRow) => void
  record: UsageRecordView
}) {
  const { t } = useLocale()
  if (!record.error_message) return <span>-</span>
  const label = record.error_code
    ? `${record.error_code}: ${record.error_message}`
    : record.error_message
  const neutral =
    record.request_category === 'ai' && record.request_state === 'aborted'
  return (
    <LocalButton
      aria-label={label}
      className={
        neutral
          ? 'max-w-56 justify-start truncate text-muted-foreground'
          : 'max-w-56 justify-start truncate text-destructive'
      }
      onClick={() => onOpenDetail(record)}
      size="sm"
      type="button"
      variant="link"
    >
      {label}
    </LocalButton>
  )
}
