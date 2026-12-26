import { useEffect, useEffectEvent, useRef, useState } from 'react'
import { useSessionStore } from '@/lib/session'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Button } from '@cloudiful/ui/controls'
import { ConfirmDialog, Dialog } from '@cloudiful/ui/overlay'
import { HeaderActions } from '@/components/layout/HeaderActions'
import { Alert, LoadingState } from '@cloudiful/ui/feedback'
import { AccountPools } from '@/components/public-accounts/AccountPools'
import {
  Earnings,
  OwnerAccess,
  accountMenuButton,
} from '@/components/public-accounts/AccountTable'
import { EndpointAccess } from '@/components/endpoints/EndpointAccess'
import { usePlatformAccounts } from '@/components/endpoints/PlatformAccounts'
import {
  AccountEditor,
  sameMembers,
} from '@/components/public-accounts/AccountEditor'
import { AccountLogin } from '@/components/public-accounts/AccountLogin'
import type {
  ErrorEnvelope,
  PublicAccount,
  PublicAccountEndpoint,
} from '@/generated/admin-api'
import {
  adminPublicAccountsOptions,
  myPublicAccountsOptions,
  createPublicAccountMutation,
  updatePublicAccountMutation,
  deletePublicAccountMutation,
  moderatePublicAccountMutation,
  setEndpointContributionsMutation,
} from '@/generated/admin-api/@tanstack/react-query.gen'
import { useLocale } from '@/lib/i18n'
import { useNotifier } from '@/lib/notifier'
import { useAsyncAction } from '@/lib/use-async-action'
import { formatApiError } from '@/api'

export type AccountAction =
  | 'poolDetails'
  | 'edit'
  | 'poolLogin'
  | 'poolPause'
  | 'poolResume'
  | 'poolRemove'
  | 'poolBlock'
  | 'poolAllow'
type Selection =
  | { action: 'poolAdd'; initialPool?: string }
  | { action: 'poolOpen' | 'poolClose'; endpoint: PublicAccountEndpoint }
  | { action: AccountAction; account: PublicAccount }

function staleRevision(cause: unknown) {
  return (
    (cause as ErrorEnvelope | undefined)?.error?.code ===
    'stale_sharing_revision'
  )
}

export function PublicAccountsPage() {
  const me = useSessionStore((state) => state.me)
  return (
    me && (
      <EndpointAccess pools>
        <PoolAccounts admin={me.is_admin} userId={me.user_id} />
      </EndpointAccess>
    )
  )
}

function PoolAccounts({ admin, userId }: { admin: boolean; userId: number }) {
  const { t } = useLocale()
  const { notifyError, notifySuccess } = useNotifier()
  const client = useQueryClient()
  const pool = useQuery(myPublicAccountsOptions())
  const moderation = useQuery({
    ...adminPublicAccountsOptions(),
    enabled: admin,
  })
  const [selection, setSelection] = useState<Selection | null>(null)
  const platform = usePlatformAccounts(admin, !!selection)
  const queries = admin ? [pool, moderation, platform.query] : [pool]
  const busy = queries.some((query) => query.isFetching)
  const loading = queries.some((query) => query.isPending)
  const failed = queries.some((query) => query.isError)
  const create = useMutation({ ...createPublicAccountMutation(), gcTime: 0 })
  const update = useMutation({
    ...updatePublicAccountMutation(),
    gcTime: 0,
    onError: refreshConflict,
  })
  const remove = useMutation(deletePublicAccountMutation())
  const moderate = useMutation(moderatePublicAccountMutation())
  const accept = useMutation(setEndpointContributionsMutation())
  const guard = useAsyncAction()
  const [error, setError] = useState('')
  const opener = useRef<HTMLElement | null>(null)
  const fallback = useRef<HTMLButtonElement>(null)
  const accounts = pool.data?.accounts ?? []
  const includesDeleted =
    pool.data?.earnings &&
    accounts.every((account) => account.earnings) &&
    pool.data.earnings.count >
      accounts.reduce((sum, account) => sum + (account.earnings?.count ?? 0), 0)
  const endpoints = pool.data?.endpoints ?? []
  const open = endpoints.filter((e) => e.open && e.enabled)
  const action = selection?.action
  const account =
    selection && 'account' in selection ? selection.account : undefined
  const endpoint =
    selection && 'endpoint' in selection ? selection.endpoint : undefined
  const key = account
    ? `public-account:${account.account_id}`
    : endpoint
      ? `contributions:${endpoint.endpoint_id}`
      : 'public-account:create'
  const pending = guard.isPending(key)
  async function refreshConflict(cause: unknown) {
    if (staleRevision(cause)) await refresh()
  }
  function checkAccess(cause?: unknown) {
    if (!staleRevision(cause)) {
      if (
        !account ||
        (action !== 'edit' && action !== 'poolResume' && action !== 'poolLogin')
      )
        return true
      const latest = client
        .getQueryData(myPublicAccountsOptions().queryKey)
        ?.accounts.find((item) => item.account_id === account.account_id)
      if (
        latest &&
        latest.sharing_revision === account.sharing_revision &&
        latest.sharing_scope === account.sharing_scope &&
        (latest.sharing_scope !== 'members' ||
          sameMembers(account, latest.member_usernames))
      )
        return true
    }
    setSelection(null)
    notifyError(t('poolAccessChanged'))
    return false
  }
  const resolving = useRef<Selection | null>(null)
  const checkRefresh = useEffectEvent(() => {
    if (resolving.current !== selection) resolving.current = null
    if (!pending && !resolving.current) checkAccess()
  })
  useEffect(() => {
    checkRefresh()
  }, [pool.data, selection])
  function show(next: Selection, trigger: HTMLElement | null) {
    opener.current = trigger
    setError('')
    setSelection(next)
  }
  const dialog = {
    open: true,
    pending,
    onOpenChange: (value: boolean) => {
      if (!value && !pending) setSelection(null)
    },
    onCloseAutoFocus: (event: Event) => {
      event.preventDefault()
      const target = opener.current
      if (target?.isConnected) target.focus()
      else if (account)
        (accountMenuButton(account) ?? fallback.current)?.focus()
      else fallback.current?.focus()
    },
  }
  async function refresh() {
    resolving.current = selection
    await Promise.all(
      [myPublicAccountsOptions(), adminPublicAccountsOptions()].map(
        ({ queryKey }) => client.invalidateQueries({ queryKey }),
      ),
    )
  }
  async function save(
    write: () => Promise<PublicAccount | PublicAccountEndpoint | void>,
    login = false,
  ) {
    if (!action || !checkAccess()) return
    try {
      const outcome = await guard.run(
        key,
        async () => {
          setError('')
          const value = await write()
          await refresh()
          return value
        },
        action,
      )
      if (!outcome.executed) return
      if (
        login &&
        outcome.value &&
        typeof outcome.value === 'object' &&
        'account_id' in outcome.value
      ) {
        setSelection({
          action: 'poolLogin',
          account: outcome.value,
        })
        notifySuccess(t('poolPending'))
      } else {
        setSelection(null)
        notifySuccess(t('saved'))
      }
    } catch (cause) {
      if (checkAccess(cause)) {
        const failure = (cause as ErrorEnvelope | undefined)?.error
        setError(
          failure?.code === 'bad_request' &&
            failure.message === 'invalid account members'
            ? t('poolInvalidMembers')
            : formatApiError(cause),
        )
      }
    } finally {
      create.reset()
      update.reset()
    }
  }
  function confirm() {
    if (endpoint)
      return save(() =>
        accept.mutateAsync({
          path: { endpoint_id: endpoint.endpoint_id },
          body: { open: action === 'poolOpen' },
        }),
      )
    if (!account) return
    const path = { account_id: account.account_id }
    if (action === 'poolRemove') return save(() => remove.mutateAsync({ path }))
    if (action === 'poolBlock' || action === 'poolAllow')
      return save(() =>
        moderate.mutateAsync({
          path,
          body: { admin_disabled: action === 'poolBlock' },
        }),
      )
    return save(() =>
      update.mutateAsync({
        path,
        body: {
          enabled: action === 'poolResume',
          expected_sharing_revision: account.sharing_revision,
        },
      }),
    )
  }
  function toggle(e: PublicAccountEndpoint) {
    return (
      <Button
        variant="secondary"
        aria-label={`${t(e.open ? 'poolClose' : 'poolOpen')} · ${e.name}`}
        disabled={
          guard.isPending(`contributions:${e.endpoint_id}`) ||
          (!e.enabled && !e.open)
        }
        onClick={(event) =>
          show(
            { action: e.open ? 'poolClose' : 'poolOpen', endpoint: e },
            event.currentTarget,
          )
        }
      >
        {t(e.open ? 'poolCloseShort' : 'poolOpenShort')}
      </Button>
    )
  }
  function add(initialPool?: string) {
    return (
      <Button
        disabled={!open.length || guard.isPending('public-account:create')}
        onClick={(event) =>
          show({ action: 'poolAdd', initialPool }, event.currentTarget)
        }
      >
        {t('poolAdd')}
      </Button>
    )
  }
  return (
    <section className="grid min-w-0 max-w-full gap-4 text-sm">
      <HeaderActions>
        <Button
          ref={fallback}
          variant="secondary"
          loading={busy}
          onClick={() => Promise.all(queries.map((query) => query.refetch()))}
        >
          {t('refresh')}
        </Button>
        {add()}
      </HeaderActions>
      {failed && (
        <Alert tone="danger">
          {pool.isError && t('poolFailed')}{' '}
          {admin && moderation.isError && t('poolAdminFailed')}{' '}
          {admin &&
            platform.query.isError &&
            `${t('platformAccounts')}: ${formatApiError(platform.query.error)}`}{' '}
          <Button
            disabled={busy}
            onClick={() =>
              Promise.all(
                queries
                  .filter((query) => query.isError)
                  .map((query) => query.refetch()),
              )
            }
          >
            {t('retry')}
          </Button>
        </Alert>
      )}
      {platform.dialog}
      {pool.data?.earnings &&
        (accounts.length > 0 || pool.data.earnings.count > 0) && (
          <div className="grid gap-2">
            <div className="flex flex-wrap items-baseline gap-x-3">
              <h2 className="font-semibold">{t('contributionIncome')}</h2>
              <span className="text-xs text-muted-foreground">
                {t('bwZone')}
                {includesDeleted && ` · ${t('poolIncludesDeleted')}`}
              </span>
            </div>
            <Earnings data={pool.data.earnings} />
          </div>
        )}
      {loading && <LoadingState>{t('loading')}</LoadingState>}
      {pool.isSuccess &&
        !open.length &&
        (accounts.length > 0 || (admin && !!platform.query.data?.length)) && (
          <p>{t('poolEmpty')}</p>
        )}
      <AccountPools
        admin={admin}
        userId={userId}
        personal={pool.data}
        moderation={admin ? moderation.data : undefined}
        nodes={admin ? platform.query.data : undefined}
        busy={busy}
        incomplete={loading || failed}
        platformLink={platform.platformLink}
        manage={platform.manage}
        toggle={toggle}
        add={add}
        onAction={(action, account, trigger) =>
          show({ action, account }, trigger)
        }
      />
      {action === 'poolDetails' && account ? (
        <Dialog
          {...dialog}
          className="wrap-anywhere"
          title={`${t('poolDetails')} · ${account.label}`}
          closeLabel={t('close')}
          description={`${t('poolAccountId')}: ${account.account_id}`}
        >
          {account.earnings && (
            <div className="grid gap-2">
              <h2 className="font-semibold">{t('contributionIncome')}</h2>
              <Earnings data={account.earnings} />
            </div>
          )}
        </Dialog>
      ) : action === 'poolLogin' && account ? (
        <AccountLogin
          {...dialog}
          account={account}
          refresh={refresh}
          checkAccess={checkAccess}
          onError={refreshConflict}
          onComplete={() => {
            setSelection(null)
            notifySuccess(t('saved'))
          }}
        />
      ) : action === 'poolAdd' || action === 'edit' ? (
        <AccountEditor
          {...dialog}
          account={account}
          initialPool={
            selection?.action === 'poolAdd' ? selection.initialPool : undefined
          }
          endpoints={open}
          error={error}
          submit={async (label, api_key, sharing, selected) => {
            if (account)
              await save(() =>
                update.mutateAsync({
                  path: { account_id: account.account_id },
                  body: {
                    label,
                    api_key,
                    expected_sharing_revision: account.sharing_revision,
                    ...sharing,
                  },
                }),
              )
            else if (selected && sharing)
              await save(
                () =>
                  create.mutateAsync({
                    body: {
                      endpoint_id: selected.endpoint_id,
                      label,
                      api_key,
                      ...sharing,
                    },
                  }),
                selected.plan === 'chatgpt_subscription',
              )
          }}
        />
      ) : (
        action && (
          <ConfirmDialog
            {...dialog}
            className="wrap-anywhere"
            title={`${t(action)} · ${endpoint?.name ?? account?.label}`}
            cancelLabel={t('cancel')}
            confirmLabel={t(action)}
            destructive={action === 'poolRemove' || action === 'poolBlock'}
            onConfirm={confirm}
          >
            {account && (
              <p className="break-all">
                {admin && `${account.owner_username} · `}
                {account.endpoint_name}
              </p>
            )}
            {action === 'poolResume' && account && (
              <OwnerAccess account={account} />
            )}
            {action === 'poolRemove' && <p>{t('poolDeleteWarning')}</p>}
            {error && <p role="alert">{error}</p>}
          </ConfirmDialog>
        )
      )}
    </section>
  )
}
