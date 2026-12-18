import { Alert } from '@cloudiful/ui/feedback'
import { useEffect, useState } from 'react'
import { useForm } from '@tanstack/react-form'
import { useQuery } from '@tanstack/react-query'
import { Navigate, useLocation, useNavigate } from 'react-router'
import { Eye, EyeOff, LogIn } from 'lucide-react'
import { Button, Input, Label, Skeleton } from '@cloudiful/ui/controls'
import {
  Card,
  CardContent,
  CardFooter,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { LocaleToggle } from '@/components/auth/DisplayControls'
import { setupStatusOptions } from '@/generated/admin-api/@tanstack/react-query.gen'
import { formatApiError } from '@/api'
import { LOGIN_NAME_STORAGE_KEY, readStorage, writeStorage } from '@/storage'
import { defaultNavPath } from '@/lib/nav'
import { useAsyncAction } from '@/lib/use-async-action'
import { useLocale } from '@/lib/i18n'
import { usePageTitle } from '@/lib/router'
import { SESSION_AUTH_KEY, useSessionStore } from '@/lib/session'

function initialLoginName(): string {
  return readStorage(LOGIN_NAME_STORAGE_KEY) ?? 'admin'
}

function safeRedirectTarget(value: string | null): string | null {
  if (
    !value ||
    !value.startsWith('/') ||
    value.startsWith('//') ||
    /[\\\r\n\t]/.test(value)
  )
    return null
  return value
}

export function LoginPage() {
  const { t } = useLocale()
  const location = useLocation()
  const navigate = useNavigate()
  const me = useSessionStore((state) => state.me)
  const bootstrapped = useSessionStore((state) => state.bootstrapped)
  const bootstrapping = useSessionStore((state) => state.bootstrapping)
  const error = useSessionStore((state) => state.error)
  const bootstrapAuth = useSessionStore((state) => state.bootstrapAuth)
  const login = useSessionStore((state) => state.login)
  const { isPending, pendingOrigin } = useAsyncAction()
  const [showPassword, setShowPassword] = useState(false)
  const [challenge, setChallenge] = useState(false)
  const busy = bootstrapping || isPending(SESSION_AUTH_KEY)
  const params = new URLSearchParams(location.search)
  const redirect = safeRedirectTarget(params.get('redirect'))
  const setupQuery = useQuery({
    ...setupStatusOptions(),
    enabled: me === null,
  })

  usePageTitle('login')

  const form = useForm({
    defaultValues: { login_name: initialLoginName(), password: '', code: '' },
    onSubmit: async ({ value }) => {
      const loginName = value.login_name.trim()
      writeStorage(LOGIN_NAME_STORAGE_KEY, loginName)
      try {
        const outcome = await login({
          login_name: loginName,
          password: value.password,
          code: challenge ? value.code.trim() : undefined,
        })
        if (outcome.executed) {
          if (!outcome.value) {
            setShowPassword(false)
            setChallenge(true)
            return
          }
          form.reset()
          const currentUser = useSessionStore.getState().me
          if (currentUser) {
            navigate(redirect ?? defaultNavPath(currentUser.is_admin), {
              replace: true,
            })
          }
        }
      } catch {
        return
      }
    },
  })

  useEffect(() => {
    if (!bootstrapped) void bootstrapAuth()
  }, [bootstrapped, bootstrapAuth])

  useEffect(() => {
    if (me) navigate(redirect ?? defaultNavPath(me.is_admin), { replace: true })
  }, [me, navigate, redirect])

  if (me) return null

  if (!bootstrapped || bootstrapping || setupQuery.isPending) {
    return (
      <main
        aria-label={t('loading')}
        className="grid min-h-screen place-items-center p-4"
        data-foundation-route-id="R-LOGIN"
        role="status"
      >
        <Skeleton className="h-8 w-40" />
      </main>
    )
  }

  if (setupQuery.isError) {
    return (
      <StatusCard
        description={t('setupStatusFailedDesc')}
        detail={formatApiError(setupQuery.error)}
        onRetry={() => void setupQuery.refetch()}
        title={t('setupStatusFailed')}
      />
    )
  }

  const setup = setupQuery.data
  if (setup && !setup.initialized) {
    if (setup.setup_available) {
      return <Navigate replace to={`/setup${location.search}`} />
    }
    return (
      <StatusCard
        description={t('setupUnavailableDesc')}
        onRetry={() => void setupQuery.refetch()}
        title={t('setupUnavailable')}
      />
    )
  }

  return (
    <main
      className="grid min-h-screen place-items-center p-4 sm:p-8"
      data-foundation-route-id="R-LOGIN"
    >
      <Card className="w-full max-w-md">
        <CardHeader>
          <CardTitle>{t('workspaceTitle')}</CardTitle>
        </CardHeader>
        <CardContent>
          <form
            className="grid gap-4"
            noValidate={!challenge}
            onSubmit={(event) => {
              event.preventDefault()
              event.stopPropagation()
              void form.handleSubmit()
            }}
          >
            {challenge ? (
              <form.Field name="code">
                {(field) => (
                  <div className="grid gap-2">
                    <Label htmlFor="login-code">{t('factorCode')}</Label>
                    <Input
                      autoFocus
                      required
                      autoComplete="one-time-code"
                      autoCapitalize="none"
                      spellCheck={false}
                      type="password"
                      id="login-code"
                      disabled={busy}
                      value={field.state.value}
                      onChange={(event) =>
                        field.handleChange(event.target.value)
                      }
                    />
                  </div>
                )}
              </form.Field>
            ) : (
              <form.Subscribe selector={(state) => state.submissionAttempts}>
                {(attempts) => (
                  <>
                    <div className="grid gap-2">
                      <Label htmlFor="login-name">{t('loginName')}</Label>
                      <form.Field
                        name="login_name"
                        validators={{
                          onChange: ({ value }) =>
                            value.trim() ? undefined : t('loginNameRequired'),
                        }}
                      >
                        {(field) => (
                          <>
                            <Input
                              className="w-full md:text-sm"
                              autoComplete="username"
                              autoFocus
                              disabled={busy}
                              id="login-name"
                              onBlur={field.handleBlur}
                              onChange={(event) =>
                                field.handleChange(event.currentTarget.value)
                              }
                              value={field.state.value}
                            />
                            <FieldError
                              attempts={attempts}
                              errors={field.state.meta.errors}
                            />
                          </>
                        )}
                      </form.Field>
                    </div>

                    <div className="grid gap-2">
                      <Label htmlFor="login-password">{t('password')}</Label>
                      <div className="flex gap-2">
                        <form.Field
                          name="password"
                          validators={{
                            onChange: ({ value }) =>
                              value ? undefined : t('passwordRequired'),
                          }}
                        >
                          {(field) => (
                            <>
                              <Input
                                autoComplete="current-password"
                                className="w-full md:text-sm min-w-0 flex-1"
                                disabled={busy}
                                id="login-password"
                                onBlur={field.handleBlur}
                                onChange={(event) =>
                                  field.handleChange(event.currentTarget.value)
                                }
                                type={showPassword ? 'text' : 'password'}
                                value={field.state.value}
                              />
                              <FieldError
                                attempts={attempts}
                                errors={field.state.meta.errors}
                              />
                            </>
                          )}
                        </form.Field>
                        <Button
                          className="shrink-0 p-0 size-9 [&_svg]:size-4"
                          aria-label={t(
                            showPassword ? 'hidePassword' : 'showPassword',
                          )}
                          disabled={busy}
                          onClick={() => setShowPassword((visible) => !visible)}
                          type="button"
                          variant="outline"
                        >
                          {showPassword ? (
                            <EyeOff aria-hidden="true" />
                          ) : (
                            <Eye aria-hidden="true" />
                          )}
                        </Button>
                      </div>
                    </div>
                  </>
                )}
              </form.Subscribe>
            )}

            {error && (
              <Alert tone="danger" density="compact">
                {error}
              </Alert>
            )}

            <Button className="text-sm w-full" disabled={busy} type="submit">
              {pendingOrigin(SESSION_AUTH_KEY) === 'login' ? (
                <span className="size-4 animate-spin rounded-full border-2 border-current border-r-transparent" />
              ) : (
                <LogIn aria-hidden="true" />
              )}
              <span>{t('login')}</span>
            </Button>
            {challenge && (
              <Button
                type="button"
                variant="outline"
                disabled={busy}
                onClick={() => {
                  form.reset({
                    login_name: form.getFieldValue('login_name'),
                    password: '',
                    code: '',
                  })
                  useSessionStore.setState({ error: '' })
                  setChallenge(false)
                }}
              >
                {t('factorBack')}
              </Button>
            )}
          </form>
        </CardContent>
        <CardFooter className="justify-center gap-2">
          <LocaleToggle />
        </CardFooter>
      </Card>
    </main>
  )
}

type StatusCardProps = {
  title: string
  description: string
  detail?: string
  onRetry: () => void
}

function StatusCard({ title, description, detail, onRetry }: StatusCardProps) {
  const { t } = useLocale()
  return (
    <main
      className="grid min-h-screen place-items-center p-4 sm:p-8"
      data-foundation-route-id="R-LOGIN"
    >
      <Card className="w-full max-w-md">
        <CardHeader>
          <CardTitle>{title}</CardTitle>
        </CardHeader>
        <CardContent className="grid gap-3">
          <p className="text-sm text-muted-foreground">{description}</p>
          {detail && (
            <Alert tone="danger" density="compact">
              {detail}
            </Alert>
          )}
          <Button
            className="text-sm"
            onClick={onRetry}
            type="button"
            variant="outline"
          >
            {t('retry')}
          </Button>
        </CardContent>
        <CardFooter className="justify-center gap-2">
          <LocaleToggle />
        </CardFooter>
      </Card>
    </main>
  )
}

type FieldErrorProps = {
  attempts: number
  errors: Array<unknown>
}

/**
 * The message of a failed field.
 *
 * The message appears with the first submission attempt and then follows the
 * field, so an untouched field does not report an error before the user
 * tried to submit.
 */
function FieldError({ attempts, errors }: FieldErrorProps) {
  if (attempts === 0 || errors.length === 0) return null
  return (
    <Alert tone="danger" density="compact">
      {String(errors[0])}
    </Alert>
  )
}
