import { useEffect, useMemo, useState } from 'react'
import { Link, useSearchParams } from 'react-router'
import { Alert, LoadingState } from '@cloudiful/ui/feedback'
import { Check, Copy, CircleAlert, RefreshCw } from 'lucide-react'
import {
  CatalogMenu,
  CatalogTrigger,
  useModelHover,
} from '@/components/models/CatalogMenu'
import { useCatalogRoute } from '@/components/models/useCatalogRoute'
import { usePageHeaderPath } from '@/components/layout/HeaderPathContext'
import {
  ModelNodes,
  useModelDirectory,
  useAccounts,
  providerName,
} from '@/components/models/ModelNodes'
import { ModelDetails } from '@/components/models/ModelDetails'
import { useQuery } from '@tanstack/react-query'
import { Button, Input, Select } from '@cloudiful/ui/controls'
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
import { useSessionStore } from '@/lib/session'
import { meListModelsOptions } from '@/generated/admin-api/@tanstack/react-query.gen'
import type {
  AvailableModel,
  AvailableModelsResponse,
} from '@/generated/admin-api'
import { CatalogPrice as Price } from '@/components/models/CatalogPrice'
import {
  CatalogGroupDialogs,
  CatalogGroupGlobalMenu,
  CatalogGroupHeader,
  CatalogGroupToolbar,
  CatalogGroupsProvider,
  CatalogModelGrip,
} from '@/components/models/CatalogGroups'
import { useCatalogGroups } from '@/components/models/useCatalogGroups'

function CopyModel({ id }: { id: string }) {
  const { t } = useLocale()
  const hovered = useModelHover()
  const [feedback, setFeedback] = useState<'copy' | 'copyDone' | 'copyFailed'>(
    'copy',
  )
  useEffect(() => {
    if (feedback === 'copy') return
    const timer = window.setTimeout(() => setFeedback('copy'), 2000)
    return () => window.clearTimeout(timer)
  }, [feedback])
  const Icon =
    feedback === 'copy' ? Copy : feedback === 'copyDone' ? Check : CircleAlert
  return (
    <Button
      variant="ghost"
      data-reveal={hovered || feedback !== 'copy'}
      title={t(feedback)}
      onClick={async () => {
        try {
          await navigator.clipboard.writeText(id)
          setFeedback('copyDone')
        } catch {
          setFeedback('copyFailed')
        }
      }}
    >
      <Icon
        className={
          feedback === 'copyFailed' ? 'size-4 text-destructive' : 'size-4'
        }
        aria-hidden="true"
      />
      <span className="sr-only" aria-live="polite">
        {t(feedback)} {id}
      </span>
    </Button>
  )
}

function PublicModel({ model }: { model: AvailableModel }) {
  const [search] = useSearchParams()
  const next = new URLSearchParams(search)
  next.set('model', model.id)
  return (
    <div className="flex min-w-0 items-start gap-1 whitespace-normal font-medium wrap-anywhere">
      <CatalogModelGrip id={model.id} />
      <div className="min-w-0">
        <div className="pf-model-id flex items-center gap-1">
          {search.has('model') ? (
            <strong>{model.id}</strong>
          ) : (
            <Link
              className="underline underline-offset-4"
              to={{ search: next.toString() }}
            >
              {model.id}
            </Link>
          )}
          <CopyModel id={model.id} key={model.id} />
        </div>
        {model.name !== model.id && (
          <div className="text-muted-foreground">{model.name}</div>
        )}
      </div>
    </div>
  )
}

function Upstream({ model, name }: { model: AvailableModel; name: string }) {
  const { t } = useLocale()
  return name === model.id ? (
    <span className="text-muted-foreground">{t('catalogSameModel')}</span>
  ) : (
    <span className="whitespace-normal wrap-anywhere">{name}</span>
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
    <div className="grid gap-1 text-xs whitespace-normal text-muted-foreground wrap-anywhere">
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
              <span>
                {t('catalogEffort')}:{' '}
                <span className="text-foreground">{effort}</span>
              </span>
            )}
            {dimensions != null && (
              <span>
                {t('catalogDimensions')}:{' '}
                <span className="text-foreground">{dimensions}</span>
              </span>
            )}
            {!effort && dimensions == null && t('catalogInherit')}
          </div>
        )
      })}
    </div>
  )
}

export function AvailableModelsPage() {
  const { t } = useLocale()
  const me = useSessionStore((state) => state.me)
  const admin = me?.is_admin === true
  const groups = useCatalogGroups(admin)
  const [search, setSearch] = useSearchParams()
  const route = useCatalogRoute()
  const routeStatus =
    route.loading !== null ? (
      <LoadingState density="compact">
        {t('loading')} {route.loading}
      </LoadingState>
    ) : (
      route.dialog
    )
  function commands(model: AvailableModel) {
    return {
      model,
      pending: route.pending(model),
      edit: me?.is_admin ? route.open : undefined,
    }
  }
  const rules = new URLSearchParams(search)
  rules.set('view', 'routes')
  rules.delete('pricing')
  const id = search.get('model')
  const offset = Number(search.get('first'))
  const first =
    Number.isSafeInteger(offset) && offset > 0 && offset <= 2147483647
      ? offset
      : 0
  const [rows, setRows] = useStoredPageSize('available-models')
  const directory = useModelDirectory()
  const accounts = useAccounts()
  const providers = [
    ...new Set(
      Array.from(directory.data?.values() ?? [], (node) => node.provider),
    ),
  ].sort()
  const provider = providers.find((value) => value === search.get('provider'))
  const q = search.get('q') ?? ''
  const [keyword, setKeyword] = useState(q)
  useEffect(() => {
    const timer = window.setTimeout(() => setKeyword(q), 300)
    return () => window.clearTimeout(timer)
  }, [q])
  const query = useQuery({
    ...meListModelsOptions({
      query:
        id !== null
          ? { first: 0, rows: 1, model_id: id }
          : { first, rows, keyword: keyword.trim() || undefined, provider },
    }),
    enabled:
      me !== null &&
      (id !== null ||
        (q === keyword && (!search.has('provider') || !directory.isPending))),
  })
  usePageHeaderPath(
    useMemo(() => {
      if (id === null) return null
      const list = new URLSearchParams(search)
      list.delete('model')
      return [
        { key: 'models', label: t('modelsTitle'), href: `/models?${list}` },
        { key: 'model', label: id || t('modelMissing') },
      ]
    }, [id, search, t]),
  )
  function filter(key: string, value: string) {
    const next = new URLSearchParams(search)
    next.delete('first')
    if (value) next.set(key, value)
    else next.delete(key)
    setSearch(next, { replace: true })
  }

  useEffect(() => {
    const page = query.data
    if (id !== null || q !== keyword || !page || page.rows <= 0) return
    const corrected =
      page.first >= page.total
        ? Math.max(0, Math.floor((page.total - 1) / page.rows) * page.rows)
        : page.first
    if (corrected !== first) {
      const next = new URLSearchParams(search)
      next.set('first', String(corrected))
      setSearch(next, { replace: true })
    }
    if (page.rows !== rows) setRows(page.rows)
  }, [first, query.data, rows, setRows, search, setSearch, id, q, keyword])

  function changePage(change: TablePageChange): void {
    filter('first', String(change.first))
    setRows(change.rows)
  }

  function refresh(): Promise<unknown> {
    return Promise.all([
      query.refetch(),
      directory.refetch(),
      accounts.pool.refetch(),
    ])
  }
  const busy =
    query.isFetching || directory.isFetching || accounts.pool.isFetching
  const failed = query.isError || directory.isError || accounts.pool.isError
  const error = failed && (
    <Alert
      tone="danger"
      density="compact"
      title={`${t(query.isError ? 'availableModels' : directory.isError ? 'endpoint' : 'myAccounts')}: ${t('error')}`}
    >
      <Button variant="outline" disabled={busy} onClick={refresh}>
        {t('retry')}
      </Button>
    </Alert>
  )
  function nodes(model: AvailableModel) {
    return (
      <ModelNodes
        model={model}
        directory={directory.data}
        accounts={accounts}
      />
    )
  }
  if (id !== null) {
    const model = query.data?.models.find((item) => item.id === id)
    return (
      <section className="grid min-w-0 gap-3">
        {error}
        {routeStatus}
        {model ? (
          <ModelDetails
            model={model}
            pending={route.pending(model)}
            onRoute={route.open}
          >
            <PublicModel model={model} />
            <div className="grid gap-1">
              <h2 className="font-semibold">{t('endpoint')}</h2>
              {nodes(model)}
            </div>
            <div className="grid gap-2">
              <h2 className="font-semibold">{t('bwCandidates')}</h2>
              {model.upstream_models.map((name) => (
                <div key={name} className="flex flex-wrap items-center gap-2">
                  <span>{name}</span>
                  <Tuning model={model} name={name} />
                </div>
              ))}
            </div>
          </ModelDetails>
        ) : query.isPending ? (
          <LoadingState>{t('loading')}</LoadingState>
        ) : (
          !query.isError && <p>{t('modelMissing')}</p>
        )}
      </section>
    )
  }

  const models = query.data?.models ?? []
  const draftReady = admin && groups.ready
  const membership = new Map<
    string,
    { index: number; position: number; name: string }
  >()
  if (draftReady) {
    groups.groups.forEach((group, index) => {
      group.model_ids.forEach((id, position) => {
        membership.set(id, { index, position, name: group.name })
      })
    })
  }
  const ordered = models
    .map((model, serverIndex) => {
      const match = membership.get(model.id)
      return {
        model,
        serverIndex,
        groupIndex: draftReady ? (match?.index ?? -1) : null,
        groupName: draftReady
          ? (match?.name ?? null)
          : model.display_group || null,
        position: match?.position ?? Infinity,
      }
    })
    .sort((left, right) => {
      if (!draftReady) return left.serverIndex - right.serverIndex
      const leftRank =
        left.groupIndex !== null && left.groupIndex >= 0
          ? left.groupIndex
          : Infinity
      const rightRank =
        right.groupIndex !== null && right.groupIndex >= 0
          ? right.groupIndex
          : Infinity
      if (leftRank !== rightRank) return leftRank - rightRank
      if (leftRank !== Infinity && left.position !== right.position)
        return left.position - right.position
      return left.serverIndex - right.serverIndex
    })
  const displayModels = ordered.map((row) => row.model)
  const headings = new Map<AvailableModel, { title: string; index: number }>()
  const rowGroupIndex = new Map<AvailableModel, number>()
  ordered.forEach((row, index) => {
    const groupIndex = row.groupIndex ?? -1
    rowGroupIndex.set(row.model, groupIndex)
    const previous = ordered[index - 1]
    const sameHeading =
      index > 0 &&
      (draftReady
        ? row.groupIndex === previous?.groupIndex
        : row.groupName === (previous?.groupName ?? null))
    if (!sameHeading) {
      headings.set(row.model, {
        index: groupIndex,
        title:
          draftReady && groupIndex >= 0
            ? row.groupName?.trim() || t('catalogGroupName')
            : (row.groupName ?? t('catalogUngrouped')),
      })
    }
  })
  const lastModelId = displayModels[displayModels.length - 1]?.id
  const showTailUngrouped =
    draftReady &&
    groups.groups.length > 0 &&
    displayModels.length > 0 &&
    !ordered.some((row) => row.groupIndex === -1)

  const columns: Array<
    DataTableColumnDef<AvailableModelsResponse['models'][number]>
  > = [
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
      header: () => (
        <span className="flex flex-wrap items-baseline gap-x-1">
          {t('bwPrice')}
          {models.some(
            ({ rate }) =>
              rate && rate.mode !== 'per_hour' && rate.mode !== 'per_call',
          ) && (
            <span className="text-xs font-normal">{t('catalogMillion')}</span>
          )}
        </span>
      ),
      cell: ({ row }) => <Price model={row.original} unitInHeader />,
    },
    {
      id: 'nodes',
      header: t('endpoint'),
      cell: ({ row }) => nodes(row.original),
    },
    { id: 'actions', header: () => null, cell: CatalogTrigger },
  ]

  const pagination = {
    first: query.data?.first ?? first,
    rows: query.data?.rows ?? rows,
    total: query.data?.total ?? 0,
    onChange: changePage,
  }

  return (
    <CatalogGroupsProvider value={groups}>
      <section
        className="grid min-w-0 max-w-full gap-3"
        data-foundation-route-id="R-AVAILABLE-MODELS"
      >
        <HeaderActions>
          <CatalogGroupGlobalMenu />
          <Button
            aria-label={t('refresh')}
            loading={busy}
            onClick={refresh}
            variant="outline"
          >
            <RefreshCw aria-hidden="true" />
          </Button>
        </HeaderActions>
        <div className="grid grid-cols-[minmax(0,1fr)_minmax(8rem,35%)] items-center gap-2 sm:grid-cols-[auto_minmax(0,1fr)_minmax(9rem,22%)]">
          <span className="col-span-2 text-sm font-medium sm:col-auto">
            {t('availableModels')} {query.data?.total}
          </span>
          <Input
            className="min-w-0"
            type="search"
            aria-label={t('modelKeyword')}
            placeholder={t('modelKeyword')}
            value={q}
            onChange={(e) => filter('q', e.target.value)}
          />
          <Select
            className="min-w-0 flex-1"
            aria-label={t('providerKind')}
            value={provider ?? ''}
            onChange={(e) => filter('provider', e.target.value)}
          >
            <option value="">{t('modelProviders')}</option>
            {providers.map((value) => (
              <option key={value} value={value}>
                {providerName(value, t)}
              </option>
            ))}
          </Select>
        </div>
        {error}
        {routeStatus}
        <CatalogGroupToolbar />
        {!query.isPending && !models.length && (
          <Link
            className="justify-self-start text-sm underline"
            to={{ search: rules.toString() }}
          >
            {t('modelAllRules')}
          </Link>
        )}
        <div className="min-w-0">
          <DataTable
            className="min-w-[60rem] table-fixed"
            headerAttributes={({ id }) => ({
              className: {
                id: 'w-[21%]',
                routes: 'w-[19%]',
                tuning: 'w-[14%]',
                actions: 'w-14',
                price: 'w-[24%]',
              }[id],
            })}
            cellAttributes={({ column, row }) => ({
              rowSpan:
                column.id !== 'routes' && column.id !== 'tuning'
                  ? row.original.upstream_models.length
                  : undefined,
            })}
            rowAttributes={(model) => ({ 'data-model-row': model.id })}
            getRowProps={(model) => {
              const index = rowGroupIndex.get(model) ?? -1
              const drop = draftReady
                ? groups.modelDropHandlers(index, model.id)
                : {}
              const dropPosition =
                groups.dropTarget?.kind === 'model' &&
                groups.dropTarget.modelId === model.id
                  ? groups.dropTarget.position
                  : null
              const dragging =
                groups.dragging?.kind === 'model' &&
                groups.dragging.id === model.id
              return {
                ...drop,
                className:
                  [
                    dropPosition ? `pf-drop-${dropPosition}` : '',
                    dragging ? 'opacity-60' : '',
                  ]
                    .filter(Boolean)
                    .join(' ') || undefined,
              }
            }}
            wrapRow={(model, row) => {
              const heading = headings.get(model)
              return (
                <>
                  {heading && (
                    <tr>
                      <th
                        colSpan={columns.length}
                        className="h-auto py-1 text-xs whitespace-normal text-foreground wrap-anywhere"
                      >
                        <CatalogGroupHeader
                          index={heading.index}
                          title={heading.title}
                          variant="table"
                        />
                      </th>
                    </tr>
                  )}
                  <CatalogMenu
                    {...commands(model)}
                    extra={model.upstream_models.slice(1).map((name) => (
                      <tr key={name}>
                        <td>
                          <Upstream model={model} name={name} />
                        </td>
                        <td>
                          <Tuning model={model} name={name} />
                        </td>
                      </tr>
                    ))}
                  >
                    {row}
                  </CatalogMenu>
                  {model.id === lastModelId && showTailUngrouped && (
                    <tr>
                      <th
                        colSpan={columns.length}
                        className="h-auto py-1 text-xs whitespace-normal text-foreground wrap-anywhere"
                      >
                        <CatalogGroupHeader
                          index={-1}
                          title={t('catalogUngrouped')}
                          variant="table"
                        />
                      </th>
                    </tr>
                  )}
                </>
              )
            }}
            columns={columns}
            data={displayModels}
            getRowId={(model) => model.id}
            label={t('availableModels')}
            loading={query.isPending}
            renderCard={(model) => {
              const heading = headings.get(model)
              const index = rowGroupIndex.get(model) ?? -1
              const drop = draftReady
                ? groups.modelDropHandlers(index, model.id)
                : {}
              const dropPosition =
                groups.dropTarget?.kind === 'model' &&
                groups.dropTarget.modelId === model.id
                  ? groups.dropTarget.position
                  : null
              const dragging =
                groups.dragging?.kind === 'model' &&
                groups.dragging.id === model.id
              return (
                <>
                  {heading && (
                    <CatalogGroupHeader
                      index={heading.index}
                      title={heading.title}
                      variant="card"
                    />
                  )}
                  <CatalogMenu {...commands(model)}>
                    <article
                      {...drop}
                      data-model-card={model.id}
                      className={`grid gap-2 rounded-lg border bg-card p-3 text-sm ${dropPosition ? `pf-drop-${dropPosition}` : ''} ${dragging ? 'opacity-60' : ''}`}
                    >
                      <div className="flex items-center justify-between gap-2">
                        <PublicModel model={model} />
                        <CatalogTrigger />
                      </div>
                      {nodes(model)}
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
                  </CatalogMenu>
                  {model.id === lastModelId && showTailUngrouped && (
                    <CatalogGroupHeader
                      index={-1}
                      title={t('catalogUngrouped')}
                      variant="card"
                    />
                  )}
                </>
              )
            }}
          />
        </div>
        <TablePagination
          {...pagination}
          pageSizeOptions={STANDARD_PAGE_SIZE_OPTIONS}
        />
        <CatalogGroupDialogs />
      </section>
    </CatalogGroupsProvider>
  )
}
