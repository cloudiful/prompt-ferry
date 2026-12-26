import { useEffect, useEffectEvent, useState } from 'react'
import { useMutation } from '@tanstack/react-query'
import { useForm } from '@tanstack/react-form'
import { Button, Input, Label } from '@cloudiful/ui/controls'
import { Dialog, type DialogProps } from '@cloudiful/ui/overlay'
import { useLocale } from '@/lib/i18n'
import { useAsyncAction } from '@/lib/use-async-action'
import { formatApiError } from '@/api'
import type {
  PublicAccount,
  OAuthDeviceStartResponse,
  OAuthBrowserStartResponse,
} from '@/generated/admin-api'
import {
  publicAccountDeviceStartMutation,
  publicAccountDevicePollMutation,
  publicAccountBrowserStartMutation,
  publicAccountBrowserCompleteMutation,
} from '@/generated/admin-api/@tanstack/react-query.gen'
import { SharingWarning } from './AccountEditor'
import { destination } from './AccountTable'

type Props = Omit<DialogProps, 'title'> & {
  account: PublicAccount
  refresh: () => Promise<void>
  onComplete: () => void
}
export function AccountLogin({
  account,
  refresh,
  onComplete,
  ...dialog
}: Props) {
  const { t } = useLocale()
  const [flow, setFlow] = useState<
    OAuthDeviceStartResponse | OAuthBrowserStartResponse
  >()
  const [error, setError] = useState('')
  const [expired, setExpired] = useState(false)
  const guard = useAsyncAction()
  const path = { account_id: account.account_id }
  const key = `public-account:${account.account_id}`
  const browser = useMutation({
    ...publicAccountBrowserStartMutation(),
    gcTime: 0,
  })
  const device = useMutation({
    ...publicAccountDeviceStartMutation(),
    gcTime: 0,
  })
  const poll = useMutation({ ...publicAccountDevicePollMutation(), gcTime: 0 })
  const complete = useMutation({
    ...publicAccountBrowserCompleteMutation(),
    gcTime: 0,
  })
  const form = useForm({
    defaultValues: { redirect: '' },
    onSubmit: async ({ value }) => {
      if (flow && !expired && 'authorize_url' in flow)
        await finish(flow.flow_id, value.redirect.trim())
    },
  })
  async function start(method: 'browser' | 'device') {
    try {
      const result = await guard.run(
        key,
        async () =>
          method === 'browser'
            ? browser.mutateAsync({ path })
            : device.mutateAsync({ path }),
        method,
      )
      if (result.executed) {
        setFlow(result.value)
        setError('')
        setExpired(false)
      }
    } catch (cause) {
      setError(formatApiError(cause))
    }
  }
  async function finish(flow_id: string, redirect_url?: string) {
    try {
      const result = await guard.run(
        key,
        async () => {
          const login =
            redirect_url === undefined
              ? await poll.mutateAsync({ path, body: { flow_id } })
              : await complete.mutateAsync({
                  path,
                  body: { flow_id, redirect_url },
                })
          if (login.status === 'complete') await refresh()
          return login.status
        },
        'finish',
      )
      if (result.executed && result.value === 'complete') onComplete()
      else if (result.executed && redirect_url !== undefined)
        setError(t('poolWaiting'))
    } catch (cause) {
      setError(formatApiError(cause))
    }
  }
  useEffect(() => {
    if (!flow) return
    const timeout = window.setTimeout(
      () => setExpired(true),
      flow.expires_in_seconds * 1000,
    )
    return () => window.clearTimeout(timeout)
  }, [flow])
  const pollFlow = useEffectEvent((id: string) => void finish(id))
  useEffect(() => {
    if (!flow || !('user_code' in flow) || expired || error || dialog.pending)
      return
    const timer = window.setTimeout(
      () => pollFlow(flow.flow_id),
      Math.max(1, flow.interval_seconds) * 1000 + 250,
    )
    return () => window.clearTimeout(timer)
  }, [flow, expired, error, dialog.pending])
  return (
    <Dialog
      {...dialog}
      className="wrap-anywhere"
      description={destination(account, t)}
      title={`${t(account.oauth_state === 'valid' ? 'poolRelogin' : 'poolLogin')} · ${account.label}`}
      closeLabel={t('close')}
    >
      <div className="grid gap-3 text-sm">
        {!flow ? (
          <>
            <SharingWarning />
            <div className="flex flex-wrap gap-2">
              <Button
                disabled={dialog.pending}
                loading={guard.pendingOrigin(key) === 'browser'}
                onClick={() => start('browser')}
              >
                {t('poolBrowser')}
              </Button>
              <Button
                variant="secondary"
                disabled={dialog.pending}
                loading={guard.pendingOrigin(key) === 'device'}
                onClick={() => start('device')}
              >
                {t('poolDevice')}
              </Button>
            </div>
          </>
        ) : (
          <>
            {expired ? (
              <p role="alert">{t('poolExpired')}</p>
            ) : (
              <>
                {'user_code' in flow && (
                  <p>
                    {t('poolCode')}: <strong>{flow.user_code}</strong>
                  </p>
                )}
                <a
                  className="underline"
                  href={
                    'authorize_url' in flow
                      ? flow.authorize_url
                      : flow.verification_uri
                  }
                  target="_blank"
                  rel="noreferrer"
                >
                  {t('poolLink')}
                </a>
                {'user_code' in flow ? (
                  error ? (
                    <Button
                      disabled={dialog.pending}
                      onClick={() => setError('')}
                    >
                      {t('retry')}
                    </Button>
                  ) : (
                    <p role="status">{t('poolWaiting')}</p>
                  )
                ) : (
                  <form
                    className="grid gap-2"
                    onSubmit={(event) => {
                      event.preventDefault()
                      void form.handleSubmit()
                    }}
                  >
                    <form.Field name="redirect">
                      {(field) => (
                        <Label className="grid gap-2">
                          {t('poolRedirect')}
                          <Input
                            type="url"
                            required
                            autoComplete="off"
                            disabled={dialog.pending}
                            value={field.state.value}
                            onChange={(e) => field.handleChange(e.target.value)}
                          />
                        </Label>
                      )}
                    </form.Field>
                    <Button type="submit" loading={dialog.pending}>
                      {t('poolComplete')}
                    </Button>
                  </form>
                )}
              </>
            )}
            <Button
              variant="secondary"
              disabled={dialog.pending}
              onClick={() => {
                setFlow(undefined)
                form.reset()
                setError('')
              }}
            >
              {t('poolRestart')}
            </Button>
          </>
        )}
        {error && <p role="alert">{error}</p>}
      </div>
    </Dialog>
  )
}
