import { useEffect, useState } from 'react'
import { useForm } from '@tanstack/react-form'
import { Button, Checkbox, Input, Label, Select } from '@cloudiful/ui/controls'
import { Dialog, type DialogProps } from '@cloudiful/ui/overlay'
import { useLocale } from '@/lib/i18n'
import type {
  PublicAccount,
  PublicAccountEndpoint,
} from '@/generated/admin-api'
import { destination } from './AccountTable'

export function SharingWarning({ admin = false }: { admin?: boolean }) {
  const { t } = useLocale()
  return (
    <div className="grid gap-2 rounded-md bg-muted p-3 text-sm">
      <strong>{t('poolWarning')}</strong>
      <p>{t('poolCost')}</p>
      {!admin && <p>{t('poolBilling')}</p>}
    </div>
  )
}

type Props = Omit<DialogProps, 'title'> & {
  account?: PublicAccount
  endpoints: PublicAccountEndpoint[]
  error: string
  submit: (
    label: string,
    key: string | undefined,
    endpoint?: PublicAccountEndpoint,
  ) => Promise<void>
}
export function AccountEditor({
  account,
  endpoints,
  error,
  submit,
  ...dialog
}: Props) {
  const { t } = useLocale()
  const [initialEndpoint] = useState(
    account?.endpoint_id ?? endpoints[0]?.endpoint_id ?? '',
  )
  const [unavailable, setUnavailable] = useState(false)
  const form = useForm({
    defaultValues: {
      endpoint: initialEndpoint,
      label: account?.label ?? '',
      key: '',
      agree: false,
    },
    onSubmit: async ({ value }) => {
      const selected = endpoints.find((e) => e.endpoint_id === value.endpoint)
      const apiKey =
        (account ?? selected)?.plan === 'platform_api_key'
          ? value.key.trim() || undefined
          : undefined
      if (
        !value.label.trim() ||
        (!account && !selected) ||
        (!account && selected?.plan === 'platform_api_key' && !apiKey) ||
        ((!account || apiKey) && !value.agree)
      )
        return
      await submit(value.label.trim(), apiKey, selected)
    },
  })
  useEffect(() => {
    const selected = form.getFieldValue('endpoint')
    if (
      account ||
      !selected ||
      endpoints.some((e) => e.endpoint_id === selected)
    )
      return
    form.setFieldValue('endpoint', '')
    form.setFieldValue('key', '')
    form.setFieldValue('agree', false)
    setUnavailable(true)
  }, [account, endpoints, form])
  return (
    <Dialog
      {...dialog}
      title={t(account ? 'edit' : 'poolAdd')}
      footer={
        <>
          <Button
            variant="secondary"
            disabled={dialog.pending}
            onClick={() => dialog.onOpenChange(false)}
          >
            {t('cancel')}
          </Button>
          <Button type="submit" form="public-account" loading={dialog.pending}>
            {t(account ? 'save' : 'poolAdd')}
          </Button>
        </>
      }
    >
      <form
        id="public-account"
        className="grid min-w-0 gap-3 text-sm"
        onSubmit={(event) => {
          event.preventDefault()
          void form.handleSubmit()
        }}
      >
        {account ? (
          <strong className="break-all">{destination(account, t)}</strong>
        ) : (
          <form.Field name="endpoint">
            {(field) => (
              <Label className="grid min-w-0 gap-1">
                {t('poolDestination')}
                <Select
                  required
                  className="w-full min-w-0"
                  disabled={dialog.pending}
                  value={field.state.value}
                  onChange={(event) => {
                    field.handleChange(event.target.value)
                    setUnavailable(false)
                    form.setFieldValue('key', '')
                    form.setFieldValue('agree', false)
                  }}
                >
                  <option value="" disabled>
                    {t('poolDestination')}
                  </option>
                  {endpoints.map((e) => (
                    <option key={e.endpoint_id} value={e.endpoint_id}>
                      {destination(e, t)}
                    </option>
                  ))}
                </Select>
              </Label>
            )}
          </form.Field>
        )}
        {unavailable && (
          <p role="alert">
            {t(endpoints.length ? 'poolUnavailable' : 'poolEmpty')}
          </p>
        )}
        <form.Field name="label">
          {(field) => (
            <Label className="grid gap-1">
              {t('poolLabel')}
              <Input
                required
                autoComplete="off"
                maxLength={100}
                pattern=".*\S.*"
                disabled={dialog.pending}
                value={field.state.value}
                onChange={(event) => field.handleChange(event.target.value)}
              />
            </Label>
          )}
        </form.Field>
        <form.Subscribe selector={(state) => state.values.endpoint}>
          {(id) =>
            (account ?? endpoints.find((e) => e.endpoint_id === id))?.plan ===
              'platform_api_key' && (
              <form.Field name="key">
                {(field) => (
                  <Label className="grid gap-1">
                    {t(account ? 'poolReplace' : 'poolKey')}
                    <Input
                      required={!account}
                      maxLength={8192}
                      pattern=".*\S.*"
                      type="password"
                      autoComplete="new-password"
                      disabled={dialog.pending}
                      value={field.state.value}
                      onChange={(event) =>
                        field.handleChange(event.target.value)
                      }
                    />
                  </Label>
                )}
              </form.Field>
            )
          }
        </form.Subscribe>
        <form.Subscribe selector={(state) => !account || !!state.values.key}>
          {(needsConsent) =>
            needsConsent && (
              <>
                <SharingWarning />
                <form.Field name="agree">
                  {(field) => (
                    <label className="flex items-start gap-2">
                      <Checkbox
                        required
                        disabled={dialog.pending || unavailable}
                        checked={field.state.value}
                        onChange={(event) =>
                          field.handleChange(event.target.checked)
                        }
                      />
                      {t('poolAgree')}
                    </label>
                  )}
                </form.Field>
              </>
            )
          }
        </form.Subscribe>
        {error && <p role="alert">{error}</p>}
      </form>
    </Dialog>
  )
}
