import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useSessionStore } from '@/lib/session'
import { useAsyncAction } from '@/lib/use-async-action'
import { expectData, withData } from '@/api'
import {
  deleteNodeRoutingPolicy,
  setNodeRoutingPolicy,
} from '@/generated/admin-api'
import {
  getNodeRoutingPolicyQueryKey,
  getNodeRoutingPolicyOptions,
} from '@/generated/admin-api/@tanstack/react-query.gen'
import type { NodeRoutingPolicyRequest } from '@/generated/admin-api'

export function canonicalNodeId(id: string) {
  return id.replace(/^node-/, '')
}

export const nodeRoutingActionKey = (sourceId: string) =>
  `node-routing-policy:${sourceId}`

export function useNodeRoutingPolicy(sourceId: string | null) {
  const isAdmin = useSessionStore((state) => state.me?.is_admin === true)
  const queryClient = useQueryClient()
  const action = useAsyncAction()
  const enabled = isAdmin && sourceId !== null
  const query = useQuery({
    ...getNodeRoutingPolicyOptions(
      enabled
        ? { path: { node_id: sourceId } }
        : { path: { node_id: '00000000-0000-0000-0000-000000000000' } },
    ),
    enabled,
  })
  const pendingOrigin = sourceId
    ? (action.pendingOrigin(nodeRoutingActionKey(sourceId)) ?? null)
    : null
  const isPending = pendingOrigin !== null

  async function invalidate() {
    if (!sourceId) return
    await queryClient.invalidateQueries({
      queryKey: getNodeRoutingPolicyQueryKey({
        path: { node_id: sourceId },
      }),
    })
  }

  async function save(body: NodeRoutingPolicyRequest) {
    if (!sourceId) return { executed: false as const }
    const capturedId = sourceId
    const capturedBody: NodeRoutingPolicyRequest = {
      mode: body.mode,
      priority: body.priority ? [...body.priority] : undefined,
      weights: body.weights ? body.weights.map((w) => ({ ...w })) : undefined,
    }
    return action.run(
      nodeRoutingActionKey(capturedId),
      async () => {
        const value = expectData(
          await setNodeRoutingPolicy<true>(
            withData({ path: { node_id: capturedId }, body: capturedBody }),
          ),
        )
        await invalidate()
        return value
      },
      'save',
    )
  }

  async function reset() {
    if (!sourceId) return { executed: false as const }
    const capturedId = sourceId
    return action.run(
      nodeRoutingActionKey(capturedId),
      async () => {
        const value = expectData(
          await deleteNodeRoutingPolicy<true>(
            withData({ path: { node_id: capturedId } }),
          ),
        )
        await invalidate()
        return value
      },
      'reset',
    )
  }

  return { query, save, reset, isPending, pendingOrigin, isAdmin }
}
