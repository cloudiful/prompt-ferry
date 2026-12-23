import { useEffect, useRef, useState } from 'react'
import { useSearchParams } from 'react-router'
import { useMutation } from '@tanstack/react-query'
import { Badge, Button } from '@cloudiful/ui/controls'
import { ConsentPage as ConsentView, PermissionList } from '@cloudiful/ui/auth'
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
import {
  GrantAllServicesRow,
  GrantServiceRow,
  idleCatalog,
  type CatalogState,
  type ServiceChoice,
} from '@/components/grants/GrantServiceRow'

export function ConsentPage() {
  const [params] = useSearchParams()
  const requests = params.getAll('request')
  const request =
    requests.length === 1 && window.top === window.self
      ? (requests[0] ?? '')
      : ''
  const { t } = useLocale()
  if (request) return <Consent key={request} request={request} />
  return (
    <main className="mx-auto grid max-w-xl gap-3 px-5 py-8">
      <h1 className="text-xl font-semibold">{t('grantTitle')}</h1>
      <p role="alert">{t('grantExpired')}</p>
    </main>
  )
}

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

function destinationOrigin(redirectUri: string): string {
  try {
    const url = new URL(redirectUri)
    if (
      (url.protocol === 'http:' || url.protocol === 'https:') &&
      url.origin !== 'null'
    ) {
      return url.origin
    }
  } catch {
    return redirectUri
  }
  return redirectUri
}

function sameDestinationOrigin(clientId: string, redirectUri: string): boolean {
  try {
    const client = new URL(clientId)
    const destination = new URL(redirectUri)
    if (
      client.protocol !== 'https:' ||
      client.username ||
      client.password ||
      (destination.protocol !== 'http:' &&
        destination.protocol !== 'https:')
    ) {
      return false
    }
    return client.origin !== 'null' && client.origin === destination.origin
  } catch {
    return false
  }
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
  const [allServices, setAllServices] = useState(false)
  const [initializedGrant, setInitializedGrant] = useState<string | null>(null)
  const [allExpanded, setAllExpanded] = useState(false)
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
  useEffect(() => {
    if (!data || initializedGrant === data.grant.id) return
    if (data.selection.all_services_allowed) {
      setAllServices(true)
      setChoices({})
    } else {
      setAllServices(false)
      setChoices(
        Object.fromEntries(
          data.selection.services.map((service) => [
            service.server_id,
            { mode: 'service' as const },
          ]),
        ),
      )
    }
    setAllExpanded(false)
    setInitializedGrant(data.grant.id)
  }, [data, initializedGrant])
  useEffect(
    () => () => {
      for (const [serverId, token] of catalogTokens.current) {
        catalogTokens.current.set(serverId, token + 1)
      }
    },
    [],
  )

  function buildPolicy(details: ConsentDetails): GrantPolicy {
    if (allServices) {
      return { servers: [], all_services: true }
    }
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
    return { servers, all_services: false }
  }

  function updateChoice(serverId: string, choice: ServiceChoice | null) {
    if (!data) return
    if (allServices) {
      setAllServices(false)
      setChoices(() => {
        const next: Record<string, ServiceChoice | null> = {}
        for (const service of data.selection.services) {
          next[service.server_id] = { mode: 'service' }
        }
        next[serverId] = choice
        return next
      })
      return
    }
    setChoices((state) => ({ ...state, [serverId]: choice }))
  }

  function toggleAll(active: boolean) {
    setAllServices(active)
    setChoices({})
    setAllExpanded(!active)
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
    if (
      approve &&
      (!policy || (!policy.all_services && policy.servers.length === 0))
    )
      return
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
      <main className="mx-auto grid max-w-xl gap-3 px-5 py-8">
        <h1 className="text-xl font-semibold">{t('grantTitle')}</h1>
        <p role="alert">{t('grantExpired')}</p>
      </main>
    )
  if (error)
    return (
      <main className="mx-auto grid max-w-xl gap-3 px-5 py-8">
        <h1 className="text-xl font-semibold">{t('grantTitle')}</h1>
        <p role="alert">{t('grantError')}</p>
        <Button onClick={() => mutate({ body: { request } })} type="button">
          {t('retry')}
        </Button>
      </main>
    )
  if (!data || initializedGrant !== data.grant.id)
    return (
      <main className="mx-auto grid max-w-xl gap-3 px-5 py-8">
        <h1 className="text-xl font-semibold">{t('grantTitle')}</h1>
        <p role="status">{t('loading')}</p>
      </main>
    )

  const policy = buildPolicy(data)
  const allServicesAllowed = data.selection.all_services_allowed
  const policyEmpty = !allServices && policy.servers.length === 0
  const selectedCount = policy.servers.length
  const overLimit = !allServices && selectedCount > 41
  const candidatesOverLimit = data.selection.services.length > 41
  const existingAll = data.existing_grants.some(
    (grant) => grant.policy?.all_services === true,
  )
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
  const sourceHostRedundant = sameDestinationOrigin(
    data.grant.client_id,
    data.grant.redirect_uri,
  )
  const destination = destinationOrigin(data.grant.redirect_uri)
  const restrictedResource = resourceName(data.grant.resource)
  const remainingSeconds = Math.floor(
    (Date.parse(data.grant.expires_at) - nowTick) / 1000,
  )
  const expiringSoon = remainingSeconds > 0 && remainingSeconds <= 120

  const serviceRows = data.selection.services.map((service) => {
    const existing = existingByServer.get(service.server_id)
    const prior =
      existing ??
      (existingAll ? { whole: true, tools: new Set<string>() } : undefined)
    const choice = allServices
      ? { mode: 'service' as const }
      : (choices[service.server_id] ?? null)
    return (
      <GrantServiceRow
        catalog={catalogs[service.server_id] ?? idleCatalog}
        choice={choice}
        disabled={pending !== null}
        expanded={expanded[service.server_id] ?? false}
        history={
          data.existing_grants.length > 0 ? (
            <span className="flex min-w-0 flex-wrap items-center gap-1">
              {prior ? (
                <>
                  <Badge tone="neutral">{t('grantAlreadyAuthorized')}</Badge>
                  <span className="min-w-0 break-words text-xs text-muted-foreground">
                    {prior.whole
                      ? t('grantWholeService')
                      : prior.tools.size === 1
                        ? t('grantToolCountOne')
                        : t('grantToolCount', {
                            count: prior.tools.size,
                          })}
                  </span>
                </>
              ) : (
                <Badge tone="success">{t('grantNewService')}</Badge>
              )}
            </span>
          ) : undefined
        }
        key={service.server_id}
        onChange={(next) => updateChoice(service.server_id, next)}
        onLoadTools={() => void loadTools(service.server_id)}
        onToggleExpanded={() => toggleExpanded(service.server_id)}
        service={service}
      />
    )
  })

  const permissions = (
    <>
      {expiringSoon && (
        <p className="font-medium text-destructive" role="alert">
          {t('grantExpiringSoon', { seconds: remainingSeconds })}
        </p>
      )}

      <PermissionList legend={t('grantSelectServices')}>
        {!allServicesAllowed && data.selection.services.length > 0 && (
          <p className="text-sm text-muted-foreground">
            {t('grantWholeServiceHint')}
          </p>
        )}
        {allServicesAllowed && !allServices && (
          <div className="flex flex-wrap items-center justify-between gap-2 text-sm">
            <p className="text-muted-foreground">
              {t('grantExplicitSelection')}
            </p>
            <Button
              disabled={pending !== null}
              onClick={() => toggleAll(true)}
              type="button"
              variant="outline"
            >
              {t('grantReturnToAll')}
            </Button>
          </div>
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
        {!allServicesAllowed && data.selection.services.length === 0 ? (
          <p className="text-sm text-muted-foreground">
            {t('grantNoServices')}
          </p>
        ) : (
          <ul className="min-w-0 divide-y overflow-hidden rounded-md border">
            {allServicesAllowed && (
              <GrantAllServicesRow
                active={allServices}
                collapseLabel={t('grantCollapseAllServices')}
                disabled={pending !== null}
                expandLabel={t('grantExpandAllServices')}
                expanded={allExpanded}
                hint={t('grantAllServicesConsentHint')}
                history={
                  existingAll ? (
                    <Badge tone="neutral">{t('grantAlreadyAuthorized')}</Badge>
                  ) : undefined
                }
                label={t('grantAllServices')}
                onChange={toggleAll}
                onToggleExpanded={() => setAllExpanded((open) => !open)}
              >
                {data.selection.services.length === 0 ? (
                  <p className="text-sm text-muted-foreground">
                    {t('grantNoCurrentServices')}
                  </p>
                ) : (
                  <ul className="min-w-0 divide-y overflow-hidden rounded-md border">
                    {serviceRows}
                  </ul>
                )}
              </GrantAllServicesRow>
            )}
            {!allServicesAllowed && serviceRows}
          </ul>
        )}
      </PermissionList>
    </>
  )
  return (
    <ConsentView
      heading={t('grantTitle')}
      client={{
        name: data.grant.client_name,
        host: sourceHost && !sourceHostRedundant ? sourceHost : undefined,
        badge: <Badge tone="warning">{t('grantUnverified')}</Badge>,
      }}
      account={
        <>
          {t('grantAccount')}: <bdi>{data.login_name}</bdi> ·{' '}
          {t('grantValidity', { days })}
        </>
      }
      redirectLabel={`${t('grantReturnTo')}:`}
      redirectUri={destination}
      notice={
        restrictedResource ? (
          <>
            {t('grantResource')}: <bdi>{restrictedResource}</bdi>
          </>
        ) : undefined
      }
      status={
        allServices
          ? undefined
          : selectedCount === 1
            ? t('grantSelectedCountOne')
            : t('grantSelectedCount', { count: selectedCount })
      }
      pending={pending ? (pending === 'deny' ? 'deny' : 'approve') : null}
      approveLabel={t('grantApprove')}
      denyLabel={t('grantDeny')}
      approveDisabled={policyEmpty || overLimit}
      onDeny={() => decide(false)}
      onApprove={() => decide(true)}
      error={decision.isError ? t('grantError') : null}
      details={
        <details className="grid gap-1 text-sm">
          <summary className="cursor-pointer font-medium">
            {t('grantDetailsSummary')}
          </summary>
          <dl className="grid gap-1 whitespace-normal [overflow-wrap:anywhere]">
            <dt className="font-medium">{t('grantCallback')}</dt>
            <dd dir="ltr">{data.grant.redirect_uri}</dd>
            <dt className="mt-1 font-medium">{t('grantResource')}</dt>
            <dd dir="ltr">{data.grant.resource}</dd>
            <dt className="mt-1 font-medium">{t('grantRequestedScope')}</dt>
            <dd dir="ltr">{data.requested_scope}</dd>
            <dt className="mt-1 font-medium">{t('grantDeadline')}</dt>
            <dd>{new Date(data.grant.expires_at).toLocaleString(locale)}</dd>
          </dl>
        </details>
      }
    >
      {permissions}
    </ConsentView>
  )
}
