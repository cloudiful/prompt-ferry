import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ComponentProps,
} from 'react'
import { useMutation, useQuery } from '@tanstack/react-query'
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
import { Ban, Eye, LoaderCircle, SlidersHorizontal } from 'lucide-react'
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
  const selections = grant.policy?.servers ?? []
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
      {grant.policy && grant.policy.servers.length > 0 ? (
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
  onNarrow: (grant: DownstreamGrant) => void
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
      {grant.policy && (
        <Item disabled={pending} onSelect={() => handlers.onNarrow(grant)}>
          <SlidersHorizontal aria-hidden="true" className="size-4" />
          {t('grantNarrowTitle')}
        </Item>
      )}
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
    <ContextMenu>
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
    <DropdownMenu>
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

type NarrowRow = {
  server_id: string
  name: string
  mode: 'service' | 'tools'
  originalMode: 'service' | 'tools'
  kept: boolean
  allTools: string[]
  selectedTools: string[]
}

function NarrowServiceRow({
  grantId,
  row,
  pending,
  onKept,
  onMode,
  onTool,
}: {
  grantId: string
  row: NarrowRow
  pending: boolean
  onKept: (kept: boolean) => void
  onMode: (mode: 'service' | 'tools') => void
  onTool: (tool: string, selected: boolean) => void
}) {
  const { t } = useLocale()
  const catalog = useMutation(downstreamCatalogMutation())
  const loadingRef = useRef(false)
  const [catalogTools, setCatalogTools] = useState<string[]>([])
  const [catalogLoading, setCatalogLoading] = useState(false)
  const [catalogError, setCatalogError] = useState(false)
  const [catalogLoaded, setCatalogLoaded] = useState(false)

  async function loadCatalogTools() {
    if (loadingRef.current) return
    loadingRef.current = true
    setCatalogLoading(true)
    setCatalogError(false)
    try {
      const result = await catalog.mutateAsync({
        body: { grant_id: grantId, server_id: row.server_id },
      })
      setCatalogTools(result.tools)
      setCatalogLoaded(true)
    } catch {
      setCatalogError(true)
    } finally {
      loadingRef.current = false
      setCatalogLoading(false)
    }
  }

  function maybeLoadCatalog() {
    if (row.originalMode === 'service' && !catalogLoaded && !catalogLoading) {
      void loadCatalogTools()
    }
  }

  const tools = row.originalMode === 'tools' ? row.allTools : catalogTools
  return (
    <fieldset className="grid min-w-0 gap-2 rounded-md border p-3">
      <legend className="sr-only">{row.name}</legend>
      <label className="flex min-w-0 items-start gap-2">
        <Checkbox
          aria-label={row.name}
          checked={row.kept}
          disabled={pending}
          onChange={(event) => {
            onKept(event.target.checked)
            if (event.target.checked && row.mode === 'tools') maybeLoadCatalog()
          }}
        />
        <span className="min-w-0">
          <span className="block break-words font-medium">{row.name}</span>
          <span className="block text-xs text-muted-foreground">
            {row.mode === 'service'
              ? t('grantWholeService')
              : t('grantSpecificTools')}
          </span>
        </span>
      </label>
      {row.kept && row.originalMode === 'service' && (
        <div
          aria-label={row.name}
          className="flex flex-wrap gap-2 pl-7"
          role="group"
        >
          <Button
            aria-pressed={row.mode === 'service'}
            disabled={pending}
            onClick={() => onMode('service')}
            type="button"
            variant={row.mode === 'service' ? 'primary' : 'outline'}
          >
            {t('grantWholeService')}
          </Button>
          <Button
            aria-pressed={row.mode === 'tools'}
            disabled={pending}
            onClick={() => {
              onMode('tools')
              maybeLoadCatalog()
            }}
            type="button"
            variant={row.mode === 'tools' ? 'primary' : 'outline'}
          >
            {t('grantSpecificTools')}
          </Button>
        </div>
      )}
      {row.kept && row.mode === 'tools' && (
        <div className="grid gap-1 pl-7">
          {catalogLoading && (
            <p className="flex items-center gap-2 text-sm" role="status">
              <LoaderCircle
                aria-hidden="true"
                className="size-4 animate-spin"
              />
              {t('loadingTools')}
            </p>
          )}
          {catalogError && !catalogLoading && (
            <div className="flex flex-wrap items-center gap-2">
              <p className="text-sm text-destructive" role="alert">
                {t('grantToolsLoadFailed')}
              </p>
              <Button
                disabled={pending}
                onClick={() => void loadCatalogTools()}
                type="button"
                variant="outline"
              >
                {t('retry')}
              </Button>
            </div>
          )}
          {!(catalogLoading || catalogError) &&
            (tools.length === 0 ? (
              <p className="text-sm text-muted-foreground">{t('mcpNoTools')}</p>
            ) : (
              tools.map((tool) => (
                <label className="flex min-w-0 items-start gap-2" key={tool}>
                  <Checkbox
                    aria-label={tool}
                    checked={row.selectedTools.includes(tool)}
                    disabled={pending}
                    onChange={(event) => onTool(tool, event.target.checked)}
                  />
                  <span className="min-w-0 break-all font-mono text-sm">
                    {tool}
                  </span>
                </label>
              ))
            ))}
        </div>
      )}
    </fieldset>
  )
}

function narrowPolicy(rows: NarrowRow[]): GrantPolicy {
  const servers: GrantServerSelection[] = rows
    .filter((row) => row.kept)
    .map((row) =>
      row.mode === 'service'
        ? { mode: 'service' as const, server_id: row.server_id }
        : {
            mode: 'tools' as const,
            server_id: row.server_id,
            tools: [...row.selectedTools].sort(),
          },
    )
    .filter(
      (selection) => selection.mode === 'service' || selection.tools.length > 0,
    )
  return { servers }
}

function samePolicy(left: GrantPolicy, right: GrantPolicy): boolean {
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

function NarrowGrantDialog({
  action,
  bulkPending,
  grant,
  onClose,
  onCloseAutoFocus,
  onDone,
}: {
  action: ReturnType<typeof useAsyncAction>
  bulkPending: boolean
  grant: DownstreamGrant
  onClose: () => void
  onCloseAutoFocus?: ComponentProps<typeof DialogContent>['onCloseAutoFocus']
  onDone: () => void
}) {
  const { t } = useLocale()
  const { notifyApiError, notifySuccess } = useNotifier()
  const narrow = useMutation(downstreamNarrowMutation())
  const key = `mcp-grant:${grant.id}`
  const pending = action.isPending(key) || bulkPending
  const [rows, setRows] = useState<NarrowRow[]>(() =>
    (grant.policy?.servers ?? []).map((selection) => ({
      server_id: selection.server_id,
      name: grantServiceName(grant, selection.server_id),
      mode: selection.mode,
      originalMode: selection.mode,
      kept: true,
      allTools: selection.mode === 'tools' ? [...selection.tools] : [],
      selectedTools: selection.mode === 'tools' ? [...selection.tools] : [],
    })),
  )
  const policy = narrowPolicy(rows)
  const unchanged = grant.policy ? samePolicy(policy, grant.policy) : true
  const empty = policy.servers.length === 0
  const hasEmptyToolsRow = rows.some(
    (row) => row.kept && row.mode === 'tools' && row.selectedTools.length === 0,
  )

  async function submit() {
    const body = { id: grant.id, policy }
    try {
      const result = await action.run(
        key,
        async () => {
          await narrow.mutateAsync({ body })
        },
        'narrow',
      )
      if (result.executed) {
        notifySuccess(t('saved'))
        onDone()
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
            {t('grantNarrowTitle')} · {grant.client_name}
          </DialogTitle>
        </DialogHeader>
        <div className="grid min-h-0 gap-3 overflow-y-auto pr-1">
          <p className="text-sm text-muted-foreground">
            {t('grantNarrowHint')}
          </p>
          {rows.map((row, index) => (
            <NarrowServiceRow
              grantId={grant.id}
              key={row.server_id}
              onKept={(kept) =>
                setRows((current) =>
                  current.map((item, itemIndex) =>
                    itemIndex === index ? { ...item, kept } : item,
                  ),
                )
              }
              onMode={(mode) =>
                setRows((current) =>
                  current.map((item, itemIndex) =>
                    itemIndex === index ? { ...item, mode } : item,
                  ),
                )
              }
              onTool={(tool, selected) =>
                setRows((current) =>
                  current.map((item, itemIndex) =>
                    itemIndex === index
                      ? {
                          ...item,
                          selectedTools: selected
                            ? [...item.selectedTools, tool]
                            : item.selectedTools.filter(
                                (name) => name !== tool,
                              ),
                        }
                      : item,
                  ),
                )
              }
              pending={pending}
              row={row}
            />
          ))}
          {(empty || hasEmptyToolsRow) && (
            <p className="text-sm text-destructive" role="alert">
              {t('grantNarrowEmpty')}
            </p>
          )}
          {!empty && unchanged && (
            <p className="text-sm text-muted-foreground">
              {t('grantNarrowUnchanged')}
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
              loading={pending}
              onClick={() => void submit()}
              type="button"
            >
              {t('grantNarrowTitle')}
            </Button>
          </div>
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
  const [narrowing, setNarrowing] = useState<DownstreamGrant | null>(null)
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
    onNarrow: (grant) => {
      returnFocusRef.current = () => focusGrantTrigger(grant.id)
      setNarrowing(grant)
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
          <div className="grid min-w-0 gap-0.5">
            <span className="break-words font-medium">
              <bdi>{row.original.client_name}</bdi>
            </span>
            {source && (
              <span
                className="break-all text-xs text-muted-foreground"
                dir="ltr"
              >
                {source}
              </span>
            )}
          </div>
        )
      },
    },
    {
      id: 'services',
      header: t('grantServices'),
      cell: ({ row }) => <GrantPolicySummary grant={row.original} />,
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
    <section
      className="grid min-w-0 gap-3"
      data-foundation-route-id="R-MCP-GRANTS"
    >
      <div className="flex min-w-0 flex-wrap items-center gap-2">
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
      </div>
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
                      <span className="break-words font-medium">
                        <bdi>{grant.client_name}</bdi>
                      </span>
                      {grantSourceHost(grant) && (
                        <span
                          className="break-all text-xs text-muted-foreground"
                          dir="ltr"
                        >
                          {grantSourceHost(grant)}
                        </span>
                      )}
                      <GrantPolicySummary grant={grant} />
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

      <Dialog
        onOpenChange={(open) => {
          if (!open) setDetails(null)
        }}
        open={details !== null}
      >
        <DialogContent
          className="sm:max-w-[min(calc(100vw_-_2rem),32rem)]"
          onCloseAutoFocus={restoreFocus}
        >
          <DialogHeader>
            <DialogTitle>{t('grantDetails')}</DialogTitle>
          </DialogHeader>
          {details && <GrantDetails grant={details} />}
          {details && (
            <details className="grid gap-1 text-sm">
              <summary className="cursor-pointer font-medium">
                {t('grantDetailsTechnical')}
              </summary>
              <dl className="grid gap-1 whitespace-normal [overflow-wrap:anywhere]">
                <dt className="font-medium">{t('grantRequestedScope')}</dt>
                <dd dir="ltr">{details.requested_scope}</dd>
                <dt className="mt-1 font-medium">{t('grantActualScope')}</dt>
                <dd dir="ltr">{details.scope}</dd>
              </dl>
            </details>
          )}
        </DialogContent>
      </Dialog>

      {narrowing && (
        <NarrowGrantDialog
          action={action}
          bulkPending={bulkPending}
          grant={narrowing}
          key={narrowing.id}
          onClose={() => setNarrowing(null)}
          onCloseAutoFocus={restoreFocus}
          onDone={() => {
            setNarrowing(null)
            void list.refetch()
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
    </section>
  )
}
