import { useState } from 'react'
import { useForm, useStore } from '@tanstack/react-form'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Button, Checkbox, Input, Select, Switch } from '@cloudiful/ui/controls'
import { Dialog } from '@cloudiful/ui/overlay'
import { LoaderCircle } from 'lucide-react'
import { formatApiError } from '@/api'
import type {
  ModelCatalogOverride,
  ModelCatalogSettings,
} from '@/generated/admin-api'
import {
  getModelCatalogOptions,
  meListModelsQueryKey,
  setModelCatalogMutation,
} from '@/generated/admin-api/@tanstack/react-query.gen'
import { useAsyncAction } from '@/lib/use-async-action'
import { useLocale } from '@/lib/i18n'

import { DisplayGroupFields, groupDraft, modelIds } from './DisplayGroupFields'

type Editor = 'routeLegacy' | 'catalogGroups'
const actionKey = 'model-catalog-overrides'
const limits = ['context_length', 'max_completion_tokens'] as const
const modalities = ['text', 'image', 'audio', 'video']

function draft(item: ModelCatalogOverride) {
  return {
    ...item,
    context_length: String(item.context_length ?? ''),
    max_completion_tokens: String(item.max_completion_tokens ?? ''),
  }
}

function valid(text: string) {
  return new TextEncoder().encode(text).length <= 256 && !/\p{Cc}/u.test(text)
}

function validate(item: ReturnType<typeof draft>, ids: Set<string>) {
  const id = item.id.trim()
  if (
    !id ||
    ids.has(id) ||
    id.includes('*') ||
    !valid(id) ||
    !valid(item.name?.trim() ?? '')
  )
    return 'discoveryInvalid'
  ids.add(id)
  if (
    limits.some(
      (key) =>
        item[key] !== '' &&
        (!/^\d+$/.test(item[key]) ||
          Number(item[key]) < 1 ||
          Number(item[key]) > 100000000),
    )
  )
    return 'discoveryLimit'
  if (
    (item.prompt || item.completion) &&
    ![item.prompt, item.completion].every(
      (value) => value && value.length <= 48 && /^\d+(\.\d+)?$/.test(value),
    )
  )
    return 'discoveryDecimal'
}

type Groups = NonNullable<ModelCatalogSettings['display_groups']>

export function validateGroups(
  groups: Groups,
  t: ReturnType<typeof useLocale>['t'],
): { index: number; message: string } | null {
  const names = new Set<string>()
  const ids = new Set<string>()
  for (const [index, group] of groups.entries()) {
    const name = group.name.trim()
    if (!name || !valid(name) || names.has(name))
      return { index, message: t('catalogGroupNameError') }
    names.add(name)
    if (!group.model_ids.length)
      return { index, message: t('catalogGroupRequired') }
    if (ids.size + group.model_ids.length > 512)
      return { index, message: t('catalogGroupLimit') }
    for (const value of group.model_ids) {
      const id = value.trim()
      if (!id || !valid(id) || id.includes('*') || ids.has(id))
        return {
          index,
          message: `${t('catalogGroupIdError')} (${id.slice(0, 64)})`,
        }
      ids.add(id)
    }
  }
  return null
}

function useModelCatalog() {
  const { t } = useLocale()
  const client = useQueryClient()
  const query = useQuery({
    ...getModelCatalogOptions(),
    gcTime: 0,
    retry: false,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  })
  const action = useAsyncAction()
  const mutation = useMutation({
    ...setModelCatalogMutation(),
    onError: async (cause) => {
      if (formatApiError(cause).includes('model_catalog_conflict'))
        await query.refetch()
    },
    onSuccess: async (data) => {
      client.setQueryData(getModelCatalogOptions().queryKey, data)
      await Promise.all([
        client.invalidateQueries({ queryKey: ['route-preview'] }),
        client.invalidateQueries({ queryKey: meListModelsQueryKey() }),
      ])
    },
  })
  const pending = action.isPending(actionKey)
  const [error, setError] = useState('')
  async function save(
    body: ModelCatalogSettings,
    origin: Editor | 'toggle' | 'inline',
  ) {
    if (body.version === undefined) {
      setError(t('routeSettingsChanged'))
      return false
    }
    try {
      const outcome = await action.run(
        actionKey,
        () => {
          setError('')
          return mutation.mutateAsync({ body })
        },
        origin,
      )
      return outcome.executed
    } catch (cause) {
      const message = formatApiError(cause)
      setError(
        message.includes('model_catalog_conflict')
          ? t(
              origin === 'toggle'
                ? 'routeSettingsChanged'
                : origin === 'inline'
                  ? 'catalogGroupConflict'
                  : 'discoveryConflict',
            )
          : message,
      )
      return false
    }
  }
  return {
    settings: query.data,
    pending,
    origin: action.pendingOrigin(actionKey),
    loading: query.isFetching,
    error: error || (query.isError ? formatApiError(query.error) : ''),
    clearError: () => setError(''),
    retry: () => {
      setError('')
      return query.refetch()
    },
    save,
  }
}

export function useModelGroupEditor() {
  const { settings, pending, loading, error, retry, save } = useModelCatalog()
  return {
    settings,
    pending,
    loading,
    error,
    retry,
    saveGroups: (snapshot: ModelCatalogSettings, groups: Groups) =>
      save({ ...snapshot, display_groups: groups }, 'inline'),
  }
}

export function ModelCatalogSettingsCard() {
  return <CatalogEntry mode="routeLegacy" />
}

export function ModelGroupManagement() {
  return <CatalogEntry mode="catalogGroups" />
}

function CatalogEntry({ mode }: { mode: Editor }) {
  const { t } = useLocale()
  const [snapshot, setSnapshot] = useState<ModelCatalogSettings | null>(null)
  const { settings, pending, loading, error, retry, clearError, origin, save } =
    useModelCatalog()
  if (!settings)
    return error ? (
      <div role="alert" className="text-sm wrap-anywhere">
        {error}{' '}
        <Button variant="outline" loading={loading} onClick={retry}>
          {t('retry')}
        </Button>
      </div>
    ) : (
      <span role="status">{t('loading')}</span>
    )
  const blocked = pending || loading
  const trigger = (
    <Button
      variant="outline"
      disabled={blocked}
      onClick={() => {
        clearError()
        setSnapshot(settings)
      }}
    >
      {t(mode)}
    </Button>
  )
  return (
    <>
      {mode === 'catalogGroups' ? (
        trigger
      ) : (
        <div className="flex flex-wrap items-center justify-between gap-2 text-sm">
          <label className="flex items-center gap-2">
            <Switch
              disabled={blocked || !!snapshot}
              checked={settings.automatic}
              onChange={(event) =>
                save({ ...settings, automatic: event.target.checked }, 'toggle')
              }
            />
            {t('discoveryAuto')}
            {origin === 'toggle' && (
              <LoaderCircle className="size-4 animate-spin" />
            )}
          </label>
          {settings.overrides.length > 0 && trigger}
        </div>
      )}
      {!snapshot && error && <div role="alert">{error}</div>}
      {snapshot && (
        <CatalogSettings
          editor={mode}
          settings={snapshot}
          save={async (body) => {
            if (await save(body, mode)) setSnapshot(null)
          }}
          error={error}
          pending={pending}
          saving={origin === mode}
          close={() => {
            setSnapshot(null)
            clearError()
          }}
        />
      )}
    </>
  )
}

function CatalogSettings({
  close,
  editor,
  settings,
  error,
  pending,
  saving,
  save,
}: {
  close: () => void
  editor: Editor
  settings: ModelCatalogSettings
  error: string
  pending: boolean
  saving: boolean
  save: (body: ModelCatalogSettings) => Promise<void>
}) {
  const { t } = useLocale()
  const [validation, setValidation] = useState('')
  const [index, select] = useState(0)
  const form = useForm({
    defaultValues: {
      settings,
      groups: (settings.display_groups ?? []).map(groupDraft),
      overrides: settings.overrides.map(draft),
    },
    onSubmit: async ({ value }) => {
      if (editor === 'catalogGroups') {
        const groups = value.groups.map(({ name, models }) => ({
          name: name.trim(),
          model_ids: modelIds(models),
        }))
        const problem = validateGroups(groups, t)
        if (problem) {
          select(problem.index)
          setValidation(`${problem.index + 1}: ${problem.message}`)
          return
        }
        setValidation('')
        await save({ ...value.settings, display_groups: groups })
        return
      }
      const ids = new Set<string>()
      for (const [i, row] of value.overrides.entries()) {
        const problem = validate(row, ids)
        if (problem) {
          select(i)
          setValidation(`${i + 1}: ${t(problem)}`)
          return
        }
      }
      const body: ModelCatalogSettings = {
        ...value.settings,
        overrides: value.overrides.map((row) => ({
          ...row,
          id: row.id.trim(),
          name: row.name?.trim() || null,
          context_length: Number(row.context_length) || null,
          max_completion_tokens: Number(row.max_completion_tokens) || null,
          prompt: row.prompt || null,
          completion: row.completion || null,
        })),
      }
      setValidation('')
      await save(body)
    },
  })
  const { overrides, groups } = useStore(form.store, (state) => state.values)
  const row = overrides[index]
  function change(fields: Partial<ReturnType<typeof draft>>) {
    setValidation('')
    form.setFieldValue(
      'overrides',
      overrides.map((entry, i) =>
        i === index ? { ...entry, ...fields } : entry,
      ),
    )
  }
  return (
    <Dialog
      open
      title={t(editor)}
      className="w-[42rem]!"
      closeLabel={t('close')}
      pending={pending}
      onOpenChange={(next) => {
        if (!next && !pending) close()
      }}
      footer={
        <div className="flex w-full flex-wrap items-center justify-end gap-2">
          {(validation || error) && (
            <div
              role="alert"
              className="w-full text-sm text-destructive wrap-anywhere"
            >
              {validation || error}
            </div>
          )}
          <Button variant="outline" disabled={pending} onClick={close}>
            {t('cancel')}
          </Button>
          <Button disabled={pending} onClick={() => form.handleSubmit()}>
            {saving && <LoaderCircle className="size-4 animate-spin" />}
            {t('save')}
          </Button>
        </div>
      }
    >
      {editor === 'catalogGroups' ? (
        <DisplayGroupFields
          pending={pending}
          groups={groups}
          index={index}
          select={select}
          change={(next) => {
            setValidation('')
            form.setFieldValue('groups', next)
          }}
        />
      ) : (
        <fieldset disabled={pending} className="grid min-w-0 gap-3 text-sm">
          <div className="flex flex-wrap items-center gap-2">
            {row ? (
              <Select
                className="min-w-0 flex-1 basis-40"
                aria-label={t('discoveryTitle')}
                value={index}
                onChange={(event) => select(Number(event.target.value))}
              >
                {overrides.map((entry, i) => (
                  <option key={i} value={i}>
                    {i + 1}. {entry.id}
                  </option>
                ))}
              </Select>
            ) : (
              <span className="flex-1">{t('discoveryEmpty')}</span>
            )}
            {row && (
              <Button
                variant="outline"
                onClick={() => {
                  form.setFieldValue(
                    'overrides',
                    overrides.filter((_, i) => i !== index),
                  )
                  select(Math.max(0, index - 1))
                  setValidation('')
                }}
              >
                {t('delete')}
              </Button>
            )}
          </div>
          {row && (
            <div className="grid min-w-0 gap-3 sm:grid-cols-2">
              {(['id', 'name', ...limits] as const).map((key) => (
                <label key={key} className="grid min-w-0 gap-1">
                  {t(
                    (
                      {
                        id: 'discoveryId',
                        name: 'discoveryName',
                        context_length: 'discoveryContext',
                        max_completion_tokens: 'discoveryOutput',
                      } as const
                    )[key],
                  )}
                  <Input
                    inputMode={
                      key === 'id' || key === 'name' ? 'text' : 'numeric'
                    }
                    value={row[key] ?? ''}
                    onChange={(event) => change({ [key]: event.target.value })}
                  />
                </label>
              ))}
              {(['tools', 'reasoning'] as const).map((key) => (
                <label key={key} className="grid gap-1">
                  {t(key === 'tools' ? 'discoveryTools' : 'discoveryReason')}
                  <Select
                    value={String(row[key] ?? '')}
                    onChange={({ target: { value } }) =>
                      change({ [key]: value === '' ? null : value === 'true' })
                    }
                  >
                    <option value="">{t('discoveryInherit')}</option>
                    <option value="true">{t('discoveryYes')}</option>
                    <option value="false">{t('discoveryNo')}</option>
                  </Select>
                </label>
              ))}
              {(['input_modalities', 'output_modalities'] as const).map(
                (key) => {
                  const input = key === 'input_modalities'
                  const values = row[key] ?? []
                  return (
                    <fieldset
                      key={key}
                      className="flex flex-wrap gap-2 sm:col-span-2"
                    >
                      <legend className="mb-1">
                        {t(input ? 'discoveryInput' : 'discoveryModalities')}
                      </legend>
                      {(input ? [...modalities, 'file'] : modalities).map(
                        (mode) => (
                          <label key={mode} className="flex items-center gap-1">
                            <Checkbox
                              checked={values.includes(mode)}
                              onChange={(event) => {
                                const next = event.target.checked
                                  ? [...values, mode]
                                  : values.filter((v) => v !== mode)
                                change({ [key]: next.length ? next : null })
                              }}
                            />
                            {mode}
                          </label>
                        ),
                      )}
                    </fieldset>
                  )
                },
              )}
              <p className="text-muted-foreground sm:col-span-2">
                {t('discoveryPrice')}
              </p>
              {(['prompt', 'completion'] as const).map((key) => (
                <label key={key} className="grid min-w-0 gap-1">
                  {t(
                    key === 'prompt'
                      ? 'discoveryPrompt'
                      : 'discoveryCompletion',
                  )}
                  <Input
                    inputMode="decimal"
                    value={row[key] ?? ''}
                    onChange={(event) => change({ [key]: event.target.value })}
                  />
                </label>
              ))}
            </div>
          )}
        </fieldset>
      )}
    </Dialog>
  )
}
