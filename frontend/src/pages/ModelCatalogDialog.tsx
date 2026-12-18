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
  setModelCatalogMutation,
} from '@/generated/admin-api/@tanstack/react-query.gen'
import { useAsyncAction } from '@/lib/use-async-action'
import { useLocale } from '@/lib/i18n'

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

function validate(item: ReturnType<typeof draft>, ids: Set<string>) {
  const id = item.id.trim()
  const valid = (text: string) =>
    new TextEncoder().encode(text).length <= 256 && !/\p{Cc}/u.test(text)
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

export function ModelCatalogSettingsCard() {
  const { t } = useLocale()
  const [open, setOpen] = useState(false)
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
    onSuccess: async (data) => {
      client.setQueryData(getModelCatalogOptions().queryKey, data)
      await client.invalidateQueries({ queryKey: ['route-preview'] })
    },
  })
  const pending = action.isPending(actionKey)
  const [error, setError] = useState('')
  const settings = query.data
  if (!settings)
    return query.isError ? (
      <div role="alert">
        {formatApiError(query.error)}{' '}
        <Button onClick={() => query.refetch()}>{t('retry')}</Button>
      </div>
    ) : (
      <span role="status">{t('loading')}</span>
    )
  async function save(body: ModelCatalogSettings, origin: string) {
    setError('')
    try {
      const outcome = await action.run(
        actionKey,
        () => mutation.mutateAsync({ body }),
        origin,
      )
      if (outcome.executed) setOpen(false)
    } catch (cause) {
      const message = formatApiError(cause)
      if (message.includes('model_catalog_conflict')) {
        if (!open) await query.refetch()
        setError(open ? t('discoveryConflict') : t('routeSettingsChanged'))
      } else setError(message)
    }
  }
  return (
    <div className="grid gap-2 text-sm">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <label className="flex items-center gap-2">
          <Switch
            disabled={pending || open}
            checked={settings.automatic}
            onChange={(event) =>
              save({ ...settings, automatic: event.target.checked }, 'toggle')
            }
          />
          {t('discoveryAuto')}
          {action.pendingOrigin(actionKey) === 'toggle' && (
            <LoaderCircle className="size-4 animate-spin" />
          )}
        </label>
        {!!settings.overrides.length && (
          <Button
            variant="outline"
            disabled={pending}
            onClick={() => {
              setError('')
              setOpen(true)
            }}
          >
            {t('routeLegacy')}
          </Button>
        )}
      </div>
      {!open && error && <div role="alert">{error}</div>}
      {open && (
        <CatalogSettings
          settings={settings}
          save={save}
          error={error}
          pending={pending}
          close={() => {
            setOpen(false)
            setError('')
            void query.refetch()
          }}
        />
      )}
    </div>
  )
}

function CatalogSettings({
  close,
  settings,
  error,
  pending,
  save,
}: {
  close: () => void
  settings: ModelCatalogSettings
  error: string
  pending: boolean
  save: (body: ModelCatalogSettings, origin: string) => Promise<void>
}) {
  const { t } = useLocale()
  const [validation, setValidation] = useState('')
  const [index, select] = useState(0)
  const form = useForm({
    defaultValues: {
      ...settings,
      overrides: settings.overrides.map(draft),
    },
    onSubmit: async ({ value }) => {
      if (value.version === undefined) return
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
        version: value.version,
        automatic: value.automatic,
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
      await save(body, 'save')
    },
  })
  const { overrides } = useStore(form.store, (state) => state.values)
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
      title={t('routeLegacy')}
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
            {pending && <LoaderCircle className="size-4 animate-spin" />}
            {t('save')}
          </Button>
        </div>
      }
    >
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
            {(['input_modalities', 'output_modalities'] as const).map((key) => {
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
            })}
            <p className="text-muted-foreground sm:col-span-2">
              {t('discoveryPrice')}
            </p>
            {(['prompt', 'completion'] as const).map((key) => (
              <label key={key} className="grid min-w-0 gap-1">
                {t(
                  key === 'prompt' ? 'discoveryPrompt' : 'discoveryCompletion',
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
    </Dialog>
  )
}
