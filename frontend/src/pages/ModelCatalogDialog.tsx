import { useState } from 'react'
import { useForm, useStore } from '@tanstack/react-form'
import { useMutation, useQuery } from '@tanstack/react-query'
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

export function ModelCatalogDialog() {
  const { t } = useLocale()
  const [open, setOpen] = useState(false)
  return (
    <>
      <Button variant="outline" onClick={() => setOpen(true)}>
        {t('discoveryTitle')}
      </Button>
      {open && <CatalogSettings close={() => setOpen(false)} />}
    </>
  )
}

function CatalogSettings({ close }: { close: () => void }) {
  const { t } = useLocale()
  const query = useQuery({
    ...getModelCatalogOptions(),
    gcTime: 0,
    retry: false,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  })
  const action = useAsyncAction()
  const mutation = useMutation(setModelCatalogMutation())
  const pending = action.isPending(actionKey)
  const [error, setError] = useState('')
  const [validation, setValidation] = useState('')
  const [index, select] = useState(0)
  const form = useForm({
    defaultValues: {
      version: query.data?.version,
      automatic: query.data?.automatic ?? true,
      overrides: (query.data?.overrides ?? []).map(draft),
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
      setError('')
      try {
        const outcome = await action.run(
          actionKey,
          () => mutation.mutateAsync({ body }),
          'save',
        )
        if (outcome.executed) close()
      } catch (cause) {
        const message = formatApiError(cause)
        setError(
          message.includes('model_catalog_conflict')
            ? t('discoveryConflict')
            : message,
        )
      }
    },
  })
  const { automatic, overrides } = useStore(form.store, (state) => state.values)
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
      title={t('discoveryTitle')}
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
          <Button
            disabled={pending || !query.data}
            onClick={() => form.handleSubmit()}
          >
            {mutation.isPending && (
              <LoaderCircle className="size-4 animate-spin" />
            )}
            {t('save')}
          </Button>
        </div>
      }
    >
      {!query.data ? (
        query.isError ? (
          <div role="alert">
            {formatApiError(query.error)}{' '}
            <Button onClick={() => query.refetch()}>{t('retry')}</Button>
          </div>
        ) : (
          <div role="status">{t('loading')}</div>
        )
      ) : (
        <fieldset disabled={pending} className="grid min-w-0 gap-3 text-sm">
          <label className="flex items-center gap-2 font-medium">
            <Switch
              checked={automatic}
              onChange={(event) =>
                form.setFieldValue('automatic', event.target.checked)
              }
            />
            {t('discoveryAuto')}
          </label>
          <p className="text-muted-foreground">{t('discoveryHint')}</p>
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
            <Button
              variant="outline"
              disabled={overrides.length >= 512}
              onClick={() => {
                form.pushFieldValue('overrides', draft({ id: '' }))
                select(overrides.length)
              }}
            >
              {t('discoveryAdd')}
            </Button>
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
