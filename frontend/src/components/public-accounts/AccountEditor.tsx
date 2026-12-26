import { useEffect, useState } from 'react'
import { useForm } from '@tanstack/react-form'
import {
  Button,
  Checkbox,
  Input,
  Label,
  Select,
  Textarea,
} from '@cloudiful/ui/controls'
import { Dialog, type DialogProps } from '@cloudiful/ui/overlay'
import { useLocale } from '@/lib/i18n'
import type {
  PublicAccount,
  PublicAccountEndpoint,
} from '@/generated/admin-api'
import { destination, scopeLabels } from './AccountTable'

type Scope = PublicAccount['sharing_scope']

export function SharingWarning({
  scope,
  plan,
  admin = false,
}: {
  scope?: Scope
  plan: PublicAccount['plan'] | undefined
  admin?: boolean
}) {
  const { t } = useLocale()
  return (
    <div className="grid gap-2 rounded-md bg-muted p-3 text-sm">
      {scope === 'private' ? (
        <p>{t('poolPrivateCost')}</p>
      ) : (
        <>
          <strong>
            {t('poolWarning')}
            {plan === 'chatgpt_subscription' && ` ${t('poolChatWarning')}`}
          </strong>
          <p>{t(admin ? 'poolCost' : 'poolSharedCost')}</p>
        </>
      )}
    </div>
  )
}

export function sameMembers(account: PublicAccount, names: string[]) {
  const members = new Set(names)
  return (
    members.size === account.member_usernames.length &&
    account.member_usernames.every((name) => members.has(name))
  )
}

function sharingChanges(
  account: PublicAccount | undefined,
  scope: Scope,
  names: string[],
) {
  const members = scope === 'members' ? names : []
  if (
    account &&
    account.sharing_scope === scope &&
    sameMembers(account, members)
  )
    return
  return { sharing_scope: scope, member_usernames: members }
}

function invalidName(name: string) {
  return !name || name.trim() !== name || /[\r\n\u0085\u2028\u2029]/u.test(name)
}

function incompleteMembers(scope: Scope, names: string[], draft: string) {
  return (
    scope === 'members' && (!names.length || names.some(invalidName) || !!draft)
  )
}

type Props = Omit<DialogProps, 'title'> & {
  account?: PublicAccount
  endpoints: PublicAccountEndpoint[]
  error: string
  submit: (
    label: string,
    key: string | undefined,
    sharing: ReturnType<typeof sharingChanges>,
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
  function needsConsent(scope: Scope, members: string[], key: string) {
    return (
      !account ||
      !!key.trim() ||
      (scope !== 'private' && !!sharingChanges(account, scope, members))
    )
  }
  const form = useForm({
    defaultValues: {
      scope: account?.sharing_scope ?? 'private',
      members: account?.member_usernames ?? [],
      username: '',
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
        incompleteMembers(value.scope, value.members, value.username) ||
        (needsConsent(value.scope, value.members, value.key) && !value.agree)
      )
        return
      await submit(
        value.label.trim(),
        apiKey,
        sharingChanges(account, value.scope, value.members),
        selected,
      )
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
          <form.Subscribe
            selector={({ values }) =>
              incompleteMembers(values.scope, values.members, values.username)
            }
          >
            {(incomplete) => (
              <Button
                type="submit"
                form="public-account"
                disabled={incomplete}
                loading={dialog.pending}
              >
                {t(account ? 'save' : 'poolAdd')}
              </Button>
            )}
          </form.Subscribe>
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
        <form.Field name="scope">
          {(field) => (
            <Label className="grid min-w-0 gap-1">
              {t('poolScope')}
              <Select
                disabled={dialog.pending}
                value={field.state.value}
                onChange={(event) => {
                  field.handleChange(event.target.value as Scope)
                  form.setFieldValue('agree', false)
                }}
              >
                {Object.entries(scopeLabels).map(([scope, label]) => (
                  <option key={scope} value={scope}>
                    {t(label)}
                  </option>
                ))}
              </Select>
            </Label>
          )}
        </form.Field>
        <form.Subscribe selector={({ values }) => values}>
          {({ scope, members, username }) => {
            if (scope !== 'members') return null
            const invalid = invalidName(username)
            const duplicate = members.includes(username)
            const error = invalid
              ? 'poolInvalidName'
              : duplicate
                ? 'poolDuplicate'
                : null
            const message = username
              ? (error ?? 'poolDraftMember')
              : members.length
                ? null
                : 'poolNoMembers'
            return (
              <div className="grid min-w-0 gap-2">
                <Label htmlFor="pool-username">{t('poolUsernames')}</Label>
                <div className="flex items-start gap-2">
                  <Textarea
                    id="pool-username"
                    className="min-w-0 flex-1"
                    rows={1}
                    autoComplete="off"
                    autoCapitalize="none"
                    spellCheck={false}
                    disabled={dialog.pending}
                    aria-describedby={
                      message ? 'pool-member-message' : undefined
                    }
                    aria-invalid={!!username && (invalid || duplicate)}
                    value={username}
                    onChange={({ target }) => {
                      form.setFieldValue('username', target.value)
                      form.setFieldValue('agree', false)
                    }}
                  />
                  <Button
                    variant="secondary"
                    disabled={dialog.pending || invalid || duplicate}
                    onClick={() => {
                      form.setFieldValue('members', [...members, username])
                      form.setFieldValue('username', '')
                      form.setFieldValue('agree', false)
                    }}
                  >
                    {t('poolAddMember')}
                  </Button>
                </div>
                {message && (
                  <p id="pool-member-message" role="status">
                    {t(message)}
                  </p>
                )}
                {members.map((name) => (
                  <div
                    key={name}
                    className="flex items-center justify-between gap-2"
                  >
                    <bdi className="whitespace-pre-wrap wrap-anywhere">
                      {name}
                    </bdi>
                    <Button
                      variant="ghost"
                      className="shrink-0"
                      aria-label={`${t('poolRemoveMember')} ${name}`}
                      disabled={dialog.pending}
                      onClick={() => {
                        form.setFieldValue(
                          'members',
                          members.filter((member) => member !== name),
                        )
                        form.setFieldValue('agree', false)
                      }}
                    >
                      {t('poolRemoveMember')}
                    </Button>
                  </div>
                ))}
              </div>
            )
          }}
        </form.Subscribe>
        <form.Subscribe selector={({ values }) => values}>
          {({ scope, endpoint }) => (
            <SharingWarning
              scope={scope}
              plan={
                account?.plan ??
                endpoints.find((e) => e.endpoint_id === endpoint)?.plan
              }
            />
          )}
        </form.Subscribe>
        <form.Subscribe
          selector={({ values }) =>
            !incompleteMembers(values.scope, values.members, values.username) &&
            needsConsent(values.scope, values.members, values.key)
          }
        >
          {(required) =>
            required && (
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
            )
          }
        </form.Subscribe>
        {error && <p role="alert">{error}</p>}
      </form>
    </Dialog>
  )
}
