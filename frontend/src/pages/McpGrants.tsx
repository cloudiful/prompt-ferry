import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ComponentProps,
} from 'react'
import { useMutation, useQuery } from '@tanstack/react-query'
import { AuthorizedApps, ClientIdentity } from '@cloudiful/ui/auth'
import { Badge, Button, Checkbox, Input } from '@cloudiful/ui/controls'
import { EmptyState, ErrorState } from '@cloudiful/ui/feedback'
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuPortal,
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuPortal,
  DropdownMenuTrigger,
  MenuTriggerButton,
  RowContextMenuTrigger,
  type RowContextMenuTriggerProps,
} from '@cloudiful/ui/menu'
import { ConfirmDialog } from '@cloudiful/ui/overlay'
import { Ban, Eye, LoaderCircle } from 'lucide-react'
import {
  DataTable,
  type DataTableColumnDef,
} from '@/components/shared/DataTable'
import {
  TablePagination,
  useStoredPageSize,
} from '@/components/shared/TablePagination'
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import type {
  DownstreamGrant,
  GrantPolicy,
  GrantServerSelection,
} from '@/generated/admin-api'
import {
  downstreamCatalogMutation,
  downstreamListOptions,
  downstreamNarrowMutation,
  downstreamRemoveMutation,
} from '@/generated/admin-api/@tanstack/react-query.gen'
import { useAsyncAction } from '@/lib/use-async-action'
import { useLocale, type Translate } from '@/lib/i18n'
import { useNotifier } from '@/lib/notifier'
import { mcpLastPageFirst } from '@/lib/mcp'
import { STANDARD_PAGE_SIZE_OPTIONS } from '@/models/pagination'
import {
  GrantServiceRow,
  idleCatalog,
  type CatalogState,
  type ServiceChoice,
} from '@/components/grants/GrantServiceRow'

function grantTime(value: string | null | undefined, locale: string): string {
  return value ? new Date(value).toLocaleString(locale) : '—'
}

function isVisibleElement(element: HTMLElement): boolean {
  return element.isConnected && element.getClientRects().length > 0
}

export function grantServiceName(
  grant: DownstreamGrant,
  serverId: string,
): string {
  return (
    grant.services?.find((service) => service.server_id === serverId)?.name ??
    serverId
  )
}

export function grantSourceHost(grant: DownstreamGrant): string | null {
  try {
    const url = new URL(grant.client_id)
    if (url.protocol === 'https:' && !url.username && !url.password) {
      return url.host
    }
  } catch {
    return null
  }
  return null
}

export function GrantPolicySummary({ grant }: { grant: DownstreamGrant }) {
  const { t } = useLocale()
  const policy = grant.policy
  const selections = policy?.servers ?? []
  if (policy?.all_services) {
    return (
      <div className="grid min-w-0 gap-1">
        <span className="flex min-w-0 flex-wrap items-center gap-1.5">
          <span className="break-words font-medium">
            {t('grantAllServices')}
          </span>
          <Badge tone="warning">{t('grantAllServicesBadge')}</Badge>
        </span>
        <span className="text-xs text-muted-foreground">
          {t('grantAllServicesHint')}
        </span>
      </div>
    )
  }
  if (selections.length === 0) {
    return <span className="text-sm text-muted-foreground">—</span>
  }
  return (
    <ul className="grid min-w-0 gap-1">
      {selections.map((selection) => (
        <li
          className="flex min-w-0 flex-wrap items-center gap-1.5"
          key={selection.server_id}
        >
          <span className="break-words font-medium">
            {grantServiceName(grant, selection.server_id)}
          </span>
          {selection.mode === 'service' ? (
            <Badge tone="neutral">{t('grantWholeService')}</Badge>
          ) : (
            <Badge tone="neutral">
              {selection.tools.length === 1
                ? t('grantToolCountOne')
                : t('grantToolCount', { count: selection.tools.length })}
            </Badge>
          )}
        </li>
      ))}
    </ul>
  )
}

export function GrantDetails({
  grant,
  consent = false,
}: {
  grant: DownstreamGrant
  consent?: boolean
}) {
  const { t, locale } = useLocale()
  const source = grantSourceHost(grant)
  return (
    <dl className="grid min-w-0 gap-1 whitespace-normal [overflow-wrap:anywhere]">
      <dt className="font-medium">{t('grantClient')}</dt>
      <dd>
        <bdi>{grant.client_name}</bdi>
      </dd>
      {source && (
        <>
          <dt className="mt-1 font-medium">{t('grantSource')}</dt>
          <dd dir="ltr">{source}</dd>
        </>
      )}
      <dt className="mt-1 font-medium">{t('grantCallback')}</dt>
      <dd dir="ltr">{grant.redirect_uri}</dd>
      <dt className="mt-1 font-medium">{t('grantResource')}</dt>
      <dd dir="ltr">{grant.resource}</dd>
      {grant.policy &&
      (grant.policy.all_services || grant.policy.servers.length > 0) ? (
        <>
          <dt className="mt-1 font-medium">{t('grantServices')}</dt>
          <dd>
            <GrantPolicySummary grant={grant} />
          </dd>
        </>
      ) : (
        <>
          <dt className="mt-1 font-medium">{t('grantRequestedScope')}</dt>
          <dd dir="ltr">{grant.requested_scope}</dd>
        </>
      )}
      {!consent && (
        <>
          <dt className="mt-1 font-medium">{t('grantAuthorizedAt')}</dt>
          <dd>{grantTime(grant.authorized_at, locale)}</dd>
          <dt className="mt-1 font-medium">{t('grantLastUsedAt')}</dt>
          <dd>
            {grant.last_used_at
              ? grantTime(grant.last_used_at, locale)
              : t('grantNeverUsed')}
          </dd>
        </>
      )}
      <dt className="mt-1 font-medium">
        {t(consent ? 'grantDeadline' : 'grantExpires')}
      </dt>
      <dd>{new Date(grant.expires_at).toLocaleString(locale)}</dd>
    </dl>
  )
}

type GrantMenuItem = typeof ContextMenuItem | typeof DropdownMenuItem

type GrantHandlers = {
  onDetails: (grant: DownstreamGrant) => void
  onRevoke: (grant: DownstreamGrant) => void
  pending: (grant: DownstreamGrant) => boolean
  registerTrigger: (
    grantId: string,
    element: HTMLButtonElement | null,
  ) => () => void
  t: Translate
}

function GrantMenuItems({
  Item,
  grant,
  handlers,
}: {
  Item: GrantMenuItem
  grant: DownstreamGrant
  handlers: GrantHandlers
}) {
  const { t } = handlers
  const pending = handlers.pending(grant)
  return (
    <>
      <Item disabled={pending} onSelect={() => handlers.onDetails(grant)}>
        <Eye aria-hidden="true" className="size-4" />
        {t('grantDetails')}
      </Item>
      <Item
        data-variant="destructive"
        disabled={pending}
        onSelect={() => handlers.onRevoke(grant)}
      >
        {pending ? (
          <LoaderCircle aria-hidden="true" className="size-4 animate-spin" />
        ) : (
          <Ban aria-hidden="true" className="size-4" />
        )}
        {t('grantRevoke')}
      </Item>
    </>
  )
}

function GrantRowMenu({
  children,
  grant,
  handlers,
}: {
  children: RowContextMenuTriggerProps['children']
  grant: DownstreamGrant
  handlers: GrantHandlers
}) {
  return (
    <ContextMenu modal={false}>
      <RowContextMenuTrigger>{children}</RowContextMenuTrigger>
      <ContextMenuPortal>
        <ContextMenuContent data-theme="dark">
          <GrantMenuItems
            Item={ContextMenuItem}
            grant={grant}
            handlers={handlers}
          />
        </ContextMenuContent>
      </ContextMenuPortal>
    </ContextMenu>
  )
}

function GrantMenuTrigger({
  grant,
  handlers,
}: {
  grant: DownstreamGrant
  handlers: GrantHandlers
}) {
  const { t } = handlers
  const registerTrigger = handlers.registerTrigger
  const triggerRef = useRef<HTMLButtonElement>(null)
  useEffect(() => {
    return registerTrigger(grant.id, triggerRef.current)
  }, [grant.id, registerTrigger])
  return (
    <DropdownMenu modal={false}>
      <DropdownMenuTrigger asChild>
        <MenuTriggerButton
          aria-label={`${t('actions')} ${grant.client_name}`}
          data-theme="dark"
          ref={triggerRef}
        />
      </DropdownMenuTrigger>
      <DropdownMenuPortal>
        <DropdownMenuContent
          data-theme="dark"
          onContextMenu={(event) => event.stopPropagation()}
        >
          <GrantMenuItems
            Item={DropdownMenuItem}
            grant={grant}
            handlers={handlers}
          />
        </DropdownMenuContent>
      </DropdownMenuPortal>
    </DropdownMenu>
  )
}

function samePolicy(left: GrantPolicy, right: GrantPolicy): boolean {
  const leftAll = left.all_services === true
  const rightAll = right.all_services === true
  if (leftAll !== rightAll) return false
  if (leftAll) return true
  const normalize = (policy: GrantPolicy) =>
    policy.servers
      .map((selection) =>
        selection.mode === 'service'
          ? `s:${selection.server_id}`
          : `t:${selection.server_id}:${[...selection.tools].sort().join(',')}`,
      )
      .sort()
      .join('|')
  return normalize(left) === normalize(right)
}

function GrantDetailsDialog({
  action,
  bulkPending,
  grant,
  onClose,
  onCloseAutoFocus,
  onRefresh,
}: {
  action: ReturnType<typeof useAsyncAction>
  bulkPending: boolean
  grant: DownstreamGrant
  onClose: () => void
  onCloseAutoFocus?: ComponentProps<typeof DialogContent>['onCloseAutoFocus']
  onRefresh: () => Promise<unknown>
}) {
  const { t, locale } = useLocale()
  const { notifyApiError, notifySuccess } = useNotifier()
  const narrow = useMutation(downstreamNarrowMutation())
  const catalog = useMutation(downstreamCatalogMutation())
  const key = `mcp-grant:${grant.id}`
  const pending = action.isPending(key) || bulkPending
  const saving = action.pendingOrigin(key) === 'save'
  const editable = !!grant.policy
  const dynamic = grant.policy?.all_services === true
  const servers = dynamic
    ? (grant.services ?? []).map((service) => ({
        selection: {
          mode: 'service' as const,
          server_id: service.server_id,
        },
        name: service.name,
      }))
    : (grant.policy?.servers ?? []).map((selection) => ({
        selection,
        name: grantServiceName(grant, selection.server_id),
      }))
  const hasWholeService = servers.some(
    (service) => service.selection.mode === 'service',
  )
  const [choices, setChoices] = useState<Record<string, ServiceChoice | null>>(
    () =>
      Object.fromEntries(
        servers.map(({ selection }) => [
          selection.server_id,
          selection.mode === 'service'
            ? { mode: 'service' as const }
            : { mode: 'tools' as const, tools: [...selection.tools] },
        ]),
      ),
  )
  const [catalogs, setCatalogs] = useState<Record<string, CatalogState>>(() =>
    Object.fromEntries(
      servers.map(({ selection }) => [
        selection.server_id,
        selection.mode === 'tools'
          ? { status: 'loaded' as const, tools: [...selection.tools] }
          : idleCatalog,
      ]),
    ),
  )
  const [expanded, setExpanded] = useState<Record<string, boolean>>({})
  const catalogTokens = useRef(new Map<string, number>())
  useEffect(
    () => () => {
      for (const [serverId, token] of catalogTokens.current) {
        catalogTokens.current.set(serverId, token + 1)
      }
    },
    [],
  )

  async function loadTools(serverId: string) {
    const current = catalogs[serverId]
    if (current?.status === 'loading' || current?.status === 'loaded') return
    const grantId = grant.id
    const token = (catalogTokens.current.get(serverId) ?? 0) + 1
    catalogTokens.current.set(serverId, token)
    setCatalogs((state) => ({
      ...state,
      [serverId]: { status: 'loading', tools: state[serverId]?.tools ?? [] },
    }))
    try {
      const result = await catalog.mutateAsync({
        body: { grant_id: grantId, server_id: serverId },
      })
      if (catalogTokens.current.get(serverId) !== token) return
      setCatalogs((state) => ({
        ...state,
        [serverId]: { status: 'loaded', tools: result.tools },
      }))
      setChoices((state) => {
        const existing = state[serverId]
        if (!existing || existing.mode !== 'tools') return state
        const tools = existing.tools.filter((tool) =>
          result.tools.includes(tool),
        )
        if (tools.length === 0) return { ...state, [serverId]: null }
        if (tools.length === existing.tools.length) return state
        return { ...state, [serverId]: { mode: 'tools', tools } }
      })
    } catch {
      if (catalogTokens.current.get(serverId) !== token) return
      setCatalogs((state) => ({
        ...state,
        [serverId]: {
          status: 'error',
          tools: state[serverId]?.tools ?? [],
        },
      }))
    }
  }

  function toggleExpanded(serverId: string) {
    const opening = !expanded[serverId]
    setExpanded((state) => ({ ...state, [serverId]: !state[serverId] }))
    if (
      opening &&
      (!catalogs[serverId] || catalogs[serverId].status === 'idle')
    ) {
      void loadTools(serverId)
    }
  }

  const policy: GrantPolicy = {
    servers: servers.flatMap<GrantServerSelection>(({ selection }) => {
      const choice = choices[selection.server_id]
      if (!choice) return []
      if (choice.mode === 'service') {
        return [{ mode: 'service' as const, server_id: selection.server_id }]
      }
      if (choice.tools.length === 0) return []
      return [
        {
          mode: 'tools' as const,
          server_id: selection.server_id,
          tools: [...choice.tools].sort(),
        },
      ]
    }),
    all_services: false,
  }
  const unchanged = !grant.policy || samePolicy(policy, grant.policy)
  const empty = policy.servers.length === 0
  const hasEmptyToolsRow = servers.some(({ selection }) => {
    const choice = choices[selection.server_id]
    return choice?.mode === 'tools' && choice.tools.length === 0
  })
  const source = grantSourceHost(grant)

  async function submit() {
    const body = { id: grant.id, policy }
    try {
      const result = await action.run(
        key,
        async () => {
          await narrow.mutateAsync({ body })
          await onRefresh()
        },
        'save',
      )
      if (result.executed) {
        notifySuccess(t('saved'))
        onClose()
      }
    } catch (cause) {
      notifyApiError(cause)
    }
  }

  return (
    <Dialog
      onOpenChange={(open) => {
        if (!open && !pending) onClose()
      }}
      open
    >
      <DialogContent
        className="max-h-[min(88dvh,44rem)] overflow-hidden sm:max-w-[min(calc(100vw_-_2rem),36rem)]"
        onCloseAutoFocus={onCloseAutoFocus}
        onEscapeKeyDown={(event) => {
          if (pending) event.preventDefault()
        }}
        onInteractOutside={(event) => {
          if (pending) event.preventDefault()
        }}
      >
        <DialogHeader>
          <DialogTitle>
            {t('grantDetails')} · {grant.client_name}
          </DialogTitle>
        </DialogHeader>
        <div className="grid min-h-0 gap-3 overflow-y-auto pr-1">
          {!editable ? (
            <GrantDetails grant={grant} />
          ) : (
            <>
              {source && (
                <p className="text-sm break-all" dir="ltr">
                  {source}
                </p>
              )}
              {dynamic && (
                <p className="text-sm text-muted-foreground">
                  {t('grantDynamicActive')}
                </p>
              )}
              {hasWholeService && !dynamic && (
                <p className="text-sm text-muted-foreground">
                  {t('grantWholeServiceFuture')}
                </p>
              )}
              <p className="text-sm text-muted-foreground">
                {t(dynamic ? 'grantDynamicEditHint' : 'grantEditHint')}
              </p>
              <ul className="min-w-0 divide-y overflow-hidden rounded-md border">
                {servers.map(({ selection, name }) => (
                  <GrantServiceRow
                    catalog={catalogs[selection.server_id] ?? idleCatalog}
                    choice={choices[selection.server_id] ?? null}
                    disabled={pending}
                    expanded={expanded[selection.server_id] ?? false}
                    key={selection.server_id}
                    onChange={(choice) =>
                      setChoices((state) => ({
                        ...state,
                        [selection.server_id]: choice,
                      }))
                    }
                    onLoadTools={() => void loadTools(selection.server_id)}
                    onToggleExpanded={() => toggleExpanded(selection.server_id)}
                    service={{
                      server_id: selection.server_id,
                      name,
                    }}
                    showModeActions
                    wholeAllowed={dynamic || selection.mode === 'service'}
                  />
                ))}
              </ul>
              {(empty || hasEmptyToolsRow) && (
                <p className="text-sm text-destructive" role="alert">
                  {t('grantEditEmpty')}
                </p>
              )}
              {narrow.isError && (
                <p className="text-sm text-destructive" role="alert">
                  {t('grantError')}
                </p>
              )}
              <div className="flex justify-end gap-3">
                <Button
                  disabled={pending}
                  onClick={onClose}
                  type="button"
                  variant="outline"
                >
                  {t('cancel')}
                </Button>
                <Button
                  disabled={pending || empty || unchanged || hasEmptyToolsRow}
                  loading={saving}
                  onClick={() => void submit()}
                  type="button"
                >
                  {t('save')}
                </Button>
              </div>
            </>
          )}
          <details className="grid gap-1 text-sm">
            <summary className="cursor-pointer font-medium">
              {t('grantDetailsTechnical')}
            </summary>
            <dl className="grid gap-1 whitespace-normal [overflow-wrap:anywhere]">
              {editable && (
                <>
                  <dt className="font-medium">{t('grantCallback')}</dt>
                  <dd dir="ltr">{grant.redirect_uri}</dd>
                  <dt className="mt-1 font-medium">{t('grantResource')}</dt>
                  <dd dir="ltr">{grant.resource}</dd>
                  <dt className="mt-1 font-medium">{t('grantExpires')}</dt>
                  <dd>{grantTime(grant.expires_at, locale)}</dd>
                </>
              )}
              <dt className="mt-1 font-medium">{t('grantRequestedScope')}</dt>
              <dd dir="ltr">{grant.requested_scope}</dd>
              <dt className="mt-1 font-medium">{t('grantActualScope')}</dt>
              <dd dir="ltr">{grant.scope}</dd>
            </dl>
          </details>
        </div>
      </DialogContent>
    </Dialog>
  )
}

export function McpGrantsPage() {
  const { t, locale } = useLocale()
  const { notifyApiError, notifySuccess } = useNotifier()
  const list = useQuery({
    ...downstreamListOptions(),
    refetchOnWindowFocus: true,
  })
  const remove = useMutation(downstreamRemoveMutation())
  const action = useAsyncAction()
  const [search, setSearch] = useState('')
  const [first, setFirst] = useState(0)
  const [rowsPerPage, setRowsPerPage] = useStoredPageSize(
    'mcp-grants',
    10,
    STANDARD_PAGE_SIZE_OPTIONS,
  )
  const [selectedIds, setSelectedIds] = useState<string[]>([])
  const [details, setDetails] = useState<DownstreamGrant | null>(null)
  const [revokeTargets, setRevokeTargets] = useState<DownstreamGrant[] | null>(
    null,
  )
  const triggerElementsRef = useRef(new Map<string, Set<HTMLButtonElement>>())
  const returnFocusRef = useRef<(() => void) | null>(null)
  const bulkRevokeRef = useRef<HTMLButtonElement>(null)
  const searchRef = useRef<HTMLInputElement>(null)
  const registerTrigger = useCallback(
    (grantId: string, element: HTMLButtonElement | null) => {
      if (!element) return () => {}
      const elements =
        triggerElementsRef.current.get(grantId) ?? new Set<HTMLButtonElement>()
      elements.add(element)
      triggerElementsRef.current.set(grantId, elements)
      return () => {
        elements.delete(element)
        if (elements.size === 0) triggerElementsRef.current.delete(grantId)
      }
    },
    [],
  )

  function focusSearch(): void {
    if (searchRef.current?.isConnected) searchRef.current.focus()
  }

  function focusGrantTrigger(grantId: string): void {
    const candidates = [
      ...(triggerElementsRef.current.get(grantId) ?? []),
    ].filter(isVisibleElement)
    const target = candidates[0]
    if (target) target.focus()
    else focusSearch()
  }

  function focusBulkTrigger(): void {
    const bulk = bulkRevokeRef.current
    if (bulk && isVisibleElement(bulk)) bulk.focus()
    else focusSearch()
  }

  function restoreFocus(event: { preventDefault: () => void }): void {
    event.preventDefault()
    const restore = returnFocusRef.current
    if (restore) restore()
    else focusSearch()
  }

  const grants = useMemo(() => list.data?.grants ?? [], [list.data])
  const filtered = useMemo(() => {
    const query = search.trim().toLowerCase()
    if (!query) return grants
    return grants.filter((grant) => {
      const haystack = [
        grant.client_name,
        grant.client_id,
        grant.redirect_uri,
        grant.resource,
        grant.scope,
        ...(grant.services?.map((service) => service.name) ?? []),
      ]
        .join('\n')
        .toLowerCase()
      return haystack.includes(query)
    })
  }, [grants, search])

  useEffect(() => {
    if (filtered.length > 0 && first >= filtered.length) {
      setFirst(mcpLastPageFirst(filtered.length, rowsPerPage))
    }
  }, [filtered.length, first, rowsPerPage])

  useEffect(() => {
    setSelectedIds((current) =>
      current.filter((id) => grants.some((grant) => grant.id === id)),
    )
  }, [grants])

  const pageGrants = filtered.slice(first, first + rowsPerPage)
  const bulkPending = action.isPending('mcp-grant-bulk')
  const revokeKey =
    revokeTargets?.length === 1
      ? `mcp-grant:${revokeTargets[0]?.id}`
      : 'mcp-grant-bulk'
  const revokePending = revokeTargets
    ? action.isPending(revokeKey) || bulkPending
    : false

  const handlers: GrantHandlers = {
    onDetails: (grant) => {
      returnFocusRef.current = () => focusGrantTrigger(grant.id)
      setDetails(grant)
    },
    onRevoke: (grant) => {
      returnFocusRef.current = () => focusGrantTrigger(grant.id)
      remove.reset()
      setRevokeTargets([grant])
    },
    pending: (grant) =>
      action.isPending(`mcp-grant:${grant.id}`) || bulkPending,
    registerTrigger,
    t,
  }

  async function revoke() {
    if (!revokeTargets) return
    const ids = revokeTargets.map((grant) => grant.id)
    const body = { ids }
    try {
      const result = await action.run(
        revokeKey,
        async () => {
          await remove.mutateAsync({ body })
          await list.refetch()
        },
        'revoke',
      )
      if (result.executed) {
        setSelectedIds((current) => current.filter((id) => !ids.includes(id)))
        setRevokeTargets(null)
        notifySuccess(t('grantRevoke'))
      }
    } catch (cause) {
      notifyApiError(cause)
    }
  }

  const disabledError =
    list.error &&
    typeof list.error === 'object' &&
    'error' in list.error &&
    list.error.error === 'disabled'

  if (disabledError) {
    return (
      <section className="grid min-w-0 gap-3">
        <EmptyState density="compact">{t('grantEmpty')}</EmptyState>
      </section>
    )
  }

  const columns: Array<DataTableColumnDef<DownstreamGrant>> = [
    {
      id: 'select',
      header: () => (
        <Checkbox
          aria-label={t('grantSelectAllGrants')}
          checked={
            pageGrants.length > 0 &&
            pageGrants.every((grant) => selectedIds.includes(grant.id))
          }
          disabled={pageGrants.length === 0 || bulkPending}
          onChange={(event) =>
            setSelectedIds((current) => {
              const pageIds = pageGrants.map((grant) => grant.id)
              return event.target.checked
                ? [...new Set([...current, ...pageIds])]
                : current.filter((id) => !pageIds.includes(id))
            })
          }
        />
      ),
      cell: ({ row }) => (
        <Checkbox
          aria-label={`${t('grantSelectGrant')}: ${row.original.client_name}`}
          checked={selectedIds.includes(row.original.id)}
          disabled={bulkPending}
          onChange={(event) =>
            setSelectedIds((current) =>
              event.target.checked
                ? [...current, row.original.id]
                : current.filter((id) => id !== row.original.id),
            )
          }
        />
      ),
    },
    {
      id: 'app',
      header: t('grantApp'),
      cell: ({ row }) => {
        const source = grantSourceHost(row.original)
        return (
          <ClientIdentity
            name={row.original.client_name}
            host={source ?? undefined}
          />
        )
      },
    },
    {
      id: 'authorized',
      header: t('grantAuthorizedAt'),
      cell: ({ row }) => grantTime(row.original.authorized_at, locale),
    },
    {
      id: 'lastUsed',
      header: t('grantLastUsedAt'),
      cell: ({ row }) =>
        row.original.last_used_at
          ? grantTime(row.original.last_used_at, locale)
          : t('grantNeverUsed'),
    },
    {
      id: 'expires',
      header: t('grantExpires'),
      cell: ({ row }) => grantTime(row.original.expires_at, locale),
    },
    {
      id: 'actions',
      header: () => <span className="sr-only">{t('actions')}</span>,
      cell: ({ row }) => (
        <div className="flex justify-end">
          <GrantMenuTrigger grant={row.original} handlers={handlers} />
        </div>
      ),
    },
  ]

  return (
    <AuthorizedApps
      label={t('grantList')}
      filters={
        <Input
          aria-label={t('grantSearchPlaceholder')}
          className="min-w-48 flex-1 sm:max-w-xs"
          onChange={(event) => {
            setSearch(event.currentTarget.value)
            setFirst(0)
          }}
          placeholder={t('grantSearchPlaceholder')}
          ref={searchRef}
          type="search"
          value={search}
        />
      }
      actions={
        <>
          {selectedIds.length > 0 && (
            <Button
              disabled={bulkPending}
              onClick={() => {
                returnFocusRef.current = focusBulkTrigger
                remove.reset()
                setRevokeTargets(
                  grants.filter((grant) => selectedIds.includes(grant.id)),
                )
              }}
              ref={bulkRevokeRef}
              type="button"
              variant="outline"
            >
              {t('grantRevokeSelected')}
            </Button>
          )}
          <Button
            disabled={list.isFetching}
            loading={list.isFetching && !list.isPending}
            onClick={() => list.refetch()}
            type="button"
            variant="outline"
          >
            {t(list.isError ? 'retry' : 'refresh')}
          </Button>
        </>
      }
    >
      {list.isError ? (
        <ErrorState
          action={
            <Button
              onClick={() => list.refetch()}
              type="button"
              variant="outline"
            >
              {t('retry')}
            </Button>
          }
          density="compact"
        >
          {t('grantError')}
        </ErrorState>
      ) : (
        <>
          <DataTable<DownstreamGrant>
            busy={list.isFetching && !list.isPending}
            columns={columns}
            data={pageGrants}
            emptyLabel={t('grantEmpty')}
            getRowId={(grant) => grant.id}
            label={t('grantList')}
            loading={list.isPending}
            renderCard={(grant) => (
              <GrantRowMenu grant={grant} handlers={handlers}>
                <article className="grid min-w-0 gap-2 rounded-lg border bg-card p-3">
                  <div className="flex min-w-0 items-start gap-2">
                    <Checkbox
                      aria-label={`${t('grantSelectGrant')}: ${grant.client_name}`}
                      checked={selectedIds.includes(grant.id)}
                      disabled={bulkPending}
                      onChange={(event) =>
                        setSelectedIds((current) =>
                          event.target.checked
                            ? [...current, grant.id]
                            : current.filter((id) => id !== grant.id),
                        )
                      }
                    />
                    <div className="grid min-w-0 flex-1 gap-0.5">
                      <ClientIdentity
                        name={grant.client_name}
                        host={grantSourceHost(grant) ?? undefined}
                      />
                      <span className="text-xs text-muted-foreground">
                        {t('grantAuthorizedAt')}:{' '}
                        {grantTime(grant.authorized_at, locale)}
                      </span>
                      <span className="text-xs text-muted-foreground">
                        {t('grantLastUsedAt')}:{' '}
                        {grant.last_used_at
                          ? grantTime(grant.last_used_at, locale)
                          : t('grantNeverUsed')}
                      </span>
                      <span className="text-xs text-muted-foreground">
                        {t('grantExpires')}:{' '}
                        {grantTime(grant.expires_at, locale)}
                      </span>
                    </div>
                    <GrantMenuTrigger grant={grant} handlers={handlers} />
                  </div>
                </article>
              </GrantRowMenu>
            )}
            wrapRow={(grant, rowElement) => (
              <GrantRowMenu grant={grant} handlers={handlers}>
                {rowElement}
              </GrantRowMenu>
            )}
          />
          <TablePagination
            first={first}
            onChange={(change) => {
              setFirst(change.first)
              setRowsPerPage(change.rows)
            }}
            pageSizeOptions={STANDARD_PAGE_SIZE_OPTIONS}
            rows={rowsPerPage}
            total={filtered.length}
          />
        </>
      )}

      {details && (
        <GrantDetailsDialog
          action={action}
          bulkPending={bulkPending}
          grant={details}
          key={details.id}
          onClose={() => setDetails(null)}
          onCloseAutoFocus={restoreFocus}
          onRefresh={async () => {
            await list.refetch()
          }}
        />
      )}

      <ConfirmDialog
        title={t('grantRevoke')}
        description={
          revokeTargets && revokeTargets.length > 1
            ? t('grantRevokeSelectedConfirm')
            : t('grantConfirm')
        }
        destructive
        open={revokeTargets !== null}
        pending={revokePending}
        onCloseAutoFocus={restoreFocus}
        onOpenChange={(open) => {
          if (!open && !revokePending) setRevokeTargets(null)
        }}
        cancelLabel={t('cancel')}
        confirmLabel={t('grantRevoke')}
        onConfirm={() => void revoke()}
      >
        {revokeTargets?.map((grant) => (
          <GrantDetails grant={grant} key={grant.id} />
        ))}
        {remove.isError && <p role="alert">{t('grantError')}</p>}
      </ConfirmDialog>
    </AuthorizedApps>
  )
}
