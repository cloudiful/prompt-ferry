import {
  useCallback,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Alert } from '@cloudiful/ui/feedback'
import { LoaderCircle, Plus, RefreshCw } from 'lucide-react'
import {
  modelRouteFormToRequest,
  modelRouteToForm,
  createEmptyModelRouteForm,
} from '@/admin-mappers/forms/model-route'
import { capturePayload } from '@/stores/record-action-types'
import type {
  ModelEndpointRule,
  ModelRouteCatalogRow,
  ModelRouteTestResponse,
  ProviderEndpoint,
} from '@/generated/admin-api'
import {
  createModelRouteMutation,
  deleteModelRouteMutation,
  listModelRoutesOptions,
  listUserOptionsOptions,
  meListModelRouteCatalogOptions,
  meListModelsQueryKey,
  testModelRouteMutation,
  updateModelRouteMutation,
} from '@/generated/admin-api/@tanstack/react-query.gen'
import { ModelRouteDialog } from '@/components/endpoints/ModelRouteDialog'
import { usePageHeaderPath } from '@/components/layout/HeaderPathContext'
import { ModelRouteTestResultsDialog } from '@/components/endpoints/ModelRouteTestResultsDialog'
import { useLocation, useSearchParams } from 'react-router'
import { Pricing } from '@/components/wallet/Pricing'
import { ModelRoutesTable } from '@/components/endpoints/ModelRoutesTable'
import {
  testResultKey,
  type TestResultSurface,
} from '@/components/shared/TestResultPopover'
import { Button } from '@cloudiful/ui/controls'
import { HeaderActions } from '@/components/layout/HeaderActions'
import { useRoutePreview } from '@/lib/route-capabilities'
import { useOpenRouterCatalog } from '@/lib/openrouter-catalog'
import { PreviewStatus } from '@/components/endpoints/RouteCapabilities'
import {
  endpointRecordsQueryKey,
  listAllEndpointRecords,
} from '@/lib/endpoints'
import {
  buildModelRouteEnabledRequest,
  buildModelRouteTargetEnabledRequest,
  patchModelRoutePages,
  refreshModelRoutePage,
} from '@/lib/model-routes'
import { useAsyncAction } from '@/lib/use-async-action'
import { useLocale } from '@/lib/i18n'
import { useNotifier } from '@/lib/notifier'
import { useSessionStore } from '@/lib/session'
import { modelRouteActionKey, networkTestKey } from '@/models/endpoints'
import {
  createCatalogModelRouteListItemView,
  createModelRouteListItemView,
  modelRouteTargetToggleOrigin,
} from '@/models/endpoints/model-route-item'
import type { ModelRouteForm } from '@/models'
import type { TablePageChange } from '@/models/pagination'
import { STANDARD_PAGE_SIZE_OPTIONS } from '@/models/pagination'
import { useStoredPageSize } from '@/components/shared/TablePagination'

const EMPTY_ENDPOINTS: ProviderEndpoint[] = []
const EMPTY_ROUTES: ModelEndpointRule[] = []
const EMPTY_CATALOG_ROUTES: ModelRouteCatalogRow[] = []

export function ModelRoutesPage() {
  const { t } = useLocale()
  const queryClient = useQueryClient()
  const asyncAction = useAsyncAction()
  const { notifyApiError, notifySuccess } = useNotifier()
  const me = useSessionStore((state) => state.me)
  const isAdmin = me?.is_admin === true
  // The normal view is the same page in read-only mode: it reads the safe
  // catalog and never mounts the administrator controls.
  const readOnly = !isAdmin
  const [search, setSearch] = useSearchParams()
  const pricing = isAdmin ? search.get('pricing') : null
  const { state } = useLocation()
  const [requested, setRequested] = useState<{
    rule?: string
    model: string
  } | null>(() => (isAdmin ? (state?.routeForModel ?? null) : null))
  const [missing, setMissing] = useState(false)
  usePageHeaderPath(
    useMemo(() => {
      const next = new URLSearchParams(search)
      next.delete('view')
      next.delete('model')
      next.delete('pricing')
      return [
        { key: 'models', label: t('modelsTitle'), href: `/models?${next}` },
        { key: 'routes', label: t('modelRoute') },
      ]
    }, [search, t]),
  )
  const pricingTrigger = useRef<HTMLButtonElement>(null)
  const pricingReturn = useRef<HTMLButtonElement | null>(null)
  function openPricing(pattern: string, trigger: HTMLButtonElement | null) {
    pricingReturn.current = trigger
    const next = new URLSearchParams(search)
    next.set('pricing', pattern)
    setSearch(next)
  }
  const probeGeneration = useRef(0)
  const wasPricing = useRef(false)
  const [first, setFirst] = useState(0)
  const [rows, setRows] = useStoredPageSize(
    'model-routes',
    10,
    STANDARD_PAGE_SIZE_OPTIONS,
  )
  const [testResults, setTestResults] = useState<
    Record<string, ModelRouteTestResponse>
  >({})
  const [openTestResultKey, setOpenTestResultKey] = useState<string | null>(
    null,
  )
  const [dialogForm, setDialogForm] = useState<ModelRouteForm | null>(null)
  const [detailsRuleId, setDetailsRuleId] = useState<string | null>(null)
  useLayoutEffect(() => {
    if (pricing !== null) {
      probeGeneration.current += 1
      setOpenTestResultKey(null)
      setDetailsRuleId(null)
      document.getElementById('lookup-model')?.focus()
    } else if (wasPricing.current) {
      const target = pricingReturn.current
      pricingReturn.current = null
      const trigger = target?.isConnected ? target : pricingTrigger.current
      trigger?.focus()
    }
    wasPricing.current = pricing !== null
  }, [pricing])
  const firstRef = useRef(first)
  const rowsRef = useRef(rows)
  const dialogOpenRef = useRef(false)
  const dialogRuleIdRef = useRef<string | null>(null)
  const dialogGenerationRef = useRef(0)
  const editReturnTargetRef = useRef<HTMLButtonElement | null>(null)
  const detailsReturnTargetRef = useRef<HTMLButtonElement | null>(null)
  const notifiedErrors = useRef(new WeakSet<object>())

  firstRef.current = first
  rowsRef.current = rows

  const routePageQuery = useQuery({
    ...listModelRoutesOptions({ query: { first, rows } }),
    enabled: isAdmin,
  })
  const catalogRouteQuery = useQuery({
    ...meListModelRouteCatalogOptions({ query: { first, rows } }),
    enabled: readOnly,
  })
  const endpointsQuery = useQuery({
    enabled: isAdmin,
    queryKey: endpointRecordsQueryKey(),
    queryFn: listAllEndpointRecords,
    staleTime: 0,
  })
  const usersQuery = useQuery({
    ...listUserOptionsOptions(),
    enabled: isAdmin && me !== null,
  })
  const catalogState = useOpenRouterCatalog({ enabled: isAdmin, poll: true })

  const createModelRoute = useMutation(createModelRouteMutation())
  const updateModelRoute = useMutation(updateModelRouteMutation())
  const deleteModelRouteRecord = useMutation(deleteModelRouteMutation())
  const testModelRouteProbe = useMutation(testModelRouteMutation())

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
    if (routePageQuery.error) reportApiError(routePageQuery.error)
  }, [reportApiError, routePageQuery.error])
  useEffect(() => {
    if (catalogRouteQuery.error) reportApiError(catalogRouteQuery.error)
  }, [catalogRouteQuery.error, reportApiError])
  useEffect(() => {
    if (endpointsQuery.error) reportApiError(endpointsQuery.error)
  }, [endpointsQuery.error, reportApiError])
  useEffect(() => {
    if (usersQuery.error) reportApiError(usersQuery.error)
  }, [reportApiError, usersQuery.error])

  const page = isAdmin ? routePageQuery.data : catalogRouteQuery.data

  useEffect(() => {
    if (!page || page.rows <= 0) return
    let correctedFirst = page.first
    if (page.routes.length === 0 && page.first >= page.total) {
      correctedFirst =
        page.total > 0
          ? Math.floor((page.total - 1) / page.rows) * page.rows
          : 0
    }
    if (correctedFirst !== first) {
      firstRef.current = correctedFirst
      setFirst(correctedFirst)
    } else if (page.first !== first) {
      firstRef.current = page.first
      setFirst(page.first)
    }
    if (page.rows !== rows) {
      rowsRef.current = page.rows
      setRows(page.rows)
    }
  }, [first, page, rows, setRows])

  useEffect(() => {
    setOpenTestResultKey(null)
  }, [first])

  const routes = routePageQuery.data?.routes ?? EMPTY_ROUTES
  const preview = useRoutePreview(isAdmin && !requested ? routes : [])
  const previews = preview.data
  const catalogRoutes = catalogRouteQuery.data?.routes ?? EMPTY_CATALOG_ROUTES
  const endpoints = endpointsQuery.data ?? EMPTY_ENDPOINTS
  const users = usersQuery.data?.users ?? []
  const pendingActions = asyncAction.pendingActions
  const items = useMemo(() => {
    if (readOnly) {
      return catalogRoutes.map((route) =>
        createCatalogModelRouteListItemView(route, {
          endpointTestIdle: t('endpointTestIdle'),
          modelRouteTestNoneEligible: t('modelRouteTestNoneEligible'),
          modelRouteTestPassed: (passed, total) =>
            t('modelRouteTestPassed', { passed, total }),
          ownerLabel: t('owner'),
          scopeAdmin: t('scopeAdmin'),
          scopeUser: t('scopeUser'),
        }),
      )
    }
    return routes.map((route, index) => ({
      original: route.capability_overrides ?? undefined,
      inherited: previews?.[index]?.inherited,
      ...createModelRouteListItemView(route, {
        endpointTestIdle: t('endpointTestIdle'),
        modelRouteTestNoneEligible: t('modelRouteTestNoneEligible'),
        modelRouteTestPassed: (passed, total) =>
          t('modelRouteTestPassed', { passed, total }),
        ownerLabel: t('owner'),
        scopeAdmin: t('scopeAdmin'),
        scopeUser: t('scopeUser'),
        testResult: testResults[route.rule_id] ?? null,
        testingModelRouteId: asyncAction.isPending(
          networkTestKey('modelroute', route.rule_id),
        )
          ? route.rule_id
          : '',
        togglingModelRouteId:
          asyncAction.pendingOrigin(modelRouteActionKey(route.rule_id)) ===
          'toggle'
            ? route.rule_id
            : '',
      }),
    }))
  }, [asyncAction, catalogRoutes, readOnly, routes, t, testResults, previews])

  function setPageAfterRefresh(
    refreshed: { first: number; rows: number },
    capturedFirst: number,
    capturedRows: number,
  ): void {
    if (firstRef.current !== capturedFirst || rowsRef.current !== capturedRows)
      return
    const nextRows = refreshed.rows > 0 ? refreshed.rows : capturedRows
    firstRef.current = refreshed.first
    rowsRef.current = nextRows
    setFirst(refreshed.first)
    setRows(nextRows)
    setOpenTestResultKey(null)
  }

  function changePage(change: TablePageChange): void {
    firstRef.current = change.first
    rowsRef.current = change.rows
    setFirst(change.first)
    setRows(change.rows)
    setOpenTestResultKey(null)
  }

  function changeTestResultOpen(key: string, open: boolean): void {
    if (open) return
    setOpenTestResultKey((current) => (current === key ? null : current))
  }

  function showModelRouteDetails(
    ruleId: string,
    trigger?: HTMLButtonElement | null,
  ): void {
    detailsReturnTargetRef.current = trigger ?? null
    setOpenTestResultKey(null)
    setDetailsRuleId(ruleId)
  }

  useEffect(() => {
    if (dialogForm) return
    const target = editReturnTargetRef.current
    if (target?.isConnected && document.activeElement === document.body) {
      target.focus({ preventScroll: true })
    }
  }, [dialogForm])

  const openRequestedRoute = useEffectEvent((rule: string) =>
    openEditDialog(rule),
  )
  useEffect(() => {
    if (
      !isAdmin ||
      !requested ||
      !page ||
      routePageQuery.isFetching ||
      routePageQuery.error ||
      page.first !== first ||
      dialogOpenRef.current
    )
      return
    if (
      requested.rule &&
      !routes.some((route) => route.rule_id === requested.rule)
    ) {
      const next = page.first + page.rows
      if (next > first && next < page.total) {
        setFirst(next)
        return
      }
      setMissing(true)
    } else if (requested.rule) {
      openRequestedRoute(requested.rule)
    } else {
      openCreateDialog(null, requested.model)
    }
    setRequested(null)
    setSearch(search, { replace: true })
  }, [
    requested,
    isAdmin,
    page,
    routePageQuery.isFetching,
    routePageQuery.error,
    first,
    routes,
    search,
    setSearch,
  ])

  function openCreateDialog(
    trigger: HTMLButtonElement | null,
    pattern = '',
  ): void {
    editReturnTargetRef.current = trigger
    dialogGenerationRef.current += 1
    dialogRuleIdRef.current = null
    dialogOpenRef.current = true
    setDialogForm({ ...createEmptyModelRouteForm(), model_pattern: pattern })
  }

  function openEditDialog(
    ruleId: string,
    trigger?: HTMLButtonElement | null,
  ): void {
    const route = routes.find((item) => item.rule_id === ruleId)
    if (!route) return
    editReturnTargetRef.current = trigger ?? null
    dialogGenerationRef.current += 1
    dialogRuleIdRef.current = ruleId
    dialogOpenRef.current = true
    setDialogForm(modelRouteToForm(route))
  }

  function changeDialogOpen(open: boolean): void {
    const ruleId = dialogRuleIdRef.current
    if (!open && asyncAction.isPending(modelRouteActionKey(ruleId))) return
    dialogOpenRef.current = open
    if (!open) {
      dialogGenerationRef.current += 1
      dialogRuleIdRef.current = null
      setDialogForm(null)
    }
  }

  async function submitModelRoute(currentForm: ModelRouteForm): Promise<void> {
    const ruleId = currentForm.rule_id || null
    const capturedRuleId = ruleId
    const body = capturePayload(modelRouteFormToRequest(currentForm))
    const capturedFirst = firstRef.current
    const capturedRows = rowsRef.current
    const generation = dialogGenerationRef.current

    try {
      const outcome = await asyncAction.run(
        modelRouteActionKey(capturedRuleId),
        async () => {
          const saved = capturedRuleId
            ? await updateModelRoute.mutateAsync({
                path: { rule_id: capturedRuleId },
                body,
              })
            : await createModelRoute.mutateAsync({ body })
          await queryClient.invalidateQueries({
            queryKey: meListModelsQueryKey(),
          })
          const refreshedPage = await refreshModelRoutePage(
            queryClient,
            capturedFirst,
            capturedRows,
          )
          setPageAfterRefresh(refreshedPage, capturedFirst, capturedRows)
          return saved
        },
        'save',
      )
      if (!outcome.executed) return
      if (
        dialogOpenRef.current &&
        dialogGenerationRef.current === generation &&
        dialogRuleIdRef.current === capturedRuleId
      ) {
        dialogOpenRef.current = false
        dialogRuleIdRef.current = null
        setDialogForm(null)
        dialogGenerationRef.current += 1
      }
      notifySuccess(t('saved'))
    } catch (cause) {
      reportApiError(cause)
    }
  }

  async function deleteModelRoute(ruleId: string): Promise<void> {
    const route = routes.find((item) => item.rule_id === ruleId)
    if (!route || !window.confirm(`${t('delete')} ${route.model_pattern}?`))
      return
    const capturedRuleId = route.rule_id
    const capturedFirst = firstRef.current
    const capturedRows = rowsRef.current
    try {
      const outcome = await asyncAction.run(
        modelRouteActionKey(capturedRuleId),
        async () => {
          await deleteModelRouteRecord.mutateAsync({
            path: { rule_id: capturedRuleId },
          })
          await queryClient.invalidateQueries({
            queryKey: meListModelsQueryKey(),
          })
          const refreshedPage = await refreshModelRoutePage(
            queryClient,
            capturedFirst,
            capturedRows,
          )
          setPageAfterRefresh(refreshedPage, capturedFirst, capturedRows)
        },
        'delete',
      )
      if (outcome.executed) notifySuccess(t('delete'))
    } catch (cause) {
      reportApiError(cause)
    }
  }

  async function toggleModelRoute(
    ruleId: string,
    enabled: boolean,
  ): Promise<void> {
    const route = routes.find((item) => item.rule_id === ruleId)
    if (!route) return
    const capturedRoute = capturePayload(route)
    try {
      await asyncAction.run(
        modelRouteActionKey(ruleId),
        async () => {
          const saved = await updateModelRoute.mutateAsync({
            path: { rule_id: capturedRoute.rule_id },
            body: buildModelRouteEnabledRequest(capturedRoute, enabled),
          })
          patchModelRoutePages(queryClient, saved)
          await queryClient.invalidateQueries({
            queryKey: meListModelsQueryKey(),
          })
        },
        'toggle',
      )
    } catch (cause) {
      reportApiError(cause)
    }
  }

  async function toggleModelRouteTarget(
    ruleId: string,
    targetId: string,
    enabled: boolean,
  ): Promise<void> {
    const route = routes.find((item) => item.rule_id === ruleId)
    if (!route) return
    const capturedRoute = capturePayload(route)
    const capturedTargetId = targetId
    try {
      const outcome = await asyncAction.run(
        modelRouteActionKey(ruleId),
        async () => {
          const saved = await updateModelRoute.mutateAsync({
            path: { rule_id: capturedRoute.rule_id },
            body: buildModelRouteTargetEnabledRequest(
              capturedRoute,
              capturedTargetId,
              enabled,
            ),
          })
          patchModelRoutePages(queryClient, saved)
          await queryClient.invalidateQueries({
            queryKey: meListModelsQueryKey(),
          })
          return saved
        },
        modelRouteTargetToggleOrigin(capturedTargetId),
      )
      if (outcome.executed) notifySuccess(t('saved'))
    } catch (cause) {
      reportApiError(cause)
    }
  }

  async function probeModelRoute(
    ruleId: string,
    surface: TestResultSurface,
  ): Promise<void> {
    const generation = probeGeneration.current
    try {
      const outcome = await asyncAction.run(
        networkTestKey('modelroute', ruleId),
        () => testModelRouteProbe.mutateAsync({ body: { rule_id: ruleId } }),
        'test',
      )
      if (!outcome.executed) return
      setTestResults((current) => ({ ...current, [ruleId]: outcome.value }))
      if (generation === probeGeneration.current) {
        setOpenTestResultKey(testResultKey(surface, ruleId))
      }
    } catch (cause) {
      reportApiError(cause)
    }
  }

  async function refresh(): Promise<void> {
    if (readOnly) {
      // The normal refresh only refetches the safe catalog.
      await catalogRouteQuery.refetch()
      return
    }
    const reads: Promise<unknown>[] = [
      routePageQuery.refetch(),
      endpointsQuery.refetch(),
    ]
    if (isAdmin) reads.push(usersQuery.refetch())
    await Promise.all(reads)
  }

  if (isAdmin && requested && !routePageQuery.isError)
    return <div role="status">{t('loading')}</div>

  const details = detailsRuleId ? testResults[detailsRuleId] : undefined

  return (
    <section
      className="grid min-w-0 gap-3"
      data-foundation-route-id="R-ENDPOINTS-ROUTES"
    >
      {missing && <Alert tone="danger">{t('modelRuleMissing')}</Alert>}
      {pricing !== null && (
        <>
          <div className="flex items-center justify-between gap-2">
            <h2 className="font-semibold">{t('bwPrices')}</h2>
            <Button
              variant="outline"
              onClick={() => {
                const next = new URLSearchParams(search)
                next.delete('pricing')
                setSearch(next, { replace: true })
              }}
            >
              {t('bwRoutes')}
            </Button>
          </div>
          <Pricing key={pricing} pattern={pricing} />
        </>
      )}
      {pricing === null && (
        <HeaderActions>
          {isAdmin && <PreviewStatus preview={preview} />}
          {readOnly ? null : (
            <Button
              className="text-sm [&_svg]:size-4"
              onClick={(event) => openCreateDialog(event.currentTarget)}
              type="button"
            >
              <Plus />
              {t('newModelRoute')}
            </Button>
          )}
          <Button
            className="text-sm [&_svg]:size-4"
            disabled={
              isAdmin
                ? routePageQuery.isFetching || endpointsQuery.isFetching
                : catalogRouteQuery.isFetching
            }
            onClick={() => void refresh()}
            type="button"
            variant="outline"
          >
            {isAdmin ? (
              routePageQuery.isFetching || endpointsQuery.isFetching ? (
                <LoaderCircle className="animate-spin" />
              ) : (
                <RefreshCw />
              )
            ) : catalogRouteQuery.isFetching ? (
              <LoaderCircle className="animate-spin" />
            ) : (
              <RefreshCw />
            )}
            {t('refresh')}
          </Button>

          {!readOnly && (
            <Button
              ref={pricingTrigger}
              variant="outline"
              onClick={(event) => openPricing('', event.currentTarget)}
            >
              {t('bwPrices')}
            </Button>
          )}
        </HeaderActions>
      )}
      <div className={pricing === null ? 'contents' : 'hidden'}>
        {isAdmin && routePageQuery.error ? (
          <Alert
            tone="danger"
            density="compact"
            title={
              <>
                {t('error')}:{' '}
                {String(
                  routePageQuery.error instanceof Error
                    ? routePageQuery.error.message
                    : routePageQuery.error,
                )}
              </>
            }
          >
            <Button
              className="text-sm"
              onClick={() => void routePageQuery.refetch()}
              type="button"
              variant="outline"
            >
              {t('retry')}
            </Button>
          </Alert>
        ) : null}
        {readOnly && catalogRouteQuery.error ? (
          <Alert
            tone="danger"
            density="compact"
            title={
              <>
                {t('error')}:{' '}
                {String(
                  catalogRouteQuery.error instanceof Error
                    ? catalogRouteQuery.error.message
                    : catalogRouteQuery.error,
                )}
              </>
            }
          >
            <Button
              className="text-sm"
              onClick={() => void catalogRouteQuery.refetch()}
              type="button"
              variant="outline"
            >
              {t('retry')}
            </Button>
          </Alert>
        ) : null}
        {isAdmin && endpointsQuery.error ? (
          <Alert
            tone="danger"
            density="compact"
            title={
              <>
                {t('error')}:{' '}
                {String(
                  endpointsQuery.error instanceof Error
                    ? endpointsQuery.error.message
                    : endpointsQuery.error,
                )}
              </>
            }
          >
            <Button
              className="text-sm"
              onClick={() => void endpointsQuery.refetch()}
              type="button"
              variant="outline"
            >
              {t('retry')}
            </Button>
          </Alert>
        ) : null}
        <ModelRoutesTable
          first={page?.first ?? first}
          items={items}
          loading={
            isAdmin ? routePageQuery.isPending : catalogRouteQuery.isPending
          }
          onDelete={(id) => void deleteModelRoute(id)}
          onPricing={openPricing}
          onEdit={openEditDialog}
          onPageChange={changePage}
          onProbe={(id, surface) => void probeModelRoute(id, surface)}
          onResultOpenChange={changeTestResultOpen}
          onShowDetails={showModelRouteDetails}
          onToggle={(id, enabled) => void toggleModelRoute(id, enabled)}
          onToggleTarget={(id, targetId, enabled) =>
            void toggleModelRouteTarget(id, targetId, enabled)
          }
          openResultKey={pricing === null ? openTestResultKey : null}
          pendingActions={pendingActions}
          readOnly={readOnly}
          rows={page?.rows ?? rows}
          total={page?.total ?? 0}
        />
      </div>
      {readOnly ? null : dialogForm ? (
        <ModelRouteDialog
          dismissPending={catalogState.pending}
          endpoints={endpoints}
          endpointOptions={endpoints.map((endpoint) => ({
            label: endpoint.name,
            value: endpoint.endpoint_id,
            provider: endpoint.provider,
          }))}
          initialForm={dialogForm}
          key={dialogGenerationRef.current}
          onCloseAutoFocus={(event) => {
            const target = editReturnTargetRef.current
            editReturnTargetRef.current = null
            if (target?.isConnected) {
              event.preventDefault()
              target.focus({ preventScroll: true })
            }
          }}
          onOpenChange={changeDialogOpen}
          onSave={(form) => void submitModelRoute(form)}
          open={dialogOpenRef.current}
          ownerOptionsLoading={usersQuery.isLoading}
          savePending={asyncAction.isPending(
            modelRouteActionKey(dialogForm.rule_id || null),
          )}
          users={users}
        />
      ) : null}
      {readOnly ? null : (
        <ModelRouteTestResultsDialog
          onCloseAutoFocus={(event) => {
            const target = detailsReturnTargetRef.current
            detailsReturnTargetRef.current = null
            if (target?.isConnected) {
              event.preventDefault()
              target.focus({ preventScroll: true })
            }
          }}
          onOpenChange={(open) => {
            if (!open) setDetailsRuleId(null)
          }}
          open={pricing === null && detailsRuleId !== null}
          results={details?.results ?? []}
        />
      )}
    </section>
  )
}
