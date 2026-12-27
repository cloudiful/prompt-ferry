import { useEffect, useEffectEvent, useRef, useState } from 'react'
import { useSessionStore } from '@/lib/session'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Button } from '@cloudiful/ui/controls'
import { ConfirmDialog, Dialog } from '@cloudiful/ui/overlay'
import { EndpointsTable } from '@/components/endpoints/EndpointsTable'
import { Alert, LoadingState } from '@cloudiful/ui/feedback'
import { AccountPools } from '@/components/public-accounts/AccountPools'
import {
  Earnings,
  OwnerAccess,
  accountMenuButton,
} from '@/components/public-accounts/AccountTable'
import { endpointActionKey } from '@/models/endpoints'
import type { UseQueryResult } from '@tanstack/react-query'
import { usePlatformAccounts } from '@/components/endpoints/PlatformAccounts'
import {
  AccountEditor,
  sameMembers,
} from '@/components/public-accounts/AccountEditor'
import { AccountLogin } from '@/components/public-accounts/AccountLogin'
import type {
  EndpointPageResponse,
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
  | { action: 'poolAdd'; initialPool: PublicAccountEndpoint }
  | { action: 'poolOpen' | 'poolClose'; endpoint: PublicAccountEndpoint }
  | { action: AccountAction; account: PublicAccount }

function staleRevision(cause: unknown) {
  return (
    (cause as ErrorEnvelope | undefined)?.error?.code ===
    'stale_sharing_revision'
  )
}

type Props = Omit<React.ComponentProps<typeof EndpointsTable>, 'renderName'> & {
  adminPage?: UseQueryResult<EndpointPageResponse, unknown>
  active: string | null
  openNode: (id: string, other?: boolean) => void
  backToNodes: () => void
  restoreList: () => void
  directoryError: boolean
  refreshAccounts: () => Promise<unknown>
}

export function PoolAccounts({
  adminPage,
  active,
  openNode,
  backToNodes,
  restoreList,
  directoryError,
  refreshAccounts,
  ...table
}: Props) {
  const userId = useSessionStore((state) => state.me?.user_id)
  const admin = !!adminPage
  const [incomeOpen, setIncomeOpen] = useState(false)
  const { t } = useLocale()
  const { notifyError, notifySuccess } = useNotifier()
  const client = useQueryClient()
  const pool = useQuery(myPublicAccountsOptions())
  const moderation = useQuery({
    ...adminPublicAccountsOptions(),
    enabled: admin && !!active,
  })
  const [selection, setSelection] = useState<Selection | null>(null)
  const platform = usePlatformAccounts(adminPage, !!selection, active)
  const queries = admin && active ? [pool, moderation] : [pool]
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
  const item = table.items.find((row) => row.endpoint_id === active)
  const destination = pool.data?.endpoints.find(
    (e) =>
      e.endpoint_id === active &&
      e.open &&
      e.enabled &&
      (!item ||
        (item.enabled &&
          item.scope !== 'owned' &&
          item.scope !== 'user' &&
          !item.owner_label)) &&
      (!admin ||
        moderation.data?.endpoints.some(
          (row) => row.endpoint_id === active && row.open && row.enabled,
        )),
  )
  const action = selection?.action
  const account =
    selection && 'account' in selection ? selection.account : undefined
  const endpoint =
    selection && 'endpoint' in selection ? selection.endpoint : undefined
  const key = account
    ? `public-account:${account.account_id}`
    : endpoint
      ? endpointActionKey(endpoint.endpoint_id)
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
    await refreshAccounts()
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
          directoryError ||
          moderation.isError ||
          busy ||
          guard.isPending(endpointActionKey(e.endpoint_id)) ||
          (!e.open && (!e.enabled || item?.enabled === false))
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
  function add(initialPool: PublicAccountEndpoint) {
    return (
      <Button
        disabled={
          directoryError ||
          failed ||
          busy ||
          table.loading ||
          guard.isPending(endpointActionKey(initialPool.endpoint_id)) ||
          guard.isPending('public-account:create')
        }
        onClick={(event) =>
          show({ action: 'poolAdd', initialPool }, event.currentTarget)
        }
      >
        {t('poolAdd')}
      </Button>
    )
  }
  if (userId === undefined) return null
  return (
    <section className="grid min-w-0 max-w-full gap-4 text-sm">
      {failed && (
        <Alert tone="danger">
          {pool.isError && t('poolFailed')}{' '}
          {admin && moderation.isError && t('poolAdminFailed')}{' '}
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
      {incomeOpen && pool.data?.earnings && (
        <Dialog
          open
          onOpenChange={setIncomeOpen}
          title={t('allNodeIncome')}
          closeLabel={t('close')}
          description={`${t('bwZone')}${includesDeleted ? ` · ${t('poolIncludesDeleted')}` : ''}`}
        >
          <Earnings data={pool.data.earnings} />
        </Dialog>
      )}
      {loading && !table.loading && <LoadingState>{t('loading')}</LoadingState>}
      <AccountPools
        active={active}
        openNode={openNode}
        backToNodes={backToNodes}
        restoreList={restoreList}
        income={
          pool.data?.earnings &&
          (accounts.length > 0 || pool.data.earnings.count > 0) && (
            <Button variant="outline" onClick={() => setIncomeOpen(true)}>
              {t('contributionIncome')}
            </Button>
          )
        }
        fallback={fallback}
        table={table}
        userId={userId}
        personal={pool.data}
        moderation={admin ? moderation.data : undefined}
        destination={destination}
        busy={busy}
        incomplete={loading || failed || directoryError}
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
          available={
            selection?.action === 'poolAdd' &&
            !!destination &&
            !failed &&
            !directoryError &&
            destination.endpoint_id === selection.initialPool.endpoint_id &&
            destination.plan === selection.initialPool.plan &&
            destination.provider === selection.initialPool.provider &&
            destination.provider_region ===
              selection.initialPool.provider_region
          }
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
