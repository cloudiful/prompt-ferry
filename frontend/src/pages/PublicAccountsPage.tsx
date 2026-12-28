import { useEffect, useEffectEvent, useRef, useState } from 'react'
import { useSessionStore } from '@/lib/session'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Button } from '@cloudiful/ui/controls'
import { ConfirmDialog, Dialog } from '@cloudiful/ui/overlay'
import { Alert, LoadingState } from '@cloudiful/ui/feedback'
import type { UseQueryResult } from '@tanstack/react-query'
import { AccountPools } from '@/components/public-accounts/AccountPools'
import { EndpointsTable } from '@/components/endpoints/EndpointsTable'
import {
  Earnings,
  OwnerAccess,
  accountMenuButton,
} from '@/components/public-accounts/AccountTable'
import {
  AccountEditor,
  sameMembers,
  sharingChanges,
  type NodeAccountTarget,
} from '@/components/public-accounts/AccountEditor'
import { AccountLogin } from '@/components/public-accounts/AccountLogin'
import {
  assignedNodeAccounts,
  endpointKeyRequests,
  isLegacyOAuthAccount,
  legacyKeyForAccount,
} from '@/components/public-accounts/node-credentials'
import { NodeSettingsDialog } from '@/components/endpoints/NodeSettingsDialog'
import { NodeOAuthDialog } from '@/components/endpoints/NodeOAuthDialog'
import type {
  EndpointKeysRequest,
  EndpointPageResponse,
  ErrorEnvelope,
  ProviderEndpoint,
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
  updateEndpointKeysMutation,
  tokenPlanUsageQueryKey,
} from '@/generated/admin-api/@tanstack/react-query.gen'
import {
  endpointRecordsQueryKey,
  endpointsPagesQueryKey,
  modelRoutePagesQueryKey,
} from '@/lib/endpoints'
import { endpointActionKey } from '@/models/endpoints'
import { clearEndpointOAuthToken } from '@/api/endpoint-oauth'
import { formatApiError } from '@/api'
import { useLocale } from '@/lib/i18n'
import { useNotifier } from '@/lib/notifier'
import { useAsyncAction } from '@/lib/use-async-action'
import type { RunOAuthAction } from '@/models/endpoints/oauth'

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
  | { kind: 'poolAdd'; endpoint?: PublicAccountEndpoint }
  | { kind: 'poolOpen' | 'poolClose'; endpoint: PublicAccountEndpoint }
  | { kind: 'edit'; account: PublicAccount }
  | {
      kind: 'accountAction'
      action: Exclude<AccountAction, 'edit' | 'poolLogin'>
      account: PublicAccount
    }
  | { kind: 'login'; account: PublicAccount }
  | { kind: 'nodeLogin'; account?: PublicAccount }
  | { kind: 'nodeSettings' }

function staleRevision(cause: unknown) {
  return (
    (cause as ErrorEnvelope | undefined)?.error?.code ===
    'stale_sharing_revision'
  )
}

function oauthComplete(value: unknown) {
  return (
    !!value &&
    typeof value === 'object' &&
    'status' in value &&
    (value as { status?: unknown }).status === 'complete'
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
  const [error, setError] = useState('')
  const [stale, setStale] = useState(false)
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
  const keysMutation = useMutation({
    ...updateEndpointKeysMutation(),
    gcTime: 0,
  })
  const guard = useAsyncAction()
  const opener = useRef<HTMLElement | null>(null)
  const fallback = useRef<HTMLButtonElement>(null)
  const accounts = pool.data?.accounts ?? []
  const includesDeleted =
    pool.data?.earnings &&
    accounts.every((account) => account.earnings) &&
    pool.data.earnings.count >
      accounts.reduce((sum, account) => sum + (account.earnings?.count ?? 0), 0)
  const item = table.items.find((row) => row.endpoint_id === active)
  const rawNode = admin
    ? adminPage?.data?.endpoints.find(
        (endpoint) => endpoint.endpoint_id === active,
      )
    : undefined
  const destination = pool.data?.endpoints.find(
    (e) =>
      e.endpoint_id === active &&
      e.pool_eligible &&
      e.open &&
      e.enabled &&
      (!item ||
        (item.enabled &&
          item.scope !== 'owned' &&
          item.scope !== 'user' &&
          !item.owner_label)) &&
      (!admin ||
        moderation.data?.endpoints.some(
          (row) =>
            row.endpoint_id === active &&
            row.pool_eligible &&
            row.open &&
            row.enabled,
        )),
  )
  const nodeAddTarget: NodeAccountTarget | undefined =
    admin && rawNode && !destination
      ? {
          name: rawNode.name,
          provider: rawNode.provider,
          provider_region: rawNode.provider_region,
          plan: rawNode.plan ?? 'platform_api_key',
          canAddSubscription:
            rawNode.provider === 'openai' && !rawNode.has_oauth_token,
        }
      : undefined
  const extraAccounts = admin && rawNode ? assignedNodeAccounts(rawNode) : []
  const selectedAccount =
    selection && 'account' in selection ? selection.account : undefined

  function selectionKey(sel: Selection | null): string {
    if (!sel) return ''
    switch (sel.kind) {
      case 'poolAdd':
        return sel.endpoint
          ? 'public-account:create'
          : endpointActionKey(active)
      case 'poolOpen':
      case 'poolClose':
        return endpointActionKey(sel.endpoint.endpoint_id)
      case 'edit':
      case 'login':
      case 'accountAction':
        if (sel.account.source === 'legacy')
          return endpointActionKey(sel.account.endpoint_id)
        return `public-account:${sel.account.account_id}`
      case 'nodeLogin':
        return endpointActionKey(sel.account?.endpoint_id ?? active)
      case 'nodeSettings':
        return endpointActionKey(active)
    }
  }
  const key = selectionKey(selection)
  const pending = !!selection && guard.isPending(key)
  function pendingFor(account: PublicAccount) {
    if (account.source === 'legacy')
      return guard.isPending(endpointActionKey(account.endpoint_id))
    return guard.isPending(`public-account:${account.account_id}`)
  }
  async function refreshConflict(cause: unknown) {
    if (staleRevision(cause)) await refresh()
  }
  function requiresAccess(
    sel: Selection | null,
    account: PublicAccount | undefined,
  ) {
    if (!account || account.source !== 'account') return false
    return (
      sel?.kind === 'edit' ||
      sel?.kind === 'login' ||
      (sel?.kind === 'accountAction' && sel.action === 'poolResume')
    )
  }
  function checkAccess(cause?: unknown) {
    const account = selectedAccount
    if (!account || account.source !== 'account') return true
    if (!staleRevision(cause)) {
      if (!requiresAccess(selection, account)) return true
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
    setError('')
    setStale(false)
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
  }, [pool.data, selection, pending])
  function resetSelection() {
    setSelection(null)
    setError('')
    setStale(false)
  }
  function show(next: Selection, trigger: HTMLElement | null) {
    opener.current = trigger
    setError('')
    setStale(false)
    setSelection(next)
  }
  const dialog = {
    open: true,
    pending,
    onOpenChange: (value: boolean) => {
      if (!value && !pending) resetSelection()
    },
    onCloseAutoFocus: (event: Event) => {
      event.preventDefault()
      const target = opener.current
      if (target?.isConnected) target.focus()
      else if (selectedAccount)
        (accountMenuButton(selectedAccount) ?? fallback.current)?.focus()
      else fallback.current?.focus()
    },
  }
  async function refresh() {
    resolving.current = selection
    await refreshAccounts()
  }
  async function refreshNode(endpointId: string) {
    resolving.current = selection
    await Promise.all([
      refreshAccounts(),
      client.invalidateQueries({ queryKey: endpointsPagesQueryKey() }),
      client.invalidateQueries({ queryKey: endpointRecordsQueryKey() }),
      client.invalidateQueries({ queryKey: modelRoutePagesQueryKey() }),
      client.invalidateQueries({
        queryKey: tokenPlanUsageQueryKey({ path: { endpoint_id: endpointId } }),
      }),
    ])
  }
  function refreshFor(sel: Selection) {
    if (sel.kind === 'nodeSettings') return refreshNode(active ?? '')
    if (sel.kind === 'nodeLogin')
      return refreshNode(sel.account?.endpoint_id ?? active ?? '')
    if (
      sel.kind === 'edit' ||
      sel.kind === 'accountAction' ||
      sel.kind === 'login'
    ) {
      if (sel.account.source === 'legacy')
        return refreshNode(sel.account.endpoint_id)
      return refresh()
    }
    if (sel.kind === 'poolAdd') {
      if (!sel.endpoint) return refreshNode(active ?? '')
      return refresh()
    }
    return refresh()
  }
  async function handleFailure(cause: unknown, sel: Selection) {
    const failure = (cause as ErrorEnvelope | undefined)?.error
    if (failure?.code === 'endpoint_changed') {
      const keepDraft =
        sel.kind === 'edit' ||
        sel.kind === 'nodeSettings' ||
        (sel.kind === 'poolAdd' && !sel.endpoint)
      if (keepDraft) {
        setStale(true)
        setError(t('platformKeysChanged'))
        await refreshFor(sel)
      } else {
        await refreshFor(sel)
        resetSelection()
        notifyError(t('platformKeysChanged'))
      }
      return
    }
    if (
      failure?.code === 'bad_request' &&
      failure.message === 'invalid account members'
    ) {
      setError(t('poolInvalidMembers'))
      return
    }
    setError(formatApiError(cause))
  }
  async function runSave(
    sel: Selection,
    origin: string,
    write: () => Promise<unknown>,
    options?: { login?: boolean },
  ) {
    const acct = 'account' in sel ? sel.account : undefined
    if (acct && acct.source === 'account' && !checkAccess()) return
    try {
      const outcome = await guard.run(
        selectionKey(sel),
        async () => {
          setError('')
          const value = await write()
          await refreshFor(sel)
          return value
        },
        origin,
      )
      if (!outcome.executed) return
      if (
        options?.login &&
        outcome.value &&
        typeof outcome.value === 'object' &&
        'account_id' in outcome.value
      ) {
        resetSelection()
        setSelection({
          kind: 'login',
          account: outcome.value as PublicAccount,
        })
        notifySuccess(t('poolPending'))
        return
      }
      resetSelection()
      notifySuccess(t('saved'))
    } catch (cause) {
      if (acct && acct.source === 'account' && !checkAccess(cause)) return
      await handleFailure(cause, sel)
    } finally {
      create.reset()
      update.reset()
      keysMutation.reset()
    }
  }
  function nodeKeysBody(
    endpoint: ProviderEndpoint,
    rows: EndpointKeysRequest['api_keys'],
  ): EndpointKeysRequest {
    return {
      expected_updated_at: endpoint.updated_at,
      key_lb_enabled: endpoint.key_lb_enabled,
      api_keys: rows,
    }
  }
  async function saveNodeKeys(
    sel: Selection,
    origin: string,
    build: (endpoint: ProviderEndpoint) => EndpointKeysRequest | null,
  ) {
    const endpoint = rawNode
    if (!endpoint) {
      setStale(true)
      setError(t('platformAccountMissing'))
      return
    }
    const body = build(endpoint)
    if (!body) {
      setStale(true)
      setError(t('platformKeysChanged'))
      return
    }
    const endpointId = endpoint.endpoint_id
    await runSave(sel, origin, async () => {
      await keysMutation.mutateAsync({
        path: { endpoint_id: endpointId },
        body,
      })
    })
  }
  async function submitAccountEditor(
    label: string,
    apiKey: string | undefined,
    sharing: ReturnType<typeof sharingChanges>,
    endpoint?: PublicAccountEndpoint,
    mode?: 'api_key' | 'subscription',
  ): Promise<void> {
    const sel = selection
    if (!sel) return
    if (sel.kind === 'poolAdd' && mode === 'subscription') {
      setError('')
      setStale(false)
      setSelection({ kind: 'nodeLogin' })
      return
    }
    if (sel.kind === 'edit') {
      const account = sel.account
      if (account.source === 'legacy') {
        await saveNodeKeys(sel, 'save', (current) => {
          const target = legacyKeyForAccount(current, account)
          if (!target) return null
          const rows = endpointKeyRequests(current)
          const index = rows.findIndex((row) => row.key_id === target.key_id)
          if (index < 0) return null
          rows[index] = {
            ...rows[index],
            key_label: label,
            api_key: apiKey ?? '',
          }
          return nodeKeysBody(current, rows)
        })
        return
      }
      await runSave(sel, 'edit', () =>
        update.mutateAsync({
          path: { account_id: account.account_id },
          body: {
            label,
            api_key: apiKey,
            expected_sharing_revision: account.sharing_revision,
            ...sharing,
          },
        }),
      )
      return
    }
    if (sel.kind !== 'poolAdd') return
    if (!endpoint) {
      if (!apiKey) {
        setError(t('platformKeyRequired'))
        return
      }
      const capturedKey = apiKey
      await saveNodeKeys(sel, 'save', (current) => {
        const rows = endpointKeyRequests(current)
        rows.push({
          key_label: label,
          api_key: capturedKey,
          enabled: true,
        })
        return nodeKeysBody(current, rows)
      })
      return
    }
    if (!sharing) return
    await runSave(
      sel,
      'poolAdd',
      () =>
        create.mutateAsync({
          body: {
            endpoint_id: endpoint.endpoint_id,
            label,
            api_key: apiKey,
            ...sharing,
          },
        }),
      { login: endpoint.plan === 'chatgpt_subscription' },
    )
  }
  async function submitNodeSettings(values: {
    keyLbEnabled: boolean
    adminKey: string
    clearAdminKey: boolean
  }) {
    const sel = selection
    if (!sel || sel.kind !== 'nodeSettings') return
    const endpoint = rawNode
    if (!endpoint) {
      setStale(true)
      setError(t('platformAccountMissing'))
      return
    }
    const body = nodeKeysBody(endpoint, endpointKeyRequests(endpoint))
    body.key_lb_enabled = values.keyLbEnabled
    if (endpoint.provider === 'openai') {
      body.admin_api_key = values.clearAdminKey
        ? ''
        : values.adminKey || undefined
    }
    const endpointId = endpoint.endpoint_id
    await runSave(sel, 'nodeSettings', async () => {
      await keysMutation.mutateAsync({
        path: { endpoint_id: endpointId },
        body,
      })
    })
  }
  async function confirm() {
    const sel = selection
    if (!sel) return
    if (sel.kind === 'poolOpen' || sel.kind === 'poolClose') {
      const endpoint = sel.endpoint
      const open = sel.kind === 'poolOpen'
      await runSave(sel, sel.kind, () =>
        accept.mutateAsync({
          path: { endpoint_id: endpoint.endpoint_id },
          body: { open },
        }),
      )
      return
    }
    if (sel.kind !== 'accountAction') return
    const account = sel.account
    const currentAction = sel.action
    if (account.source === 'legacy') {
      if (currentAction === 'poolRemove' && isLegacyOAuthAccount(account)) {
        const endpointId = account.endpoint_id
        await runSave(sel, currentAction, () =>
          clearEndpointOAuthToken(endpointId),
        )
        return
      }
      if (
        currentAction === 'poolRemove' ||
        currentAction === 'poolPause' ||
        currentAction === 'poolResume'
      ) {
        await saveNodeKeys(sel, currentAction, (current) => {
          const target = legacyKeyForAccount(current, account)
          if (!target) return null
          const rows = endpointKeyRequests(current)
          if (currentAction === 'poolRemove') {
            return nodeKeysBody(
              current,
              rows.filter((row) => row.key_id !== target.key_id),
            )
          }
          const index = rows.findIndex((row) => row.key_id === target.key_id)
          if (index < 0) return null
          rows[index] = {
            ...rows[index],
            enabled: currentAction === 'poolResume',
          }
          return nodeKeysBody(current, rows)
        })
        return
      }
      return
    }
    const path = { account_id: account.account_id }
    if (currentAction === 'poolRemove') {
      await runSave(sel, currentAction, () => remove.mutateAsync({ path }))
      return
    }
    if (currentAction === 'poolBlock' || currentAction === 'poolAllow') {
      await runSave(sel, currentAction, () =>
        moderate.mutateAsync({
          path,
          body: { admin_disabled: currentAction === 'poolBlock' },
        }),
      )
      return
    }
    await runSave(sel, currentAction, () =>
      update.mutateAsync({
        path,
        body: {
          enabled: currentAction === 'poolResume',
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
          !e.pool_eligible ||
          guard.isPending(endpointActionKey(e.endpoint_id)) ||
          (!e.open && (!e.enabled || item?.enabled === false))
        }
        onClick={(event) =>
          show(
            {
              kind: e.open ? 'poolClose' : 'poolOpen',
              endpoint: e,
            },
            event.currentTarget,
          )
        }
      >
        {t(e.open ? 'poolClose' : 'poolOpen')}
      </Button>
    )
  }
  const addAvailable = !!(destination || (admin && rawNode))
  const addPending = destination
    ? guard.isPending(endpointActionKey(destination.endpoint_id)) ||
      guard.isPending('public-account:create')
    : guard.isPending(endpointActionKey(active))
  const addControl =
    userId !== undefined && addAvailable ? (
      <Button
        disabled={
          directoryError ||
          failed ||
          busy ||
          table.loading ||
          loading ||
          addPending
        }
        onClick={(event) =>
          show(
            destination
              ? { kind: 'poolAdd', endpoint: destination }
              : { kind: 'poolAdd' },
            event.currentTarget,
          )
        }
      >
        {t('poolAdd')}
      </Button>
    ) : null
  const nodeSettingsControl =
    admin && rawNode ? (
      <Button
        variant="outline"
        aria-label={`${t('nodeSettings')} · ${rawNode.name}`}
        disabled={
          directoryError ||
          table.loading ||
          busy ||
          guard.isPending(endpointActionKey(active))
        }
        onClick={(event) => show({ kind: 'nodeSettings' }, event.currentTarget)}
      >
        {t('nodeSettings')}
      </Button>
    ) : null
  const runNodeOAuth: RunOAuthAction = async (endpointId, run, label) => {
    if (!admin || endpointId !== active) return { executed: false }
    let completed = false
    const outcome = await guard.run(
      endpointActionKey(endpointId),
      async () => {
        setError('')
        const result = await run()
        if (
          label === 'oauth-clear' ||
          label === 'oauth-refresh' ||
          oauthComplete(result)
        ) {
          await refreshNode(endpointId)
        }
        if (oauthComplete(result)) completed = true
        return result
      },
      label,
    )
    if (outcome.executed && completed) {
      resetSelection()
      notifySuccess(t('saved'))
    }
    return outcome
  }
  if (userId === undefined) return null
  const confirmSelection =
    selection?.kind === 'poolOpen' || selection?.kind === 'poolClose'
      ? selection
      : selection?.kind === 'accountAction' &&
          selection.action !== 'poolDetails'
        ? selection
        : undefined
  const confirmAction = confirmSelection
    ? confirmSelection.kind === 'accountAction'
      ? confirmSelection.action
      : confirmSelection.kind
    : undefined
  const confirmTargetName =
    confirmSelection?.kind === 'accountAction'
      ? confirmSelection.account.label
      : confirmSelection?.endpoint.name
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
        nodeEndpoint={admin ? rawNode : undefined}
        extraAccounts={extraAccounts}
        busy={busy}
        incomplete={loading || failed || directoryError}
        nodeSettings={nodeSettingsControl}
        toggle={toggle}
        add={addControl}
        pendingFor={pendingFor}
        onAction={(action, account, trigger) => {
          if (action === 'edit') {
            show({ kind: 'edit', account }, trigger)
            return
          }
          if (action === 'poolLogin') {
            show(
              account.source === 'legacy'
                ? { kind: 'nodeLogin', account }
                : { kind: 'login', account },
              trigger,
            )
            return
          }
          show({ kind: 'accountAction', action, account }, trigger)
        }}
      />
      {selection?.kind === 'nodeSettings' && rawNode ? (
        <NodeSettingsDialog
          key={rawNode.endpoint_id}
          {...dialog}
          endpoint={rawNode}
          error={error}
          stale={stale}
          submit={submitNodeSettings}
        />
      ) : selection?.kind === 'nodeLogin' ? (
        <NodeOAuthDialog
          key={`${selection.account?.account_id ?? 'add'}-${active}`}
          {...dialog}
          endpointId={selection.account?.endpoint_id ?? active ?? ''}
          title={`${t(selection.account ? (selection.account.oauth_state === 'valid' ? 'poolRelogin' : 'poolLogin') : 'poolAdd')} · ${selection.account?.label ?? rawNode?.name ?? ''}`}
          description={rawNode?.name ?? selection.account?.endpoint_name}
          runAction={runNodeOAuth}
        />
      ) : selection &&
        (selection.kind === 'poolAdd' || selection.kind === 'edit') ? (
        <AccountEditor
          key={
            selection.kind === 'edit'
              ? `edit-${selection.account.account_id}`
              : `add-${selection.endpoint?.endpoint_id ?? active ?? ''}`
          }
          {...dialog}
          account={selection.kind === 'edit' ? selection.account : undefined}
          initialPool={
            selection.kind === 'poolAdd' ? selection.endpoint : undefined
          }
          node={
            selection.kind === 'poolAdd' && !selection.endpoint
              ? nodeAddTarget
              : undefined
          }
          available={
            selection.kind === 'poolAdd' && selection.endpoint
              ? !!destination &&
                !failed &&
                !directoryError &&
                destination.endpoint_id === selection.endpoint.endpoint_id &&
                destination.plan === selection.endpoint.plan &&
                destination.provider === selection.endpoint.provider &&
                destination.provider_region ===
                  selection.endpoint.provider_region
              : true
          }
          error={error}
          stale={stale}
          submit={submitAccountEditor}
        />
      ) : selection?.kind === 'login' && selection.account ? (
        <AccountLogin
          key={selection.account.account_id}
          {...dialog}
          account={selection.account}
          refresh={refresh}
          checkAccess={checkAccess}
          onError={refreshConflict}
          onComplete={() => {
            resetSelection()
            notifySuccess(t('saved'))
          }}
        />
      ) : selection?.kind === 'accountAction' &&
        selection.action === 'poolDetails' ? (
        <Dialog
          {...dialog}
          className="wrap-anywhere"
          title={`${t('poolDetails')} · ${selection.account.label}`}
          closeLabel={t('close')}
          description={`${t('poolAccountId')}: ${selection.account.account_id}`}
        >
          {selection.account.earnings && (
            <div className="grid gap-2">
              <h2 className="font-semibold">{t('contributionIncome')}</h2>
              <Earnings data={selection.account.earnings} />
            </div>
          )}
        </Dialog>
      ) : (
        confirmSelection &&
        confirmAction &&
        confirmTargetName && (
          <ConfirmDialog
            {...dialog}
            className="wrap-anywhere"
            title={`${t(confirmAction)} · ${confirmTargetName}`}
            cancelLabel={t('cancel')}
            confirmLabel={t(confirmAction)}
            destructive={
              confirmAction === 'poolRemove' || confirmAction === 'poolBlock'
            }
            onConfirm={confirm}
          >
            {confirmSelection.kind === 'accountAction' && (
              <p className="break-all">
                {[
                  admin ? confirmSelection.account.owner_username : null,
                  confirmSelection.account.endpoint_name,
                ]
                  .filter(Boolean)
                  .join(' · ')}
              </p>
            )}
            {confirmSelection.kind === 'accountAction' &&
              confirmAction === 'poolResume' &&
              confirmSelection.account.source === 'account' && (
                <OwnerAccess account={confirmSelection.account} />
              )}
            {confirmAction === 'poolRemove' && <p>{t('poolDeleteWarning')}</p>}
            {error && <p role="alert">{error}</p>}
          </ConfirmDialog>
        )
      )}
    </section>
  )
}
