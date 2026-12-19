import { useRef, useState } from 'react'
import { useMutation, useQuery } from '@tanstack/react-query'
import { Button } from '@cloudiful/ui/controls'
import { ConfirmDialog } from '@cloudiful/ui/overlay'
import { DataTable } from '@/components/shared/DataTable'
import type { DownstreamGrant } from '@/generated/admin-api'
import {
  downstreamListOptions,
  downstreamRemoveMutation,
} from '@/generated/admin-api/@tanstack/react-query.gen'
import { useAsyncAction } from '@/lib/use-async-action'
import { useLocale } from '@/lib/i18n'

export function GrantDetails({
  grant,
  consent = false,
}: {
  grant: DownstreamGrant
  consent?: boolean
}) {
  const { t, locale } = useLocale()
  let source: string | null = null
  try {
    const url = new URL(grant.client_id)
    if (url.protocol === 'https:' && !url.username && !url.password) {
      source = url.host
    }
  } catch {
    source = null
  }
  return (
    <dl className="grid min-w-0 gap-1 whitespace-normal [overflow-wrap:anywhere]">
      <dt className="font-medium">{t('grantClient')}</dt>
      <dd>
        <bdi>{grant.client_name}</bdi>
      </dd>
      {source && (
        <>
          <dt className="mt-1 font-medium">{t('grantSource')}</dt>
          <dd dir="ltr">{source}</dd>
        </>
      )}
      <dt className="mt-1 font-medium">{t('grantCallback')}</dt>
      <dd dir="ltr">{grant.redirect_uri}</dd>
      <dt className="mt-1 font-medium">{t('grantResource')}</dt>
      <dd dir="ltr">{grant.resource}</dd>
      <dt className="mt-1 font-medium">
        {t(consent ? 'grantDeadline' : 'grantExpires')}
      </dt>
      <dd>{new Date(grant.expires_at).toLocaleString(locale)}</dd>
    </dl>
  )
}

export function McpGrants() {
  const { t } = useLocale()
  const list = useQuery({
    ...downstreamListOptions(),
    refetchOnWindowFocus: true,
  })
  const trigger = useRef('')
  const refresh = useRef<HTMLButtonElement>(null)
  const remove = useMutation(downstreamRemoveMutation())
  const action = useAsyncAction()
  const [selected, setSelected] = useState<DownstreamGrant | null>(null)
  const key = `mcp-revoke:${selected?.id}`
  const pending = action.isPending(key)
  async function revoke() {
    if (!selected) return
    const body = { ids: [selected.id] }
    try {
      const result = await action.run(
        key,
        async () => {
          await remove.mutateAsync({ body })
          await list.refetch()
        },
        'revoke',
      )
      if (result.executed) setSelected(null)
    } catch {
      return
    }
  }
  if (
    list.error &&
    typeof list.error === 'object' &&
    'error' in list.error &&
    list.error.error === 'disabled'
  )
    return null
  return (
    <section className="grid min-w-0 gap-3">
      <div className="flex items-center justify-between gap-2">
        <h2 className="font-semibold">{t('grantList')}</h2>
        <Button
          variant="outline"
          ref={refresh}
          loading={list.isFetching && !list.isPending}
          disabled={list.isFetching}
          onClick={() => list.refetch()}
        >
          {t(list.isError ? 'retry' : 'refresh')}
        </Button>
      </div>
      {list.isError && <p role="alert">{t('grantError')}</p>}
      {!!list.data?.grants.length && (
        <p className="text-sm">
          {t('grantPermission', { scope: list.data.scope })}
        </p>
      )}
      {(!list.isError || list.data) && (
        <DataTable<DownstreamGrant>
          data={list.data?.grants ?? []}
          getRowId={(grant) => grant.id}
          label={t('grantList')}
          loading={list.isPending}
          busy={list.isFetching}
          emptyLabel={t('grantEmpty')}
          columns={[
            {
              id: 'grant',
              header: t('grantDetails'),
              cell: ({ row }) => (
                <div className="flex flex-wrap items-start justify-between gap-3">
                  <div className="min-w-0 flex-[1_1_20rem]">
                    <GrantDetails grant={row.original} />
                  </div>
                  <Button
                    id={`grant-${row.original.id}`}
                    variant="outline"
                    disabled={action.isPending(`mcp-revoke:${row.original.id}`)}
                    onClick={(event) => {
                      trigger.current = event.currentTarget.id
                      remove.reset()
                      setSelected(row.original)
                    }}
                  >
                    {t('grantRevoke')}
                  </Button>
                </div>
              ),
            },
          ]}
        />
      )}
      <ConfirmDialog
        title={t('grantRevoke')}
        description={t('grantConfirm')}
        destructive
        open={!!selected}
        pending={pending}
        onCloseAutoFocus={(event) => {
          event.preventDefault()
          const button =
            document.getElementById(trigger.current) ?? refresh.current
          button?.focus()
        }}
        onOpenChange={(open) => {
          if (!open && !pending) setSelected(null)
        }}
        cancelLabel={t('cancel')}
        confirmLabel={t('grantRevoke')}
        onConfirm={() => void revoke()}
      >
        {selected && <GrantDetails grant={selected} />}
        {remove.isError && <p role="alert">{t('grantError')}</p>}
      </ConfirmDialog>
    </section>
  )
}
