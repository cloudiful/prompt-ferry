import type {
  EndpointApiKeyRequest,
  ProviderEndpoint,
  PublicAccount,
} from '@/generated/admin-api'

export const NIL_UUID = '00000000-0000-0000-0000-000000000000'
const ASSIGNED_KEY = 'assigned-key-'
const ASSIGNED_OAUTH = 'assigned-oauth-'

export function isLegacyOAuthAccount(account: PublicAccount) {
  return account.source === 'legacy' && account.plan === 'chatgpt_subscription'
}

export function isLegacyKeyAccount(account: PublicAccount) {
  return account.source === 'legacy' && account.plan === 'platform_api_key'
}

export function assignedNodeAccounts(
  endpoint: ProviderEndpoint,
): PublicAccount[] {
  if (endpoint.scope === 'admin' && endpoint.owner_user_id == null) return []
  const base = {
    source: 'legacy' as const,
    endpoint_id: endpoint.endpoint_id,
    endpoint_name: endpoint.name,
    provider: endpoint.provider,
    provider_region: endpoint.provider_region ?? null,
    owner_user_id: null,
    owner_username: null,
    sharing_scope: 'public' as const,
    member_usernames: [],
    admin_disabled: false,
    endpoint_open: false,
    endpoint_enabled: endpoint.enabled,
    expires_at: null,
  }
  const accounts: PublicAccount[] = (endpoint.api_keys ?? []).map((key) => ({
    ...base,
    source: 'legacy',
    account_id:
      key.key_id === NIL_UUID
        ? `${ASSIGNED_KEY}${endpoint.endpoint_id}`
        : key.key_id,
    label: key.key_label.trim() || endpoint.name,
    plan: 'platform_api_key',
    enabled: key.enabled,
    oauth_state: null,
    sharing_revision: key.updated_at,
    created_at: key.created_at,
    updated_at: key.updated_at,
  }))
  if (endpoint.has_oauth_token) {
    accounts.push({
      ...base,
      source: 'legacy',
      account_id: `${ASSIGNED_OAUTH}${endpoint.endpoint_id}`,
      label: endpoint.name,
      plan: 'chatgpt_subscription',
      enabled: true,
      oauth_state: 'valid',
      sharing_revision: endpoint.updated_at,
      created_at: endpoint.created_at,
      updated_at: endpoint.updated_at,
    })
  }
  return accounts
}

export function legacyKeyForAccount(
  endpoint: ProviderEndpoint,
  account: PublicAccount,
) {
  if (!isLegacyKeyAccount(account)) return null
  const keys = endpoint.api_keys ?? []
  const exact = keys.find((key) => key.key_id === account.account_id)
  if (exact) return exact
  return keys.find((key) => key.key_id === NIL_UUID) ?? null
}

export function endpointKeyRequests(
  endpoint: ProviderEndpoint,
): EndpointApiKeyRequest[] {
  return (endpoint.api_keys ?? []).map((key) => ({
    key_id: key.key_id,
    key_label: key.key_label,
    api_key: '',
    enabled: key.enabled,
  }))
}

export function canPauseLegacyAccount(
  endpoint: ProviderEndpoint,
  account: PublicAccount,
) {
  const key = legacyKeyForAccount(endpoint, account)
  if (!key) return false
  if (!key.enabled) return true
  return (endpoint.api_keys ?? []).some(
    (other) => other.key_id !== key.key_id && other.enabled,
  )
}
