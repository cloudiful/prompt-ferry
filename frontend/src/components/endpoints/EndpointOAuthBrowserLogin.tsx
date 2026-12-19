import { ExternalLink, LoaderCircle } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import type { OAuthBrowserStartResponse } from '@/generated/admin-api'
import type { MessageKey } from '@/i18n'
import {
  completeEndpointBrowserLogin,
  startEndpointBrowserLogin,
} from '@/api/endpoint-oauth'
import { CopyButton } from '@cloudiful/ui/feedback'
import { Button, Input } from '@cloudiful/ui/controls'
import { useLocale } from '@/lib/i18n'
import {
  oauthErrorMessageKey,
  safeOAuthUrl,
  validateOAuthRedirectUrl,
  type OAuthStatusSnapshot,
  type RunOAuthAction,
} from '@/models/endpoints/oauth'

type EndpointOAuthBrowserLoginProps = {
  actionPending: boolean
  captureStatusSnapshot: () => OAuthStatusSnapshot
  dialogGeneration: number
  endpointId: string
  isSnapshotCurrent: (snapshot: OAuthStatusSnapshot) => boolean
  refreshStatus: () => Promise<void>
  runAction: RunOAuthAction
}

export function EndpointOAuthBrowserLogin({
  actionPending,
  captureStatusSnapshot,
  dialogGeneration,
  endpointId,
  isSnapshotCurrent,
  refreshStatus,
  runAction,
}: EndpointOAuthBrowserLoginProps) {
  const { t } = useLocale()
  const [browser, setBrowser] = useState<OAuthBrowserStartResponse | null>(null)
  const [redirectUrl, setRedirectUrl] = useState('')
  const [busyAction, setBusyAction] = useState<'start' | 'complete' | null>(
    null,
  )
  const [message, setMessage] = useState<MessageKey | null>(null)
  const [inputError, setInputError] = useState<MessageKey | null>(null)
  const browserRef = useRef<OAuthBrowserStartResponse | null>(null)
  const redirectUrlRef = useRef('')
  const busyRef = useRef(false)
  const flowGenerationRef = useRef(0)
  const flowEndpointIdRef = useRef('')
  const captureRef = useRef(captureStatusSnapshot)
  const isCurrentRef = useRef(isSnapshotCurrent)
  const refreshRef = useRef(refreshStatus)
  const runActionRef = useRef(runAction)

  captureRef.current = captureStatusSnapshot
  isCurrentRef.current = isSnapshotCurrent
  refreshRef.current = refreshStatus
  runActionRef.current = runAction

  function clearFlow(): void {
    flowGenerationRef.current += 1
    flowEndpointIdRef.current = ''
    browserRef.current = null
    redirectUrlRef.current = ''
    busyRef.current = false
  }

  useEffect(() => {
    clearFlow()
    setBrowser(null)
    setRedirectUrl('')
    setBusyAction(null)
    setMessage(null)
    setInputError(null)
    return clearFlow
  }, [dialogGeneration, endpointId])

  function currentFlowIsValid(
    snapshot: OAuthStatusSnapshot,
    flowGeneration: number,
    flowId?: string,
  ): boolean {
    return (
      snapshot.endpointId === endpointId &&
      snapshot.dialogGeneration === dialogGeneration &&
      isCurrentRef.current(snapshot) &&
      flowGenerationRef.current === flowGeneration &&
      flowEndpointIdRef.current === endpointId &&
      (flowId === undefined || browserRef.current?.flow_id === flowId)
    )
  }

  function updateRedirectUrl(value: string): void {
    redirectUrlRef.current = value
    setRedirectUrl(value)
    setInputError(null)
    setMessage(null)
  }

  async function startBrowser(): Promise<void> {
    if (busyRef.current) return
    const snapshot = captureRef.current()
    if (snapshot.endpointId !== endpointId) return
    let claimed = false
    let flowGeneration = -1

    try {
      const outcome = await runActionRef.current(
        snapshot.endpointId,
        async () => {
          claimed = true
          flowGeneration = ++flowGenerationRef.current
          flowEndpointIdRef.current = snapshot.endpointId
          busyRef.current = true
          setBusyAction('start')
          setMessage(null)
          setInputError(null)
          return startEndpointBrowserLogin(snapshot.endpointId)
        },
        'oauth-browser-start',
      )
      if (!outcome.executed || !currentFlowIsValid(snapshot, flowGeneration)) {
        return
      }
      browserRef.current = outcome.value
      redirectUrlRef.current = ''
      setRedirectUrl('')
      setBrowser(outcome.value)
    } catch (cause) {
      if (claimed && currentFlowIsValid(snapshot, flowGeneration)) {
        const errorKey = oauthErrorMessageKey(cause)
        if (browserRef.current) {
          setInputError(errorKey)
          setMessage(null)
        } else {
          setMessage(errorKey)
        }
      }
    } finally {
      if (claimed && flowGenerationRef.current === flowGeneration) {
        busyRef.current = false
        setBusyAction(null)
      }
    }
  }

  async function completeBrowser(): Promise<void> {
    if (busyRef.current) return
    const snapshot = captureRef.current()
    const flow = browserRef.current
    const flowGeneration = flowGenerationRef.current
    if (
      !flow ||
      flowEndpointIdRef.current !== endpointId ||
      !isCurrentRef.current(snapshot)
    ) {
      return
    }
    const validation = validateOAuthRedirectUrl(
      redirectUrlRef.current,
      flow.authorize_url,
    )
    if (!validation.ok) {
      setInputError(validation.messageKey)
      setMessage(null)
      return
    }
    let claimed = false

    try {
      const outcome = await runActionRef.current(
        snapshot.endpointId,
        async () => {
          claimed = true
          busyRef.current = true
          setBusyAction('complete')
          setMessage(null)
          setInputError(null)
          const result = await completeEndpointBrowserLogin(
            snapshot.endpointId,
            flow.flow_id,
            validation.value,
          )
          if (
            result.status === 'complete' &&
            currentFlowIsValid(snapshot, flowGeneration, flow.flow_id)
          ) {
            await refreshRef.current()
          }
          return result
        },
        'oauth-browser-complete',
      )
      if (
        !outcome.executed ||
        !currentFlowIsValid(snapshot, flowGeneration, flow.flow_id)
      ) {
        return
      }
      if (outcome.value.status === 'complete') {
        clearFlow()
        setBrowser(null)
        setRedirectUrl('')
        setBusyAction(null)
        setMessage(null)
        setInputError(null)
      }
    } catch (cause) {
      if (
        claimed &&
        currentFlowIsValid(snapshot, flowGeneration, flow.flow_id)
      ) {
        setInputError(oauthErrorMessageKey(cause))
        setMessage(null)
      }
    } finally {
      if (claimed && flowGenerationRef.current === flowGeneration) {
        busyRef.current = false
        setBusyAction(null)
      }
    }
  }

  const authorizeUrl = browser ? safeOAuthUrl(browser.authorize_url) : null
  const busy = busyAction !== null
  const copyLabels = {
    idle: t('copy'),
    copied: t('copyDone'),
    failed: t('copyFailed'),
  }

  return (
    <section aria-label={t('endpointOAuthBrowserLogin')} className="grid gap-3">
      {!browser ? (
        <Button
          className="text-sm justify-self-start [&_svg]:size-4"
          disabled={actionPending || busy}
          onClick={() => void startBrowser()}
          type="button"
        >
          {busyAction === 'start' ? (
            <LoaderCircle aria-hidden="true" className="animate-spin" />
          ) : null}
          {t('endpointOAuthBrowserStart')}
        </Button>
      ) : (
        <div className="grid min-w-0 gap-3">
          <div className="flex flex-wrap items-center gap-2">
            {authorizeUrl ? (
              <a
                className="inline-flex min-h-9 items-center gap-2 rounded-md border px-3 text-sm font-medium hover:bg-muted focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
                href={authorizeUrl}
                rel="noreferrer"
                target="_blank"
              >
                <ExternalLink aria-hidden="true" className="size-4" />
                {t('endpointOAuthOpenAuthorize')}
              </a>
            ) : null}
            <CopyButton
              disabled={actionPending}
              labels={copyLabels}
              value={browser.authorize_url}
            />
            <Button
              className="text-sm [&_svg]:size-4"
              disabled={actionPending || busy}
              onClick={() => void startBrowser()}
              type="button"
              variant="outline"
            >
              {busyAction === 'start' ? (
                <LoaderCircle aria-hidden="true" className="animate-spin" />
              ) : null}
              {t('endpointOAuthBrowserRestart')}
            </Button>
          </div>
          <div className="grid min-w-0 gap-1">
            <label
              className="text-xs font-medium"
              htmlFor="endpoint-oauth-redirect"
            >
              {t('endpointOAuthRedirectUrl')}
            </label>
            <Input
              aria-describedby={
                inputError
                  ? 'endpoint-oauth-redirect-error'
                  : 'endpoint-oauth-redirect-hint'
              }
              aria-invalid={inputError ? true : undefined}
              autoCapitalize="off"
              autoComplete="off"
              autoCorrect="off"
              className="w-full md:text-sm"
              disabled={actionPending || busy}
              id="endpoint-oauth-redirect"
              onChange={(event) => updateRedirectUrl(event.currentTarget.value)}
              placeholder={t('endpointOAuthRedirectPlaceholder')}
              spellCheck={false}
              type="password"
              value={redirectUrl}
            />
            {inputError ? (
              <p
                className="break-words text-sm text-destructive"
                id="endpoint-oauth-redirect-error"
                role="alert"
              >
                {t(inputError)}
              </p>
            ) : (
              <p
                className="text-xs text-muted-foreground"
                id="endpoint-oauth-redirect-hint"
              >
                {t('endpointOAuthRedirectHint')}
              </p>
            )}
          </div>
          <Button
            className="justify-self-start text-sm [&_svg]:size-4"
            disabled={actionPending || busy || redirectUrl.trim().length === 0}
            onClick={() => void completeBrowser()}
            type="button"
          >
            {busyAction === 'complete' ? (
              <LoaderCircle aria-hidden="true" className="animate-spin" />
            ) : null}
            {t('endpointOAuthComplete')}
          </Button>
        </div>
      )}
      {message ? (
        <p className="break-words text-sm text-destructive" role="alert">
          {t(message)}
        </p>
      ) : null}
    </section>
  )
}
