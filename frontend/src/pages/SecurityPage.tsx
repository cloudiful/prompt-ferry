import { useEffect, useState } from 'react'
import { useForm } from '@tanstack/react-form'
import { useQuery } from '@tanstack/react-query'
import { Button, Input, Label } from '@cloudiful/ui/controls'
import { Alert, CopyButton } from '@cloudiful/ui/feedback'
import { LoaderCircle } from 'lucide-react'
import { Card, CardHeader, CardTitle, CardContent } from '@/components/ui/card'
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { expectData, withData } from '@/api'
import {
  totpStart,
  totpConfirm,
  totpDisable,
  totpRegenerate,
  type TotpEnrollment,
} from '@/generated/admin-api'
import { totpStatusOptions } from '@/generated/admin-api/@tanstack/react-query.gen'
import { useLocale } from '@/lib/i18n'
import { proofError, SESSION_AUTH_KEY } from '@/lib/session'
import { useAsyncAction } from '@/lib/use-async-action'
import { copyText } from '@/lib/clipboard'

type Step = 'factorStart' | 'factorConfirm' | 'factorReset' | 'factorDisable'

export function SecurityPage() {
  const { t } = useLocale()
  const status = useQuery({ ...totpStatusOptions(), gcTime: 0 })
  const action = useAsyncAction()
  const busy = action.isPending(SESSION_AUTH_KEY)
  const [step, setStep] = useState<Step | null>(null)
  const [enrollment, setEnrollment] = useState<TotpEnrollment | null>(null)
  const [codes, setCodes] = useState<string[] | null>(null)
  const [error, setError] = useState('')
  const form = useForm({
    defaultValues: { password: '', code: '' },
    onSubmit: async ({ value }) => {
      if (!step || codes) return
      const body = { password: value.password, code: value.code.trim() }
      try {
        const result = await action.run(
          SESSION_AUTH_KEY,
          async () => {
            setError('')
            if (step === 'factorStart')
              return expectData(
                await totpStart<true>(
                  withData({ body: { password: body.password } }),
                ),
              )
            if (step === 'factorDisable')
              await totpDisable<true>(withData({ body }))
            const issued =
              step === 'factorConfirm'
                ? expectData(
                    await totpConfirm<true>(
                      withData({ body: { code: body.code } }),
                    ),
                  )
                : step === 'factorReset'
                  ? expectData(await totpRegenerate<true>(withData({ body })))
                  : null
            await status.refetch()
            return issued
          },
          step,
        )
        if (!result.executed) return
        form.reset()
        if (result.value && 'secret' in result.value) {
          setEnrollment(result.value)
          setStep('factorConfirm')
          return
        }
        setEnrollment(null)
        if (result.value) setCodes(result.value.recovery_codes)
        else setStep(null)
      } catch (cause) {
        setError(proofError(cause))
      }
    },
  })
  useEffect(() => {
    if (!enrollment) return
    const timer = window.setTimeout(() => {
      setEnrollment(null)
      setError(t('factorExpired'))
    }, 300000)
    return () => window.clearTimeout(timer)
  }, [enrollment, t])
  function close() {
    if (busy) return
    setCodes(null)
    setEnrollment(null)
    setStep(null)
    setError('')
    form.reset()
  }
  const locked = busy || !!codes
  const labels = {
    idle: t('copy'),
    copied: t('copyDone'),
    failed: t('copyFailed'),
  }
  return (
    <Card className="min-w-0 max-w-xl">
      <CardHeader>
        <CardTitle>{t('factorTitle')}</CardTitle>
      </CardHeader>
      <CardContent className="grid gap-4 text-sm">
        {status.isPending ? (
          t('loading')
        ) : status.isError ? (
          <Alert tone="danger">
            {t('proofFailed')}{' '}
            <Button
              disabled={status.isFetching}
              onClick={async () => {
                await status.refetch()
              }}
            >
              {t('retry')}
            </Button>
          </Alert>
        ) : (
          <>
            <p role="status">
              {status.data.enabled
                ? `${t('active')} · ${t('factorRemaining')}: ${status.data.remaining_codes}`
                : t('disabled')}
            </p>
            <div className="flex flex-wrap gap-2">
              {status.data.enabled ? (
                <>
                  <Button
                    disabled={busy}
                    onClick={() => setStep('factorReset')}
                  >
                    {t('factorReset')}
                  </Button>
                  <Button
                    disabled={busy}
                    variant="outline"
                    onClick={() => setStep('factorDisable')}
                  >
                    {t('factorDisable')}
                  </Button>
                </>
              ) : (
                <Button disabled={busy} onClick={() => setStep('factorStart')}>
                  {t('factorStart')}
                </Button>
              )}
            </div>
            {status.data.enabled && (
              <p className="text-muted-foreground">{t('factorBackup')}</p>
            )}
          </>
        )}
      </CardContent>
      <Dialog
        open={step !== null}
        onOpenChange={(open) => {
          if (!open && !locked) close()
        }}
      >
        <DialogContent
          className="max-h-[92dvh] overflow-y-auto"
          showCloseButton={!locked}
          onEscapeKeyDown={(e) => {
            if (locked) e.preventDefault()
          }}
          onInteractOutside={(e) => {
            if (locked) e.preventDefault()
          }}
        >
          <DialogHeader>
            <DialogTitle>
              {codes ? t('factorTitle') : step && t(step)}
            </DialogTitle>
          </DialogHeader>
          {codes ? (
            <div className="grid min-w-0 gap-3 text-sm">
              <p role="status">{t('factorSave')}</p>
              <pre className="select-all whitespace-pre-wrap break-all rounded bg-muted p-2 text-xs">
                {codes.join('\n')}
              </pre>
              <CopyButton
                labels={labels}
                onCopy={() => copyText(codes.join('\n'))}
              />
              <Button autoFocus onClick={close}>
                {t('factorSaved')}
              </Button>
            </div>
          ) : (
            <form
              key={step}
              className="grid min-w-0 gap-3 text-sm"
              onSubmit={(event) => {
                event.preventDefault()
                void form.handleSubmit()
              }}
            >
              {step === 'factorConfirm' ? (
                enrollment && (
                  <>
                    <p>{t('factorScan')}</p>
                    {enrollment.qr_data_uri.startsWith(
                      'data:image/png;base64,',
                    ) && (
                      <img
                        className="mx-auto w-48 max-w-full"
                        alt={t('factorStart')}
                        src={enrollment.qr_data_uri}
                      />
                    )}
                    <div className="flex items-center gap-2">
                      <code className="select-all break-all">
                        {enrollment.secret}
                      </code>
                      <CopyButton
                        disabled={busy}
                        labels={labels}
                        onCopy={() => copyText(enrollment.secret)}
                      />
                    </div>
                  </>
                )
              ) : (
                <form.Field name="password">
                  {(field) => (
                    <>
                      <Label htmlFor="security-password">{t('password')}</Label>
                      <Input
                        autoFocus
                        required
                        id="security-password"
                        type="password"
                        autoComplete="current-password"
                        disabled={busy}
                        value={field.state.value}
                        onChange={(e) => field.handleChange(e.target.value)}
                      />
                    </>
                  )}
                </form.Field>
              )}
              {step !== 'factorStart' && (
                <form.Field name="code">
                  {(field) => (
                    <>
                      <Label htmlFor="security-code">
                        {t(
                          step === 'factorConfirm' ? 'factorOtp' : 'factorCode',
                        )}
                      </Label>
                      <Input
                        required
                        autoFocus={step === 'factorConfirm'}
                        id="security-code"
                        autoComplete="one-time-code"
                        type="password"
                        pattern={
                          step === 'factorConfirm' ? '[0-9]{6}' : undefined
                        }
                        inputMode={
                          step === 'factorConfirm' ? 'numeric' : 'text'
                        }
                        disabled={busy}
                        value={field.state.value}
                        onChange={(e) => field.handleChange(e.target.value)}
                      />
                    </>
                  )}
                </form.Field>
              )}
              {step !== 'factorStart' && (
                <p className="text-muted-foreground">{t('factorWarning')}</p>
              )}
              {error && (
                <Alert tone="danger" role="alert">
                  {error}
                </Alert>
              )}
              <div className="flex flex-wrap justify-end gap-2">
                <Button
                  variant="outline"
                  type="button"
                  disabled={busy}
                  onClick={close}
                >
                  {t('cancel')}
                </Button>
                <Button
                  type="submit"
                  disabled={busy || (step === 'factorConfirm' && !enrollment)}
                >
                  {busy && <LoaderCircle className="animate-spin" />}
                  {step && t(step)}
                </Button>
              </div>
            </form>
          )}
        </DialogContent>
      </Dialog>
    </Card>
  )
}
