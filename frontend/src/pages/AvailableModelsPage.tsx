import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { RefreshCw } from 'lucide-react'
import { Badge, Button } from '@cloudiful/ui/controls'
import { HeaderActions } from '@/components/layout/HeaderActions'
import {
  DataTable,
  type DataTableColumnDef,
} from '@/components/shared/DataTable'
import {
  TablePagination,
  useStoredPageSize,
} from '@/components/shared/TablePagination'
import {
  STANDARD_PAGE_SIZE_OPTIONS,
  type TablePageChange,
} from '@/models/pagination'
import { useLocale } from '@/lib/i18n'
import { useNotifier } from '@/lib/notifier'
import { useSessionStore } from '@/lib/session'
import { meListModelsOptions } from '@/generated/admin-api/@tanstack/react-query.gen'
import type {
  AvailableModel,
  AvailableModelsResponse,
} from '@/generated/admin-api'
import { CatalogPrice as Price } from '@/components/models/CatalogPrice'
import { AvailableModelGroupEditor } from './AvailableModelGroupEditor'

function PublicModel({ model }: { model: AvailableModel }) {
  return (
    <div className="break-all whitespace-normal font-medium">
      {model.id}
      {model.name !== model.id && (
        <div className="text-muted-foreground">{model.name}</div>
      )}
    </div>
  )
}

function Upstream({ model, name }: { model: AvailableModel; name: string }) {
  const { t } = useLocale()
  return name === model.id ? (
    <span className="text-muted-foreground">{t('catalogSameModel')}</span>
  ) : (
    <span className="break-all whitespace-normal">{name}</span>
  )
}

function Tuning({ model, name }: { model: AvailableModel; name: string }) {
  const { t } = useLocale()
  const targets = model.tuning?.filter(
    (target) => target.upstream_model === name,
  )
  if (
    !targets?.some(
      (target) =>
        target.thinking_effort_override ||
        target.embedding_dimensions_override != null,
    )
  ) {
    return <span className="text-muted-foreground">—</span>
  }
  return (
    <div className="grid gap-1 whitespace-normal">
      {targets.map((target, index) => {
        const effort = target.thinking_effort_override
        const dimensions = target.embedding_dimensions_override
        return (
          <div key={index} className="flex flex-wrap items-center gap-1">
            {index > 0 && (
              <span className="text-xs text-muted-foreground">
                {t('catalogOr')}
              </span>
            )}
            {effort && (
              <Badge tone="info">
                {t('catalogEffort')}: {effort}
              </Badge>
            )}
            {dimensions != null && (
              <Badge tone="info">
                {t('catalogDimensions')}: {dimensions}
              </Badge>
            )}
            {!effort && dimensions == null && (
              <Badge>{t('catalogInherit')}</Badge>
            )}
          </div>
        )
      })}
    </div>
  )
}

export function AvailableModelsPage() {
  const { t } = useLocale()
  const { notifyApiError } = useNotifier()
  const me = useSessionStore((state) => state.me)
  const [editing, setEditing] = useState(false)
  const [first, setFirst] = useState(0)
  const [rows, setRows] = useStoredPageSize('available-models')
  const notifiedErrors = useRef(new WeakSet<object>())

  const query = useQuery({
    ...meListModelsOptions({ query: { first, rows } }),
    enabled: me !== null,
  })

  const reportApiError = useCallback(
    (cause: unknown) => {
      if (cause && typeof cause === 'object') {
        if (notifiedErrors.current.has(cause)) return
        notifiedErrors.current.add(cause)
      }
      notifyApiError(cause)
    },
    [notifyApiError],
  )

  useEffect(() => {
    if (query.error) reportApiError(query.error)
  }, [query.error, reportApiError])

  useEffect(() => {
    const page = query.data
    if (!page || page.rows <= 0) return
    if (page.models.length === 0 && page.first >= page.total) {
      const correctedFirst =
        page.total > 0
          ? Math.floor((page.total - 1) / page.rows) * page.rows
          : 0
      if (correctedFirst !== first) setFirst(correctedFirst)
      return
    }
    if (page.first !== first) setFirst(page.first)
    if (page.rows !== rows) setRows(page.rows)
  }, [first, query.data, rows, setRows])

  function changePage(change: TablePageChange): void {
    setFirst(change.first)
    setRows(change.rows)
  }

  function refresh(): Promise<unknown> {
    return query.refetch()
  }

  const models = query.data?.models ?? []
  const headings = new Map<AvailableModel, string>()
  models.forEach((model, index) => {
    const group = model.display_group || null
    if (index === 0 || group !== (models[index - 1].display_group || null)) {
      headings.set(model, group ?? t('catalogUngrouped'))
    }
  })

  const columns = useMemo<
    Array<DataTableColumnDef<AvailableModelsResponse['models'][number]>>
  >(
    () => [
      {
        id: 'id',
        header: t('bwPublic'),
        cell: ({ row }) => <PublicModel model={row.original} />,
      },
      {
        id: 'routes',
        header: t('bwCandidates'),
        cell: ({ row: { original: model } }) => (
          <Upstream model={model} name={model.upstream_models[0]} />
        ),
      },
      {
        id: 'tuning',
        header: t('catalogTuning'),
        cell: ({ row: { original: model } }) => (
          <Tuning model={model} name={model.upstream_models[0]} />
        ),
      },
      {
        id: 'price',
        header: t('bwPrice'),
        cell: ({ row }) => <Price model={row.original} />,
      },
    ],
    [t],
  )

  const pagination = {
    first: query.data?.first ?? first,
    rows: query.data?.rows ?? rows,
    total: query.data?.total ?? 0,
    onChange: changePage,
  }

  if (me?.is_admin && editing) {
    return (
      <section
        data-foundation-route-id="R-AVAILABLE-MODELS"
        className="min-w-0"
      >
        <AvailableModelGroupEditor
          key={me.user_id}
          models={models}
          close={() => setEditing(false)}
          pagination={pagination}
          loadingPage={query.isPending || (query.isError && query.isFetching)}
          retryPage={query.isError ? refresh : undefined}
        />
      </section>
    )
  }

  return (
    <section
      className="grid min-w-0 max-w-full gap-3"
      data-foundation-route-id="R-AVAILABLE-MODELS"
    >
      <HeaderActions>
        {me?.is_admin && (
          <Button
            variant="outline"
            className="text-sm"
            onClick={() => setEditing(true)}
          >
            {t('catalogEditGroups')}
          </Button>
        )}
        <Button
          className="text-sm"
          aria-label={t('refresh')}
          onClick={() => void refresh()}
          type="button"
          variant="outline"
        >
          {query.isFetching ? (
            <span className="size-4 animate-spin rounded-full border-2 border-current border-r-transparent" />
          ) : (
            <RefreshCw aria-hidden="true" />
          )}
          <span>{t('refresh')}</span>
        </Button>
      </HeaderActions>
      <div className="min-w-0">
        <DataTable
          className="min-w-[42rem] table-fixed"
          headerAttributes={({ id }) => ({
            className: id === 'price' ? 'w-1/3' : undefined,
          })}
          cellAttributes={({ column, row }) => ({
            rowSpan:
              column.id === 'id' || column.id === 'price'
                ? row.original.upstream_models.length
                : undefined,
          })}
          wrapRow={(model, row) => (
            <>
              {headings.has(model) && (
                <tr>
                  <th
                    colSpan={columns.length}
                    className="break-all whitespace-normal text-foreground"
                  >
                    <h2>{headings.get(model)}</h2>
                  </th>
                </tr>
              )}
              {row}
              {model.upstream_models.slice(1).map((name) => (
                <tr key={name}>
                  <td>
                    <Upstream model={model} name={name} />
                  </td>
                  <td>
                    <Tuning model={model} name={name} />
                  </td>
                </tr>
              ))}
            </>
          )}
          columns={columns}
          data={models}
          getRowId={(model) => model.id}
          label={t('availableModels')}
          loading={query.isPending}
          renderCard={(model) => (
            <>
              {headings.has(model) && (
                <h2 className="mb-2 break-all font-semibold">
                  {headings.get(model)}
                </h2>
              )}
              <article className="grid gap-2 rounded-lg border bg-card p-3 text-sm">
                <PublicModel model={model} />
                <div className="grid grid-cols-2 gap-2 text-xs text-muted-foreground">
                  <span>{t('bwCandidates')}</span>
                  <span>{t('catalogTuning')}</span>
                </div>
                {model.upstream_models.map((name) => (
                  <div
                    className="grid grid-cols-2 items-center gap-2"
                    key={name}
                  >
                    <Upstream model={model} name={name} />
                    <Tuning model={model} name={name} />
                  </div>
                ))}
                <Price model={model} />
              </article>
            </>
          )}
        />
      </div>
      <TablePagination
        {...pagination}
        pageSizeOptions={STANDARD_PAGE_SIZE_OPTIONS}
      />
    </section>
  )
}
