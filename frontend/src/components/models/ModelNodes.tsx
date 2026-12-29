import { useQuery } from '@tanstack/react-query'
import { Link } from 'react-router'
import {
  meListEndpointCatalog,
  type AvailableModel,
  type EndpointCatalogRow,
  type EndpointProvider,
} from '@/generated/admin-api'
import {
  meListEndpointCatalogQueryKey,
  myPublicAccountsOptions,
} from '@/generated/admin-api/@tanstack/react-query.gen'
import { expectData, withData } from '@/api'
import { useLocale } from '@/lib/i18n'
import { useSessionStore } from '@/lib/session'
import { providerLabelKey } from '@/components/providers/provider-visuals'

export function providerName(
  provider: EndpointProvider,
  t: ReturnType<typeof useLocale>['t'],
) {
  const key = providerLabelKey(provider)
  return key ? t(key) : provider
}

export function useModelDirectory() {
  return useQuery({
    queryKey: [...meListEndpointCatalogQueryKey(), 'models'],
    queryFn: async ({ signal }) => {
      const nodes = new Map<string, EndpointCatalogRow>()
      let first = 0
      for (;;) {
        const page = expectData(
          await meListEndpointCatalog<true>(
            withData({ signal, query: { first, rows: 200 } }),
          ),
        )
        for (const node of page.endpoints)
          if (node.enabled) nodes.set(node.endpoint_id, node)
        const next = page.first + page.rows
        if (next >= page.total) return nodes
        if (next <= first || !page.endpoints.length)
          throw new Error('Incomplete endpoint catalog')
        first = next
      }
    },
  })
}

export function ModelNodes({
  model,
  directory,
  accounts,
}: {
  model: AvailableModel
  directory?: Map<string, EndpointCatalogRow>
  accounts: ReturnType<typeof useAccounts>
}) {
  const { t } = useLocale()
  const me = useSessionStore((s) => s.me)
  const nodes = model.endpoint_ids.flatMap((id) => directory?.get(id) ?? [])
  if (!nodes.length) return <>—</>
  return (
    <ul className="grid gap-1 whitespace-normal wrap-anywhere">
      {nodes.map((node) => {
        const id = node.endpoint_id
        const count = accounts.counts?.get(id)?.size ?? 0
        const manage =
          me?.is_admin ||
          count > 0 ||
          (node.visibility === 'shared' && accounts.open?.has(id))
        const label = `${node.name} · ${providerName(node.provider, t)}`
        return (
          <li key={id}>
            {manage ? (
              <Link
                className="font-medium underline underline-offset-4"
                to={`/endpoints/upstreams?node=${encodeURIComponent(id)}`}
              >
                {label}
              </Link>
            ) : (
              label
            )}
            {accounts.counts && (
              <span className="mt-1 block text-xs text-muted-foreground tabular-nums">
                {t('myAccounts')}: {count}
              </span>
            )}
          </li>
        )
      })}
    </ul>
  )
}

export function useAccounts() {
  const me = useSessionStore((s) => s.me)
  const pool = useQuery(myPublicAccountsOptions())
  if (!pool.data || pool.isError) return { pool }
  const counts = new Map<string, Set<string>>()
  for (const account of pool.data.accounts) {
    if (account.owner_user_id !== me?.user_id) continue
    const ids = counts.get(account.endpoint_id) ?? new Set<string>()
    ids.add(account.account_id)
    counts.set(account.endpoint_id, ids)
  }
  const open = new Set(
    pool.data.endpoints
      .filter((e) => e.pool_eligible && e.enabled && e.open)
      .map((e) => e.endpoint_id),
  )
  return { counts, open, pool }
}
