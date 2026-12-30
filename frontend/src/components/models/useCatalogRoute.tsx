import { useLayoutEffect, useRef, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { useLocation } from 'react-router'
import { ModelRouteDialog } from '@/components/endpoints/ModelRouteDialog'
import { useModelRouteSave } from '@/components/endpoints/useModelRouteSave'
import {
  createEmptyModelRouteForm,
  modelRouteToForm,
} from '@/admin-mappers/forms/model-route'
import type {
  AvailableModel,
  ProviderEndpoint,
  User,
} from '@/generated/admin-api'
import { listUserOptionsOptions } from '@/generated/admin-api/@tanstack/react-query.gen'
import {
  endpointRecordsQueryKey,
  listAllEndpointRecords,
} from '@/lib/endpoints'
import { useLocale } from '@/lib/i18n'
import { findModelRoute } from '@/lib/model-routes'
import { useNotifier } from '@/lib/notifier'
import { useOpenRouterCatalog } from '@/lib/openrouter-catalog'
import { useSessionStore } from '@/lib/session'
import { useAsyncAction } from '@/lib/use-async-action'
import type { ModelRouteForm } from '@/models'
import { modelRouteActionKey } from '@/models/endpoints'

type Editor = {
  form: ModelRouteForm
  endpoints: ProviderEndpoint[]
  users: User[]
  trigger: HTMLButtonElement
}

export function useCatalogRoute() {
  const { t } = useLocale()
  const { notifyApiError, notifyError } = useNotifier()
  const client = useQueryClient()
  const { key } = useLocation()
  const admin = useSessionStore((state) =>
    state.me?.is_admin ? state.me.user_id : null,
  )
  const action = useAsyncAction()
  const save = useModelRouteSave()
  const lookup = useRef<AbortController | null>(null)
  const [loading, setLoading] = useState<string | null>(null)
  const [editor, setEditor] = useState<Editor | null>(null)
  const catalog = useOpenRouterCatalog({
    enabled: admin !== null && !!editor,
    poll: true,
  })
  useLayoutEffect(() => {
    setLoading(null)
    return () => lookup.current?.abort()
  }, [key, admin])
  useLayoutEffect(() => setEditor(null), [admin])

  function pending(model: AvailableModel) {
    return (
      loading === model.id ||
      action.isPending(modelRouteActionKey(model.winning_route_id ?? null))
    )
  }

  async function open(model: AvailableModel, trigger: HTMLButtonElement) {
    if (admin === null || editor || pending(model)) return
    lookup.current?.abort()
    const controller = new AbortController()
    lookup.current = controller
    setLoading(model.id)
    const rule = model.winning_route_id
    try {
      const [route, endpoints, owners] = await Promise.all([
        rule == null ? null : findModelRoute(rule, controller.signal),
        client.fetchQuery({
          queryKey: endpointRecordsQueryKey(),
          queryFn: listAllEndpointRecords,
          staleTime: 0,
        }),
        client.fetchQuery(listUserOptionsOptions()),
      ])
      if (controller.signal.aborted) return
      if (!trigger.isConnected) {
        notifyError(t('modelRuleMissing'))
        return
      }
      if (
        rule != null &&
        (!route ||
          !route.enabled ||
          (model.model_pattern && route.model_pattern !== model.model_pattern))
      ) {
        notifyError(t('modelRuleMissing'))
        return
      }
      const form = route
        ? modelRouteToForm(route)
        : { ...createEmptyModelRouteForm(), model_pattern: model.id }
      setEditor({ form, endpoints, users: owners.users, trigger })
    } catch (error) {
      if (!controller.signal.aborted) notifyApiError(error)
    } finally {
      if (!controller.signal.aborted) setLoading(null)
    }
  }

  const dialog =
    admin !== null && editor ? (
      <ModelRouteDialog
        open
        initialForm={editor.form}
        endpoints={editor.endpoints}
        endpointOptions={editor.endpoints.map(
          ({ name, endpoint_id, provider }) => ({
            label: name,
            value: endpoint_id,
            provider,
          }),
        )}
        users={editor.users}
        ownerOptionsLoading={false}
        dismissPending={catalog.pending}
        savePending={action.isPending(
          modelRouteActionKey(editor.form.rule_id || null),
        )}
        onOpenChange={(next) => {
          if (!next) setEditor(null)
        }}
        onCloseAutoFocus={(event) => {
          if (editor.trigger.isConnected) {
            event.preventDefault()
            editor.trigger.focus({ preventScroll: true })
          }
        }}
        onSave={async (form) => {
          if (await save(form))
            setEditor((current) => (current === editor ? null : current))
        }}
      />
    ) : null
  return { open, pending, dialog, loading }
}
