import type { HTMLAttributes, ReactNode } from 'react'
import {
  tableFeatures,
  useTable,
  type ColumnDef,
  type RowData,
} from '@tanstack/react-table'
import { DataTableView, type DataTableRowWrapper } from '@cloudiful/ui/table'
import { useLocale } from '@/lib/i18n'
import { useThemeMode } from '@/lib/theme'

export const dataTableFeatures = tableFeatures({})

export type DataTableColumnDef<TData extends RowData> = ColumnDef<
  typeof dataTableFeatures,
  TData
>

export type DataTableProps<TData extends RowData> = {
  columns: Array<DataTableColumnDef<TData>>
  data: Array<TData>
  getRowId?: (row: TData, index: number) => string
  label: string
  loading?: boolean
  busy?: boolean
  emptyLabel?: string
  className?: string
  /**
   * The attributes of one row, for the markers a domain reads back from the
   * rendered list.
   */
  rowAttributes?: (row: TData) => Record<string, string | number | undefined>
  /**
   * The native props of one row, for the interactions a domain owns.
   */
  getRowProps?: (row: TData) => HTMLAttributes<HTMLTableRowElement>
  headerAttributes?: (column: {
    id: string
  }) => Record<string, string | number | undefined>
  cellAttributes?: (cell: {
    id: string
    column: { id: string }
    row: { original: TData }
  }) => Record<string, string | number | undefined>
  tableAttributes?: HTMLAttributes<HTMLTableElement> & {
    [key: `data-${string}`]: string | number | boolean | undefined
  }
  /**
   * The card of one row on a narrow screen. The list keeps one row model:
   * the card and the table row render the same record.
   */
  renderCard?: (row: TData) => ReactNode
  wrapRow?: (
    row: TData,
    rowElement: Parameters<
      DataTableRowWrapper<typeof dataTableFeatures, TData>
    >[1],
  ) => ReturnType<DataTableRowWrapper<typeof dataTableFeatures, TData>>
}

/**
 * The shared renderer of a business list.
 *
 * The table owns the row model and the column model only. Pagination,
 * sorting, filtering and every row action stay with the domain that owns the
 * resource, so the same renderer serves a server-paginated list and a list
 * that is filtered in the browser.
 */
export function DataTable<TData extends RowData>({
  columns,
  data,
  getRowId,
  label,
  loading = false,
  busy = false,
  emptyLabel,
  className,
  rowAttributes,
  getRowProps,
  headerAttributes,
  cellAttributes,
  tableAttributes,
  renderCard,
  wrapRow,
}: DataTableProps<TData>) {
  const { t } = useLocale()
  const { mode } = useThemeMode()
  const table = useTable({
    features: dataTableFeatures,
    columns,
    data,
    getRowId,
  })
  const rows = table.getRowModel().rows
  const emptyMessage = loading ? t('loading') : (emptyLabel ?? t('noData'))

  const tableElement = (
    <DataTableView
      busy={busy}
      cellProps={(cell) =>
        cellAttributes?.({
          id: cell.id,
          column: cell.column,
          row: cell.row,
        }) ?? {}
      }
      emptyContent={emptyMessage}
      headerProps={(header) => headerAttributes?.(header.column) ?? {}}
      label={label}
      rowProps={(row) => ({
        ...rowAttributes?.(row.original),
        ...getRowProps?.(row.original),
      })}
      table={table}
      tableProps={{ className, ...tableAttributes }}
      theme={mode}
      wrapRow={
        wrapRow
          ? (row, rowElement) => wrapRow(row.original, rowElement)
          : undefined
      }
    />
  )

  if (!renderCard) return tableElement

  return (
    <>
      <div className="grid gap-3 md:hidden">
        {rows.length === 0 ? (
          <div
            className="rounded-xl border bg-card px-4 py-6 text-sm text-muted-foreground"
            role={loading ? 'status' : undefined}
          >
            {emptyMessage}
          </div>
        ) : (
          rows.map((row) => <div key={row.id}>{renderCard(row.original)}</div>)
        )}
      </div>
      <div className="hidden min-w-0 md:block">{tableElement}</div>
    </>
  )
}
