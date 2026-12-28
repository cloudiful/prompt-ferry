import { useState } from 'react'
import { useForm } from '@tanstack/react-form'
import { Button, Input, Label, Select, Textarea } from '@cloudiful/ui/controls'
import { Dialog, type DialogProps } from '@cloudiful/ui/overlay'
import { useLocale } from '@/lib/i18n'
import type {
  EndpointPlan,
  EndpointProvider,
  PublicAccount,
  PublicAccountEndpoint,
} from '@/generated/admin-api'
import { destination, scopeLabels } from './AccountTable'

type Scope = PublicAccount['sharing_scope']

export type NodeAccountTarget = {
  name: string
  provider: EndpointProvider
  provider_region?: PublicAccountEndpoint['provider_region']
  plan: EndpointPlan
  canAddSubscription: boolean
}

export function sameMembers(account: PublicAccount, names: string[]) {
  const members = new Set(names)
  return (
    members.size === account.member_usernames.length &&
    account.member_usernames.every((name) => members.has(name))
  )
}

export function sharingChanges(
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
  initialPool?: PublicAccountEndpoint
  node?: NodeAccountTarget
  available: boolean
  error: string
  stale?: boolean
  submit: (
    label: string,
    key: string | undefined,
    sharing: ReturnType<typeof sharingChanges>,
    endpoint?: PublicAccountEndpoint,
    mode?: 'api_key' | 'subscription',
  ) => Promise<void>
}
export function AccountEditor({
  account,
  initialPool,
  node,
  available,
  error,
  stale = false,
  submit,
  ...dialog
}: Props) {
  const { t } = useLocale()
  const [nodeType, setNodeType] = useState<'api_key' | 'subscription'>(
    'api_key',
  )
  const legacy = account?.source === 'legacy'
  const nodeAdd = !!node && !account && !initialPool
  const plan =
    account?.plan ??
    initialPool?.plan ??
    (nodeType === 'subscription' ? 'chatgpt_subscription' : 'platform_api_key')
  const target =
    account ?? initialPool ?? (node ? { ...node, plan } : undefined)
  const disabled = dialog.pending || stale
  const showFields = !nodeAdd || nodeType === 'api_key'
  const showScope = !legacy && !nodeAdd
  const form = useForm({
    defaultValues: {
      scope: account?.sharing_scope ?? 'private',
      members: account?.member_usernames ?? [],
      username: '',
      label: account?.label ?? '',
      key: '',
    },
    onSubmit: async ({ value }) => {
      if (nodeAdd && nodeType === 'subscription') {
        await submit('', undefined, undefined, undefined, 'subscription')
        return
      }
      const selected = available ? initialPool : undefined
      const apiKey =
        plan === 'platform_api_key' ? value.key.trim() || undefined : undefined
      if (
        !value.label.trim() ||
        (!account && nodeAdd && plan === 'platform_api_key' && !apiKey) ||
        (!account && !nodeAdd && !selected) ||
        (!account && selected?.plan === 'platform_api_key' && !apiKey) ||
        (showScope &&
          incompleteMembers(value.scope, value.members, value.username))
      )
        return
      const sharing = showScope
        ? sharingChanges(account, value.scope, value.members)
        : undefined
      await submit(
        value.label.trim(),
        apiKey,
        sharing,
        selected,
        nodeAdd ? 'api_key' : undefined,
      )
    },
  })
  const submitKey =
    nodeAdd && nodeType === 'subscription'
      ? 'poolLogin'
      : account
        ? 'save'
        : 'poolAdd'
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
              showScope
                ? incompleteMembers(
                    values.scope,
                    values.members,
                    values.username,
                  )
                : false
            }
          >
            {(incomplete) => (
              <Button
                type="submit"
                form="public-account"
                disabled={incomplete || stale || (!account && !available)}
                loading={dialog.pending}
              >
                {t(submitKey)}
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
        {target && (
          <strong className="break-all">{destination(target, t)}</strong>
        )}
        {nodeAdd && node?.canAddSubscription && (
          <fieldset className="grid gap-1" disabled={disabled}>
            <legend className="text-xs font-medium">{t('type')}</legend>
            <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
              {(['api_key', 'subscription'] as const).map((option) => (
                <label
                  key={option}
                  className="inline-flex min-h-8 items-center gap-2"
                >
                  <input
                    checked={nodeType === option}
                    name="node-account-type"
                    type="radio"
                    onChange={() => setNodeType(option)}
                  />
                  <span>
                    {t(option === 'api_key' ? 'poolApiPlan' : 'poolChatPlan')}
                  </span>
                </label>
              ))}
            </div>
          </fieldset>
        )}
        {!account && !nodeAdd && !available && (
          <p role="alert">{t('poolUnavailable')}</p>
        )}
        {showFields && (
          <>
            <form.Field name="label">
              {(field) => (
                <Label className="grid gap-1">
                  {t('poolLabel')}
                  <Input
                    required
                    autoComplete="off"
                    maxLength={100}
                    pattern=".*\S.*"
                    disabled={disabled}
                    value={field.state.value}
                    onChange={(event) => field.handleChange(event.target.value)}
                  />
                </Label>
              )}
            </form.Field>
            {plan === 'platform_api_key' && (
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
                      disabled={disabled}
                      value={field.state.value}
                      onChange={(event) =>
                        field.handleChange(event.target.value)
                      }
                    />
                  </Label>
                )}
              </form.Field>
            )}
          </>
        )}
        {showScope && (
          <form.Field name="scope">
            {(field) => (
              <Label className="grid min-w-0 gap-1">
                {t('poolScope')}
                <Select
                  disabled={disabled}
                  value={field.state.value}
                  onChange={(event) => {
                    field.handleChange(event.target.value as Scope)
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
        )}
        {showScope && (
          <form.Subscribe selector={({ values }) => values}>
            {({ scope, members, username }) => {
              if (scope !== 'members') return null
              const invalid = invalidName(username)
              const duplicate = members.includes(username)
              const errorKey = invalid
                ? 'poolInvalidName'
                : duplicate
                  ? 'poolDuplicate'
                  : null
              const message = username
                ? (errorKey ?? 'poolDraftMember')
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
                      disabled={disabled}
                      aria-describedby={
                        message ? 'pool-member-message' : undefined
                      }
                      aria-invalid={!!username && (invalid || duplicate)}
                      value={username}
                      onChange={({ target }) => {
                        form.setFieldValue('username', target.value)
                      }}
                    />
                    <Button
                      variant="secondary"
                      disabled={disabled || invalid || duplicate}
                      onClick={() => {
                        form.setFieldValue('members', [...members, username])
                        form.setFieldValue('username', '')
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
                        disabled={disabled}
                        onClick={() => {
                          form.setFieldValue(
                            'members',
                            members.filter((member) => member !== name),
                          )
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
        )}
        {error && <p role="alert">{error}</p>}
      </form>
    </Dialog>
  )
}
