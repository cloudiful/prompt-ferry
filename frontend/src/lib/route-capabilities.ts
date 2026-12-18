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

export function useRoutePreview(
  rows: (ModelEndpointRule | ModelRouteForm)[],
  delay = 0,
) {
  const routes: RoutePreviewDraft[] = rows.map((row) => ({
    model_pattern: row.model_pattern.trim(),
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
    loading: query.isFetching,
    retry:
      ready && (query.isError || query.data?.some((row) => row.incomplete))
        ? query.refetch
        : undefined,
  }
}

export type CapabilityKey = keyof RouteCapabilities
export type CapabilityDraft = Partial<Record<CapabilityKey, string | null>>
export const limits = ['context_length', 'max_completion_tokens'] as const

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

function parse(key: CapabilityKey, raw: string) {
  const text = raw.trim()
  if (!text) return null
  switch (key) {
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
