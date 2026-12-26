import { Alert } from '@cloudiful/ui/feedback'
import { useForm, useStore } from '@tanstack/react-form'
import type { FormValidateOrFn } from '@tanstack/form-core'
import { ArrowLeft, LoaderCircle, Save, Settings2 } from 'lucide-react'
import { useEffect, useState, type ComponentProps } from 'react'
import { EndpointProviderFields } from '@/components/endpoints/EndpointProviderFields'
import {
  ProxySettingsFields,
  isProxyUrlValid,
} from '@/components/shared/ProxySettingsFields'
import { ScheduleWindowsFields } from '@/components/shared/ScheduleWindowsFields'
import { ServiceTierOverrideField } from '@/components/shared/ServiceTierOverrideField'
import { SettingsFieldRow } from '@/components/shared/SettingsFieldRow'
import { Button } from '@cloudiful/ui/controls'
import { DialogFrame } from '@cloudiful/ui/overlay'
import {
  Dialog,
  DialogContent,
  DialogTitle,
  DialogFooter,
} from '@/components/ui/dialog'
import { Switch } from '@/components/ui/switch'
import type { User } from '@/generated/admin-api'
import { useLocale } from '@/lib/i18n'
import type { EndpointForm } from '@/models'
import {
  endpointFormProtocol,
  supportsServiceTierFor,
} from '@/models/endpoints/service-tier'
import { isScheduleRowValid } from '@/models/endpoints/schedule-windows'

type EndpointDialogProps = {
  endpointId: string | null
  initialForm: EndpointForm
  onCloseAutoFocus?: ComponentProps<typeof DialogContent>['onCloseAutoFocus']
  onOpenChange: (open: boolean) => void
  onSubmit: (form: EndpointForm) => void | Promise<void>
  open: boolean
  pending: boolean
  users: User[]
}

export function EndpointDialog({
  endpointId,
  initialForm,
  onCloseAutoFocus,
  onOpenChange,
  onSubmit,
  open,
  pending,
  users,
}: EndpointDialogProps) {
  const { t } = useLocale()
  const [view, setView] = useState<'main' | 'settings'>('main')

  const form = useForm<
    EndpointForm,
    undefined,
    undefined,
    undefined,
    undefined,
    undefined,
    FormValidateOrFn<EndpointForm>,
    undefined,
    undefined,
    undefined,
    undefined,
    never
  >({
    defaultValues: initialForm,
    onSubmit: async ({ value }) => {
      await onSubmit(value)
    },
    validators: {
      onSubmit: ({ value }) => {
        if (
          value.scope === 'user' &&
          (value.owner_user_id === null ||
            !users.some((user) => user.user_id === value.owner_user_id))
        ) {
          return t('ownerRequired')
        }
        if (!isProxyUrlValid(value.proxy_url)) return t('proxyAddress')
        if (!value.active_windows.every(isScheduleRowValid)) {
          return t('scheduleInvalid')
        }
        return undefined
      },
    },
  })
  const values = useStore(form.store, (state) => state.values)
  const submitAttempts = useStore(
    form.store,
    (state) => state.submissionAttempts,
  )
  const formAccepted = useStore(
    form.store,
    (state) => typeof state.errorMap.onSubmit === 'undefined',
  )
  const submitError =
    submitAttempts > 0 && typeof form.store.state.errorMap.onSubmit === 'string'
      ? form.store.state.errorMap.onSubmit
      : undefined

  const serviceTierEligible = supportsServiceTierFor(
    endpointFormProtocol(values),
  )
  const validOwner =
    values.scope !== 'user' ||
    (values.owner_user_id !== null &&
      users.some((user) => user.user_id === values.owner_user_id))
  const clientValid =
    submitAttempts === 0
      ? validOwner &&
        isProxyUrlValid(values.proxy_url) &&
        values.active_windows.every(isScheduleRowValid)
      : formAccepted
  const canSave = !pending && clientValid
  const hasSettings =
    values.proxy_url.trim() !== '' ||
    values.has_saved_proxy_url ||
    values.active_windows.length > 0 ||
    (values.service_tier ?? '').trim() !== ''

  useEffect(() => {
    if (!open) setView('main')
  }, [open])

  return (
    <Dialog
      onOpenChange={(nextOpen) => !pending && onOpenChange(nextOpen)}
      open={open}
    >
      <DialogContent
        showCloseButton={false}
        className="max-h-[calc(100dvh-2rem)] border-0 p-0 sm:max-w-[min(calc(100vw_-_2rem),64rem)]"
        onCloseAutoFocus={onCloseAutoFocus}
        onEscapeKeyDown={(event) => {
          if (pending) event.preventDefault()
        }}
        onPointerDownOutside={(event) => {
          if (pending) event.preventDefault()
        }}
      >
        <DialogFrame
          pending={pending}
          closeLabel={t('close')}
          onClose={() => !pending && onOpenChange(false)}
          title={
            <DialogTitle asChild>
              <span>{endpointId ? t('editEndpoint') : t('newEndpoint')}</span>
            </DialogTitle>
          }
        >
          <form
            className="grid min-w-0 gap-4"
            noValidate
            onSubmit={(event) => {
              event.preventDefault()
              event.stopPropagation()
              if (pending) return
              void form.handleSubmit()
            }}
          >
            {submitError ? (
              <Alert tone="danger" density="compact">
                {submitError}
              </Alert>
            ) : null}
            <fieldset className="grid min-w-0 gap-4" disabled={pending}>
              {view === 'main' ? (
                <EndpointProviderFields form={form} users={users} />
              ) : (
                <>
                  <Button
                    aria-label={t('cancel')}
                    className="[&_svg:not([class*='size-'])]:size-4 text-sm justify-self-start"
                    onClick={() => setView('main')}
                    type="button"
                    variant="ghost"
                  >
                    <ArrowLeft aria-hidden="true" />
                    {t('endpointSettings')}
                  </Button>
                  <div className="grid gap-4 rounded-lg border bg-muted/30 p-3">
                    <SettingsFieldRow
                      hint={t('proxyUrlHint')}
                      label={t('proxyUrl')}
                    >
                      <ProxySettingsFields
                        hasSaved={values.has_saved_proxy_url}
                        onChange={({ proxyUrl, hasSaved }) => {
                          form.setFieldValue('proxy_url', proxyUrl)
                          form.setFieldValue('has_saved_proxy_url', hasSaved)
                        }}
                        proxyUrl={values.proxy_url}
                      />
                    </SettingsFieldRow>
                    <SettingsFieldRow
                      hint={t('scheduleWindowsHint')}
                      label={t('scheduleWindows')}
                    >
                      <ScheduleWindowsFields
                        onChange={(windows, touched) => {
                          form.setFieldValue('active_windows', windows)
                          form.setFieldValue(
                            'active_windows_touched',
                            values.active_windows_touched || touched,
                          )
                        }}
                        windows={values.active_windows}
                      />
                    </SettingsFieldRow>
                    {serviceTierEligible ? (
                      <ServiceTierOverrideField
                        onChange={(value) =>
                          form.setFieldValue('service_tier', value)
                        }
                        value={values.service_tier}
                      />
                    ) : null}
                  </div>
                </>
              )}
            </fieldset>
            <DialogFooter
              className={`flex-col items-stretch gap-3 border-t pt-3 sm:flex-row sm:items-center ${view === 'main' ? 'sm:justify-between' : 'sm:justify-end'}`}
            >
              {view === 'main' ? (
                <div className="flex flex-wrap items-center gap-3">
                  {values.provider === 'minimax' ||
                  values.provider === 'deepseek' ? (
                    <label className="inline-flex min-h-8 items-center gap-2 text-sm">
                      <span>
                        {t(
                          values.provider === 'deepseek'
                            ? 'deepseekMcp'
                            : 'minimaxMcp',
                        )}
                      </span>
                      <Switch
                        aria-label={t(
                          values.provider === 'deepseek'
                            ? 'deepseekMcp'
                            : 'minimaxMcp',
                        )}
                        checked={values.mcp_enabled}
                        onCheckedChange={(checked) =>
                          form.setFieldValue('mcp_enabled', checked === true)
                        }
                      />
                    </label>
                  ) : null}
                  <Button
                    aria-pressed={hasSettings}
                    className="text-sm [&_svg]:size-4"
                    onClick={() => setView('settings')}
                    type="button"
                    variant={hasSettings ? 'secondary' : 'outline'}
                  >
                    <Settings2 aria-hidden="true" />
                    {t('endpointSettings')}
                  </Button>
                </div>
              ) : null}
              <div className="flex flex-wrap justify-end gap-2">
                <Button
                  className="text-sm"
                  disabled={pending}
                  onClick={() => onOpenChange(false)}
                  type="button"
                  variant="outline"
                >
                  {t('cancel')}
                </Button>
                <Button className="text-sm" disabled={!canSave} type="submit">
                  {pending ? (
                    <LoaderCircle
                      aria-hidden="true"
                      className="size-4 animate-spin"
                    />
                  ) : (
                    <Save aria-hidden="true" />
                  )}
                  {t('saveEndpoint')}
                </Button>
              </div>
            </DialogFooter>
          </form>
        </DialogFrame>
      </DialogContent>
    </Dialog>
  )
}
