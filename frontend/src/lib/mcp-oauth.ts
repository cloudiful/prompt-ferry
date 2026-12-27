import { useQuery } from '@tanstack/react-query'
import type {
  McpOAuthRenewal,
  McpServer,
  MeResponse,
} from '@/generated/admin-api'
import { getMcpOauthStatusOptions } from '@/generated/admin-api/@tanstack/react-query.gen'
import type { Translate } from '@/lib/i18n'
import { isMcpSharedServer } from '@/lib/mcp'
import { useSessionStore } from '@/lib/session'

export function canManageMcpOAuth(server: McpServer, me: MeResponse | null) {
  return (
    me != null &&
    server.server_id !== '' &&
    server.auth_mode === 'oauth' &&
    server.transport === 'http' &&
    (isMcpSharedServer(server)
      ? me.is_admin
      : server.scope === 'user' && server.owner_user_id === me.user_id)
  )
}

export function useMcpOAuthStatus(server: McpServer | null) {
  const me = useSessionStore((state) => state.me)
  const enabled = server != null && canManageMcpOAuth(server, me)
  const options = getMcpOauthStatusOptions({
    path: { server_id: server?.server_id ?? '' },
  })
  return useQuery({
    ...options,
    queryKey: [
      {
        ...options.queryKey[0],
        tags: [String(me?.user_id), String(me?.is_admin)],
      },
    ],
    enabled,
    retry: false,
    refetchOnWindowFocus: true,
    refetchInterval: ({ state: { data } }) =>
      data?.status === 'authorizing' ||
      data?.renewal?.paused_reason === 'refreshing'
        ? 3000
        : data?.renewal?.enabled
          ? 60_000
          : false,
  })
}

export function oauthLabel(
  query: ReturnType<typeof useMcpOAuthStatus>,
  t: Translate,
) {
  if (query.isPending) return t('oauthStatusLoading')
  if (query.isError || !query.data) return t('oauthStatusUnknown')
  if (query.data.reason?.trim()) return t('oauthConfigMissing')
  switch (query.data.status) {
    case 'connected':
      return t('oauthStatusConnected')
    case 'expired':
      return t('oauthExpired')
    case 'authorizing':
      return t('oauthStatusAuthorizing')
    case 'reauth_required':
      return t('oauthStatusReauthRequired')
    case 'disconnected':
      return t('oauthStatusDisconnected')
    default:
      return t('oauthStatusUnknown')
  }
}

export function renewalLabel(health: McpOAuthRenewal, t: Translate) {
  switch (health.paused_reason) {
    case 'reauth_required':
      return t('oauthStatusReauthRequired')
    case 'server_disabled':
      return t('oauthServerDisabled')
    case 'unavailable':
      return t('oauthConfigMissing')
    case 'disabled':
      return t('oauthRenewalOff')
    case 'no_refresh_token':
      return t('oauthNoToken')
    case 'no_expiry':
      return t('oauthNoExpiry')
    case 'refreshing':
      return t('oauthRefreshing')
    case null:
    case undefined:
      if (health.next_refresh_at)
        return t(health.consecutive_failures ? 'oauthRetryAt' : 'oauthNext')
  }
  return t('oauthScheduleUnknown')
}
