import { useEffect, useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { Select } from '@cloudiful/ui/controls'
import '@cloudiful/ui/controls.css'
import { RefreshCw } from 'lucide-react'
import { Button } from '@cloudiful/ui/controls'
import { HeaderActions } from '@/components/layout/HeaderActions'
import {
  TablePagination,
  useStoredPageSize,
} from '@/components/shared/TablePagination'
import {
  listNodesOptions,
  nodeStatusOptions,
} from '@/generated/admin-api/@tanstack/react-query.gen'
import { useLocale } from '@/lib/i18n'
import { Pipeline, hostname, reportDeadline } from './NodeStatusPage'

export function NodesPage() {
  const { t } = useLocale()
  const [first, setFirst] = useState(0)
  const [rows, setRows] = useStoredPageSize('nodes')
  const [selected, select] = useState('')
  const registry = useQuery({
    ...listNodesOptions({ query: { first, rows } }),
    refetchInterval: 5000,
  })
  const local = useQuery({ ...nodeStatusOptions(), refetchInterval: 5000 })
  const page = registry.data
  useEffect(() => {
    if (!page) return
    setFirst(
      page.first >= page.total
        ? Math.max(0, Math.ceil(page.total / page.rows) - 1) * page.rows
        : page.first,
    )
    if (page.rows !== rows) setRows(page.rows)
  }, [page, rows, setRows])
  const localId = local.data && `node-${local.data.node_id}`
  const others = page?.nodes.filter((n) => n.node_id !== localId) ?? []
  const group = page?.nodes.find((n) => n.node_id === (selected || localId))
  const remote = useQuery({
    ...nodeStatusOptions({ query: { incarnation: group?.incarnation } }),
    gcTime: 0,
    enabled: !!selected && !!group?.incarnation && !registry.isError,
    refetchInterval: 5000,
  })
  const query = selected ? remote : local
  const data = query.data
  const [revision, tick] = useState(0)
  const now = Date.now()
  const snapshot = Date.parse(data?.snapshot_at ?? '')
  const deadline =
    Math.min(query.dataUpdatedAt, selected ? snapshot : Infinity) + 25000
  const expired = !!data && now >= deadline
  let next = deadline
  if (data && !expired) {
    for (const peer of data.peers) {
      for (const report of peer.health?.reported_links ?? []) {
        const until = reportDeadline(report.reported_at)
        if (report.current && until > now) next = Math.min(next, until)
      }
    }
  }
  const wakeAt = next > now ? next : null
  useEffect(() => {
    if (wakeAt == null) return
    const wake = () => tick((value) => value + 1)
    const timer = window.setTimeout(wake, Math.max(0, wakeAt - Date.now()))
    document.addEventListener('visibilitychange', wake)
    return () => {
      window.clearTimeout(timer)
      document.removeEventListener('visibilitychange', wake)
    }
  }, [wakeAt, revision])
  const valid =
    !selected ||
    (group?.incarnation &&
      Number.isFinite(snapshot) &&
      `node-${data?.node_id}` === selected &&
      data?.group_id === data?.node_id &&
      !registry.isError &&
      group.status === 'online')
  const busy = registry.isFetching || query.isFetching
  function refresh() {
    void registry.refetch()
    if (!selected || group?.incarnation) void query.refetch()
  }
  function error(message: string) {
    return (
      <div
        role="alert"
        className="flex items-center gap-3 text-sm text-destructive"
      >
        {message}
        <Button
          className="text-sm"
          type="submit"
          variant="outline"
          disabled={busy}
          onClick={refresh}
        >
          {t('retry')}
        </Button>
      </div>
    )
  }
  return (
    <section className="grid min-w-0 max-w-full gap-3">
      <HeaderActions>
        <Button
          className="text-sm [&_svg]:size-4"
          type="submit"
          disabled={busy}
          onClick={refresh}
          variant="outline"
        >
          <RefreshCw className={busy ? 'animate-spin' : ''} />
          {t('refresh')}
        </Button>
      </HeaderActions>
      {(selected || others.length > 0) && (
        <Select
          className="max-w-full min-w-0 justify-self-start"
          aria-label={t('nodeGroupId')}
          value={selected}
          onChange={(e) => select(e.target.value)}
        >
          <option value="">
            {t('nodeLocal')} · {local.data ? hostname(local.data) : '—'}
          </option>
          {selected && !others.some((n) => n.node_id === selected) && (
            <option value={selected}>
              {t('nodeGroupId')} · {hostname({ node_id: selected })}
            </option>
          )}
          {others.map((n) => (
            <option key={n.node_id} value={n.node_id}>
              {t('nodeGroupId')} ·{' '}
              {selected === n.node_id && valid && data
                ? hostname(data)
                : hostname(n)}{' '}
              ·{' '}
              {t(
                n.status === 'online'
                  ? 'nodeGroupOnline'
                  : n.status === 'offline'
                    ? 'nodeGroupOffline'
                    : 'nodeGroupStopped',
              )}
            </option>
          ))}
        </Select>
      )}
      {registry.isError
        ? error(t('nodeRegistryError'))
        : page?.total === 0 &&
          !data && (
            <span className="text-sm text-muted-foreground">
              {t('nodeGroupEmpty')}
            </span>
          )}
      {registry.isError && selected
        ? null
        : expired
          ? error(t('nodeExpired'))
          : query.isError ||
              (selected && !group?.incarnation) ||
              (data && !valid)
            ? error(t('nodeUnavailable'))
            : !data && t('loading')}
      <Pipeline
        key={selected}
        now={now}
        expired={expired}
        status={valid && !expired && !query.isError ? data : undefined}
        group={group}
        registry={registry.isError ? undefined : page}
      />
      {page && page.total > rows && (
        <TablePagination
          first={first}
          rows={rows}
          total={page.total}
          pageSizeOptions={[10, 20, 50]}
          onChange={(change) => {
            select('')
            setFirst(change.first)
            setRows(change.rows)
          }}
        />
      )}
    </section>
  )
}
