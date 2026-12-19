import type {
  EndpointOAuthStatusResponse,
  EndpointPlan,
  EndpointProvider,
} from '@/generated/admin-api'
import type { MessageKey } from '@/i18n'
import type { EndpointForm } from '@/models'
import type { AsyncActionOutcome } from '@/lib/async-action'

export type RunOAuthAction = <T>(
  endpointId: string,
  action: () => Promise<T>,
  label: string,
) => Promise<AsyncActionOutcome<T>>

export type OAuthStatusSnapshot = {
  endpointId: string
  dialogGeneration: number
  provider: EndpointProvider
  plan: EndpointPlan
  has_oauth_token: boolean
  userPlanRevision: number
}

export type OAuthStatusContext = Pick<
  OAuthStatusSnapshot,
  'endpointId' | 'dialogGeneration' | 'userPlanRevision'
>

export type OAuthStatusValue = Pick<
  EndpointOAuthStatusResponse,
  'has_oauth_token' | 'plan'
>

export type OAuthRedirectValidation =
  { ok: true; value: string } | { ok: false; messageKey: MessageKey }

export function applyOAuthStatusToForm(
  form: EndpointForm,
  snapshot: OAuthStatusSnapshot,
  status: OAuthStatusValue,
  current: OAuthStatusContext,
): EndpointForm | null {
  if (
    snapshot.provider !== 'openai' ||
    form.provider !== 'openai' ||
    current.endpointId !== snapshot.endpointId ||
    current.dialogGeneration !== snapshot.dialogGeneration
  ) {
    return null
  }

  let plan = form.plan
  if (!status.has_oauth_token) {
    plan = 'platform_api_key'
  } else if (
    !snapshot.has_oauth_token &&
    current.userPlanRevision === snapshot.userPlanRevision &&
    form.plan === snapshot.plan
  ) {
    plan = status.plan
  }

  if (form.has_oauth_token === status.has_oauth_token && form.plan === plan) {
    return form
  }

  return { ...form, has_oauth_token: status.has_oauth_token, plan }
}

function apiErrorEnvelope(cause: unknown): unknown {
  if (!cause || typeof cause !== 'object') return null
  if ('error' in cause) return (cause as { error?: unknown }).error
  return cause
}

export function oauthErrorCode(cause: unknown): string | null {
  const envelope = apiErrorEnvelope(cause)
  if (!envelope || typeof envelope !== 'object' || !('code' in envelope)) {
    return null
  }
  const code = (envelope as { code?: unknown }).code
  return typeof code === 'string' ? code : null
}

function oauthErrorMessage(cause: unknown): string {
  const envelope = apiErrorEnvelope(cause)
  if (!envelope || typeof envelope !== 'object' || !('message' in envelope)) {
    return ''
  }
  const message = (envelope as { message?: unknown }).message
  return typeof message === 'string' ? message : ''
}

export function oauthErrorMessageKey(cause: unknown): MessageKey {
  const code = oauthErrorCode(cause)
  switch (code) {
    case 'oauth_invalid_redirect': {
      const message = oauthErrorMessage(cause)
      if (message.includes('missing the authorization code')) {
        return 'endpointOAuthErrorMissingCode'
      }
      if (message.includes('does not match the pending login state')) {
        return 'endpointOAuthErrorStateMismatch'
      }
      return 'endpointOAuthErrorInvalidLink'
    }
    case 'oauth_authorization_denied':
      return 'endpointOAuthErrorDenied'
    case 'oauth_invalid_grant':
      return 'endpointOAuthErrorInvalidGrant'
    case 'oauth_rate_limited':
      return 'endpointOAuthErrorRateLimited'
    case 'oauth_flow_expired':
    case 'oauth_flow_not_found':
      return 'endpointOAuthErrorExpired'
    case 'oauth_upstream_error':
      return 'endpointOAuthErrorUpstream'
    case 'oauth_not_configured':
      return 'endpointOAuthErrorNotConfigured'
    default:
      return 'endpointOAuthErrorGeneric'
  }
}

export function safeOAuthUrl(value: string): string | null {
  try {
    const url = new URL(value)
    return url.protocol === 'http:' || url.protocol === 'https:'
      ? url.toString()
      : null
  } catch {
    return null
  }
}

function expectedOAuthState(authorizeUrl: string): string | null {
  try {
    return new URL(authorizeUrl).searchParams.get('state')?.trim() || null
  } catch {
    return null
  }
}

function looksLikeAuthorizeUrl(value: string, authorizeUrl: string): boolean {
  if (value === authorizeUrl.trim()) return true
  if (!/^https?:\/\//i.test(value)) return false
  try {
    const input = new URL(value)
    const authorize = new URL(authorizeUrl)
    if (
      input.origin === authorize.origin &&
      input.pathname === authorize.pathname
    ) {
      return true
    }
    if (input.pathname.endsWith('/oauth/authorize')) return true
    const params = input.searchParams
    return (
      params.has('code_challenge') ||
      params.get('response_type') === 'code' ||
      (params.has('redirect_uri') && params.has('client_id'))
    )
  } catch {
    return false
  }
}

function parseOAuthRedirectParams(value: string): URLSearchParams | null {
  if (/^[a-z][a-z0-9+.-]*:/i.test(value)) {
    let url: URL
    try {
      url = new URL(value)
    } catch {
      return null
    }
    if (url.protocol !== 'http:' && url.protocol !== 'https:') return null
    return url.searchParams
  }
  if (value.startsWith('#')) return null
  const query = value.startsWith('?') ? value.slice(1) : value
  if (!query.includes('=')) return null
  return new URLSearchParams(query)
}

export function validateOAuthRedirectUrl(
  value: string,
  authorizeUrl: string,
): OAuthRedirectValidation {
  const trimmed = value.trim()
  if (!trimmed) {
    return { ok: false, messageKey: 'endpointOAuthErrorRequired' }
  }
  if (looksLikeAuthorizeUrl(trimmed, authorizeUrl)) {
    return { ok: false, messageKey: 'endpointOAuthErrorAuthorizeLink' }
  }
  const params = parseOAuthRedirectParams(trimmed)
  if (!params) {
    return { ok: false, messageKey: 'endpointOAuthErrorInvalidLink' }
  }
  if (params.has('error')) {
    return { ok: false, messageKey: 'endpointOAuthErrorDenied' }
  }
  if (!(params.get('code') ?? '').trim()) {
    return { ok: false, messageKey: 'endpointOAuthErrorMissingCode' }
  }
  const state = (params.get('state') ?? '').trim()
  if (!state) {
    return { ok: false, messageKey: 'endpointOAuthErrorMissingState' }
  }
  const expected = expectedOAuthState(authorizeUrl)
  if (expected && state !== expected) {
    return { ok: false, messageKey: 'endpointOAuthErrorStateMismatch' }
  }
  return { ok: true, value: trimmed }
}
