import { useEffect, useState } from 'react'
import { useSearchParams } from 'react-router'
import { useMutation } from '@tanstack/react-query'
import { Button } from '@cloudiful/ui/controls'
import {
  downstreamDetailsMutation,
  downstreamDecideMutation,
} from '@/generated/admin-api/@tanstack/react-query.gen'
import { useLocale } from '@/lib/i18n'
import { useSessionStore } from '@/lib/session'
import { useAsyncAction } from '@/lib/use-async-action'
import { GrantDetails } from './McpGrants'

export function ConsentPage() {
  const [params] = useSearchParams()
  const requests = params.getAll('request')
  const request =
    requests.length === 1 && window.top === window.self
      ? (requests[0] ?? '')
      : ''
  const { t } = useLocale()
  return (
    <main className="mx-auto grid max-w-xl gap-5 p-5 sm:py-16">
      <h1 className="text-xl font-semibold">{t('grantTitle')}</h1>
      {request ? (
        <Consent key={request} request={request} />
      ) : (
        <p role="alert">{t('grantExpired')}</p>
      )}
    </main>
  )
}

function Consent({ request }: { request: string }) {
  const { t } = useLocale()
  const login = useSessionStore((state) => state.me?.login_name)
  const { mutate, data, error } = useMutation({
    ...downstreamDetailsMutation(),
    gcTime: 0,
  })
  const decision = useMutation({ ...downstreamDecideMutation(), gcTime: 0 })
  const action = useAsyncAction()
  const key = `mcp-consent:${request}`
  const pending = action.pendingOrigin(key)
  const [expired, setExpired] = useState(false)
  useEffect(() => {
    mutate({ body: { request } })
  }, [mutate, request])
  useEffect(() => {
    if (!data) return
    const timer = window.setTimeout(
      () => setExpired(true),
      Date.parse(data.grant.expires_at) - Date.now(),
    )
    return () => window.clearTimeout(timer)
  }, [data])
  function decide(approve: boolean) {
    const body = { request, approve }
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
    return <p role="alert">{t('grantExpired')}</p>
  if (error)
    return (
      <>
        <p role="alert">{t('grantError')}</p>
        <Button onClick={() => mutate({ body: { request } })}>
          {t('retry')}
        </Button>
      </>
    )
  if (!data) return <p role="status">{t('loading')}</p>
  return (
    <>
      <p className="break-all">
        {t('loginName')}: <bdi>{data.login_name}</bdi>
      </p>
      <GrantDetails grant={data.grant} consent />
      <p>{t('grantPermission', { scope: data.scope })}</p>
      <p className="font-medium text-destructive">
        {t('grantRisk', { days: data.grant_duration_seconds / 86400 })}
      </p>
      {decision.isError && <p role="alert">{t('grantError')}</p>}
      <div className="flex justify-end gap-3">
        <Button
          variant="outline"
          disabled={!!pending}
          loading={pending === 'deny'}
          onClick={() => decide(false)}
        >
          {t('grantDeny')}
        </Button>
        <Button
          disabled={!!pending}
          loading={pending === 'approve'}
          onClick={() => decide(true)}
        >
          {t('grantApprove')}
        </Button>
      </div>
    </>
  )
}
