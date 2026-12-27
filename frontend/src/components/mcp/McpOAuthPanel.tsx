import { Alert } from '@cloudiful/ui/feedback'
import { Button, Switch } from '@cloudiful/ui/controls'
import {
  KeyRound,
  LoaderCircle,
  PlugZap,
  RefreshCw,
  Unplug,
} from 'lucide-react'
import type { McpServer } from '@/generated/admin-api'
import { useLocale, type Translate } from '@/lib/i18n'
import { oauthLabel, renewalLabel, useMcpOAuthStatus } from '@/lib/mcp-oauth'

type McpOAuthPanelProps = {
  server: McpServer
  pendingOrigin: string | null
  scopes?: string[]
  onConnect: (server: McpServer) => void
  onDisconnect: (server: McpServer) => void
  onRenewal: (server: McpServer, enabled: boolean) => void
}

const PROVIDER_SCOPES: Record<string, string[]> = {
  generic: ['read-mcp'],
  context7: ['profile', 'email', 'offline_access'],
  firecrawl: ['firecrawl:global', 'offline_access'],
  parallel: ['*'],
}

function failureLabel(code: string | null | undefined, t: Translate) {
  switch (code) {
    case 'network_error':
      return t('oauthNetwork')
    case 'temporary_error':
      return t('oauthTemporary')
    case 'invalid_grant':
      return t('oauthRejected')
    case 'outcome_unknown':
      return t('oauthUncertain')
    default:
      return t('oauthFailed')
  }
}

export function McpOAuthPanel({
  server,
  pendingOrigin,
  scopes,
  onConnect,
  onDisconnect,
  onRenewal,
}: McpOAuthPanelProps) {
  const { t, locale } = useLocale()
  const query = useMcpOAuthStatus(server)
  if (!query.isEnabled) return null
  const status = query.isSuccess ? query.data : undefined
  const health = status?.renewal
  const value = status?.status
  const blocked =
    pendingOrigin !== null || !status || Boolean(status.reason?.trim())
  const displayScopes = scopes?.length
    ? scopes
    : status?.scopes.length
      ? status.scopes
      : (PROVIDER_SCOPES[server.provider_kind ?? 'generic'] ?? ['read-mcp'])
  const spin = (
    <LoaderCircle
      aria-label={t('loading')}
      className="size-4 shrink-0 animate-spin"
    />
  )
  return (
    <section
      aria-label={t('authModeOAuth')}
      className="grid min-w-0 gap-2 rounded-md border p-3"
    >
      <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
        <KeyRound aria-hidden="true" className="size-4 shrink-0" />
        <span className="font-medium">{t('authModeOAuth')}</span>
        <span className="text-sm text-muted-foreground">
          {oauthLabel(query, t)}
        </span>
        {status?.expires_at && (
          <span className="min-w-0 break-words text-xs text-muted-foreground">
            {t('oauthExpires')}:{' '}
            {new Date(status.expires_at).toLocaleString(locale)}
          </span>
        )}
        {query.isLoading && spin}
      </div>
      {query.isError && (
        <div className="grid gap-1" role="alert">
          <p className="text-xs text-destructive">
            {t('oauthStatusUnavailable')}
          </p>
          <Button
            className="text-sm justify-self-start"
            disabled={query.isFetching}
            onClick={() => query.refetch()}
            type="button"
            variant="outline"
          >
            {query.isFetching ? spin : <RefreshCw aria-hidden="true" />}
            {t('oauthRetry')}
          </Button>
        </div>
      )}
      {health && (
        <div className="grid min-w-0 gap-1 text-xs text-muted-foreground">
          <label className="flex items-center gap-2 text-sm text-foreground">
            <Switch
              checked={health.enabled}
              disabled={blocked || value === 'authorizing'}
              onChange={(event) =>
                onRenewal(server, event.currentTarget.checked)
              }
            />
            {t('oauthRenewal')}
            {pendingOrigin === 'oauth-renewal' && spin}
          </label>
          <p>
            {t('oauthLast')}:{' '}
            {health.last_refreshed_at
              ? new Date(health.last_refreshed_at).toLocaleString(locale)
              : t('oauthNever')}
          </p>
          {health.paused_reason !== 'reauth_required' && (
            <p>
              {renewalLabel(health, t)}
              {health.next_refresh_at &&
                `: ${new Date(health.next_refresh_at).toLocaleString(locale)}`}
            </p>
          )}
          {health.consecutive_failures > 0 && (
            <Alert tone="danger" density="compact">
              {failureLabel(health.error_code, t)} ·{' '}
              {t('oauthFailures', { count: health.consecutive_failures })}
            </Alert>
          )}
        </div>
      )}
      <p className="break-all text-xs text-muted-foreground">
        {t('oauthScopes')}: {displayScopes.join(' ')}
      </p>
      <div className="flex flex-wrap gap-2">
        <Button
          className="text-sm [&_svg]:size-4"
          disabled={blocked || value === 'authorizing'}
          onClick={() => onConnect(server)}
          type="button"
          variant="outline"
        >
          {pendingOrigin === 'oauth-connect' ? (
            spin
          ) : (
            <PlugZap aria-hidden="true" />
          )}
          {health || value === 'connected' || value === 'reauth_required'
            ? t('oauthReconnect')
            : t('oauthConnect')}
        </Button>
        <Button
          className="text-sm [&_svg]:size-4"
          disabled={blocked || value === 'disconnected'}
          onClick={() => onDisconnect(server)}
          type="button"
          variant="outline"
        >
          {pendingOrigin === 'oauth-disconnect' ? (
            spin
          ) : (
            <Unplug aria-hidden="true" />
          )}
          {t('oauthDisconnect')}
        </Button>
      </div>
    </section>
  )
}
