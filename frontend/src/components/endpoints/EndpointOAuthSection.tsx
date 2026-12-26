import { LoaderCircle, RefreshCw } from 'lucide-react'
import { useEffect, useEffectEvent, useRef, useState } from 'react'
import type { EndpointOAuthStatusResponse } from '@/generated/admin-api'
import type { MessageKey } from '@/i18n'
import type { AsyncActionOutcome } from '@/lib/async-action'
import {
  clearEndpointOAuthToken,
  getEndpointOAuthStatus,
  refreshEndpointOAuthToken,
} from '@/api/endpoint-oauth'
import { EndpointOAuthBrowserLogin } from '@/components/endpoints/EndpointOAuthBrowserLogin'
import { EndpointOAuthDeviceLogin } from '@/components/endpoints/EndpointOAuthDeviceLogin'
import { Badge, Button } from '@cloudiful/ui/controls'
import { ConfirmDialog } from '@cloudiful/ui/overlay'
import { useLocale } from '@/lib/i18n'
import {
  oauthErrorCode,
  oauthErrorMessageKey,
  type OAuthStatusSnapshot,
  type RunOAuthAction,
} from '@/models/endpoints/oauth'

type EndpointOAuthSectionProps = {
  actionPending: boolean
  endpointId: string
  reloginOpen: boolean
  setReloginOpen: (open: boolean) => void
  runAction: RunOAuthAction
}

function formatExpiresAt(value: string, locale: string): string {
  const date = new Date(value)
  if (Number.isNaN(date.getTime())) return value
  return new Intl.DateTimeFormat(locale, {
    day: 'numeric',
    hour: 'numeric',
    minute: 'numeric',
    month: 'numeric',
    second: 'numeric',
    year: 'numeric',
  }).format(date)
}

export function EndpointOAuthSection({
  actionPending,
  endpointId,
  reloginOpen,
  setReloginOpen,
  runAction,
}: EndpointOAuthSectionProps) {
  const { locale, t } = useLocale()
  const [status, setStatus] = useState<EndpointOAuthStatusResponse | null>(null)
  const [statusError, setStatusError] = useState<MessageKey | null>(null)
  const [refreshing, setRefreshing] = useState(false)
  const [clearing, setClearing] = useState(false)
  const [loginMethod, setLoginMethod] = useState<'browser' | 'device'>(
    'browser',
  )
  const [clearConfirmOpen, setClearConfirmOpen] = useState(false)
  const readGenerationRef = useRef(0)
  const activeRef = useRef(true)
  const identityRef = useRef({ endpointId })
  const runActionRef = useRef(runAction)

  if (identityRef.current.endpointId !== endpointId)
    identityRef.current = { endpointId }
  runActionRef.current = runAction

  function isCurrent(snapshot: OAuthStatusSnapshot): boolean {
    return activeRef.current && snapshot === identityRef.current
  }

  function applyStatus(
    snapshot: OAuthStatusSnapshot,
    next: EndpointOAuthStatusResponse,
  ): void {
    if (!isCurrent(snapshot)) return
    setStatus(next)
    setStatusError(null)
  }

  async function refreshStatus(): Promise<void> {
    const snapshot = identityRef.current
    if (!isCurrent(snapshot)) return
    const requestGeneration = ++readGenerationRef.current
    setStatusError(null)
    try {
      const next = await getEndpointOAuthStatus(snapshot.endpointId)
      if (
        requestGeneration !== readGenerationRef.current ||
        !isCurrent(snapshot)
      ) {
        return
      }
      applyStatus(snapshot, next)
    } catch (cause) {
      if (
        requestGeneration === readGenerationRef.current &&
        isCurrent(snapshot)
      ) {
        setStatusError(oauthErrorMessageKey(cause))
      }
    }
  }

  function invalidateReads(endpointIdToInvalidate: string): void {
    if (endpointIdToInvalidate === identityRef.current.endpointId) {
      readGenerationRef.current += 1
    }
  }

  async function runGuarded<T>(
    actionEndpointId: string,
    action: () => Promise<T>,
    label: string,
  ): Promise<AsyncActionOutcome<T>> {
    const snapshot = identityRef.current
    const run = runActionRef.current
    if (
      !run ||
      actionEndpointId !== snapshot.endpointId ||
      !isCurrent(snapshot)
    ) {
      return { executed: false }
    }
    return run(
      actionEndpointId,
      async () => {
        if (!isCurrent(snapshot)) return undefined as T
        invalidateReads(actionEndpointId)
        return action()
      },
      label,
    )
  }

  const loadStatus = useEffectEvent(refreshStatus)
  useEffect(() => {
    activeRef.current = true
    setStatus(null)
    setStatusError(null)
    setRefreshing(false)
    setClearing(false)
    setLoginMethod('browser')
    setReloginOpen(false)
    setClearConfirmOpen(false)
    void loadStatus()
    return () => {
      activeRef.current = false
      readGenerationRef.current += 1
    }
  }, [endpointId, setReloginOpen])

  useEffect(() => {
    if (status?.state !== 'invalidated') {
      setReloginOpen(false)
    }
  }, [status?.state, setReloginOpen])

  async function refreshToken(): Promise<void> {
    const snapshot = identityRef.current
    let claimed = false
    try {
      await runGuarded(
        snapshot.endpointId,
        async () => {
          claimed = true
          setRefreshing(true)
          setStatusError(null)
          try {
            const next = await refreshEndpointOAuthToken(snapshot.endpointId)
            applyStatus(snapshot, next)
          } catch (cause) {
            if (oauthErrorCode(cause) === 'oauth_invalid_grant') {
              if (isCurrent(snapshot)) await refreshStatus()
            }
            throw cause
          }
        },
        'oauth-refresh',
      )
    } catch (cause) {
      if (
        claimed &&
        isCurrent(snapshot) &&
        oauthErrorCode(cause) !== 'oauth_invalid_grant'
      ) {
        setStatusError(oauthErrorMessageKey(cause))
      }
    } finally {
      if (claimed && isCurrent(snapshot)) {
        setRefreshing(false)
      }
    }
  }

  async function clearToken(): Promise<void> {
    const snapshot = identityRef.current
    let claimed = false
    try {
      const outcome = await runGuarded(
        snapshot.endpointId,
        async () => {
          claimed = true
          setClearing(true)
          setStatusError(null)
          await clearEndpointOAuthToken(snapshot.endpointId)
          if (!isCurrent(snapshot)) return
          applyStatus(snapshot, {
            endpoint_id: snapshot.endpointId,
            plan: 'platform_api_key',
            has_oauth_token: false,
            expires_at: null,
            expired: false,
            state: 'not_logged_in',
          })
          await refreshStatus()
        },
        'oauth-clear',
      )
      if (claimed && outcome.executed && isCurrent(snapshot)) {
        setClearConfirmOpen(false)
      }
    } catch (cause) {
      if (claimed && isCurrent(snapshot)) {
        setStatusError(oauthErrorMessageKey(cause))
      }
    } finally {
      if (claimed && isCurrent(snapshot)) {
        setClearing(false)
      }
    }
  }

  function openClearConfirm(): void {
    setStatusError(null)
    setClearConfirmOpen(true)
  }

  const state = status?.state ?? 'not_logged_in'
  const hasToken = status?.has_oauth_token ?? false
  const expiresAt = status?.expires_at
  const canLogin =
    status !== null && (state === 'not_logged_in' || state === 'invalidated')
  const Login =
    loginMethod === 'browser'
      ? EndpointOAuthBrowserLogin
      : EndpointOAuthDeviceLogin
  const stateLabel =
    state === 'invalidated'
      ? t('endpointOAuthInvalidated')
      : state === 'expired'
        ? t('endpointOAuthExpired')
        : state === 'valid'
          ? t('endpointOAuthLoggedIn')
          : t('endpointOAuthNotLoggedIn')
  const stateTone =
    state === 'invalidated'
      ? 'danger'
      : state === 'expired'
        ? 'warning'
        : state === 'valid'
          ? 'success'
          : 'neutral'

  return (
    <section aria-label={t('endpointOAuth')} className="grid min-w-0 gap-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <span className="text-sm font-medium">{t('endpointOAuth')}</span>
          {status ? (
            <Badge tone={stateTone}>{stateLabel}</Badge>
          ) : (
            <span className="text-xs text-muted-foreground">
              {t('endpointOAuthLoading')}
            </span>
          )}
          {status && hasToken && state !== 'invalidated' && expiresAt ? (
            <span className="text-xs text-muted-foreground">
              {t('endpointOAuthExpiresAt')}:{' '}
              {formatExpiresAt(expiresAt, locale)}
            </span>
          ) : null}
        </div>
        {status ? (
          <div className="flex flex-wrap items-center gap-2">
            {state === 'valid' || state === 'expired' ? (
              <Button
                className="text-sm [&_svg]:size-4"
                disabled={actionPending || refreshing || clearing}
                onClick={() => void refreshToken()}
                type="button"
                variant="outline"
              >
                {refreshing ? (
                  <LoaderCircle aria-hidden="true" className="animate-spin" />
                ) : (
                  <RefreshCw aria-hidden="true" />
                )}
                {t('endpointOAuthRefresh')}
              </Button>
            ) : null}
            {canLogin ? (
              <Button
                aria-controls="endpoint-oauth-login"
                aria-expanded={reloginOpen}
                className="text-sm [&_svg]:size-4"
                disabled={actionPending || clearing}
                onClick={() => {
                  if (
                    !reloginOpen &&
                    !hasToken &&
                    !window.confirm(t('platformLoginConfirm'))
                  )
                    return
                  setReloginOpen(!reloginOpen)
                }}
                type="button"
              >
                {reloginOpen
                  ? t('endpointOAuthCollapseLogin')
                  : t(
                      hasToken ? 'endpointOAuthRelogin' : 'platformSwitchLogin',
                    )}
              </Button>
            ) : null}
            {hasToken ? (
              <Button
                disabled={actionPending || refreshing || clearing}
                onClick={openClearConfirm}
                variant="outline"
              >
                {t('platformSwitchKeys')}
              </Button>
            ) : null}
          </div>
        ) : null}
      </div>
      {statusError ? (
        <div className="flex flex-wrap items-center gap-2" role="alert">
          <p className="break-words text-sm text-destructive">
            {t(statusError)}
          </p>
          {status === null ? (
            <Button
              className="text-sm"
              disabled={refreshing}
              onClick={() => void refreshStatus()}
              type="button"
              variant="outline"
            >
              {t('retry')}
            </Button>
          ) : null}
        </div>
      ) : null}
      {canLogin && reloginOpen ? (
        <div className="grid min-w-0 gap-3" id="endpoint-oauth-login">
          <fieldset className="grid gap-1" disabled={actionPending}>
            <legend className="text-xs font-medium">
              {t('endpointOAuthMethod')}
            </legend>
            <div className="flex flex-wrap items-center gap-x-4 gap-y-2 text-sm">
              <label className="inline-flex min-h-8 items-center gap-2">
                <input
                  checked={loginMethod === 'browser'}
                  name={`endpoint-oauth-method-${endpointId}`}
                  onChange={() => setLoginMethod('browser')}
                  type="radio"
                />
                <span>{t('endpointOAuthBrowserLogin')}</span>
                <Badge tone="info">{t('endpointOAuthRecommended')}</Badge>
              </label>
              <label className="inline-flex min-h-8 items-center gap-2">
                <input
                  checked={loginMethod === 'device'}
                  name={`endpoint-oauth-method-${endpointId}`}
                  onChange={() => setLoginMethod('device')}
                  type="radio"
                />
                <span>{t('endpointOAuthDeviceLogin')}</span>
              </label>
            </div>
          </fieldset>
          <Login
            actionPending={actionPending}
            captureStatusSnapshot={() => identityRef.current}
            endpointId={endpointId}
            isSnapshotCurrent={isCurrent}
            refreshStatus={refreshStatus}
            runAction={runGuarded}
          />
        </div>
      ) : null}
      <ConfirmDialog
        cancelLabel={t('cancel')}
        confirmLabel={t('platformSwitchKeys')}
        description={t('platformClearConfirm')}
        destructive
        onConfirm={() => void clearToken()}
        onOpenChange={(open) => {
          if (!open && (clearing || actionPending)) return
          setClearConfirmOpen(open)
          if (!open) setStatusError(null)
        }}
        open={clearConfirmOpen}
        pending={actionPending || clearing}
        title={t('endpointOAuthClearConfirmTitle')}
      >
        {statusError ? (
          <p className="break-words text-sm text-destructive" role="alert">
            {t(statusError)}
          </p>
        ) : null}
      </ConfirmDialog>
    </section>
  )
}
