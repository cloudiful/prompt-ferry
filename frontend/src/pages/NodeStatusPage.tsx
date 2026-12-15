import { useQuery } from '@tanstack/react-query'
import { Copy, RefreshCw } from 'lucide-react'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import { HeaderActions } from '@/components/layout/HeaderActions'
import { Skeleton } from '@/components/ui/skeleton'
import {
  DataTable,
  type DataTableColumnDef,
} from '@/components/shared/DataTable'
import type {
  NodeMachine,
  NodePeerSummary,
  NodeStatusResponse,
} from '@/generated/admin-api'
import { nodeStatusOptions } from '@/generated/admin-api/@tanstack/react-query.gen'
import { formatApiError } from '@/api'
import { copyText } from '@/lib/clipboard'
import { useLocale } from '@/lib/i18n'
import { useNotifier } from '@/lib/notifier'
import { usePageTitle } from '@/lib/router'

export function NodeStatusPage() {
  const { t } = useLocale()
  const query = useQuery({
    ...nodeStatusOptions(),
    refetchInterval: (query) => (query.state.data ? 5000 : false),
  })

  usePageTitle('nodeInfo')

  const status = query.data
  const errorMessage = query.error ? formatApiError(query.error) : ''
  const unavailable = errorMessage.includes('service_unavailable')

  return (
    <section
      className="grid min-w-0 max-w-full gap-3"
      data-foundation-route-id="R-NODE"
    >
      <HeaderActions>
        <Button
          aria-label={t('refresh')}
          disabled={query.isFetching}
          onClick={() => void query.refetch()}
          size="sm"
          type="button"
          variant="outline"
        >
          {query.isFetching ? (
            <span className="size-4 animate-spin rounded-full border-2 border-current border-r-transparent" />
          ) : (
            <RefreshCw aria-hidden="true" />
          )}
          <span>{t('refresh')}</span>
        </Button>
      </HeaderActions>
      <div className="text-sm text-muted-foreground">
        <p>{t('nodeDescription')}</p>
        <p>
          {t('nodeLiveView')} · {t('nodePlatform')}
        </p>
      </div>
      {query.isError && (
        <Alert variant="destructive">
          <AlertTitle>
            {t(unavailable ? 'nodeUnavailable' : 'nodeLoadFailed')}
          </AlertTitle>
          <AlertDescription className="grid gap-3">
            <span>
              {unavailable
                ? t('nodeUnavailableDesc')
                : errorMessage || t('nodeUnavailableDesc')}
            </span>
            <Button
              className="w-fit"
              disabled={query.isFetching}
              onClick={() => void query.refetch()}
              size="sm"
              type="button"
              variant="outline"
            >
              {t('retry')}
            </Button>
          </AlertDescription>
        </Alert>
      )}
      {query.isPending ? (
        <div aria-label={t('loading')} className="grid gap-3" role="status">
          <Skeleton className="h-8 w-48" />
          <Skeleton className="h-28 w-full" />
        </div>
      ) : (
        status && (
          <>
            <Card className="min-w-0">
              <CardHeader>
                <CardTitle className="text-base">
                  {t('nodeProcessingTitle')}
                </CardTitle>
              </CardHeader>
              <CardContent className="grid gap-2 text-sm md:grid-cols-2">
                <Identity node={status} />
                <div className="grid gap-1">
                  <NodeFact label={t('nodeGroupId')} value={status.group_id} />
                  <Versions node={status} />
                </div>
              </CardContent>
            </Card>
            <Peers peers={status.peers} local={status} />
            {!!status.disconnected_peers?.length && (
              <Peers peers={status.disconnected_peers} />
            )}
          </>
        )
      )}
    </section>
  )
}

function Identity({
  node,
}: {
  node: { node_id: string; machine?: NodeMachine | null }
}) {
  const { t } = useLocale()
  const { notifySuccess, notifyApiError } = useNotifier()
  const label = `${t('copy')} ${t('nodeId')} ${node.node_id}`
  return (
    <div className="min-w-0 text-sm wrap-anywhere">
      <strong>{node.machine?.hostname || t('nodeUnknown')}</strong>
      <div className="text-xs text-muted-foreground">
        {node.machine?.os || '—'} · {node.machine?.os_version || '—'}
      </div>
      <div className="flex items-center gap-1">
        <code className="text-xs">{node.node_id}</code>
        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          aria-label={label}
          title={label}
          onClick={() =>
            void copyText(node.node_id).then(
              () => notifySuccess(t('copied')),
              notifyApiError,
            )
          }
        >
          <Copy />
        </Button>
      </div>
    </div>
  )
}

function Versions({ node }: { node: NodePeerSummary | NodeStatusResponse }) {
  const { t } = useLocale()
  return (
    <div className="flex flex-wrap items-center gap-2 text-xs">
      <Badge variant={node.has_database ? 'default' : 'secondary'}>
        {t(node.has_database ? 'nodeDatabasePresent' : 'nodeDatabaseAbsent')}
      </Badge>
      <NodeFact label={t('nodeRuntimeVersion')} value={node.runtime_version} />
      <NodeFact
        label={t('nodeProtocolVersion')}
        value={node.protocol_version}
      />
    </div>
  )
}

function Peers({
  peers,
  local,
}: {
  peers: NodePeerSummary[]
  local?: NodeStatusResponse
}) {
  const { t, locale } = useLocale()
  const title = t(local ? 'nodePeersTitle' : 'nodeRecent')
  function path(peer: NodePeerSummary) {
    const origins = peer.health?.indirect_origins
    return (
      <div className="grid min-w-0 gap-1 whitespace-normal">
        {!!origins?.length && (
          <div className="max-h-44 overflow-y-auto rounded-md bg-muted p-2 text-xs">
            <div className="mb-1 text-muted-foreground">{t('nodeSeen')}</div>
            {origins.map((origin) => (
              <div key={origin.node_id} className="border-l-2 pl-2">
                <Identity node={origin} />↓{' '}
                {formatTimestamp(locale, origin.last_seen_at)}
              </div>
            ))}
          </div>
        )}
        <Identity node={peer} />
        {local && (
          <div className="text-sm font-medium wrap-anywhere">
            → {local.machine?.hostname || local.node_id}
          </div>
        )}
        <Versions node={peer} />
      </div>
    )
  }
  const columns: DataTableColumnDef<NodePeerSummary>[] = [
    {
      id: 'peer',
      header: local ? t('nodePath') : title,
      cell: ({ row }) => path(row.original),
    },
    {
      id: 'health',
      header: t('nodeHealth'),
      cell: ({ row }) => <Metrics peer={row.original} />,
    },
  ]
  return (
    <section className="grid min-w-0 gap-2">
      <h2 className="text-sm font-semibold">
        {title} · {peers.length.toLocaleString(locale)}
      </h2>
      <div className="max-h-[70vh] min-w-0 overflow-auto">
        <DataTable
          className="w-full table-fixed"
          columns={columns}
          data={peers}
          emptyLabel={t('nodePeersEmpty')}
          getRowId={(peer) => peer.node_id}
          label={title}
          renderCard={(peer) => (
            <Card className="min-w-0">
              <CardContent className="grid gap-3">
                {path(peer)}
                <Metrics peer={peer} />
              </CardContent>
            </Card>
          )}
        />
      </div>
    </section>
  )
}

function Metrics({ peer }: { peer: NodePeerSummary }) {
  const { t, locale } = useLocale()
  const h = peer.health
  const ms = (value?: number | null) =>
    value == null ? '—' : `${value.toLocaleString(locale)} ${t('nodeMs')}`
  function duration(value?: number | null) {
    if (value == null || value < 1000) return ms(value)
    let seconds = Math.floor(value / 1000)
    const parts: string[] = []
    for (const [size, unit] of [
      [86400, 'nodeDay'],
      [3600, 'nodeHour'],
      [60, 'nodeMinute'],
      [1, 'nodeSecond'],
    ] as const) {
      const count = Math.floor(seconds / size)
      if (count) parts.push(`${count.toLocaleString(locale)} ${t(unit)}`)
      seconds %= size
    }
    return parts.join(' ')
  }
  function traffic(bytes: number) {
    const units = ['B', 'KiB', 'MiB', 'GiB']
    let index = 0
    while (bytes >= 1024 && index < units.length - 1) {
      bytes /= 1024
      index++
    }
    return `${bytes.toLocaleString(locale, { maximumFractionDigits: 2 })} ${units[index]}`
  }
  return (
    <div className="grid gap-1 text-xs whitespace-normal xl:grid-cols-2">
      <NodeFact
        label={t('nodeConnectedAt')}
        value={formatTimestamp(locale, peer.connected_at)}
      />
      <NodeFact
        label={t('nodeDuration')}
        value={duration(h?.connected_duration_ms)}
      />
      <NodeFact label={t('nodeRtt')} value={ms(h?.rtt_ms)} />
      <NodeFact label={t('nodeRx')} value={duration(h?.last_received_age_ms)} />
      <NodeFact
        label={t('nodeQueue')}
        value={
          h?.send_queue_used == null
            ? '—'
            : `${h.send_queue_used.toLocaleString(locale)} / 256`
        }
      />
      <NodeFact
        label={t('nodeDrops')}
        value={h?.disconnect_count.toLocaleString(locale) ?? '—'}
      />
      <NodeFact
        label={t('nodeFrames')}
        value={
          h
            ? `${h.frames_in.toLocaleString(locale)} / ${h.frames_out.toLocaleString(locale)}`
            : '—'
        }
      />
      <NodeFact
        label={t('nodeBytes')}
        value={h ? `${traffic(h.bytes_in)} / ${traffic(h.bytes_out)}` : '—'}
      />
      <NodeFact
        label={t('nodeLastDrop')}
        value={formatTimestamp(locale, h?.last_disconnected_at)}
      />
      <NodeFact label={t('nodeGap')} value={duration(h?.reconnect_gap_ms)} />
    </div>
  )
}

function NodeFact({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex flex-wrap items-center gap-x-2">
      <span className="text-muted-foreground">{label}</span>
      <span className="break-all font-mono text-xs">{value}</span>
    </div>
  )
}

function formatTimestamp(
  locale: string,
  value: string | null | undefined,
): string {
  if (!value) return '—'
  const date = new Date(value)
  return Number.isNaN(date.getTime()) ? '—' : date.toLocaleString(locale)
}
