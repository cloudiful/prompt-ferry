import { useCallback, useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { Copy, CornerDownRight, Database, RefreshCw } from 'lucide-react'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { HeaderActions } from '@/components/layout/HeaderActions'
import { Skeleton } from '@/components/ui/skeleton'
import {
  DataTable,
  type DataTableColumnDef,
} from '@/components/shared/DataTable'
import type {
  NodeMachine,
  NodePeerSummary,
  NodePeerTransport,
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
  const errorMessage = query.error ? formatApiError(query.error) : ''
  const unavailable = errorMessage.includes('service_unavailable')
  return (
    <section
      className="grid min-w-0 max-w-full gap-4"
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
          <RefreshCw
            aria-hidden="true"
            className={query.isFetching ? 'animate-spin' : undefined}
          />
          {t('refresh')}
        </Button>
      </HeaderActions>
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
          <Skeleton className="h-16" />
          <Skeleton className="h-28" />
        </div>
      ) : (
        query.data && <Topology status={query.data} />
      )}
    </section>
  )
}

type Identity = { node_id: string; machine?: NodeMachine | null }
type Peer = NodePeerSummary & { connected: boolean }

function useTransportLabel() {
  const { t } = useLocale()
  return (transport?: NodePeerTransport | null) => {
    if (!transport) return '—'
    const auto = transport.configured === 'auto'
    if (transport.active === 'http_polling')
      return t(auto ? 'nodeFallback' : 'nodePolling')
    return auto ? t('nodeAutoSocket') : 'WebSocket'
  }
}

function hostname(node: Identity) {
  return (
    node.machine?.hostname ||
    `${node.node_id.slice(0, 4)}…${node.node_id.slice(-6)}`
  )
}

function platform(node: Identity) {
  const os = node.machine?.os
    ?.replace(/^macos$/i, 'macOS')
    .replace(/^linux$/i, 'Linux')
    .replace(/^windows$/i, 'Windows')
  const version = node.machine?.os_version ?? undefined
  if (!os || version?.toLowerCase().includes(os.toLowerCase())) return version
  return [os, version].filter(Boolean).join(' ')
}

function Topology({ status }: { status: NodeStatusResponse }) {
  const { t, locale } = useLocale()
  const [selected, setSelected] = useState<{
    id: string
    trigger: HTMLButtonElement
  } | null>(null)
  const peers: Peer[] = [
    ...status.peers.map((peer) => ({ ...peer, connected: true })),
    ...(status.disconnected_peers ?? []).map((peer) => ({
      ...peer,
      connected: false,
    })),
  ]
  const current =
    selected?.id === status.node_id
      ? status
      : peers.find((peer) => peer.node_id === selected?.id)
  const { ms, duration } = useTimeUnits()
  const transportLabel = useTransportLabel()
  const details = useCallback(
    (node: Identity) => {
      return (
        <Button
          type="button"
          variant="ghost"
          size="sm"
          aria-haspopup="dialog"
          aria-label={`${t('nodeDetails')} · ${hostname(node)}`}
          onClick={(event) =>
            setSelected({ id: node.node_id, trigger: event.currentTarget })
          }
        >
          {t('nodeDetails')}
        </Button>
      )
    },
    [t],
  )
  const detailCell = useCallback(
    ({ row }: { row: { original: Peer } }) => details(row.original),
    [details],
  )
  function identity(peer: Peer) {
    const origins = peer.health?.indirect_origins
    return (
      <div className="grid min-w-0 gap-1 text-sm">
        <strong className="truncate font-semibold" title={hostname(peer)}>
          {hostname(peer)}
        </strong>
        {platform(peer) && (
          <span
            className="truncate text-muted-foreground"
            title={platform(peer)}
          >
            {platform(peer)}
          </span>
        )}
        {!!origins?.length && (
          <div className="text-muted-foreground">
            <div className="flex items-center gap-1">
              <CornerDownRight className="size-4 shrink-0" />
              <span className="truncate">
                {t('nodeObserved')} {hostname(origins[0])}
              </span>
              {origins.length > 1 && <span>+{origins.length - 1}</span>}
            </div>
            {origins[0].transport && (
              <div className="pl-5 text-xs whitespace-normal">
                {t('nodeLastMode', {
                  mode: transportLabel(origins[0].transport),
                })}
              </div>
            )}
          </div>
        )}
      </div>
    )
  }
  function state(peer: Peer) {
    const mode = transportLabel(peer.health?.transport)
    return (
      <div className="grid shrink-0 gap-1 md:whitespace-normal">
        <span className="inline-flex items-center gap-2 whitespace-nowrap">
          <span
            className={`size-2 rounded-full ${peer.connected ? 'bg-emerald-500' : 'bg-muted-foreground'}`}
          />
          {t(peer.connected ? 'nodeConnected' : 'nodeDisconnected')}
        </span>
        {peer.health?.transport && (
          <span className="max-w-36 text-xs text-muted-foreground">
            {peer.connected ? mode : t('nodeLastMode', { mode })}
          </span>
        )}
      </div>
    )
  }
  function elapsed(peer: Peer) {
    const last = Date.parse(peer.health?.last_disconnected_at ?? '')
    return duration(
      peer.connected
        ? peer.health?.connected_duration_ms
        : Number.isFinite(last) && last <= Date.now()
          ? Date.now() - last
          : null,
      2,
    )
  }
  const metrics = [
    {
      id: 'rtt',
      header: t('nodeRtt'),
      value: (p: Peer) => ms(p.connected ? p.health?.rtt_ms : null),
    },
    { id: 'elapsed', header: t('nodeElapsed'), value: elapsed },
    {
      id: 'drops',
      header: t('nodeDrops'),
      value: (p: Peer) =>
        p.health?.disconnect_count.toLocaleString(locale) ?? '—',
    },
  ]
  const columns: DataTableColumnDef<Peer>[] = [
    {
      id: 'peer',
      header: t('nodePeersTitle'),
      cell: ({ row }) => identity(row.original),
    },
    {
      id: 'status',
      header: t('nodeGroupStatus'),
      cell: ({ row }) => state(row.original),
    },
    ...metrics.map(({ id, header, value }) => ({
      id,
      header,
      cell: ({ row }: { row: { original: Peer } }) => value(row.original),
    })),
    { id: 'details', header: '', cell: detailCell },
  ]
  return (
    <>
      <div className="flex min-w-0 items-center gap-3 rounded-xl border bg-card p-4 text-sm">
        <Database className="size-5 shrink-0 text-muted-foreground" />
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-baseline gap-x-3">
            <strong className="truncate text-base">{hostname(status)}</strong>
            <span>{t('nodeProcessingTitle')}</span>
          </div>
          <div className="truncate text-muted-foreground">
            {[platform(status), status.runtime_version]
              .filter(Boolean)
              .join(' · ')}
          </div>
        </div>
        {details(status)}
      </div>
      <div className="min-w-0 text-sm tabular-nums">
        <DataTable
          className="w-full min-w-[54rem] table-fixed text-sm [&_td]:py-4 [&_th:first-child]:w-[32%] [&_th:last-child]:w-24 [&_td:last-child]:text-right"
          columns={columns}
          data={peers}
          getRowId={(p) => p.node_id}
          label={t('nodePeersTitle')}
          emptyLabel={t('nodePeersEmpty')}
          renderCard={(peer) => (
            <div className="grid min-w-0 gap-3 rounded-xl border bg-card p-4">
              <div className="flex items-start justify-between gap-2">
                {identity(peer)}
                {state(peer)}
              </div>
              <dl className="flex flex-wrap justify-between gap-2">
                {metrics.map((m) => (
                  <div key={m.id}>
                    <dt className="text-muted-foreground">{m.header}</dt>
                    <dd>{m.value(peer)}</dd>
                  </div>
                ))}
              </dl>
              <div className="flex justify-end">{details(peer)}</div>
            </div>
          )}
        />
      </div>
      {current && (
        <Dialog
          open
          onOpenChange={(open) => {
            if (!open) setSelected(null)
          }}
        >
          <DialogContent
            className="max-h-[90dvh] overflow-y-auto sm:max-w-xl"
            onCloseAutoFocus={(event) => {
              event.preventDefault()
              selected?.trigger.focus()
            }}
          >
            <DialogHeader className="min-w-0 pr-5 text-left">
              <DialogTitle className="wrap-anywhere">
                {hostname(current)}
              </DialogTitle>
              <DialogDescription className="wrap-anywhere">
                {[
                  t(current.has_database ? 'nodeProcessingTitle' : 'nodeEdge'),
                  platform(current),
                  'connected' in current
                    ? t(
                        current.connected
                          ? 'nodeConnected'
                          : 'nodeDisconnected',
                      )
                    : null,
                ]
                  .filter(Boolean)
                  .join(' · ')}
              </DialogDescription>
            </DialogHeader>
            <NodeId id={current.node_id} />
            <div className="grid gap-2 border-t pt-4 sm:grid-cols-2">
              <NodeFact
                label={t('nodeRuntimeVersion')}
                value={current.runtime_version}
              />
              <NodeFact
                label={t('nodeProtocolVersion')}
                value={current.protocol_version}
              />
              {'group_id' in current && (
                <NodeFact label={t('nodeGroupId')} value={current.group_id} />
              )}
            </div>
            {'connected' in current && <Metrics peer={current} />}
          </DialogContent>
        </Dialog>
      )}
    </>
  )
}

function NodeId({ id }: { id: string }) {
  const { t } = useLocale()
  const { notifySuccess, notifyApiError } = useNotifier()
  return (
    <div className="flex min-w-0 items-center gap-1">
      <code className="break-all text-sm">{id}</code>
      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        aria-label={`${t('copy')} ${t('nodeId')} ${id}`}
        onClick={() =>
          void copyText(id).then(
            () => notifySuccess(t('copied')),
            notifyApiError,
          )
        }
      >
        <Copy />
      </Button>
    </div>
  )
}

function useTimeUnits() {
  const { t, locale } = useLocale()
  const ms = (value?: number | null) =>
    value == null ? '—' : `${value.toLocaleString(locale)} ${t('nodeMs')}`
  function duration(value?: number | null, limit = 4) {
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
      if (parts.length === limit) break
      seconds %= size
    }
    return parts.join(' ')
  }
  return { ms, duration }
}

function Metrics({ peer }: { peer: Peer }) {
  const { t, locale } = useLocale()
  const { ms, duration } = useTimeUnits()
  const transportLabel = useTransportLabel()
  const h = peer.health
  function timestamp(value?: string | null) {
    const date = new Date(value ?? '')
    return Number.isNaN(date.getTime()) ? '—' : date.toLocaleString(locale)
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
    <>
      <div className="grid gap-3 border-t pt-4 tabular-nums sm:grid-cols-2">
        <NodeFact
          label={t(peer.connected ? 'nodeTransport' : 'nodeLastTransport')}
          value={transportLabel(h?.transport)}
        />
        <NodeFact
          label={t('nodeConnectedAt')}
          value={timestamp(peer.connected_at)}
        />
        <NodeFact
          label={t('nodeDuration')}
          value={duration(h?.connected_duration_ms)}
        />
        {peer.connected && (
          <>
            <NodeFact label={t('nodeRtt')} value={ms(h?.rtt_ms)} />
            <NodeFact
              label={t('nodeRx')}
              value={duration(h?.last_received_age_ms)}
            />
            <NodeFact
              label={t('nodeQueue')}
              value={
                h?.send_queue_used == null
                  ? '—'
                  : `${h.send_queue_used.toLocaleString(locale)} / 256`
              }
            />
          </>
        )}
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
          value={timestamp(h?.last_disconnected_at)}
        />
        <NodeFact label={t('nodeGap')} value={duration(h?.reconnect_gap_ms)} />
      </div>
      {!!h?.indirect_origins.length && (
        <div className="grid min-w-0 gap-3 border-t pt-4 text-sm">
          <strong>{t('nodeSeen')}</strong>
          {h.indirect_origins.map((origin) => (
            <div className="min-w-0 wrap-anywhere" key={origin.node_id}>
              <div>
                {[hostname(origin), platform(origin)]
                  .filter(Boolean)
                  .join(' · ')}
              </div>
              <span className="text-muted-foreground">
                {t('nodeObservedAt')} · {timestamp(origin.last_seen_at)}
              </span>
              <NodeFact
                label={t('nodeLastTransport')}
                value={transportLabel(origin.transport)}
              />
              <NodeId id={origin.node_id} />
            </div>
          ))}
        </div>
      )}
    </>
  )
}

function NodeFact({ label, value }: { label: string; value: string }) {
  return (
    <div className="text-sm wrap-anywhere">
      <div className="text-muted-foreground">{label}</div>
      {value}
    </div>
  )
}
