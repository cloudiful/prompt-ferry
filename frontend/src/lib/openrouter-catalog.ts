import { useEffect, useRef, useState, useSyncExternalStore } from 'react'
import {
  useQuery,
  useQueryClient,
  type QueryClient,
} from '@tanstack/react-query'
import { client } from '@/api'
import type {
  OpenRouterCatalogResponse,
  RefreshOpenrouterModelsErrors,
  RefreshOpenrouterModelsResponses,
} from '@/generated/admin-api'
import {
  listOpenrouterModelsOptions,
  listOpenrouterModelsQueryKey,
} from '@/generated/admin-api/@tanstack/react-query.gen'
import type { AsyncActionOutcome } from './async-action'
import { useSessionStore } from './session'
import { useAsyncAction } from './use-async-action'

export const OPENROUTER_CATALOG_REFRESH_KEY = 'openrouter:catalog-refresh'

const REFRESH_ORIGIN = 'openrouter-catalog-refresh'
const CATALOG_STALE_MS = 5 * 60 * 1000
const REFRESH_POLL_MS = 2000
const MAX_REFRESH_POLLS = 10
const DEFAULT_COOLDOWN_SECONDS = 30

let cooldownUntil = 0
let refreshFailed = false
const cooldownListeners = new Set<() => void>()
const refreshFailureListeners = new Set<() => void>()
const catalogPreviewSync = new WeakMap<QueryClient, string>()

function subscribeCooldown(listener: () => void): () => void {
  cooldownListeners.add(listener)
  return () => {
    cooldownListeners.delete(listener)
  }
}

function getCooldownUntil(): number {
  return cooldownUntil
}

function setCooldownUntil(until: number): void {
  if (cooldownUntil === until) return
  cooldownUntil = until
  for (const listener of cooldownListeners) listener()
}

function subscribeRefreshFailure(listener: () => void): () => void {
  refreshFailureListeners.add(listener)
  return () => {
    refreshFailureListeners.delete(listener)
  }
}

function getRefreshFailed(): boolean {
  return refreshFailed
}

function setRefreshFailed(failed: boolean): void {
  if (refreshFailed === failed) return
  refreshFailed = failed
  for (const listener of refreshFailureListeners) listener()
}

function useCooldownRemaining(): number {
  const until = useSyncExternalStore(
    subscribeCooldown,
    getCooldownUntil,
    getCooldownUntil,
  )
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    const current = Date.now()
    setNow(current)
    if (until <= current) return
    const timer = window.setInterval(() => {
      const next = Date.now()
      setNow(next)
      if (next >= until) window.clearInterval(timer)
    }, 250)
    return () => window.clearInterval(timer)
  }, [until])
  return until > now ? Math.ceil((until - now) / 1000) : 0
}

function useRefreshFailed(): boolean {
  return useSyncExternalStore(
    subscribeRefreshFailure,
    getRefreshFailed,
    getRefreshFailed,
  )
}

function catalogSignature(data: OpenRouterCatalogResponse): string {
  return [
    data.updated_at ?? '',
    data.status,
    data.available ? '1' : '0',
    data.models.length,
    data.error?.category ?? '',
    data.error?.status ?? '',
    data.error?.source ?? '',
  ].join('|')
}

function retryAfterSeconds(header: string | null): number {
  if (!header) return DEFAULT_COOLDOWN_SECONDS
  const seconds = Number(header.trim())
  if (Number.isFinite(seconds) && seconds > 0) return Math.ceil(seconds)
  const retryAt = Date.parse(header)
  if (!Number.isNaN(retryAt)) {
    return Math.max(1, Math.ceil((retryAt - Date.now()) / 1000))
  }
  return DEFAULT_COOLDOWN_SECONDS
}

function isRateLimitedError(error: unknown): boolean {
  if (!error || typeof error !== 'object' || !('error' in error)) return false
  const envelope = (error as { error?: unknown }).error
  return Boolean(
    envelope &&
    typeof envelope === 'object' &&
    'code' in envelope &&
    (envelope as { code?: unknown }).code ===
      'openrouter_catalog_refresh_rate_limited',
  )
}

function previewNeedsCatalogRefresh(queryClient: QueryClient): boolean {
  return queryClient
    .getQueryCache()
    .findAll({ queryKey: ['route-preview'], type: 'active' })
    .some((query) => {
      const data = query.state.data
      return (
        Array.isArray(data) &&
        data.some(
          (row) =>
            row &&
            typeof row === 'object' &&
            'openrouter_status' in row &&
            row.openrouter_status === 'catalog_unavailable',
        )
      )
    })
}

export type CatalogRefreshResult = 'updated' | 'rate_limited' | 'failed'

export function useOpenRouterCatalog(
  options: { enabled?: boolean; poll?: boolean } = {},
) {
  const queryClient = useQueryClient()
  const asyncAction = useAsyncAction()
  const isAdmin = useSessionStore((state) => state.me?.is_admin === true)
  const enabled = isAdmin && (options.enabled ?? true)
  const poll = options.poll ?? false
  const query = useQuery({
    ...listOpenrouterModelsOptions(),
    enabled,
    staleTime: CATALOG_STALE_MS,
    retry: false,
    refetchOnWindowFocus: false,
  })
  const pollAttempts = useRef(0)
  const refreshing = enabled && query.data?.status === 'refreshing'
  const pending = asyncAction.isPending(OPENROUTER_CATALOG_REFRESH_KEY)
  const pendingOrigin = asyncAction.pendingOrigin(
    OPENROUTER_CATALOG_REFRESH_KEY,
  )

  useEffect(() => {
    if (!poll || !refreshing || pending) {
      pollAttempts.current = 0
      return
    }
    if (pollAttempts.current >= MAX_REFRESH_POLLS) return
    const timer = window.setTimeout(() => {
      pollAttempts.current += 1
      void query.refetch()
    }, REFRESH_POLL_MS)
    return () => window.clearTimeout(timer)
  }, [poll, refreshing, pending, query.dataUpdatedAt, query.refetch])

  useEffect(() => {
    if (!enabled || !query.data) return
    const data = query.data
    const key = catalogSignature(data)
    const previous = catalogPreviewSync.get(queryClient)
    if (previous === key) return
    catalogPreviewSync.set(queryClient, key)
    if (
      previous === undefined
        ? previewNeedsCatalogRefresh(queryClient)
        : previous !== key
    ) {
      void queryClient.invalidateQueries({ queryKey: ['route-preview'] })
    }
  }, [enabled, query.data, queryClient])

  async function refresh(
    origin = REFRESH_ORIGIN,
  ): Promise<AsyncActionOutcome<CatalogRefreshResult>> {
    if (!enabled || Date.now() < getCooldownUntil()) {
      return { executed: false }
    }
    return asyncAction.run(
      OPENROUTER_CATALOG_REFRESH_KEY,
      async () => {
        setRefreshFailed(false)
        try {
          await queryClient.cancelQueries({
            queryKey: listOpenrouterModelsQueryKey(),
          })
          const result = await client.post<
            RefreshOpenrouterModelsResponses,
            RefreshOpenrouterModelsErrors,
            false,
            'fields'
          >({
            url: '/api/v1/admin/openrouter-models/refresh',
            responseStyle: 'fields',
            throwOnError: false,
          })
          if (
            result.response?.status === 429 ||
            isRateLimitedError(result.error)
          ) {
            const seconds = retryAfterSeconds(
              result.response?.headers.get('Retry-After') ?? null,
            )
            setCooldownUntil(Date.now() + seconds * 1000)
            setRefreshFailed(false)
            return 'rate_limited'
          }
          if (result.error || !result.data) {
            setRefreshFailed(true)
            return 'failed'
          }
          const data = result.data
          await queryClient.cancelQueries({
            queryKey: listOpenrouterModelsQueryKey(),
          })
          queryClient.setQueryData(listOpenrouterModelsQueryKey(), data)
          catalogPreviewSync.set(queryClient, catalogSignature(data))
          const retryAt = data.retry_at ? Date.parse(data.retry_at) : NaN
          setCooldownUntil(Number.isNaN(retryAt) ? 0 : Math.max(0, retryAt))
          setRefreshFailed(false)
          await queryClient.invalidateQueries({ queryKey: ['route-preview'] })
          return 'updated'
        } catch {
          setRefreshFailed(true)
          return 'failed'
        }
      },
      origin,
    )
  }

  return {
    query,
    refresh,
    cooldownRemaining: useCooldownRemaining(),
    refreshFailed: useRefreshFailed(),
    pending,
    pendingOrigin,
  }
}
