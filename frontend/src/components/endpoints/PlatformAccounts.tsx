import { useEffect, useRef, useState } from 'react'
import { useSearchParams } from 'react-router'
import {
  hashKey,
  useMutation,
  useQuery,
  useQueryClient,
} from '@tanstack/react-query'
import { useForm, useStore } from '@tanstack/react-form'
import type { FormValidateOrFn } from '@tanstack/form-core'
import { Button } from '@cloudiful/ui/controls'
import { Alert } from '@cloudiful/ui/feedback'
import { DialogFrame } from '@cloudiful/ui/overlay'
import { Dialog, DialogContent, DialogTitle } from '@/components/ui/dialog'
import { formatApiError } from '@/api'
import {
  duplicateEndpointApiKeyLabelIndexes,
  endpointKeysToRequest,
  endpointKeysToForm,
} from '@/admin-mappers/forms/endpoint'
import type { ErrorEnvelope, ProviderEndpoint } from '@/generated/admin-api'
import {
  adminPublicAccountsQueryKey,
  myPublicAccountsQueryKey,
  tokenPlanUsageQueryKey,
  updateEndpointKeysMutation,
} from '@/generated/admin-api/@tanstack/react-query.gen'
import {
  endpointRecordsQueryKey,
  endpointsPagesQueryKey,
  listAllEndpointRecords,
  modelRoutePagesQueryKey,
} from '@/lib/endpoints'
import { useLocale } from '@/lib/i18n'
import { useNotifier } from '@/lib/notifier'
import { useSessionStore } from '@/lib/session'
import { useAsyncAction } from '@/lib/use-async-action'
import type { EndpointKeysForm } from '@/models'
import { endpointActionKey } from '@/models/endpoints'
import type { RunOAuthAction } from '@/models/endpoints/oauth'
import { EndpointApiKeysEditor } from './EndpointApiKeysEditor'
import { EndpointOAuthSection } from './EndpointOAuthSection'

export function usePlatformAccounts(admin: boolean, dialogOpen: boolean) {
  const epoch = useSessionStore((state) => state.epoch)
  const { t } = useLocale()
  const client = useQueryClient()
  const [selected, setSelected] = useState<ProviderEndpoint | null>(null)
  const trigger = useRef<HTMLButtonElement | null>(null)
  const query = useQuery({
    queryKey: [...endpointRecordsQueryKey(), epoch],
    queryFn: listAllEndpointRecords,
    enabled: admin,
    staleTime: 0,
    gcTime: 0,
  })
  const [params, setParams] = useSearchParams()
  const requested = params.get('endpoint')
  useEffect(() => {
    if (
      !admin ||
      dialogOpen ||
      !requested ||
      selected ||
      query.isFetching ||
      query.isError
    )
      return
    const match = query.data?.find((item) => item.endpoint_id === requested)
    if (!match) return
    trigger.current = null
    setSelected(match)
    const next = new URLSearchParams(params)
    next.delete('endpoint')
    setParams(next, { replace: true })
  }, [
    admin,
    dialogOpen,
    requested,
    selected,
    query.data,
    query.isFetching,
    query.isError,
    params,
    setParams,
  ])

  function manage(endpoint: ProviderEndpoint) {
    return (
      <Button
        variant="outline"
        aria-label={`${t('platformManage')} · ${endpoint.name}`}
        onClick={(event) => {
          trigger.current = event.currentTarget
          setSelected(endpoint)
        }}
      >
        {t('platformAccounts')}
      </Button>
    )
  }

  const current = query.data?.find(
    (item) => item.endpoint_id === selected?.endpoint_id,
  )
  return {
    query,
    manage,
    platformLink: admin && params.get('tab') === 'platform',
    dialog: admin && (
      <>
        {requested &&
          query.isSuccess &&
          !query.isFetching &&
          !query.data.some((item) => item.endpoint_id === requested) && (
            <Alert tone="danger">{t('platformAccountMissing')}</Alert>
          )}
        {selected && (
          <PlatformDialog
            key={selected.endpoint_id}
            endpoint={selected}
            onPlanChange={(loggedIn) => {
              const fresh = client
                .getQueryData<ProviderEndpoint[]>([
                  ...endpointRecordsQueryKey(),
                  epoch,
                ])
                ?.find((item) => item.endpoint_id === selected.endpoint_id)
              if (!fresh || !!fresh.has_oauth_token !== loggedIn) return
              const expected = {
                ...selected,
                updated_at: fresh.updated_at,
                plan: fresh.plan,
                has_oauth_token: fresh.has_oauth_token,
              }
              if (hashKey([expected]) === hashKey([fresh])) {
                setSelected((previous) =>
                  previous === selected ? fresh : previous,
                )
              }
            }}
            current={query.isError ? undefined : current}
            trigger={trigger.current}
            onClose={() => setSelected(null)}
          />
        )}
      </>
    ),
  }
}

function PlatformDialog({
  endpoint,
  current,
  onPlanChange,
  onClose,
  trigger,
}: {
  endpoint: ProviderEndpoint
  current?: ProviderEndpoint
  onPlanChange: (loggedIn: boolean) => void
  onClose: () => void
  trigger: HTMLButtonElement | null
}) {
  const { t } = useLocale()
  const { notifySuccess } = useNotifier()
  const client = useQueryClient()
  const action = useAsyncAction()
  const id = endpoint.endpoint_id
  const key = endpointActionKey(id)
  const pending = action.isPending(key)
  const [conflict, setConflict] = useState(false)
  const [loginOpen, setLoginOpen] = useState(false)
  const stale =
    conflict ||
    !current ||
    (!pending && current.updated_at !== endpoint.updated_at)
  const [error, setError] = useState<string | null>(null)
  const update = useMutation({ ...updateEndpointKeysMutation(), gcTime: 0 })

  async function refresh() {
    await Promise.all(
      [
        endpointRecordsQueryKey(),
        endpointsPagesQueryKey(),
        modelRoutePagesQueryKey(),
        tokenPlanUsageQueryKey({ path: { endpoint_id: id } }),
        adminPublicAccountsQueryKey(),
        myPublicAccountsQueryKey(),
      ].map((queryKey) => client.invalidateQueries({ queryKey })),
    )
  }

  const runOAuth: RunOAuthAction = (endpointId, run, label) => {
    if (stale || endpointId !== id) return Promise.resolve({ executed: false })
    return action.run(
      key,
      async () => {
        const result = await run()
        if (
          label === 'oauth-clear' ||
          label === 'oauth-refresh' ||
          (result &&
            typeof result === 'object' &&
            'status' in result &&
            result.status === 'complete')
        ) {
          await refresh()
          if (label !== 'oauth-refresh') onPlanChange(label !== 'oauth-clear')
        }
        return result
      },
      label,
    )
  }

  const form = useForm<
    EndpointKeysForm,
    undefined,
    undefined,
    undefined,
    undefined,
    undefined,
    FormValidateOrFn<EndpointKeysForm>,
    undefined,
    undefined,
    undefined,
    undefined,
    never
  >({
    defaultValues: endpointKeysToForm(endpoint),
    onSubmit: async ({ value }) => {
      if (pending || stale) return
      if (
        value.api_keys.some((row) => !row.has_saved_key && !row.api_key.trim())
      ) {
        setError(t('platformKeyRequired'))
        return
      }
      if (duplicateEndpointApiKeyLabelIndexes(value.api_keys).length) {
        setError(t('apiKeyNameDuplicate'))
        return
      }
      const body = endpointKeysToRequest(endpoint, value)
      if (
        !body.api_keys.length &&
        current.api_keys?.length &&
        !window.confirm(t('platformKeysClear'))
      )
        return
      try {
        const outcome = await action.run(
          key,
          async () => {
            setError(null)
            try {
              await update.mutateAsync({ path: { endpoint_id: id }, body })
            } catch (cause) {
              if (
                (cause as ErrorEnvelope | undefined)?.error?.code !==
                'endpoint_changed'
              )
                throw cause
              setConflict(true)
              await refresh()
              return false
            } finally {
              update.reset()
            }
            await refresh()
            return true
          },
          'save-keys',
        )
        if (!outcome.executed || !outcome.value) return
        notifySuccess(t('platformKeysSaved'))
        onClose()
      } catch (cause) {
        setError(formatApiError(cause))
      }
    },
  })
  const dirty = useStore(form.store, (state) => state.isDirty)
  function close() {
    if (!pending && (!dirty || window.confirm(t('platformKeysDiscard'))))
      onClose()
  }

  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) close()
      }}
    >
      <DialogContent
        showCloseButton={false}
        className="max-h-[calc(100dvh-2rem)] border-0 p-0 sm:max-w-[min(calc(100vw_-_2rem),56rem)]"
        onCloseAutoFocus={(event) => {
          if (!trigger?.isConnected) return
          event.preventDefault()
          trigger.focus({ preventScroll: true })
        }}
      >
        <DialogFrame
          pending={pending}
          closeLabel={t('close')}
          onClose={close}
          description={
            [
              endpoint.api_keys?.length &&
                `${t('apiKeys')}: ${endpoint.api_keys.length}`,
              endpoint.has_oauth_token && 'ChatGPT',
            ]
              .filter(Boolean)
              .join(' · ') || undefined
          }
          title={
            <DialogTitle asChild>
              <span>
                {t('platformManage')} · {endpoint.name}
              </span>
            </DialogTitle>
          }
        >
          <div className="grid min-w-0 gap-4">
            {stale && (
              <Alert tone="danger">
                {t(current ? 'platformKeysChanged' : 'platformAccountMissing')}
              </Alert>
            )}
            {endpoint.provider === 'openai' && !stale && (
              <div className="grid min-w-0 gap-1">
                <EndpointOAuthSection
                  endpointId={id}
                  actionPending={pending || dirty}
                  reloginOpen={loginOpen}
                  setReloginOpen={setLoginOpen}
                  runAction={runOAuth}
                />
                {dirty && (
                  <span className="text-xs text-muted-foreground">
                    {t('platformDraftFirst')}
                  </span>
                )}
              </div>
            )}
            <form
              className={
                loginOpen && !dirty && !stale ? 'hidden' : 'grid min-w-0 gap-3'
              }
              onSubmit={(event) => {
                event.preventDefault()
                if (!pending && !stale && dirty) void form.handleSubmit()
              }}
            >
              <fieldset disabled={pending || stale} className="min-w-0">
                <EndpointApiKeysEditor
                  form={form}
                  organizationKeySaved={
                    endpoint.provider === 'openai'
                      ? !!endpoint.has_admin_api_key
                      : undefined
                  }
                />
              </fieldset>
              {error && <Alert tone="danger">{error}</Alert>}
              <Button
                className="justify-self-end"
                type="submit"
                disabled={pending || stale || !dirty}
                loading={action.pendingOrigin(key) === 'save-keys'}
              >
                {t('save')}
              </Button>
            </form>
          </div>
        </DialogFrame>
      </DialogContent>
    </Dialog>
  )
}
