import type {
  AdminProviderEndpoint,
  EndpointKeysRequest,
  EndpointRequest,
  ProviderEndpoint,
} from '../../generated/admin-api'
import type {
  EndpointApiKeyForm,
  EndpointForm,
  EndpointKeysForm,
} from '../../models'
import { normalizeScheduleWindowTimes } from '../../models/endpoints/schedule-windows'

// Issue #637: service tiers are free-form strings, not a fixed enum. Trim the
// value and treat blank/whitespace-only input as inherit (`null`) so the
// request leaves the caller/provider default untouched; non-empty values are
// preserved verbatim.
export function normalizeServiceTier(
  value: string | null | undefined,
): string | null {
  const trimmed = value?.trim() ?? ''
  return trimmed === '' ? null : trimmed
}

// Issue #34 P1: `key_label` is the operator-facing nickname shown in token plan
// usage and routing details. The server rejects duplicate non-empty labels, so
// the editor reports them before submit; blank labels are normalized to the
// positional default server-side and never collide.
export function duplicateEndpointApiKeyLabelIndexes(
  keys: ReadonlyArray<Pick<EndpointApiKeyForm, 'key_label'>>,
): number[] {
  const firstIndexByLabel = new Map<string, number>()
  const duplicates = new Set<number>()
  for (const [index, key] of (keys ?? []).entries()) {
    const label = (key?.key_label ?? '').trim()
    if (label === '') continue
    const first = firstIndexByLabel.get(label)
    if (first === undefined) {
      firstIndexByLabel.set(label, index)
      continue
    }
    duplicates.add(first)
    duplicates.add(index)
  }
  return [...duplicates]
}

// Issue #34 P1: the editor exposes the nickname next to the secret, so clearing
// a label must not drop the key. The server matches a submitted row to the
// stored one by `key_id` and keeps both the secret and the label when the
// request fields are blank, so a saved row is always submitted; only a row with
// nothing stored and nothing typed is discarded.
export function isSubmittedEndpointApiKey(
  key: Partial<EndpointApiKeyForm> | null | undefined,
): boolean {
  if (!key) return false
  return (
    key.has_saved_key === true ||
    (key.key_id ?? '') !== '' ||
    (key.key_label ?? '').trim() !== '' ||
    (key.api_key ?? '').trim() !== ''
  )
}

// Issue #409/#1032: the manual protocol override axis. `auto` is represented by
// `protocol_mode: 'auto'` with a null override, so only the explicit protocols
// survive here; anything else (including `auto` or an unknown legacy value)
// normalizes to null.
const ENDPOINT_NATIVE_API_OVERRIDES: readonly NonNullable<
  EndpointForm['native_api_override']
>[] = ['anthropic_messages', 'responses', 'chat', 'embeddings', 'realtime']

export function normalizeEndpointNativeApiOverride(
  value: unknown,
): EndpointForm['native_api_override'] {
  return ENDPOINT_NATIVE_API_OVERRIDES.includes(
    value as NonNullable<EndpointForm['native_api_override']>,
  )
    ? (value as NonNullable<EndpointForm['native_api_override']>)
    : null
}

export function createEmptyEndpointForm(): EndpointForm {
  return {
    endpoint_id: '',
    scope: 'admin',
    owner_user_id: null,
    name: '',
    provider: 'generic',
    provider_region: null,
    // Issue #637: inherit until the operator configures an override.
    service_tier: null,
    base_url: '',
    protocol_mode: 'auto',
    native_api_override: null,
    enabled: true,
    mcp_enabled: false,
    // Issue #368 Phase C: masked proxy default; empty + no saved means direct.
    proxy_url: '',
    saved_proxy_url: '',
    has_saved_proxy_url: false,
    // Issue #392 Phase L: untouched all-day endpoint schedule.
    active_windows: [],
    active_windows_touched: false,
  }
}

export function endpointKeysToForm(
  endpoint: ProviderEndpoint,
): EndpointKeysForm {
  return {
    admin_api_key: '',
    admin_api_key_clear: false,
    api_keys: (endpoint.api_keys ?? []).map((key) => ({
      key_label: key.key_label ?? '',
      api_key: '',
      has_saved_key: true,
      enabled: key.enabled ?? true,
      key_id: key.key_id ?? '',
    })),
    key_lb_enabled: endpoint.key_lb_enabled ?? false,
  }
}

export function endpointToForm(endpoint: AdminProviderEndpoint): EndpointForm {
  const source = (endpoint ?? {}) as Partial<AdminProviderEndpoint>
  const nativeApiOverride = normalizeEndpointNativeApiOverride(
    source.native_api,
  )
  return {
    endpoint_id: source.endpoint_id ?? '',
    expected_updated_at: source.updated_at,
    scope: source.scope === 'user' ? 'user' : 'admin',
    owner_user_id: source.owner_user_id ?? null,
    name: source.name ?? '',
    provider: source.provider ?? 'generic',
    provider_region: source.provider_region ?? null,
    service_tier: normalizeServiceTier(source.service_tier),
    base_url: source.base_url ?? '',
    protocol_mode:
      source.native_api_source === 'auto' && source.native_api === 'auto'
        ? 'auto'
        : 'manual',
    native_api_override: nativeApiOverride,
    enabled: source.enabled ?? true,
    mcp_enabled: source.mcp_enabled ?? false,
    // Issue #368 Phase C: masked proxy input; never echo the secret.
    // `has_proxy_url` is optional for legacy payloads (missing means direct).
    proxy_url: source.proxy_url ?? '',
    saved_proxy_url: source.proxy_url ?? '',
    has_saved_proxy_url: source.has_proxy_url ?? false,
    // Issue #392 Phase L: copy stored windows; untouched until the schedule
    // dialog saves. Tolerate legacy payloads without the field.
    active_windows: (source.active_windows ?? []).map((window) => ({
      start: window?.start ?? '',
      end: window?.end ?? '',
      ...(Array.isArray((window as { days?: unknown })?.days)
        ? { days: [...((window as { days?: number[] }).days ?? [])] }
        : {}),
    })),
    active_windows_touched: false,
  }
}

export function endpointKeysToRequest(
  endpoint: ProviderEndpoint,
  value: EndpointKeysForm,
): EndpointKeysRequest {
  const adminKey = value.admin_api_key_clear
    ? ''
    : value.admin_api_key.trim() || undefined
  return {
    expected_updated_at: endpoint.updated_at,
    api_keys: endpointKeyRows(value.api_keys),
    key_lb_enabled: value.key_lb_enabled,
    admin_api_key: endpoint.provider === 'openai' ? adminKey : undefined,
  }
}

function endpointKeyRows(apiKeys: EndpointApiKeyForm[]) {
  return (
    apiKeys
      // Issue #34 P1: keep the row before mapping so `has_saved_key` still
      // tells a cleared-label saved key apart from an empty new row.
      .filter(isSubmittedEndpointApiKey)
      .map((key) => ({
        key_label: (key.key_label ?? '').trim(),
        api_key: key.api_key ?? '',
        enabled: key.enabled ?? true,
        key_id: key.key_id || undefined,
      }))
  )
}

export function endpointFormToRequest(form: EndpointForm): EndpointRequest {
  // Issue #368 Phase C: omit-when-untouched to avoid the P2 secret-wipe.
  // Non-empty means replace; empty + saved means omit (keep stored value);
  // empty + no saved means clear to direct (`""`). The request-side
  // `has_proxy_url` hint is intentionally not sent (server ignores it).
  // INLINE-proxy-ui-a1: tolerate legacy forms missing proxy fields.
  const safe = (form ?? {}) as Partial<EndpointForm>
  const trimmedProxy = (safe.proxy_url ?? '').trim()
  const savedProxy = (safe.saved_proxy_url ?? '').trim()
  const proxy_url =
    trimmedProxy !== ''
      ? trimmedProxy === savedProxy
        ? undefined
        : trimmedProxy
      : safe.has_saved_proxy_url
        ? undefined
        : ''
  // Issue #392 Phase L: omit-when-untouched for endpoint schedules.
  // Untouched omits the key (PATCH keeps the stored value); touched sends
  // the edited array (empty = all-day, sorted).
  const endpointTouched = safe.active_windows_touched ?? false
  const active_windows = endpointTouched
    ? [...(safe.active_windows ?? [])]
        .map((window) => {
          // Issue #514: keep `days` so a restricted window reopens on the
          // same weekdays; empty/all-7 are omitted to mean every day.
          const rawDays = Array.isArray((window as { days?: unknown })?.days)
            ? ([...((window as { days?: number[] }).days ?? [])] as number[])
            : undefined
          const days = rawDays
            ? [
                ...new Set(
                  rawDays.filter(
                    (d) => Number.isInteger(d) && d >= 1 && d <= 7,
                  ),
                ),
              ].sort((a, b) => a - b)
            : undefined
          // Issue #1045: a row with both times empty is the all-day form of
          // that row and is sent as the canonical `00:00`-`24:00` window.
          const times = normalizeScheduleWindowTimes(window)
          return {
            start: times.start,
            end: times.end,
            ...(days && days.length > 0 && days.length < 7 ? { days } : {}),
          }
        })
        .sort((a, b) =>
          a.start === b.start
            ? a.end.localeCompare(b.end)
            : a.start.localeCompare(b.start),
        )
    : undefined
  return {
    ...(safe.endpoint_id
      ? { expected_updated_at: safe.expected_updated_at }
      : {}),
    api_key: '',
    api_keys: [],
    base_url: (safe.base_url ?? '').trim(),
    enabled: safe.enabled ?? true,
    name: (safe.name ?? '').trim(),
    provider: safe.provider ?? 'generic',
    provider_region: safe.provider_region ?? null,
    service_tier: normalizeServiceTier(safe.service_tier),
    native_api_override:
      safe.protocol_mode === 'manual'
        ? (safe.native_api_override ?? null)
        : null,
    owner_user_id: safe.scope === 'user' ? (safe.owner_user_id ?? null) : null,
    protocol_mode: safe.protocol_mode === 'manual' ? 'manual' : 'auto',
    scope: safe.scope === 'user' ? 'user' : 'admin',
    mcp_enabled: safe.mcp_enabled ?? false,
    proxy_url,
    active_windows,
  }
}
