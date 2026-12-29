import { useEffect, useRef, useState } from 'react'
import { Badge } from '@cloudiful/ui/controls'
import { Dialog, type DialogProps } from '@cloudiful/ui/overlay'
import { EndpointOAuthBrowserLogin } from './EndpointOAuthBrowserLogin'
import { EndpointOAuthDeviceLogin } from './EndpointOAuthDeviceLogin'
import { useLocale } from '@/lib/i18n'
import type {
  OAuthStatusSnapshot,
  RunOAuthAction,
} from '@/models/endpoints/oauth'

type Props = Omit<DialogProps, 'title'> & {
  endpointId: string
  title: string
  description?: string
  runAction: RunOAuthAction
}

async function noRefresh() {}

export function NodeOAuthDialog({
  endpointId,
  title,
  description,
  runAction,
  ...dialog
}: Props) {
  const { t } = useLocale()
  const [method, setMethod] = useState<'browser' | 'device'>('browser')
  const activeRef = useRef(true)
  const identityRef = useRef({ endpointId })
  if (identityRef.current.endpointId !== endpointId)
    identityRef.current = { endpointId }
  useEffect(() => {
    activeRef.current = true
    return () => {
      activeRef.current = false
    }
  }, [])
  function isCurrent(snapshot: OAuthStatusSnapshot) {
    return (
      activeRef.current &&
      snapshot === identityRef.current &&
      snapshot.endpointId === endpointId
    )
  }
  const Login =
    method === 'browser' ? EndpointOAuthBrowserLogin : EndpointOAuthDeviceLogin
  return (
    <Dialog
      {...dialog}
      title={title}
      description={description}
      closeLabel={t('close')}
    >
      <div className="grid min-w-0 gap-3">
        <fieldset className="grid gap-1" disabled={dialog.pending ?? false}>
          <legend className="text-xs font-medium">
            {t('endpointOAuthMethod')}
          </legend>
          <div className="flex flex-wrap items-center gap-x-4 gap-y-2 text-sm">
            <label className="inline-flex min-h-8 items-center gap-2">
              <input
                checked={method === 'browser'}
                name={`node-oauth-method-${endpointId}`}
                type="radio"
                onChange={() => setMethod('browser')}
              />
              <span>{t('endpointOAuthBrowserLogin')}</span>
              <Badge tone="info">{t('endpointOAuthRecommended')}</Badge>
            </label>
            <label className="inline-flex min-h-8 items-center gap-2">
              <input
                checked={method === 'device'}
                name={`node-oauth-method-${endpointId}`}
                type="radio"
                onChange={() => setMethod('device')}
              />
              <span>{t('endpointOAuthDeviceLogin')}</span>
            </label>
          </div>
        </fieldset>
        <Login
          actionPending={dialog.pending ?? false}
          captureStatusSnapshot={() => identityRef.current}
          endpointId={endpointId}
          isSnapshotCurrent={isCurrent}
          refreshStatus={noRefresh}
          runAction={runAction}
        />
      </div>
    </Dialog>
  )
}
