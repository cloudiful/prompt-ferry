import { useState } from 'react'
import { Badge, Button, Checkbox, Input, Label } from '@cloudiful/ui/controls'
import { Dialog, type DialogProps } from '@cloudiful/ui/overlay'
import { Switch } from '@/components/ui/switch'
import type { ProviderEndpoint } from '@/generated/admin-api'
import { useLocale } from '@/lib/i18n'

type Props = Omit<DialogProps, 'title'> & {
  endpoint: ProviderEndpoint
  error: string
  stale?: boolean
  submit: (values: {
    keyLbEnabled: boolean
    adminKey: string
    clearAdminKey: boolean
  }) => Promise<void>
}

export function NodeSettingsDialog({
  endpoint,
  error,
  stale = false,
  submit,
  ...dialog
}: Props) {
  const { t } = useLocale()
  const [keyLbEnabled, setKeyLbEnabled] = useState(endpoint.key_lb_enabled)
  const [adminKey, setAdminKey] = useState('')
  const [clearAdminKey, setClearAdminKey] = useState(false)
  const disabled = dialog.pending || stale
  const isOpenAi = endpoint.provider === 'openai'
  const dirty =
    keyLbEnabled !== endpoint.key_lb_enabled ||
    (isOpenAi &&
      (adminKey.trim() !== '' ||
        (clearAdminKey && (endpoint.has_admin_api_key ?? false))))
  function close() {
    if (dialog.pending) return
    if (dirty && !window.confirm(t('platformKeysDiscard'))) return
    dialog.onOpenChange(false)
  }
  return (
    <Dialog
      {...dialog}
      title={t('nodeSettings')}
      description={endpoint.name}
      closeLabel={t('close')}
      onOpenChange={(open) => {
        if (!open) close()
        else dialog.onOpenChange(true)
      }}
      footer={
        <>
          <Button variant="secondary" disabled={dialog.pending} onClick={close}>
            {t('cancel')}
          </Button>
          <Button
            type="submit"
            form="node-settings"
            disabled={disabled || !dirty}
            loading={dialog.pending}
          >
            {t('save')}
          </Button>
        </>
      }
    >
      <form
        id="node-settings"
        className="grid min-w-0 gap-4 text-sm"
        onSubmit={(event) => {
          event.preventDefault()
          if (disabled || !dirty) return
          void submit({
            keyLbEnabled,
            adminKey: adminKey.trim(),
            clearAdminKey: isOpenAi && clearAdminKey,
          })
        }}
      >
        <fieldset className="grid min-w-0 gap-4" disabled={disabled}>
          <div className="flex min-h-9 items-center justify-between gap-3">
            <Label htmlFor="node-key-lb">{t('endpointKeyLbEnabled')}</Label>
            <Switch
              id="node-key-lb"
              aria-label={t('endpointKeyLbEnabled')}
              checked={keyLbEnabled}
              onCheckedChange={(checked) => setKeyLbEnabled(checked === true)}
            />
          </div>
          {isOpenAi && (
            <div className="grid min-w-0 gap-2 border-t pt-4">
              <div className="flex flex-wrap items-center gap-2">
                <Label htmlFor="node-org-key">{t('platformOrgKey')}</Label>
                {endpoint.has_admin_api_key && (
                  <Badge tone="neutral">{t('saved')}</Badge>
                )}
              </div>
              <Input
                id="node-org-key"
                maxLength={8192}
                autoComplete="new-password"
                type="password"
                disabled={clearAdminKey}
                value={adminKey}
                placeholder={
                  endpoint.has_admin_api_key
                    ? t('apiKeyOptionalOnEdit')
                    : t('platformOrgKey')
                }
                onChange={(event) => setAdminKey(event.currentTarget.value)}
              />
              {endpoint.has_admin_api_key && (
                <label className="inline-flex items-center gap-2">
                  <Checkbox
                    checked={clearAdminKey}
                    onChange={(event) =>
                      setClearAdminKey(event.currentTarget.checked)
                    }
                  />
                  {t('platformOrgClear')}
                </label>
              )}
            </div>
          )}
        </fieldset>
        {error && <p role="alert">{error}</p>}
      </form>
    </Dialog>
  )
}
