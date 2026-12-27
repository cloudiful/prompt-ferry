import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  getCrossModelReplayOptions,
  setCrossModelReplayMutation,
} from '@/generated/admin-api/@tanstack/react-query.gen'
import { useSessionStore } from './session'
import { settingKey } from './settings-keys'
import { useAsyncAction } from './use-async-action'

export function useCrossModelReplay() {
  const userId = useSessionStore((state) => state.me?.user_id)
  const epoch = useSessionStore((state) => state.epoch)
  const actions = useAsyncAction()
  const key = `${settingKey('crossModelReplay')}:${userId}`
  const client = useQueryClient()
  const options = getCrossModelReplayOptions()
  const queryKey: [(typeof options.queryKey)[0]] = [
    { ...options.queryKey[0], tags: [key, String(epoch)] },
  ]
  const query = useQuery({
    ...options,
    queryKey,
    enabled: userId !== undefined,
    retry: false,
  })
  const mutation = useMutation({
    ...setCrossModelReplayMutation(),
    mutationKey: [key, epoch],
  })

  function save(enabled: boolean) {
    if (!query.data || query.isFetching || query.isError) return
    void actions.run(
      key,
      async () => {
        if (useSessionStore.getState().epoch !== epoch) return
        try {
          await mutation.mutateAsync({ body: { enabled } })
        } catch {
          return
        }
        if (useSessionStore.getState().epoch === epoch) {
          await client.invalidateQueries({ queryKey, exact: true })
        }
      },
      key,
    )
  }

  return {
    enabled: query.data?.enabled,
    fetching: query.isFetching,
    loadFailed: query.isError,
    retry: query.refetch,
    saving: actions.isPending(key),
    saveFailed: mutation.isError,
    save,
  }
}
