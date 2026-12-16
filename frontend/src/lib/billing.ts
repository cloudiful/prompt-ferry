import { useMutation, useQueryClient } from '@tanstack/react-query'

import {
  adjustWalletMutation,
  savePriceMutation,
  billingUsersQueryKey,
  userWalletQueryKey,
  myWalletQueryKey,
  priceHistoryQueryKey,
  meListModelsQueryKey,
} from '@/generated/admin-api/@tanstack/react-query.gen'
import type { WalletChange, ModelRate } from '@/generated/admin-api'
import { useAsyncAction } from './use-async-action'
import { useSessionStore } from './session'

const unresolved = new Map<string, WalletChange>()

export function useWalletChange(id: number) {
  const actions = useAsyncAction(),
    client = useQueryClient(),
    mutation = useMutation(adjustWalletMutation())
  const key = `wallet:${id}`
  const me = useSessionStore((s) => s.me)
  const origin = `wallet:${me?.user_id}:${id}`
  return {
    pending: actions.isPending(key),
    submit: (draft: Omit<WalletChange, 'operation_id'>) =>
      actions.run(
        key,
        async () => {
          const prior = unresolved.get(origin)
          const body =
            prior &&
            prior.direction === draft.direction &&
            prior.reason === draft.reason &&
            prior.amount === draft.amount
              ? prior
              : { ...draft, operation_id: crypto.randomUUID() }
          unresolved.set(origin, body)
          await mutation.mutateAsync({ path: { id }, body })
          await Promise.all(
            [
              userWalletQueryKey({ path: { id } }),
              billingUsersQueryKey(),
              myWalletQueryKey(),
            ].map((queryKey) =>
              client.invalidateQueries({ queryKey }, { throwOnError: true }),
            ),
          )
          unresolved.delete(origin)
        },
        origin,
      ),
  }
}
export function usePriceChange(model: string) {
  const actions = useAsyncAction(),
    client = useQueryClient(),
    mutation = useMutation(savePriceMutation())
  const key = `price:${model}`
  return {
    pending: actions.isPending(key),
    submit: (body: ModelRate) =>
      actions.run(
        key,
        async () => {
          await mutation.mutateAsync({ body })
          await Promise.all([
            client.invalidateQueries({
              queryKey: priceHistoryQueryKey({ query: { model } }),
            }),
            client.invalidateQueries({ queryKey: meListModelsQueryKey() }),
          ])
        },
        key,
      ),
  }
}
