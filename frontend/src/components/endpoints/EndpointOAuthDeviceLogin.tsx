import { ExternalLink, LoaderCircle, RefreshCw } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import type { OAuthDeviceStartResponse } from '@/generated/admin-api'
import type { MessageKey } from '@/i18n'
import {
  pollEndpointDeviceLogin,
  startEndpointDeviceLogin,
} from '@/api/endpoint-oauth'
import { CopyButton } from '@cloudiful/ui/feedback'
import { Button } from '@cloudiful/ui/controls'
import { useLocale } from '@/lib/i18n'
import {
  oauthErrorMessageKey,
  safeOAuthUrl,
  type OAuthStatusSnapshot,
  type RunOAuthAction,
} from '@/models/endpoints/oauth'

type EndpointOAuthDeviceLoginProps = {
  actionPending: boolean
  captureStatusSnapshot: () => OAuthStatusSnapshot
  dialogGeneration: number
  endpointId: string
  isSnapshotCurrent: (snapshot: OAuthStatusSnapshot) => boolean
  refreshStatus: () => Promise<void>
  runAction: RunOAuthAction
}

export function EndpointOAuthDeviceLogin({
  actionPending,
  captureStatusSnapshot,
  dialogGeneration,
  endpointId,
  isSnapshotCurrent,
  refreshStatus,
  runAction,
}: EndpointOAuthDeviceLoginProps) {
  const { t } = useLocale()
  const [device, setDevice] = useState<OAuthDeviceStartResponse | null>(null)
  const [starting, setStarting] = useState(false)
  const [polling, setPolling] = useState(false)
  const [message, setMessage] = useState<MessageKey | null>(null)
  const deviceRef = useRef<OAuthDeviceStartResponse | null>(null)
  const startingRef = useRef(false)
  const pollingRef = useRef(false)
  const flowGenerationRef = useRef(0)
  const flowEndpointIdRef = useRef('')
  const pollTimerRef = useRef<number | null>(null)
  const captureRef = useRef(captureStatusSnapshot)
  const isCurrentRef = useRef(isSnapshotCurrent)
  const refreshRef = useRef(refreshStatus)
  const runActionRef = useRef(runAction)

  captureRef.current = captureStatusSnapshot
  isCurrentRef.current = isSnapshotCurrent
  refreshRef.current = refreshStatus
  runActionRef.current = runAction

  function stopPolling(): void {
    if (pollTimerRef.current !== null) {
      window.clearInterval(pollTimerRef.current)
      pollTimerRef.current = null
    }
  }

  function releaseFlow(): void {
    flowGenerationRef.current += 1
    stopPolling()
    flowEndpointIdRef.current = ''
    deviceRef.current = null
    startingRef.current = false
    pollingRef.current = false
  }

  useEffect(() => {
    releaseFlow()
    setDevice(null)
    setStarting(false)
    setPolling(false)
    setMessage(null)
    return () => releaseFlow()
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
      (flowId === undefined || deviceRef.current?.flow_id === flowId)
    )
  }

  async function pollDevice(
    snapshot: OAuthStatusSnapshot,
    flowGeneration: number,
    flowId: string,
  ): Promise<void> {
    if (
      pollingRef.current ||
      !currentFlowIsValid(snapshot, flowGeneration, flowId)
    ) {
      return
    }

    let claimed = false
    try {
      const outcome = await runActionRef.current(
        snapshot.endpointId,
        async () => {
          claimed = true
          pollingRef.current = true
          setPolling(true)
          const result = await pollEndpointDeviceLogin(
            snapshot.endpointId,
            flowId,
          )
          if (
            result.status === 'complete' &&
            currentFlowIsValid(snapshot, flowGeneration, flowId)
          ) {
            await refreshRef.current()
          }
          return result
        },
        'oauth-device-poll',
      )
      if (
        !outcome.executed ||
        !currentFlowIsValid(snapshot, flowGeneration, flowId)
      ) {
        return
      }
      if (outcome.value.status === 'complete') {
        stopPolling()
        flowEndpointIdRef.current = ''
        deviceRef.current = null
        setDevice(null)
        setMessage(null)
      }
    } catch (cause) {
      if (claimed && currentFlowIsValid(snapshot, flowGeneration, flowId)) {
        stopPolling()
        flowEndpointIdRef.current = ''
        deviceRef.current = null
        setDevice(null)
        setMessage(oauthErrorMessageKey(cause))
      }
    } finally {
      if (claimed && flowGenerationRef.current === flowGeneration) {
        pollingRef.current = false
        setPolling(false)
      }
    }
  }

  async function startDevice(): Promise<void> {
    if (startingRef.current) return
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
          stopPolling()
          deviceRef.current = null
          setDevice(null)
          flowEndpointIdRef.current = snapshot.endpointId
          startingRef.current = true
          setStarting(true)
          setMessage(null)
          return startEndpointDeviceLogin(snapshot.endpointId)
        },
        'oauth-device-start',
      )
      if (!outcome.executed || !currentFlowIsValid(snapshot, flowGeneration)) {
        return
      }
      const started = outcome.value
      deviceRef.current = started
      setDevice(started)
      const intervalSeconds = Math.max(1, started.interval_seconds)
      pollTimerRef.current = window.setInterval(() => {
        void pollDevice(snapshot, flowGeneration, started.flow_id)
      }, intervalSeconds * 1000)
    } catch (cause) {
      if (claimed && currentFlowIsValid(snapshot, flowGeneration)) {
        setMessage(oauthErrorMessageKey(cause))
      }
    } finally {
      if (claimed && flowGenerationRef.current === flowGeneration) {
        startingRef.current = false
        setStarting(false)
      }
    }
  }

  const verificationUrl = device ? safeOAuthUrl(device.verification_uri) : null
  const copyLabels = {
    idle: t('copy'),
    copied: t('copyDone'),
    failed: t('copyFailed'),
  }

  return (
    <section aria-label={t('endpointOAuthDeviceLogin')} className="grid gap-3">
      {!device ? (
        <Button
          className="text-sm justify-self-start [&_svg]:size-4"
          disabled={actionPending || starting || polling}
          onClick={() => void startDevice()}
          type="button"
        >
          {starting ? (
            <LoaderCircle aria-hidden="true" className="animate-spin" />
          ) : null}
          {t('endpointOAuthDeviceStart')}
        </Button>
      ) : (
        <div className="grid min-w-0 gap-2">
          <p className="text-xs text-muted-foreground">
            {t('endpointOAuthDeviceHint')}
          </p>
          <div className="flex flex-wrap items-center gap-2">
            <code className="rounded bg-muted px-2 py-1 font-mono text-sm">
              {device.user_code}
            </code>
            <CopyButton
              disabled={actionPending}
              labels={copyLabels}
              value={device.user_code}
            />
          </div>
          <div className="flex flex-wrap items-center gap-2">
            {verificationUrl ? (
              <a
                className="inline-flex min-h-9 items-center gap-2 rounded-md border px-3 text-sm font-medium hover:bg-muted focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
                href={verificationUrl}
                rel="noreferrer"
                target="_blank"
              >
                <ExternalLink aria-hidden="true" className="size-4" />
                {t('endpointOAuthOpenVerification')}
              </a>
            ) : (
              <span className="break-all text-sm">
                {device.verification_uri}
              </span>
            )}
            {verificationUrl ? (
              <CopyButton
                disabled={actionPending}
                labels={copyLabels}
                value={verificationUrl}
              />
            ) : null}
            <Button
              className="text-sm [&_svg]:size-4"
              disabled={actionPending || starting || polling}
              onClick={() => void startDevice()}
              type="button"
              variant="outline"
            >
              {starting ? (
                <LoaderCircle aria-hidden="true" className="animate-spin" />
              ) : (
                <RefreshCw aria-hidden="true" />
              )}
              {t('endpointOAuthDeviceRestart')}
            </Button>
          </div>
          <p
            aria-busy={polling}
            className="flex flex-wrap items-center gap-1 text-xs text-muted-foreground"
          >
            {polling ? (
              <LoaderCircle
                aria-hidden="true"
                className="size-3 animate-spin"
              />
            ) : null}
            <span>{t('endpointOAuthDeviceWaiting')}</span>
          </p>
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
