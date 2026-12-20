import { useEffect, useState } from 'react'
import { useSearchParams } from 'react-router'
import { useMutation } from '@tanstack/react-query'
import { Badge, Button, Checkbox } from '@cloudiful/ui/controls'
import { LoaderCircle } from 'lucide-react'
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
    <main className="mx-auto grid max-w-xl gap-4 px-5 pt-5 pb-24 sm:py-16">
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

type ServiceChoice = {
  mode: 'service' | 'tools'
  tools: string[]
  catalog: string[] | null
  catalogLoading: boolean
  catalogError: boolean
  catalogLoaded: boolean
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
  existingSummary,
  disabled,
  onChange,
  onLoadTools,
}: {
  service: { server_id: string; name: string }
  choice: ServiceChoice | null
  existingSummary: string | null
  disabled: boolean
  onChange: (choice: ServiceChoice | null) => void
  onLoadTools: (serverId: string) => void
}) {
  const { t } = useLocale()
  const selectedTools = choice?.tools ?? []
  return (
    <fieldset className="grid min-w-0 gap-2 rounded-md border p-3">
      <legend className="sr-only">{service.name}</legend>
      <div className="flex min-w-0 flex-wrap items-center gap-2">
        <span className="min-w-0 break-words font-medium">{service.name}</span>
        {existingSummary ? (
          <>
            <Badge tone="neutral">{t('grantAlreadyAuthorized')}</Badge>
            <span className="text-xs text-muted-foreground">
              {existingSummary}
            </span>
          </>
        ) : (
          <Badge tone="success">{t('grantNewService')}</Badge>
        )}
      </div>
      <div
        className="flex flex-wrap gap-2"
        role="group"
        aria-label={service.name}
      >
        <Button
          aria-pressed={choice?.mode === 'service'}
          disabled={disabled}
          onClick={() =>
            onChange({
              mode: 'service',
              tools: [],
              catalog: choice?.catalog ?? null,
              catalogLoading: false,
              catalogError: false,
              catalogLoaded: choice?.catalogLoaded ?? false,
            })
          }
          type="button"
          variant={choice?.mode === 'service' ? 'primary' : 'outline'}
        >
          {t('grantWholeService')}
        </Button>
        <Button
          aria-pressed={choice?.mode === 'tools'}
          disabled={disabled}
          onClick={() => {
            const next: ServiceChoice = {
              mode: 'tools',
              tools: choice?.mode === 'tools' ? choice.tools : [],
              catalog: choice?.catalog ?? null,
              catalogLoading: choice?.catalogLoading ?? false,
              catalogError: false,
              catalogLoaded: choice?.catalogLoaded ?? false,
            }
            onChange(next)
            if (!next.catalogLoaded && !next.catalogLoading) {
              onLoadTools(service.server_id)
            }
          }}
          type="button"
          variant={choice?.mode === 'tools' ? 'primary' : 'outline'}
        >
          {t('grantSpecificTools')}
        </Button>
        {choice && (
          <Button
            disabled={disabled}
            onClick={() => onChange(null)}
            type="button"
            variant="ghost"
          >
            {t('grantClearChoice')}
          </Button>
        )}
      </div>
      {choice?.mode === 'service' && (
        <p className="text-sm text-muted-foreground">
          {t('grantWholeServiceHint')}
        </p>
      )}
      {choice?.mode === 'tools' && (
        <div className="grid gap-1">
          {choice.catalogLoading && (
            <p className="flex items-center gap-2 text-sm" role="status">
              <LoaderCircle
                aria-hidden="true"
                className="size-4 animate-spin"
              />
              {t('loadingTools')}
            </p>
          )}
          {choice.catalogError && !choice.catalogLoading && (
            <div className="flex flex-wrap items-center gap-2">
              <p className="text-sm text-destructive" role="alert">
                {t('grantToolsLoadFailed')}
              </p>
              <Button
                disabled={disabled}
                onClick={() => onLoadTools(service.server_id)}
                type="button"
                variant="outline"
              >
                {t('retry')}
              </Button>
            </div>
          )}
          {choice.catalogLoaded &&
            !choice.catalogLoading &&
            !choice.catalogError && (
              <>
                {(choice.catalog ?? []).length === 0 ? (
                  <p className="text-sm text-muted-foreground">
                    {t('mcpNoTools')}
                  </p>
                ) : (
                  (choice.catalog ?? []).map((tool) => (
                    <label
                      className="flex min-w-0 items-start gap-2"
                      key={tool}
                    >
                      <Checkbox
                        aria-label={tool}
                        checked={selectedTools.includes(tool)}
                        disabled={disabled}
                        onChange={(event) =>
                          onChange({
                            ...choice,
                            tools: event.target.checked
                              ? [...selectedTools, tool]
                              : selectedTools.filter((name) => name !== tool),
                          })
                        }
                      />
                      <span className="min-w-0 break-all font-mono text-sm">
                        {tool}
                      </span>
                    </label>
                  ))
                )}
              </>
            )}
          {!choice.catalogLoaded &&
            !choice.catalogLoading &&
            !choice.catalogError && (
              <Button
                disabled={disabled}
                onClick={() => onLoadTools(service.server_id)}
                type="button"
                variant="outline"
              >
                {t('grantLoadTools')}
              </Button>
            )}
        </div>
      )}
    </fieldset>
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
    setChoices((current) => {
      const existing = current[serverId]
      if (!existing) return current
      return {
        ...current,
        [serverId]: {
          ...existing,
          catalogLoading: true,
          catalogError: false,
        },
      }
    })
    try {
      const result = await catalog.mutateAsync({
        body: { request, server_id: serverId },
      })
      setChoices((current) => {
        const existing = current[serverId]
        if (!existing || existing.mode !== 'tools') return current
        return {
          ...current,
          [serverId]: {
            ...existing,
            catalog: result.tools,
            catalogLoading: false,
            catalogError: false,
            catalogLoaded: true,
            tools: existing.tools.filter((tool) => result.tools.includes(tool)),
          },
        }
      })
    } catch {
      setChoices((current) => {
        const existing = current[serverId]
        if (!existing) return current
        return {
          ...current,
          [serverId]: {
            ...existing,
            catalogLoading: false,
            catalogError: true,
          },
        }
      })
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
      <div className="flex min-w-0 flex-wrap items-center gap-2">
        {sourceHost && (
          <span className="break-all font-medium" dir="ltr">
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
      <p className="text-sm">
        {t('grantResource')}: <bdi>{conciseResource}</bdi>
      </p>
      <p className="font-medium text-destructive">{t('grantRiskShort')}</p>
      {expiringSoon && (
        <p className="font-medium text-destructive" role="alert">
          {t('grantExpiringSoon', { seconds: remainingSeconds })}
        </p>
      )}

      <section className="grid min-w-0 gap-2">
        <h2 className="font-medium">{t('grantSelectServices')}</h2>
        {data.existing_grants.length > 0 && (
          <p className="text-sm text-muted-foreground">
            {t('grantExistingNote')}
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
            {t('grantMaxServices', { count: selectedCount })}
          </p>
        )}
        {data.selection.services.length === 0 ? (
          <p className="text-sm text-muted-foreground">
            {t('grantNoServiceSelected')}
          </p>
        ) : (
          data.selection.services.map((service) => {
            const existing = existingByServer.get(service.server_id)
            return (
              <ConsentServiceRow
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
                key={service.server_id}
                onChange={(choice) =>
                  setChoices((current) => ({
                    ...current,
                    [service.server_id]: choice,
                  }))
                }
                onLoadTools={(serverId) => void loadTools(serverId)}
                service={service}
              />
            )
          })
        )}
        {policyEmpty && data.selection.services.length > 0 && (
          <p className="text-sm text-muted-foreground">
            {t('grantNoServiceSelected')}
          </p>
        )}
      </section>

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

      {decision.isError && <p role="alert">{t('grantError')}</p>}
      {actionBar}
    </>
  )
}
