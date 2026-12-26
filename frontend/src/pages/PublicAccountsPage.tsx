import { useEffect, useEffectEvent, useRef, useState } from 'react'
import { useSessionStore } from '@/lib/session'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Button } from '@cloudiful/ui/controls'
import { ConfirmDialog } from '@cloudiful/ui/overlay'
import { HeaderActions } from '@/components/layout/HeaderActions'
import { DataTable } from '@/components/shared/DataTable'
import {
  AccountTable,
  Earnings,
  OwnerAccess,
  accountMenuButton,
  destination,
} from '@/components/public-accounts/AccountTable'
import { Tabs, TabsList, TabsContent, TabsTrigger } from '@cloudiful/ui/tabs'
import { useSearchParams } from 'react-router'
import { PlatformAccounts } from '@/components/endpoints/PlatformAccounts'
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
  | 'edit'
  | 'poolLogin'
  | 'poolPause'
  | 'poolResume'
  | 'poolRemove'
  | 'poolBlock'
  | 'poolAllow'
type Selection =
  | { action: 'poolAdd' }
  | { action: 'poolOpen' | 'poolClose'; endpoint: PublicAccountEndpoint }
  | { action: AccountAction; account: PublicAccount }

class PoolAccessDenied extends Error {}

function staleRevision(cause: unknown) {
  return (
    (cause as ErrorEnvelope | undefined)?.error?.code ===
    'stale_sharing_revision'
  )
}

const poolFetch: typeof fetch = async (...args) => {
  const response = await fetch(...args)
  if (response.status === 401 || response.status === 403)
    throw new PoolAccessDenied()
  return response
}

export function PublicAccountsPage({ admin }: { admin: boolean }) {
  const isAdmin = useSessionStore((state) => state.me?.is_admin === true)
  if (admin) return isAdmin ? <PoolAccounts admin /> : null
  return isAdmin ? <AccountTabs /> : <PoolAccounts admin={false} />
}

function AccountTabs() {
  const { t } = useLocale()
  const [params, setParams] = useSearchParams()
  const [personalDialog, setPersonalDialog] = useState(false)
  const [platformDialog, setPlatformDialog] = useState(false)
  const tab =
    platformDialog || (!personalDialog && params.get('tab') === 'platform')
      ? 'platform'
      : 'mine'
  return (
    <Tabs
      className="grid min-w-0 gap-4 text-sm"
      value={tab}
      activationMode="manual"
      onValueChange={(value) => {
        const next = new URLSearchParams(params)
        if (value === 'platform') next.set('tab', value)
        else next.delete('tab')
        setParams(next)
      }}
    >
      <TabsList aria-label={t('upstreamAccounts')}>
        <TabsTrigger value="mine">{t('myAccounts')}</TabsTrigger>
        <TabsTrigger value="platform">{t('platformAccounts')}</TabsTrigger>
      </TabsList>
      <TabsContent className="min-w-0" value="mine">
        <PoolAccounts admin={false} onDialogOpenChange={setPersonalDialog} />
      </TabsContent>
      <TabsContent className="min-w-0" value="platform">
        <PlatformAccounts onDialogOpenChange={setPlatformDialog} />
      </TabsContent>
    </Tabs>
  )
}

function PoolAccounts({
  admin,
  onDialogOpenChange,
}: {
  admin: boolean
  onDialogOpenChange?: (open: boolean) => void
}) {
  const { t } = useLocale()
  const { notifyError, notifySuccess } = useNotifier()
  const client = useQueryClient()
  const pool = useQuery(
    admin
      ? adminPublicAccountsOptions({ fetch: poolFetch })
      : myPublicAccountsOptions({ fetch: poolFetch }),
  )
  const revoked = pool.isRefetchError && pool.error instanceof PoolAccessDenied
  useEffect(() => {
    if (revoked) void useSessionStore.getState().bootstrapAuth(true)
  }, [revoked])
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
  const [selection, updateSelection] = useState<Selection | null>(null)
  function setSelection(next: Selection | null) {
    updateSelection(next)
    onDialogOpenChange?.(next !== null)
  }
  const [error, setError] = useState('')
  const opener = useRef<HTMLElement | null>(null)
  const fallback = useRef<HTMLButtonElement>(null)
  const accounts = pool.data?.accounts ?? []
  const includesDeleted =
    !admin &&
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
    if (!pending && !revoked && !resolving.current) checkAccess()
  })
  useEffect(() => {
    checkRefresh()
  }, [pool.data, selection])
  if (revoked) return null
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
        {t(e.open ? 'poolClose' : 'poolOpen')}
      </Button>
    )
  }
  function status(e: PublicAccountEndpoint) {
    return [
      t(e.open ? 'poolAccepting' : 'poolNotAccepting'),
      !e.enabled && t('poolDisabled'),
    ]
      .filter(Boolean)
      .join(' · ')
  }
  return (
    <section className="grid min-w-0 max-w-full gap-4 text-sm">
      <HeaderActions>
        <Button
          ref={fallback}
          variant="secondary"
          loading={pool.isFetching}
          onClick={() => pool.refetch()}
        >
          {t('refresh')}
        </Button>
        {!admin && (
          <Button
            disabled={!open.length || guard.isPending('public-account:create')}
            onClick={(event) =>
              show({ action: 'poolAdd' }, event.currentTarget)
            }
          >
            {t('poolAdd')}
          </Button>
        )}
      </HeaderActions>
      {pool.isError && (
        <div role="alert">
          {t('poolFailed')}{' '}
          <Button disabled={pool.isFetching} onClick={() => pool.refetch()}>
            {t('retry')}
          </Button>
        </div>
      )}
      {!admin &&
        pool.data?.earnings &&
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
      {!admin && !!accounts.length && !open.length && <p>{t('poolEmpty')}</p>}
      {(!pool.isError || pool.data) && (
        <>
          {admin && (
            <>
              <DataTable<PublicAccountEndpoint>
                label={t('accountPools')}
                data={endpoints}
                loading={pool.isPending}
                busy={pool.isFetching}
                getRowId={(e) => e.endpoint_id}
                columns={[
                  {
                    id: 'pool',
                    header: t('poolDestination'),
                    cell: ({ row }) => destination(row.original, t),
                  },
                  {
                    id: 'state',
                    header: t('poolAcceptance'),
                    cell: ({ row }) => status(row.original),
                  },
                  {
                    id: 'toggle',
                    header: '',
                    cell: ({ row }) => toggle(row.original),
                  },
                ]}
                renderCard={(e) => (
                  <div className="grid justify-items-start gap-2 rounded-md border p-3 wrap-anywhere">
                    <strong>{destination(e, t)}</strong>
                    {status(e)}
                    {toggle(e)}
                  </div>
                )}
              />
              <h2 className="font-semibold">{t('poolContributions')}</h2>
            </>
          )}
          <AccountTable
            admin={admin}
            accounts={accounts}
            emptyLabel={t(
              admin
                ? 'poolNoContributions'
                : open.length
                  ? 'poolNoAccounts'
                  : 'poolEmpty',
            )}
            loading={pool.isPending}
            busy={pool.isFetching}
            onAction={(action, account, trigger) =>
              show({ action, account }, trigger)
            }
          />
        </>
      )}
      {action === 'poolLogin' && account ? (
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
