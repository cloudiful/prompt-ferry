import { useEffect, useState } from 'react'
import { Button } from '@cloudiful/ui/controls'
import { TablePagination as SharedTablePagination } from '@cloudiful/ui/table'
import { useLocale } from '@/lib/i18n'
import { readStorage, writeStorage } from '@/storage'
import {
  normalizePageSize,
  pageChange,
  pageSizeStorageKey,
  STANDARD_PAGE_SIZE_OPTIONS,
  type TablePageChange,
} from '@/models/pagination'

export function useStoredPageSize(
  scope: string,
  fallback = 10,
  allowed: readonly number[] = STANDARD_PAGE_SIZE_OPTIONS,
): [number, (value: number) => void] {
  const storageKey = pageSizeStorageKey(scope)
  const [rows, setRows] = useState(() =>
    normalizePageSize(readStorage(storageKey), fallback, allowed),
  )

  useEffect(() => {
    writeStorage(storageKey, String(rows))
  }, [rows, storageKey])

  function setNormalizedRows(value: number): void {
    setRows(normalizePageSize(value, fallback, allowed))
  }

  return [rows, setNormalizedRows]
}

type TablePaginationProps = {
  first: number
  rows: number
  total: number
  pageSizeOptions: readonly number[]
  onChange: (change: TablePageChange) => void
}

export function TablePagination({
  first,
  rows,
  total,
  pageSizeOptions,
  onChange,
}: TablePaginationProps) {
  const { t } = useLocale()
  const currentPage = Math.floor(first / rows) + 1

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
    <SharedTablePagination
      className="px-3"
      hideSinglePageNavigation
      summary={
        first > 0 && total <= rows ? (
          <Button
            type="button"
            variant="ghost"
            onClick={() => onChange(pageChange(1, rows))}
          >
            {t('paginationPage', { page: 1 })}
          </Button>
        ) : undefined
      }
      label={t('paginationPageCurrent', { page: currentPage })}
      labels={labels}
      onPageChange={(index) => onChange(pageChange(index + 1, rows))}
      onPageSizeChange={(size) => onChange(pageChange(1, size))}
      pageCount={Math.ceil(total / rows)}
      pageIndex={Math.floor(first / rows)}
      pageSize={rows}
      pageSizeOptions={pageSizeOptions}
    />
  )
}
