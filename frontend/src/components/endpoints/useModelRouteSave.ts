import { useMutation, useQueryClient } from '@tanstack/react-query'
import { modelRouteFormToRequest } from '@/admin-mappers/forms/model-route'
import {
  createModelRouteMutation,
  updateModelRouteMutation,
  listModelRoutesQueryKey,
  meListModelRouteCatalogQueryKey,
  meListModelsQueryKey,
} from '@/generated/admin-api/@tanstack/react-query.gen'
import { useAsyncAction } from '@/lib/use-async-action'
import { useLocale } from '@/lib/i18n'
import { useNotifier } from '@/lib/notifier'
import type { ModelRouteForm } from '@/models'
import { modelRouteActionKey } from '@/models/endpoints'
import { capturePayload } from '@/stores/record-action-types'

export function useModelRouteSave() {
  const client = useQueryClient()
  const action = useAsyncAction()
  const create = useMutation(createModelRouteMutation())
  const update = useMutation(updateModelRouteMutation())
  const { notifyApiError, notifySuccess } = useNotifier()
  const { t } = useLocale()

  return async (form: ModelRouteForm, refreshPage?: () => Promise<void>) => {
    const ruleId = form.rule_id || null
    const body = capturePayload(modelRouteFormToRequest(form))
    try {
      const outcome = await action.run(
        modelRouteActionKey(ruleId),
        async () => {
          if (ruleId)
            await update.mutateAsync({ path: { rule_id: ruleId }, body })
          else await create.mutateAsync({ body })
          await Promise.all([
            client.invalidateQueries({ queryKey: meListModelsQueryKey() }),
            client.invalidateQueries({
              queryKey: meListModelRouteCatalogQueryKey(),
            }),
            refreshPage
              ? refreshPage()
              : client.invalidateQueries({
                  queryKey: listModelRoutesQueryKey(),
                }),
          ])
        },
        'save',
      )
      if (outcome.executed) notifySuccess(t('saved'))
      return outcome.executed
    } catch (cause) {
      notifyApiError(cause)
      return false
    }
  }
}
