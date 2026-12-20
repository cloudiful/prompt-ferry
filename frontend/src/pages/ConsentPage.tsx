import { useEffect, useId, useRef, useState } from 'react'
import { useSearchParams } from 'react-router'
import { useMutation } from '@tanstack/react-query'
import { Badge, Button, Checkbox } from '@cloudiful/ui/controls'
import { ChevronDown, ChevronRight, LoaderCircle } from 'lucide-react'
import type {
  ConsentDetails,
  GrantPolicy,
  GrantServerSelection,
} from '@/generated/admin-api'
import {
  downstreamCatalogMutation,
  downstreamDetailsMutation,
  downstreamDecideMutation,
} from '@/generated/admin-api/@tanstack/react-query.gen'
import { useLocale } from '@/lib/i18n'
import { useSessionStore } from '@/lib/session'
import { useAsyncAction } from '@/lib/use-async-action'

export function ConsentPage() {
  const [params] = useSearchParams()
  const requests = params.getAll('request')
  const request =
    requests.length === 1 && window.top === window.self
      ? (requests[0] ?? '')
      : ''
  const { t } = useLocale()
  return (
    <main className="mx-auto grid max-w-xl scroll-pb-28 gap-3 px-5 pt-5 pb-28 sm:py-8">
      {request ? (
        <Consent key={request} request={request} />
      ) : (
        <>
          <h1 className="text-xl font-semibold">{t('grantTitle')}</h1>
          <p role="alert">{t('grantExpired')}</p>
        </>
      )}
    </main>
  )
}

type ServiceChoice = { mode: 'service' } | { mode: 'tools'; tools: string[] }

type CatalogState = {
  status: 'idle' | 'loading' | 'loaded' | 'error'
  tools: string[]
}

const idleCatalog: CatalogState = { status: 'idle', tools: [] }

function clientSourceHost(clientId: string): string | null {
  try {
    const url = new URL(clientId)
    if (url.protocol === 'https:' && !url.username && !url.password) {
      return url.host
    }
  } catch {
    return null
  }
  return null
}

function resourceName(resource: string): string | null {
  try {
    const path = new URL(resource).pathname.replace(/\/+$/, '')
    const segment = path.split('/').filter(Boolean).pop()
    if (!segment || segment === 'mcp') return null
    return decodeURIComponent(segment)
  } catch {
    return null
  }
}

function ConsentServiceRow({
  service,
  choice,
  catalog,
  expanded,
  showHistory,
  existingSummary,
  disabled,
  onChange,
  onToggleExpanded,
  onLoadTools,
}: {
  service: { server_id: string; name: string }
  choice: ServiceChoice | null
  catalog: CatalogState
  expanded: boolean
  showHistory: boolean
  existingSummary: string | null
  disabled: boolean
  onChange: (choice: ServiceChoice | null) => void
  onToggleExpanded: () => void
  onLoadTools: () => void
}) {
  const { t } = useLocale()
  const panelId = useId()
  const checkboxRef = useRef<HTMLInputElement>(null)
  const whole = choice?.mode === 'service'
  const selectedTools = choice?.mode === 'tools' ? choice.tools : []
  const mixed = choice?.mode === 'tools' && choice.tools.length > 0
  const summary = whole
    ? t('grantWholeService')
    : mixed
      ? selectedTools.length === 1
        ? t('grantToolCountOne')
        : t('grantToolCount', { count: selectedTools.length })
      : null

  useEffect(() => {
    if (checkboxRef.current) checkboxRef.current.indeterminate = mixed
  }, [mixed])

  function toggleTool(tool: string, checked: boolean) {
    if (choice?.mode === 'service') {
      const remaining = catalog.tools.filter((name) => name !== tool)
      onChange(
        remaining.length > 0 ? { mode: 'tools', tools: remaining } : null,
      )
      return
    }
    const current = choice?.mode === 'tools' ? choice.tools : []
    const next = checked
      ? current.includes(tool)
        ? current
        : [...current, tool]
      : current.filter((name) => name !== tool)
    onChange(next.length > 0 ? { mode: 'tools', tools: next } : null)
  }

  return (
    <li className="min-w-0">
      <div className="flex min-w-0 items-center gap-2 px-3">
        <label className="flex min-h-10 min-w-0 flex-1 cursor-pointer items-center gap-2 py-1.5">
          <Checkbox
            checked={whole}
            disabled={disabled}
            onChange={() =>
              onChange(whole || mixed ? null : { mode: 'service' })
            }
            ref={checkboxRef}
          />
          <span className="grid min-w-0 gap-0.5">
            <span className="min-w-0 break-words font-medium">
              {service.name}
            </span>
            {showHistory && (
              <span className="flex min-w-0 flex-wrap items-center gap-1">
                {existingSummary ? (
                  <>
                    <Badge tone="neutral">{t('grantAlreadyAuthorized')}</Badge>
                    <span className="min-w-0 break-words text-xs text-muted-foreground">
                      {existingSummary}
                    </span>
                  </>
                ) : (
                  <Badge tone="success">{t('grantNewService')}</Badge>
                )}
              </span>
            )}
          </span>
        </label>
        <div className="flex shrink-0 items-center gap-1">
          {summary && (
            <span className="text-right text-xs text-muted-foreground sm:text-sm">
              {summary}
            </span>
          )}
          <Button
            aria-controls={panelId}
            aria-expanded={expanded}
            aria-label={t(
              expanded ? 'grantCollapseTools' : 'grantExpandTools',
              { name: service.name },
            )}
            className="size-10 min-h-10 min-w-10 shrink-0 p-0"
            disabled={disabled}
            onClick={onToggleExpanded}
            type="button"
            variant="ghost"
          >
            {expanded ? (
              <ChevronDown aria-hidden="true" className="size-4" />
            ) : (
              <ChevronRight aria-hidden="true" className="size-4" />
            )}
          </Button>
        </div>
      </div>
      {expanded && (
        <div className="border-t px-3 py-2" id={panelId}>
          {catalog.status === 'loading' && (
            <p className="flex items-center gap-2 text-sm" role="status">
              <LoaderCircle
                aria-hidden="true"
                className="size-4 animate-spin"
              />
              {t('loadingTools')}
            </p>
          )}
          {catalog.status === 'error' && (
            <div className="flex flex-wrap items-center gap-2">
              <p className="text-sm text-destructive" role="alert">
                {t('grantToolsLoadFailed')}
              </p>
              <Button
                disabled={disabled}
                onClick={onLoadTools}
                type="button"
                variant="outline"
              >
                {t('retry')}
              </Button>
            </div>
          )}
          {catalog.status === 'loaded' &&
            (catalog.tools.length === 0 ? (
              <p className="text-sm text-muted-foreground">{t('mcpNoTools')}</p>
            ) : (
              <fieldset className="min-w-0 border-0 p-0">
                <legend className="sr-only">{t('grantSpecificTools')}</legend>
                <div className="grid min-w-0 gap-0.5">
                  {catalog.tools.map((tool) => (
                    <label
                      className="flex min-h-9 min-w-0 cursor-pointer items-center gap-2 py-1"
                      key={tool}
                    >
                      <Checkbox
                        checked={whole || selectedTools.includes(tool)}
                        disabled={disabled}
                        onChange={(event) =>
                          toggleTool(tool, event.target.checked)
                        }
                      />
                      <span className="min-w-0 break-all font-mono text-sm">
                        {tool}
                      </span>
                    </label>
                  ))}
                </div>
              </fieldset>
            ))}
        </div>
      )}
    </li>
  )
}

function Consent({ request }: { request: string }) {
  const { t, locale } = useLocale()
  const login = useSessionStore((state) => state.me?.login_name)
  const { mutate, data, error } = useMutation({
    ...downstreamDetailsMutation(),
    gcTime: 0,
  })
  const decision = useMutation({ ...downstreamDecideMutation(), gcTime: 0 })
  const catalog = useMutation({ ...downstreamCatalogMutation(), gcTime: 0 })
  const action = useAsyncAction()
  const key = `mcp-consent:${request}`
  const pending = action.pendingOrigin(key)
  const [expired, setExpired] = useState(false)
  const [nowTick, setNowTick] = useState(() => Date.now())
  const [choices, setChoices] = useState<Record<string, ServiceChoice | null>>(
    {},
  )
  const [catalogs, setCatalogs] = useState<Record<string, CatalogState>>({})
  const [expanded, setExpanded] = useState<Record<string, boolean>>({})
  const catalogTokens = useRef(new Map<string, number>())
  useEffect(() => {
    mutate({ body: { request } })
  }, [mutate, request])
  useEffect(() => {
    if (!data) return
    const timer = window.setTimeout(
      () => setExpired(true),
      Date.parse(data.grant.expires_at) - Date.now(),
    )
    const ticker = window.setInterval(() => setNowTick(Date.now()), 1000)
    return () => {
      window.clearTimeout(timer)
      window.clearInterval(ticker)
    }
  }, [data])
  useEffect(
    () => () => {
      for (const [serverId, token] of catalogTokens.current) {
        catalogTokens.current.set(serverId, token + 1)
      }
    },
    [],
  )

  function buildPolicy(details: ConsentDetails): GrantPolicy {
    const servers: GrantServerSelection[] = []
    for (const service of details.selection.services) {
      const choice = choices[service.server_id]
      if (!choice) continue
      if (choice.mode === 'service') {
        servers.push({ mode: 'service', server_id: service.server_id })
      } else if (choice.tools.length > 0) {
        servers.push({
          mode: 'tools',
          server_id: service.server_id,
          tools: [...choice.tools].sort(),
        })
      }
    }
    return { servers }
  }

  async function loadTools(serverId: string) {
    const current = catalogs[serverId]
    if (current?.status === 'loading' || current?.status === 'loaded') return
    const token = (catalogTokens.current.get(serverId) ?? 0) + 1
    catalogTokens.current.set(serverId, token)
    setCatalogs((state) => ({
      ...state,
      [serverId]: {
        status: 'loading',
        tools: state[serverId]?.tools ?? [],
      },
    }))
    try {
      const result = await catalog.mutateAsync({
        body: { request, server_id: serverId },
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

  function decide(approve: boolean) {
    if (!data) return
    const policy = approve ? buildPolicy(data) : undefined
    if (approve && (!policy || policy.servers.length === 0)) return
    const body = approve ? { request, approve, policy } : { request, approve }
    void action
      .run(
        key,
        () => decision.mutateAsync({ body }),
        approve ? 'approve' : 'deny',
      )
      .then((result) => {
        if (
          result.executed &&
          window.location.href === href &&
          useSessionStore.getState().epoch === epoch
        )
          window.location.replace(result.value.redirect_uri)
      })
      .catch(() => undefined)
  }
  const href = window.location.href
  const epoch = useSessionStore((state) => state.epoch)
  const failure = error ?? decision.error
  if (
    expired ||
    (failure &&
      typeof failure === 'object' &&
      'error' in failure &&
      failure.error === 'access_denied') ||
    (data &&
      (data.login_name !== login ||
        !(Date.parse(data.grant.expires_at) > Date.now())))
  )
    return (
      <>
        <h1 className="text-xl font-semibold">{t('grantTitle')}</h1>
        <p role="alert">{t('grantExpired')}</p>
      </>
    )
  if (error)
    return (
      <>
        <h1 className="text-xl font-semibold">{t('grantTitle')}</h1>
        <p role="alert">{t('grantError')}</p>
        <Button onClick={() => mutate({ body: { request } })} type="button">
          {t('retry')}
        </Button>
      </>
    )
  if (!data)
    return (
      <>
        <h1 className="text-xl font-semibold">{t('grantTitle')}</h1>
        <p role="status">{t('loading')}</p>
      </>
    )

  const policy = buildPolicy(data)
  const policyEmpty = policy.servers.length === 0
  const selectedCount = policy.servers.length
  const overLimit = selectedCount > 41
  const candidatesOverLimit = data.selection.services.length > 41
  const existingByServer = new Map<
    string,
    { whole: boolean; tools: Set<string> }
  >()
  for (const grant of data.existing_grants) {
    for (const selection of grant.policy?.servers ?? []) {
      const entry = existingByServer.get(selection.server_id) ?? {
        whole: false,
        tools: new Set<string>(),
      }
      if (selection.mode === 'service') entry.whole = true
      else for (const tool of selection.tools) entry.tools.add(tool)
      existingByServer.set(selection.server_id, entry)
    }
  }
  const days = Math.round(data.grant_duration_seconds / 86400)
  const sourceHost = clientSourceHost(data.grant.client_id)
  const conciseResource =
    resourceName(data.grant.resource) ?? t('grantAggregateResource')
  const remainingSeconds = Math.floor(
    (Date.parse(data.grant.expires_at) - nowTick) / 1000,
  )
  const expiringSoon = remainingSeconds > 0 && remainingSeconds <= 120

  const actionBar = (
    <div className="fixed inset-x-0 bottom-0 z-10 border-t bg-background p-3 pb-[max(0.75rem,env(safe-area-inset-bottom))] sm:static sm:border-0 sm:bg-transparent sm:p-0 sm:pb-0">
      <div className="mx-auto flex max-w-xl items-center justify-between gap-3 sm:max-w-none">
        <span className="text-sm text-muted-foreground" role="status">
          {selectedCount === 1
            ? t('grantSelectedCountOne')
            : t('grantSelectedCount', { count: selectedCount })}
        </span>
        <div className="flex justify-end gap-3">
          <Button
            variant="outline"
            disabled={!!pending}
            loading={pending === 'deny'}
            onClick={() => decide(false)}
            type="button"
          >
            {t('grantDeny')}
          </Button>
          <Button
            disabled={!!pending || policyEmpty || overLimit}
            loading={pending === 'approve'}
            onClick={() => decide(true)}
            type="button"
          >
            {t('grantApprove')}
          </Button>
        </div>
      </div>
    </div>
  )

  return (
    <>
      <h1 className="min-w-0 text-xl font-semibold break-words">
        {t('grantTitleForClient', { name: data.grant.client_name })}
      </h1>
      <div className="grid min-w-0 gap-1">
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          {sourceHost && (
            <span className="min-w-0 break-all font-medium" dir="ltr">
              {sourceHost}
            </span>
          )}
          <Badge tone="neutral">{t('grantUnverified')}</Badge>
        </div>
        <p className="text-sm">
          {t('grantAccount')}: <bdi>{data.login_name}</bdi> ·{' '}
          {t('grantValidity', { days })}
        </p>
        <p className="text-sm break-all">
          {t('grantCallback')}: <span dir="ltr">{data.grant.redirect_uri}</span>
        </p>
        <p className="min-w-0 text-sm [overflow-wrap:anywhere]">
          {t('grantResource')}: <bdi>{conciseResource}</bdi>
        </p>
      </div>
      {expiringSoon && (
        <p className="font-medium text-destructive" role="alert">
          {t('grantExpiringSoon', { seconds: remainingSeconds })}
        </p>
      )}

      <section className="grid min-w-0 gap-2">
        <h2 className="font-medium">{t('grantSelectServices')}</h2>
        {data.selection.services.length > 0 && (
          <p className="text-sm text-muted-foreground">
            {t('grantWholeServiceHint')}
          </p>
        )}
        {candidatesOverLimit && (
          <p
            className={
              overLimit
                ? 'text-sm font-medium text-destructive'
                : 'text-sm text-muted-foreground'
            }
            role={overLimit ? 'alert' : undefined}
          >
            {t('grantMaxServices')}
          </p>
        )}
        {data.selection.services.length === 0 ? (
          <p className="text-sm text-muted-foreground">
            {t('grantNoServices')}
          </p>
        ) : (
          <ul className="min-w-0 divide-y overflow-hidden rounded-md border">
            {data.selection.services.map((service) => {
              const existing = existingByServer.get(service.server_id)
              return (
                <ConsentServiceRow
                  catalog={catalogs[service.server_id] ?? idleCatalog}
                  choice={choices[service.server_id] ?? null}
                  disabled={pending !== null}
                  existingSummary={
                    existing
                      ? existing.whole
                        ? t('grantWholeService')
                        : existing.tools.size === 1
                          ? t('grantToolCountOne')
                          : t('grantToolCount', { count: existing.tools.size })
                      : null
                  }
                  expanded={expanded[service.server_id] ?? false}
                  key={service.server_id}
                  onChange={(choice) =>
                    setChoices((state) => ({
                      ...state,
                      [service.server_id]: choice,
                    }))
                  }
                  onLoadTools={() => void loadTools(service.server_id)}
                  onToggleExpanded={() => toggleExpanded(service.server_id)}
                  service={service}
                  showHistory={data.existing_grants.length > 0}
                />
              )
            })}
          </ul>
        )}
      </section>

      {decision.isError && <p role="alert">{t('grantError')}</p>}
      {actionBar}

      <details className="grid gap-1 text-sm">
        <summary className="cursor-pointer font-medium">
          {t('grantDetailsTechnical')}
        </summary>
        <dl className="grid gap-1 whitespace-normal [overflow-wrap:anywhere]">
          <dt className="font-medium">{t('grantResource')}</dt>
          <dd dir="ltr">{data.grant.resource}</dd>
          <dt className="mt-1 font-medium">{t('grantRequestedScope')}</dt>
          <dd dir="ltr">{data.requested_scope}</dd>
          <dt className="mt-1 font-medium">{t('grantDeadline')}</dt>
          <dd>{new Date(data.grant.expires_at).toLocaleString(locale)}</dd>
        </dl>
      </details>
    </>
  )
}
