import { Alert } from '@cloudiful/ui/feedback'
import { useQuery } from '@tanstack/react-query'
import {
  KeyRound,
  LoaderCircle,
  PlugZap,
  RefreshCw,
  Unplug,
} from 'lucide-react'
import type { McpServer } from '@/generated/admin-api'
import { getMcpOauthStatusOptions } from '@/generated/admin-api/@tanstack/react-query.gen'
import { Button } from '@cloudiful/ui/controls'
import { useLocale } from '@/lib/i18n'
import { isMcpSharedServer } from '@/lib/mcp'
import { useSessionStore } from '@/lib/session'

type McpOAuthPanelProps = {
  server: McpServer
  pending: boolean
  scopes?: string[]
  onConnect: (server: McpServer) => void
  onDisconnect: (server: McpServer) => void
}

const PROVIDER_SCOPES: Record<string, string[]> = {
  generic: ['read-mcp'],
  context7: ['profile', 'email', 'offline_access'],
  firecrawl: ['firecrawl:global', 'offline_access'],
  parallel: ['*'],
}

export function McpOAuthPanel({
  server,
  pending,
  scopes,
  onConnect,
  onDisconnect,
}: McpOAuthPanelProps) {
  const { t } = useLocale()
  const me = useSessionStore((state) => state.me)
  const isShared = isMcpSharedServer(server)
  const ownedByCurrentUser =
    server.scope === 'user' && me != null && server.owner_user_id === me.user_id
  const canManage = isShared ? me?.is_admin === true : ownedByCurrentUser
  const queryEnabled =
    canManage && server.auth_mode === 'oauth' && server.server_id !== ''
  const statusQuery = useQuery({
    ...getMcpOauthStatusOptions({
      path: { server_id: server.server_id },
    }),
    enabled: queryEnabled,
    retry: false,
    refetchOnWindowFocus: true,
    refetchInterval: (query) =>
      query.state.data?.status === 'authorizing' ? 3000 : false,
  })
  const status = statusQuery.isError ? undefined : statusQuery.data
  const reason = status?.reason?.trim() ?? ''
  const missing = status != null && reason !== ''
  const value = status == null ? null : missing ? 'disconnected' : status.status
  const isLoading =
    queryEnabled &&
    (statusQuery.isPending || (statusQuery.isError && statusQuery.isFetching))
  const isUnknown =
    queryEnabled &&
    (statusQuery.isError || (!statusQuery.isPending && status == null))
  const label = isLoading
    ? t('oauthStatusLoading')
    : isUnknown
      ? t('oauthStatusUnknown')
      : value === 'connected'
        ? t('oauthStatusConnected')
        : value === 'authorizing'
          ? t('oauthStatusAuthorizing')
          : value === 'reauth_required'
            ? t('oauthStatusReauthRequired')
            : t('oauthStatusDisconnected')
  const canConnect =
    queryEnabled &&
    canManage &&
    !pending &&
    !missing &&
    !isLoading &&
    !isUnknown &&
    value !== 'authorizing'
  const displayScopes =
    scopes && scopes.length > 0
      ? scopes
      : status?.scopes && status.scopes.length > 0
        ? status.scopes
        : (PROVIDER_SCOPES[server.provider_kind ?? 'generic'] ?? ['read-mcp'])
  const canDisconnect =
    queryEnabled &&
    canManage &&
    !pending &&
    !missing &&
    (statusQuery.isError || (status != null && value !== 'disconnected'))

  if (!canManage) return null

  return (
    <section
      aria-label={t('authModeOAuth')}
      className="grid min-w-0 gap-2 rounded-md border p-3"
    >
      <div className="flex items-center gap-2">
        <KeyRound aria-hidden="true" className="size-4" />
        <span className="font-medium">{t('authModeOAuth')}</span>
        {queryEnabled ? (
          <span className="text-sm text-muted-foreground">{label}</span>
        ) : null}
        {statusQuery.isFetching ? (
          <LoaderCircle
            aria-label={t('loading')}
            className="size-4 animate-spin text-muted-foreground"
          />
        ) : null}
      </div>
      {isShared ? (
        <Alert density="compact">{t('oauthSharedWarning')}</Alert>
      ) : null}
      {missing ? (
        <Alert tone="danger" density="compact">
          {t('oauthConfigMissing')}: {reason}
        </Alert>
      ) : null}
      {statusQuery.isError ? (
        <div className="grid gap-1" role="alert">
          <p className="text-xs text-destructive">
            {t('oauthStatusUnavailable')}
          </p>
          <Button
            className="[&_svg:not([class*='size-'])]:size-4 text-sm justify-self-start"
            disabled={statusQuery.isFetching}
            onClick={() => statusQuery.refetch()}
            type="button"
            variant="outline"
          >
            {statusQuery.isFetching ? (
              <LoaderCircle aria-hidden="true" className="animate-spin" />
            ) : (
              <RefreshCw aria-hidden="true" />
            )}
            {t('oauthRetry')}
          </Button>
        </div>
      ) : null}
      {status?.expires_at && !isUnknown ? (
        <p className="text-xs text-muted-foreground">
          {t('oauthExpires')}: {new Date(status.expires_at).toLocaleString()}
        </p>
      ) : null}
      <p className="text-xs text-muted-foreground">
        {t('oauthScopes')}: {displayScopes.join(' ')}
      </p>
      <div className="flex flex-wrap gap-2">
        <Button
          className="text-sm [&_svg]:size-4"
          disabled={!canConnect}
          onClick={() => onConnect(server)}
          type="button"
          variant="outline"
        >
          <PlugZap aria-hidden="true" />
          {value === 'connected' || value === 'reauth_required'
            ? t('oauthReconnect')
            : t('oauthConnect')}
        </Button>
        <Button
          className="text-sm [&_svg]:size-4"
          disabled={!canDisconnect}
          onClick={() => onDisconnect(server)}
          type="button"
          variant="outline"
        >
          <Unplug aria-hidden="true" />
          {t('oauthDisconnect')}
        </Button>
      </div>
    </section>
  )
}
