import { useEffect, useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import {
  previewModelRoutes,
  type ModelEndpointRule,
  type RouteCapabilities,
  type RoutePreviewDraft,
  type RoutePreviewResult,
} from '@/generated/admin-api'
import type { ModelRouteForm } from '@/models'

type PreviewRow = ModelEndpointRule | ModelRouteForm

function previewOpenRouterModel(
  row: PreviewRow,
  index: number,
  openrouterModels?: ReadonlyArray<string | null | undefined>,
): string | null | undefined {
  if (openrouterModels) return openrouterModels[index]
  if ('capability_overrides' in row)
    return row.capability_overrides?.openrouter_model
  return 'originalCapabilities' in row
    ? row.originalCapabilities?.openrouter_model
    : undefined
}

export function useRoutePreview(
  rows: PreviewRow[],
  delay = 0,
  openrouterModels?: ReadonlyArray<string | null | undefined>,
) {
  const routes: RoutePreviewDraft[] = rows.map((row, index) => ({
    model_pattern: row.model_pattern.trim(),
    openrouter_model:
      previewOpenRouterModel(row, index, openrouterModels) ?? null,
    targets: row.targets
      .filter((target) => target.enabled && target.endpoint_id)
      .map((target) => ({
        endpoint_id: target.endpoint_id,
        upstream_model: target.upstream_model?.trim() || null,
        active_windows: target.active_windows ?? [],
      })),
  }))
  const signature = JSON.stringify(routes)
  const [stable, setStable] = useState(signature)
  useEffect(() => {
    if (!delay || stable === signature) return
    const timer = setTimeout(() => setStable(signature), delay)
    return () => clearTimeout(timer)
  }, [signature, delay, stable])
  const ready =
    (!delay || stable === signature) &&
    routes.some(
      (route) =>
        route.model_pattern &&
        !route.model_pattern.includes('*') &&
        route.targets.length,
    )
  const query = useQuery({
    queryKey: ['route-preview', signature],
    enabled: ready,
    staleTime: 30000,
    retry: false,
    refetchOnWindowFocus: false,
    queryFn: async ({ signal }) => {
      const results: RoutePreviewResult[] = []
      let batch: RoutePreviewDraft[] = []
      let count = 0
      async function flush() {
        const data = await previewModelRoutes({
          body: { routes: batch },
          signal,
          throwOnError: true,
        })
        results.push(...data.routes)
        batch = []
        count = 0
      }
      for (const route of routes) {
        if (
          batch.length &&
          (batch.length === 100 || count + route.targets.length > 100)
        )
          await flush()
        batch.push(route)
        count += route.targets.length
      }
      if (batch.length) await flush()
      return results
    },
  })
  return {
    data: ready ? query.data : undefined,
    loading: ready && query.isFetching,
    failed: ready && query.isError,
    retry:
      ready && (query.isError || query.data?.some((row) => row.incomplete))
        ? () => query.refetch()
        : undefined,
    refetch: ready ? () => query.refetch() : undefined,
  }
}

export type CapabilityKey = keyof RouteCapabilities
export type CapabilityDraft = Partial<Record<CapabilityKey, string | null>>
export const limits = ['context_length', 'max_completion_tokens'] as const
export type RouteLimitKey = (typeof limits)[number]
export type OpenRouterReferenceMode =
  | { mode: 'auto'; model: null }
  | { mode: 'off'; model: null }
  | { mode: 'manual'; model: string }

function decimal(text: string, shift: number) {
  if (!/^\d+(\.\d+)?$/.test(text)) return undefined
  const [whole, fraction = ''] = text.split('.')
  const digits = whole + fraction
  const point = whole.length + shift
  const left =
    point <= 0
      ? '0'
      : digits
          .padEnd(point, '0')
          .slice(0, point)
          .replace(/^0+(?=\d)/, '')
  const right = (
    '0'.repeat(Math.max(0, -point)) + digits.slice(Math.max(0, point))
  ).replace(/0+$/, '')
  return right ? `${left}.${right}` : left
}

export function displayValue(key: CapabilityKey, source: RouteCapabilities) {
  const value = source[key]
  if (value == null) return ''
  if (key === 'prompt' || key === 'completion')
    return decimal(String(value), 6) ?? ''
  return String(value)
}

export function isValidOpenRouterModel(value: string): boolean {
  if (value === 'off') return true
  if (
    new TextEncoder().encode(value).length > 512 ||
    value.trim() !== value ||
    value.includes('*') ||
    /\p{Cc}/u.test(value) ||
    /\s/u.test(value)
  ) {
    return false
  }
  const segments = value.split('/')
  if (segments.length !== 2) return false
  let [provider, model] = segments
  if (provider === undefined || model === undefined) return false
  if (provider.startsWith('~')) provider = provider.slice(1)
  if (
    !provider ||
    !model ||
    !/^[A-Za-z0-9_.-]+$/.test(provider) ||
    !/^[A-Za-z0-9_.:@-]+$/.test(model) ||
    model.split(':').some((segment) => segment === '')
  ) {
    return false
  }
  return true
}

export function openRouterReferenceMode(
  value: string | null | undefined,
): OpenRouterReferenceMode {
  if (value == null || value === '') return { mode: 'auto', model: null }
  if (value === 'off') return { mode: 'off', model: null }
  return { mode: 'manual', model: value }
}

function parse(key: CapabilityKey, raw: string) {
  const text = raw.trim()
  if (!text) return null
  switch (key) {
    case 'openrouter_model':
      return isValidOpenRouterModel(text) ? text : undefined
    case 'context_length':
    case 'max_completion_tokens': {
      const suffix = text.slice(-1).toLowerCase()
      const shift = suffix === 'k' ? 3 : suffix === 'm' ? 6 : 0
      const integer = decimal(shift ? text.slice(0, -1) : text, shift)
      if (!integer || integer.includes('.')) return undefined
      const value = Number(integer)
      return Number.isInteger(value) && value >= 1 && value <= 100000000
        ? value
        : undefined
    }
    case 'prompt':
    case 'completion': {
      const value = decimal(text, -6)
      return value && value.length <= 48 ? value : undefined
    }
    case 'name':
      return new TextEncoder().encode(text).length <= 256 &&
        !/\p{Cc}/u.test(text)
        ? text
        : undefined
    case 'tools':
    case 'reasoning':
      return text === 'true'
    default:
      return text.split(',').sort()
  }
}

export function capabilityPatch(
  draft: CapabilityDraft,
  original: RouteCapabilities,
  inherited: RouteCapabilities,
) {
  const changes: RouteCapabilities = {}
  const invalid = new Set<CapabilityKey>()
  for (const key of Object.keys(draft) as CapabilityKey[]) {
    if (draft[key] === undefined) continue
    if (key === 'openrouter_model') {
      const value = parse(key, draft[key] ?? '')
      if (value === undefined) {
        invalid.add(key)
        continue
      }
      const next = value as string | null
      if ((original.openrouter_model ?? null) === next) continue
      Object.assign(changes, { openrouter_model: next })
      continue
    }
    const value = parse(key, draft[key] ?? '')
    if (value === undefined) {
      invalid.add(key)
      continue
    }
    const matches = (source: RouteCapabilities) =>
      JSON.stringify(value) ===
      JSON.stringify(parse(key, displayValue(key, source)))
    if (matches(original)) continue
    const next = matches(inherited) ? null : value
    if (next !== null || original[key] != null)
      Object.assign(changes, { [key]: next })
  }
  return { changes: Object.keys(changes).length ? changes : undefined, invalid }
}

export function formatTokenCount(
  value: number | null | undefined,
): string | null {
  if (value == null) return null
  if (!Number.isFinite(value)) return String(value)
  const integer = Math.trunc(value)
  const magnitude = Math.abs(integer)
  if (magnitude >= 1000) {
    const thousands = Math.round(integer / 1000)
    if (Math.abs(thousands) >= 1000) {
      const millions = Number((integer / 1000000).toFixed(2))
      return `${millions}M`
    }
    return `${thousands}K`
  }
  return integer.toLocaleString('en-US')
}

export type RouteLimit = { value: number; source: 'manual' | 'auto' }

export function routeLimit(
  item: { original?: RouteCapabilities; inherited?: RouteCapabilities },
  key: RouteLimitKey,
): RouteLimit | null {
  const original = item.original?.[key]
  if (original != null) return { value: original, source: 'manual' }
  const inherited = item.inherited?.[key]
  if (inherited != null) return { value: inherited, source: 'auto' }
  return null
}
