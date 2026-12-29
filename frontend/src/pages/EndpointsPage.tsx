import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react'
import { useLocation, useNavigate, useSearchParams } from 'react-router'
import { Alert } from '@cloudiful/ui/feedback'
import { formatApiError } from '@/api'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Button } from '@cloudiful/ui/controls'
import { HeaderActions } from '@/components/layout/HeaderActions'
import { CatalogQuota } from '@/components/endpoints/CatalogQuota'
import { EndpointAccess } from '@/components/endpoints/EndpointAccess'
import { EndpointDialog } from '@/components/endpoints/EndpointDialog'
import { PoolAccounts } from './PublicAccountsPage'
import { TokenPlanUsageDialog } from '@/components/endpoints/TokenPlanUsageDialog'
import {
  testResultKey,
  type TestResultSurface,
} from '@/components/shared/TestResultPopover'
import type {
  EndpointCatalogRow,
  EndpointTestResponse,
  ProviderEndpoint,
} from '@/generated/admin-api'
import {
  adminPublicAccountsQueryKey,
  myPublicAccountsQueryKey,
  createEndpointMutation,
  deleteEndpointMutation,
  listEndpointsOptions,
  listUserOptionsOptions,
  meListEndpointCatalogOptions,
  meListEndpointCatalogQueryKey,
  meListModelsQueryKey,
  testEndpointMutation,
  updateEndpointMutation,
} from '@/generated/admin-api/@tanstack/react-query.gen'
import {
  createEmptyEndpointForm,
  endpointFormToRequest,
  endpointToForm,
} from '@/admin-mappers/forms/endpoint'
import { capturePayload } from '@/stores/record-action-types'
import {
  buildEndpointEnabledRequest,
  endpointRecordsQueryKey,
  modelRoutePagesQueryKey,
  patchEndpointPages,
  refreshEndpointsPage,
} from '@/lib/endpoints'
import {
  prefetchTokenPlanUsageBatch,
  refreshCatalogQuotaBatch,
  refreshTokenPlanUsageBatch,
} from '@/lib/quota-cache'
import { useAsyncAction } from '@/lib/use-async-action'
import { useLocale } from '@/lib/i18n'
import { useNotifier } from '@/lib/notifier'
import { useSessionStore } from '@/lib/session'
import { isQuotaEligible } from '@/models/endpoints/quota'
import {
  createCatalogEndpointListItemView,
  createEndpointListItemView,
} from '@/models/endpoints/endpoint-item'
import {
  ENDPOINTS_REFRESH_KEY,
  endpointActionKey,
  networkTestKey,
  type EndpointListItemView,
} from '@/models/endpoints'
import type { EndpointForm } from '@/models'
import type { TablePageChange } from '@/models/pagination'
import { useStoredPageSize } from '@/components/shared/TablePagination'

type TokenPlanDialogTarget = {
  endpointId: string
  endpointName: string
  provider: ProviderEndpoint['provider']
  plan: ProviderEndpoint['plan']
}

const EMPTY_ENDPOINTS: ProviderEndpoint[] = []
const EMPTY_CATALOG_ENDPOINTS: EndpointCatalogRow[] = []

export function EndpointsPage() {
  return (
    <EndpointAccess>
      <EndpointRecords />
    </EndpointAccess>
  )
}

function EndpointRecords() {
  const { t } = useLocale()
  const queryClient = useQueryClient()
  const asyncAction = useAsyncAction()
  const { notifyApiError, notifySuccess } = useNotifier()
  const me = useSessionStore((state) => state.me)
  const isAdmin = me?.is_admin === true
  // The normal view is the same page in read-only mode: it reads the safe
  // catalog and never mounts the administrator controls.
  const readOnly = !isAdmin
  const [params, setParams] = useSearchParams()
  const location = useLocation()
  const navigate = useNavigate()
  const active = params.get('node') || (isAdmin ? params.get('endpoint') : null)
  useEffect(() => {
    if (!isAdmin || !params.get('endpoint') || !active) return
    const next = new URLSearchParams(params)
    next.delete('endpoint')
    next.set('node', active)
    setParams(next, { replace: true })
  }, [active, isAdmin, params, setParams])
  const origin = location.state?.upstreamList as
    | { id: string; first: number; scroll: number; other: boolean; key: string }
    | undefined
  const restore = useRef(origin)
  const [listFirst, setFirst] = useState(origin?.first ?? 0)
  const [lookup, setLookup] = useState<{
    id: string
    first: number
    scan?: { start: number; total: number }
  } | null>(null)
  const first = active
    ? lookup?.id === active
      ? lookup.first
      : origin?.id === active && !origin.other
        ? origin.first
        : 0
    : listFirst
  const [rows, setRows] = useStoredPageSize('endpoints')
  function openNode(id: string, other = false) {
    const next = new URLSearchParams(params)
    next.delete('endpoint')
    next.set('node', id)
    const upstreamList = {
      id,
      first: listFirst,
      scroll: document.querySelector('main')?.scrollTop ?? 0,
      other,
      key: location.key,
    }
    setParams(next, { state: { upstreamList } })
  }
  const backToNodes = useCallback(() => {
    if (origin) {
      void navigate(-1)
      return
    }
    const next = new URLSearchParams(params)
    next.delete('node')
    next.delete('endpoint')
    setParams(next, { replace: true })
  }, [navigate, origin, params, setParams])
  const [testResults, setTestResults] = useState<
    Record<string, EndpointTestResponse>
  >({})
  const [openTestResultKey, setOpenTestResultKey] = useState<string | null>(
    null,
  )
  const [dialogOpen, setDialogOpen] = useState(false)
  const [dialogEndpointId, setDialogEndpointId] = useState<string | null>(null)
  const [dialogInitialForm, setDialogInitialForm] =
    useState<EndpointForm | null>(null)
  const [tokenPlanDialogTarget, setTokenPlanDialogTarget] =
    useState<TokenPlanDialogTarget | null>(null)
  const firstRef = useRef(first)
  const rowsRef = useRef(rows)
  const dialogOpenRef = useRef(false)
  const dialogEndpointIdRef = useRef<string | null>(null)
  const dialogGenerationRef = useRef(0)
  const editReturnTargetRef = useRef<HTMLButtonElement | null>(null)
  const tokenPlanReturnTargetRef = useRef<HTMLButtonElement | null>(null)
  const notifiedErrors = useRef(new WeakSet<object>())

  firstRef.current = first
  rowsRef.current = rows

  const endpointPageQuery = useQuery({
    ...listEndpointsOptions({ query: { first, rows } }),
    enabled: isAdmin,
  })
  const catalogPageQuery = useQuery({
    ...meListEndpointCatalogOptions({ query: { first, rows } }),
    enabled: readOnly,
  })
  const userOptionsQuery = useQuery({
    ...listUserOptionsOptions(),
    enabled: isAdmin && me !== null,
  })

  const createEndpoint = useMutation(createEndpointMutation())
  const updateEndpoint = useMutation(updateEndpointMutation())
  const deleteEndpointRecord = useMutation(deleteEndpointMutation())
  const testEndpoint = useMutation(testEndpointMutation())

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
    if (endpointPageQuery.error) reportApiError(endpointPageQuery.error)
  }, [endpointPageQuery.error, reportApiError])

  useEffect(() => {
    if (catalogPageQuery.error) reportApiError(catalogPageQuery.error)
  }, [catalogPageQuery.error, reportApiError])

  useEffect(() => {
    if (userOptionsQuery.error) reportApiError(userOptionsQuery.error)
  }, [reportApiError, userOptionsQuery.error])

  const directory = isAdmin ? endpointPageQuery : catalogPageQuery
  const page = directory.data
  const matched = page?.endpoints.some((row) => row.endpoint_id === active)
  const scan = lookup?.id === active ? lookup.scan : undefined
  let nextFirst: number | null = null
  if (active && !matched && page && page.rows > 0 && !directory.isError) {
    const start = scan?.start ?? first
    let candidate = scan ? first + page.rows : 0
    if (candidate === start) candidate += page.rows
    if (candidate < Math.min(page.total, scan?.total ?? page.total)) {
      nextFirst = candidate
    }
  }
  useEffect(() => {
    if (!active) {
      setLookup(null)
      return
    }
    if (!page || directory.isFetching || directory.isError) return
    if (matched && scan) setLookup({ id: active, first })
    else if (nextFirst !== null) {
      setLookup({
        id: active,
        first: nextFirst,
        scan: scan ?? { start: first, total: page.total },
      })
    }
  }, [
    active,
    first,
    page,
    matched,
    scan,
    nextFirst,
    directory.isFetching,
    directory.isError,
  ])
  useLayoutEffect(() => {
    if (active) {
      restore.current = origin
      document.querySelector('main')?.scrollTo(0, 0)
    }
  }, [active, origin])
  function restoreList() {
    const saved = restore.current
    if (active || !saved || saved.key !== location.key || !page) return
    const selector = saved.other
      ? '[data-other-nodes]'
      : `[data-account-node="${CSS.escape(saved.id)}"]`
    const target = Array.from(
      document.querySelectorAll<HTMLElement>(selector),
    ).find((el) => el.offsetWidth > 0)
    if (!target) return
    restore.current = undefined
    document.querySelector('main')?.scrollTo(0, saved.scroll)
    target.focus({ preventScroll: true })
  }

  useEffect(() => {
    if (active || !page || page.rows <= 0) return
    if (page.endpoints.length === 0 && page.first >= page.total) {
      const correctedFirst =
        page.total > 0
          ? Math.floor((page.total - 1) / page.rows) * page.rows
          : 0
      if (correctedFirst !== first) {
        firstRef.current = correctedFirst
        setFirst(correctedFirst)
      }
      return
    }
    if (page.first !== first) {
      firstRef.current = page.first
      setFirst(page.first)
    }
    if (page.rows !== rows) {
      rowsRef.current = page.rows
      setRows(page.rows)
    }
  }, [active, page, first, rows, setRows])

  const endpoints = endpointPageQuery.data?.endpoints ?? EMPTY_ENDPOINTS
  const catalogEndpoints =
    catalogPageQuery.data?.endpoints ?? EMPTY_CATALOG_ENDPOINTS
  const users = userOptionsQuery.data?.users ?? []
  const eligibleQuotaIds = useMemo(
    () =>
      endpoints.filter(isQuotaEligible).map((endpoint) => endpoint.endpoint_id),
    [endpoints],
  )
  useEffect(() => {
    if (active || !isAdmin || eligibleQuotaIds.length === 0) return
    let running = true
    void prefetchTokenPlanUsageBatch(
      queryClient,
      eligibleQuotaIds,
      4,
      () => running,
    )
    return () => {
      running = false
    }
  }, [active, eligibleQuotaIds, isAdmin, queryClient])
  const probeInFlightId =
    endpoints.find((endpoint) =>
      asyncAction.isPending(networkTestKey('endpoint', endpoint.endpoint_id)),
    )?.endpoint_id ?? ''
  const toggleInFlightId =
    endpoints.find(
      (endpoint) =>
        asyncAction.pendingOrigin(endpointActionKey(endpoint.endpoint_id)) ===
        'toggle',
    )?.endpoint_id ?? ''
  const items = useMemo<EndpointListItemView[]>(() => {
    if (readOnly) {
      return catalogEndpoints.map((row) =>
        createCatalogEndpointListItemView(row, {
          endpointTestIdle: t('endpointTestIdle'),
          endpointSourceAuto: t('endpointSourceAuto'),
          endpointSourceDetected: t('endpointSourceDetected'),
          endpointSourceManual: t('endpointSourceManual'),
          nativeApiChat: t('nativeApiChat'),
          nativeApiAnthropicMessages: t('nativeApiAnthropicMessages'),
          nativeApiResponses: t('nativeApiResponses'),
          nativeApiRealtime: t('nativeApiRealtime'),
          ownerLabel: t('owner'),
          scopeAdmin: t('scopeAdmin'),
          scopeUser: t('scopeUser'),
        }),
      )
    }
    return endpoints.map((endpoint) =>
      createEndpointListItemView(endpoint, {
        endpointTestIdle: t('endpointTestIdle'),
        endpointSourceAuto: t('endpointSourceAuto'),
        endpointSourceDetected: t('endpointSourceDetected'),
        endpointSourceManual: t('endpointSourceManual'),
        nativeApiChat: t('nativeApiChat'),
        nativeApiAnthropicMessages: t('nativeApiAnthropicMessages'),
        nativeApiResponses: t('nativeApiResponses'),
        nativeApiRealtime: t('nativeApiRealtime'),
        ownerLabel: t('owner'),
        scopeAdmin: t('scopeAdmin'),
        scopeUser: t('scopeUser'),
        testResult: testResults[endpoint.endpoint_id] ?? null,
        testingEndpointId: probeInFlightId,
        togglingEndpointId: toggleInFlightId,
      }),
    )
  }, [
    catalogEndpoints,
    endpoints,
    probeInFlightId,
    readOnly,
    t,
    testResults,
    toggleInFlightId,
  ])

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

  function openTokenPlanUsage(
    endpointId: string,
    trigger?: HTMLButtonElement | null,
  ): void {
    tokenPlanReturnTargetRef.current = trigger ?? null
    if (readOnly) {
      const row = catalogEndpoints.find(
        (item) => item.endpoint_id === endpointId,
      )
      if (!row || !isQuotaEligible(row)) return
      setTokenPlanDialogTarget({
        endpointId,
        endpointName: row.name,
        provider: row.provider,
        plan: row.plan,
      })
      return
    }
    const endpoint = endpoints.find((item) => item.endpoint_id === endpointId)
    if (!endpoint || !isQuotaEligible(endpoint)) return
    setTokenPlanDialogTarget({
      endpointId,
      endpointName: endpoint.name,
      provider: endpoint.provider,
      plan: endpoint.plan,
    })
  }

  function changeTokenPlanDialogOpen(open: boolean): void {
    if (!open) setTokenPlanDialogTarget(null)
  }

  function setPageAfterRefresh(
    page: { first: number; rows: number },
    capturedFirst: number,
    capturedRows: number,
  ): void {
    if (firstRef.current !== capturedFirst || rowsRef.current !== capturedRows)
      return
    const nextRows = page.rows > 0 ? page.rows : capturedRows
    firstRef.current = page.first
    rowsRef.current = nextRows
    setFirst(page.first)
    setRows(nextRows)
    setOpenTestResultKey(null)
  }

  useEffect(() => {
    if (dialogInitialForm) return
    const target = editReturnTargetRef.current
    if (target?.isConnected && document.activeElement === document.body) {
      target.focus({ preventScroll: true })
    }
  }, [dialogInitialForm])

  function openCreateDialog(trigger: HTMLButtonElement): void {
    editReturnTargetRef.current = trigger
    dialogGenerationRef.current += 1
    dialogEndpointIdRef.current = null
    dialogOpenRef.current = true
    setDialogEndpointId(null)
    setDialogInitialForm(createEmptyEndpointForm())
    setDialogOpen(true)
  }

  function openEditDialog(
    endpointId: string,
    trigger?: HTMLButtonElement | null,
  ): void {
    const endpoint = endpoints.find((item) => item.endpoint_id === endpointId)
    if (!endpoint) return
    editReturnTargetRef.current = trigger ?? null
    dialogGenerationRef.current += 1
    dialogEndpointIdRef.current = endpointId
    dialogOpenRef.current = true
    setDialogEndpointId(endpointId)
    setDialogInitialForm(endpointToForm(endpoint))
    setDialogOpen(true)
  }

  function changeDialogOpen(open: boolean): void {
    const endpointId = dialogEndpointIdRef.current
    if (!open && asyncAction.isPending(endpointActionKey(endpointId))) return
    dialogOpenRef.current = open
    setDialogOpen(open)
    if (!open) {
      dialogGenerationRef.current += 1
      dialogEndpointIdRef.current = null
      setDialogEndpointId(null)
      setDialogInitialForm(null)
    }
  }

  function refreshAccounts() {
    const keys = isAdmin
      ? [myPublicAccountsQueryKey(), adminPublicAccountsQueryKey()]
      : [myPublicAccountsQueryKey()]
    return Promise.all([
      ...keys.map((queryKey) => queryClient.invalidateQueries({ queryKey })),
      queryClient.invalidateQueries({ queryKey: meListModelsQueryKey() }),
      queryClient.invalidateQueries({
        queryKey: meListEndpointCatalogQueryKey(),
        refetchType: 'none',
      }),
    ])
  }

  async function invalidateEndpointDependents(): Promise<void> {
    await Promise.all([
      refreshAccounts(),
      queryClient.invalidateQueries({
        queryKey: modelRoutePagesQueryKey(),
        refetchType: 'none',
      }),
      queryClient.invalidateQueries({
        queryKey: endpointRecordsQueryKey(),
        refetchType: 'none',
      }),
    ])
  }

  async function submitEndpoint(currentForm: EndpointForm): Promise<void> {
    const endpointId = dialogEndpointIdRef.current
    const capturedId = endpointId
    const body = capturePayload(endpointFormToRequest(currentForm))
    const capturedFirst = firstRef.current
    const capturedRows = rowsRef.current
    const generation = dialogGenerationRef.current

    try {
      const outcome = await asyncAction.run(
        endpointActionKey(capturedId),
        async () => {
          const saved = capturedId
            ? await updateEndpoint.mutateAsync({
                path: { endpoint_id: capturedId },
                body,
              })
            : await createEndpoint.mutateAsync({ body })
          await invalidateEndpointDependents()
          const refreshedPage = await refreshEndpointsPage(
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
        dialogEndpointIdRef.current === capturedId
      ) {
        dialogOpenRef.current = false
        dialogEndpointIdRef.current = null
        setDialogOpen(false)
        setDialogEndpointId(null)
        setDialogInitialForm(null)
        dialogGenerationRef.current += 1
      }
      notifySuccess(t('endpointSaved'))
    } catch (cause) {
      reportApiError(cause)
    }
  }

  async function deleteEndpoint(endpointId: string): Promise<void> {
    const endpoint = endpoints.find((item) => item.endpoint_id === endpointId)
    if (!endpoint || !window.confirm(`${t('delete')} ${endpoint.name}?`)) return
    const capturedId = endpoint.endpoint_id
    const capturedFirst = firstRef.current
    const capturedRows = rowsRef.current

    try {
      const outcome = await asyncAction.run(
        endpointActionKey(capturedId),
        async () => {
          await deleteEndpointRecord.mutateAsync({
            path: { endpoint_id: capturedId },
          })
          await invalidateEndpointDependents()
          const refreshedPage = await refreshEndpointsPage(
            queryClient,
            capturedFirst,
            capturedRows,
          )
          setPageAfterRefresh(refreshedPage, capturedFirst, capturedRows)
        },
        'delete',
      )
      if (outcome.executed) notifySuccess(t('endpointDeleted'))
    } catch (cause) {
      reportApiError(cause)
    }
  }

  async function toggleEndpoint(
    endpointId: string,
    enabled: boolean,
  ): Promise<void> {
    const endpoint = endpoints.find((item) => item.endpoint_id === endpointId)
    if (!endpoint) return
    const capturedEndpoint = capturePayload(endpoint) as ProviderEndpoint
    try {
      await asyncAction.run(
        endpointActionKey(endpointId),
        async () => {
          const saved = await updateEndpoint.mutateAsync({
            path: { endpoint_id: capturedEndpoint.endpoint_id },
            body: buildEndpointEnabledRequest(capturedEndpoint, enabled),
          })
          patchEndpointPages(queryClient, saved)
          await invalidateEndpointDependents()
          return saved
        },
        'toggle',
      )
    } catch (cause) {
      reportApiError(cause)
    }
  }

  async function probeEndpoint(
    endpointId: string,
    surface: TestResultSurface,
  ): Promise<void> {
    const capturedId = endpointId
    const capturedSurface = surface
    try {
      const outcome = await asyncAction.run(
        networkTestKey('endpoint', capturedId),
        () => testEndpoint.mutateAsync({ path: { endpoint_id: capturedId } }),
        'test',
      )
      if (!outcome.executed) return
      setTestResults((current) => ({ ...current, [capturedId]: outcome.value }))
      setOpenTestResultKey(testResultKey(capturedSurface, capturedId))
    } catch (cause) {
      reportApiError(cause)
    }
  }

  async function refresh(): Promise<void> {
    if (active) {
      await asyncAction.run(
        ENDPOINTS_REFRESH_KEY,
        () => {
          setLookup({ id: active, first })
          return Promise.all([directory.refetch(), refreshAccounts()])
        },
        'refresh',
      )
      return
    }
    if (readOnly) {
      // The normal refresh only refetches the safe catalog and the cached
      // quota: it never collects quota and never forces an administrator
      // token-plan refresh.
      const capturedQuotaIds = catalogEndpoints
        .filter(isQuotaEligible)
        .map((row) => row.endpoint_id)
      try {
        const outcome = await asyncAction.run(
          ENDPOINTS_REFRESH_KEY,
          async () => {
            const [readResults] = await Promise.all([
              Promise.allSettled([
                catalogPageQuery.refetch(),
                refreshAccounts(),
              ]),
              refreshCatalogQuotaBatch(queryClient, capturedQuotaIds),
            ])
            return readResults
          },
          'refresh',
        )
        if (!outcome.executed) return
        for (const result of outcome.value) {
          if (result.status === 'rejected') reportApiError(result.reason)
        }
      } catch (cause) {
        reportApiError(cause)
      }
      return
    }
    const capturedQuotaIds = endpoints
      .filter(isQuotaEligible)
      .map((endpoint) => endpoint.endpoint_id)
    try {
      const outcome = await asyncAction.run(
        ENDPOINTS_REFRESH_KEY,
        async () => {
          const reads: Promise<unknown>[] = [
            endpointPageQuery.refetch(),
            refreshAccounts(),
          ]
          if (isAdmin) reads.push(userOptionsQuery.refetch())
          const [readResults, quotaOutcomes] = await Promise.all([
            Promise.allSettled(reads),
            refreshTokenPlanUsageBatch(queryClient, capturedQuotaIds),
          ])
          return { readResults, quotaOutcomes }
        },
        'refresh',
      )
      if (!outcome.executed) return
      for (const result of outcome.value.readResults) {
        if (result.status === 'rejected') reportApiError(result.reason)
      }
      for (const result of outcome.value.quotaOutcomes) {
        if (result.failed) reportApiError(result.cause)
      }
    } catch (cause) {
      reportApiError(cause)
    }
  }

  const dialogPending = asyncAction.isPending(
    endpointActionKey(dialogEndpointId),
  )
  const refreshing = asyncAction.isPending(ENDPOINTS_REFRESH_KEY)

  return (
    <section
      className="grid min-w-0 gap-3"
      data-endpoint-building-block="upstreams"
      data-foundation-route-id="R-ENDPOINTS-UPSTREAMS"
    >
      <HeaderActions>
        <Button
          className="text-sm"
          aria-label={t('refresh')}
          disabled={refreshing}
          onClick={() => void refresh()}
          type="button"
          variant="outline"
        >
          {refreshing ? (
            <span
              aria-hidden="true"
              className="size-4 animate-spin rounded-full border-2 border-current border-r-transparent"
            />
          ) : null}
          {t('refresh')}
        </Button>
        {readOnly || active ? null : (
          <Button
            className="text-sm"
            onClick={(event) => openCreateDialog(event.currentTarget)}
            type="button"
            disabled={asyncAction.isPending(endpointActionKey(null))}
          >
            {t('newEndpoint')}
          </Button>
        )}
      </HeaderActions>
      {directory.isError && (
        <Alert tone="danger">
          {formatApiError(directory.error)}{' '}
          <Button
            loading={directory.isFetching}
            onClick={() => directory.refetch()}
          >
            {t('retry')}
          </Button>
        </Alert>
      )}
      <PoolAccounts
        key={active || ''}
        active={active}
        openNode={openNode}
        backToNodes={backToNodes}
        restoreList={restoreList}
        adminPage={isAdmin ? endpointPageQuery : undefined}
        directoryError={directory.isError}
        refreshAccounts={refreshAccounts}
        first={page?.first ?? first}
        items={items}
        loading={directory.isPending || nextFirst !== null}
        onDelete={(endpointId) => void deleteEndpoint(endpointId)}
        onEdit={openEditDialog}
        onPage={changePage}
        onResultOpenChange={changeTestResultOpen}
        onTest={(endpointId, surface) =>
          void probeEndpoint(endpointId, surface)
        }
        onTokenPlanUsage={openTokenPlanUsage}
        onToggle={(endpointId, enabled) =>
          void toggleEndpoint(endpointId, enabled)
        }
        openResultKey={openTestResultKey}
        pendingActions={asyncAction.pendingActions}
        readOnly={readOnly}
        rows={page?.rows ?? rows}
        total={page?.total ?? 0}
      />
      {readOnly ? null : dialogInitialForm ? (
        <EndpointDialog
          endpointId={dialogEndpointId}
          initialForm={dialogInitialForm}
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
          onSubmit={(form) => submitEndpoint(form)}
          open={dialogOpen}
          pending={dialogPending}
          users={users}
        />
      ) : null}
      {tokenPlanDialogTarget ? (
        readOnly ? (
          <CatalogQuota
            endpointId={tokenPlanDialogTarget.endpointId}
            endpointName={tokenPlanDialogTarget.endpointName}
            onError={reportApiError}
            onOpenChange={changeTokenPlanDialogOpen}
            open
          />
        ) : (
          <TokenPlanUsageDialog
            endpointId={tokenPlanDialogTarget.endpointId}
            endpointName={tokenPlanDialogTarget.endpointName}
            onCloseAutoFocus={(event) => {
              const target = tokenPlanReturnTargetRef.current
              tokenPlanReturnTargetRef.current = null
              if (target?.isConnected) {
                event.preventDefault()
                target.focus({ preventScroll: true })
              }
            }}
            onError={reportApiError}
            onOpenChange={changeTokenPlanDialogOpen}
            open
            provider={tokenPlanDialogTarget.provider}
          />
        )
      ) : null}
    </section>
  )
}
