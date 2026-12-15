import { useRef, useState, type ReactNode } from 'react'
import {
  Copy,
  Database,
  Server,
  Activity,
  Repeat2,
  History,
  Unplug,
  RefreshCw,
  CircleHelp,
} from 'lucide-react'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import type {
  NodeMachine,
  NodeStatusResponse,
  NodeSummary,
  NodeListResponse,
  NodePeerHealth,
  NodeLinkSample,
} from '@/generated/admin-api'
import { copyText } from '@/lib/clipboard'
import { useLocale } from '@/lib/i18n'
import { useNotifier } from '@/lib/notifier'
import '@/components/nodes/pipeline.css'

type Machine = {
  node_id: string
  machine?: NodeMachine | null
  runtime_version?: string | null
  protocol_version?: string
  has_database?: boolean
}
type Link = {
  from: Machine
  to: Machine
  sample?: NodeLinkSample & Partial<NodePeerHealth>
  forwarded?: string
  observed?: string | null
  connected?: string | null
  state: 'current' | 'past' | 'offline' | 'unknown'
}
type Props = {
  status?: NodeStatusResponse
  group?: NodeSummary
  registry?: NodeListResponse
}

export function hostname(node: Machine) {
  const id = node.node_id.replace(/^node-/, '')
  return node.machine?.hostname?.trim() || `${id.slice(0, 5)}…${id.slice(-6)}`
}
function platform(node: Machine) {
  const os = node.machine?.os
  const version = node.machine?.os_version
  return os && version?.toLowerCase().includes(os.toLowerCase())
    ? version
    : [os, version].filter(Boolean).join(' ')
}
function useFormats() {
  const { t, locale } = useLocale()
  const number = (value?: number | null) => value?.toLocaleString(locale) ?? '—'
  const ms = (value?: number | null) =>
    value == null ? '—' : `${number(value)} ${t('nodeMs')}`
  function timestamp(value?: string | null) {
    return value && Number.isFinite(Date.parse(value))
      ? new Date(value).toLocaleString(locale)
      : '—'
  }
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
      if (count) parts.push(`${number(count)} ${t(unit)}`)
      if (parts.length === limit) break
      seconds %= size
    }
    return parts.join(' ') || '—'
  }
  function transport(l: Link) {
    switch (l.sample?.transport) {
      case 'websocket':
        return 'WebSocket'
      case 'http_polling':
        return t('nodePolling')
      case 'reconnecting':
        return t('nodeReconnect')
      default:
        return t('nodeUnknown')
    }
  }
  function rtt(l: Link) {
    return l.state === 'current' &&
      ['websocket', 'http_polling'].includes(l.sample?.transport ?? '')
      ? ms(l.sample?.rtt_ms)
      : '—'
  }
  function bytes(value?: number) {
    if (value == null) return '—'
    let i = 0
    while (value >= 1024 && i < 4) {
      value /= 1024
      i++
    }
    return `${number(Number(value.toFixed(2)))} ${['B', 'KiB', 'MiB', 'GiB', 'TiB'][i]}`
  }
  return { number, timestamp, duration, transport, rtt, bytes }
}
function NodeId({ id }: { id: string }) {
  const { t } = useLocale()
  const { notifySuccess, notifyApiError } = useNotifier()
  return (
    <div className="flex min-w-0 items-center gap-1">
      <code className="break-all text-sm">{id}</code>
      <Button
        variant="ghost"
        size="icon-sm"
        aria-label={`${t('copy')} ${id}`}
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
function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="text-sm wrap-anywhere">
      <div className="text-muted-foreground">{label}</div>
      {children ?? '—'}
    </div>
  )
}
function GroupFacts({ group, registry }: Props) {
  const { t } = useLocale()
  const { timestamp, number } = useFormats()
  const c = registry?.coordination
  return (
    <>
      {group && (
        <>
          <Fact label={t('nodeGroupId')}>{group.node_id}</Fact>
          <Fact label={t('nodeGroupStatus')}>
            {registry
              ? t(
                  group.status === 'online'
                    ? 'nodeGroupOnline'
                    : group.status === 'offline'
                      ? 'nodeGroupOffline'
                      : 'nodeGroupStopped',
                )
              : t('nodeUnknown')}
          </Fact>
          <Fact label={t('nodeGroupVersion')}>{group.version}</Fact>
          <Fact label={t('nodeGroupRevision')}>
            {number(group.config_applied_revision)}{' '}
            {group.config_restart_required && t('nodeGroupRestart')}
          </Fact>
          <Fact label={t('nodeGroupHeartbeat')}>
            {timestamp(group.last_heartbeat_at)}
          </Fact>
          <Fact label={t('nodeGroupStarted')}>
            {timestamp(group.started_at)}
          </Fact>
          {group.stopped_at && (
            <Fact label={t('nodeStopped')}>{timestamp(group.stopped_at)}</Fact>
          )}
        </>
      )}
      {c && (
        <Fact label={t('nodeShared')}>
          {t(
            c.shared_valkey_configured ? 'nodeConfigured' : 'nodeNotConfigured',
          )}{' '}
          ·{' '}
          {c.degraded
            ? t('nodeGroupDegraded', {
                count: c.live_node_count,
                reason: c.degraded_reason ?? c.mode,
              })
            : t('nodeGroupShared', { count: c.live_node_count, mode: c.mode })}
        </Fact>
      )}
    </>
  )
}
function Metrics({ link }: { link: Link }) {
  const { t } = useLocale()
  const { timestamp, duration, number, bytes, transport, rtt } = useFormats()
  const h = link.sample
  const directQueue = link.to.has_database && !link.observed
  return (
    <>
      <Fact label={t('nodeConfiguredTransport')}>
        {h?.configured_transport === 'auto'
          ? t('nodeAuto')
          : h?.configured_transport === 'websocket'
            ? 'WebSocket'
            : h?.configured_transport === 'http_polling'
              ? t('nodePolling')
              : t('nodeUnknown')}
      </Fact>
      <Fact label={t('nodeTransport')}>
        {h?.transport === 'http_polling' && h.configured_transport === 'auto'
          ? t('nodePollingFallback')
          : transport(link)}
      </Fact>
      {link.forwarded && (
        <Fact label={t('nodeObserved')}>{timestamp(link.forwarded)}</Fact>
      )}
      <Fact label={link.observed ? t('nodeReport') : t('nodeConnectedAt')}>
        {timestamp(link.observed ?? link.connected)}
      </Fact>
      <Fact label={t('nodeDuration')}>
        {duration(h?.connected_duration_ms)}
      </Fact>
      <Fact label={t('nodeRtt')}>{rtt(link)}</Fact>
      <Fact label={t('nodeRx')}>{duration(h?.last_received_age_ms)}</Fact>
      <Fact label={t(directQueue ? 'nodeQueue' : 'nodePendingFrames')}>
        {number(h?.send_queue_used)}
        {directQueue && h?.send_queue_used != null && ' / 256'}
      </Fact>
      <Fact label={t('nodeFrames')}>
        {number(h?.frames_in)} / {number(h?.frames_out)}
      </Fact>
      <Fact label={t('nodeBytes')}>
        {bytes(h?.bytes_in)} / {bytes(h?.bytes_out)}
      </Fact>
      {!link.observed && (
        <>
          <Fact label={t('nodeDrops')}>{number(h?.disconnect_count)}</Fact>
          <Fact label={t('nodeLastDrop')}>
            {timestamp(h?.last_disconnected_at)}
          </Fact>
          <Fact label={t('nodeGap')}>{duration(h?.reconnect_gap_ms)}</Fact>
        </>
      )}
      {h?.indirect_origins
        ?.filter((o) => !h.reported_links?.some((r) => r.node_id === o.node_id))
        .map((o) => (
          <Fact key={o.node_id} label={t('nodeObserved')}>
            {hostname(o)} · {timestamp(o.last_seen_at)}
            <NodeId id={o.node_id} />
          </Fact>
        ))}
    </>
  )
}

export function reportDeadline(reportedAt: string) {
  return Date.parse(reportedAt) + 35000
}

export function Pipeline(props: Props & { now: number; expired: boolean }) {
  const { status } = props
  const { t } = useLocale()
  const [selected, select] = useState('')
  const trigger = useRef<HTMLButtonElement>(null)
  const peers = [
    ...(status?.peers ?? []),
    ...(status?.disconnected_peers ?? []),
  ]
  const seen = new Set(peers.map((p) => p.node_id))
  const machines = new Map<string, Machine>(peers.map((p) => [p.node_id, p]))
  const links = new Map<string, Link>()
  function machine(n: Machine, compact = false) {
    const db = n.has_database
    const Icon = db ? Database : Server
    if (!machines.has(n.node_id)) machines.set(n.node_id, n)
    return (
      <button
        className={`machine flex items-center gap-2 rounded-lg border px-3 text-left shadow-sm hover:bg-accent ${compact ? 'py-1' : 'py-3'} ${db ? 'border-primary/50 bg-primary/5' : 'bg-card'}`}
        onClick={(e) => {
          trigger.current = e.currentTarget
          select(n.node_id)
        }}
      >
        <Icon className="size-4 shrink-0 text-muted-foreground" />
        <span className="min-w-0">
          <span
            className="block truncate text-sm font-semibold"
            title={hostname(n)}
          >
            {hostname(n)}
          </span>
          {!compact && (
            <span className="block truncate text-xs text-muted-foreground">
              {[db && 'DB', platform(n)].filter(Boolean).join(' · ') || '—'}
            </span>
          )}
        </span>
      </button>
    )
  }
  const { transport, duration, timestamp, rtt } = useFormats()
  function label(l: Link) {
    if (l.state === 'unknown') return t('nodeUnknown')
    return l.state === 'current'
      ? transport(l)
      : t(l.state === 'past' ? 'nodeHistory' : 'nodeGroupOffline')
  }
  function wire(l: Link) {
    const key = `${l.from.node_id}:${l.to.node_id}`
    links.set(key, l)
    const h = l.sample
    const past = l.state !== 'current'
    const Icon =
      l.state === 'unknown'
        ? CircleHelp
        : l.state === 'offline'
          ? Unplug
          : past
            ? History
            : h?.transport === 'reconnecting'
              ? RefreshCw
              : h?.transport === 'http_polling'
                ? Repeat2
                : h?.transport === 'websocket'
                  ? Activity
                  : CircleHelp
    const color =
      Icon === Activity
        ? 'text-emerald-700 dark:text-emerald-400'
        : Icon === Repeat2
          ? 'text-amber-700 dark:text-amber-400'
          : Icon === RefreshCw
            ? 'text-blue-700 dark:text-blue-400'
            : 'text-muted-foreground'
    const at = l.observed ?? h?.last_disconnected_at
    const detail = past
      ? at && duration(Math.max(0, Date.now() - Date.parse(at)), 1)
      : rtt(l)
    return (
      <div className={`wire ${color} ${past ? 'past' : ''}`}>
        <button
          className="rounded-md border bg-background px-2 py-1 text-xs hover:bg-accent"
          aria-label={`${hostname(l.from)} → ${hostname(l.to)} · ${label(l)}`}
          onClick={(e) => {
            trigger.current = e.currentTarget
            select(key)
          }}
        >
          <span className="flex items-center justify-center gap-1">
            <Icon className="size-3.5" />
            {label(l)}
          </span>
          <span className="text-muted-foreground tabular-nums">
            {detail ?? '—'}
          </span>
        </button>
      </div>
    )
  }
  const graph = status && (
    <div className="pipeline rounded-xl border bg-muted/20 p-4">
      <div className="path">
        {!!peers.length && (
          <>
            <div className="fork">
              {peers.map((p, i) => {
                const reports = p.health?.reported_links ?? []
                const active = i < status.peers.length
                return (
                  <div className="branch" key={p.node_id}>
                    {!!reports.length && (
                      <>
                        <div className="fork">
                          {reports.map((r) => {
                            const n = {
                              ...r,
                              runtime_version: r.sample.runtime_version,
                            }
                            const until = reportDeadline(r.reported_at)
                            const compact = seen.has(n.node_id)
                            seen.add(n.node_id)
                            return (
                              <div className="branch" key={n.node_id}>
                                {machine(n, compact)}
                                {wire({
                                  from: n,
                                  to: p,
                                  sample: r.sample,
                                  observed: r.reported_at,
                                  forwarded: p.health.indirect_origins?.find(
                                    (o) => o.node_id === r.node_id,
                                  )?.last_seen_at,
                                  state: !Number.isFinite(until)
                                    ? 'unknown'
                                    : active && r.current && props.now < until
                                      ? 'current'
                                      : 'past',
                                })}
                              </div>
                            )
                          })}
                        </div>
                        <span className="stem" />
                      </>
                    )}
                    {machine(p)}
                    {wire({
                      from: p,
                      to: status,
                      sample: p.health,
                      connected: p.connected_at,
                      state: active ? 'current' : 'offline',
                    })}
                  </div>
                )
              })}
            </div>
            <span className="stem" />
          </>
        )}
        {machine(status)}
      </div>
      {!peers.length && (
        <p className="mt-3 text-right text-sm text-muted-foreground">
          {t('nodePeersEmpty')}
        </p>
      )}
    </div>
  )
  const n = machines.get(selected)
  const l = links.get(selected)
  return (
    <>
      {graph}
      {!status && props.group && (
        <details className="rounded-lg border p-3 text-sm">
          <summary className="cursor-pointer">
            {t('nodeGroupId')} · {hostname(props.group)}
          </summary>
          <div className="mt-3 grid gap-3 sm:grid-cols-2">
            <GroupFacts {...props} />
          </div>
        </details>
      )}
      <Dialog
        open={!!selected}
        onOpenChange={(open) => {
          if (!open) select('')
        }}
      >
        <DialogContent
          className="max-h-[85dvh] overflow-y-auto wrap-anywhere"
          onCloseAutoFocus={(e) => {
            e.preventDefault()
            trigger.current?.focus()
          }}
        >
          <DialogHeader>
            <DialogTitle>
              {n
                ? hostname(n)
                : l
                  ? `${hostname(l.from)} → ${hostname(l.to)}`
                  : t(props.expired ? 'nodeExpired' : 'nodeUnavailable')}
            </DialogTitle>
            <DialogDescription>
              {n
                ? [
                    n.has_database ? t('nodeProcessingTitle') : t('nodeInfo'),
                    platform(n),
                  ]
                    .filter(Boolean)
                    .join(' · ')
                : l && `${t('nodeLink')} · ${label(l)}`}
            </DialogDescription>
          </DialogHeader>
          {n && <NodeId id={n.node_id} />}
          <div className="grid gap-3 border-t pt-4 sm:grid-cols-2">
            {n && (
              <>
                <Fact label={t('nodeRuntimeVersion')}>{n.runtime_version}</Fact>
                <Fact label={t('nodeProtocolVersion')}>
                  {n.protocol_version}
                </Fact>
              </>
            )}
            {n && n === status && (
              <>
                {!props.group && (
                  <Fact label={t('nodeGroupId')}>{status.group_id}</Fact>
                )}
                {status.snapshot_at && (
                  <Fact label={t('nodeObservedAt')}>
                    {timestamp(status.snapshot_at)}
                  </Fact>
                )}
                <GroupFacts {...props} />
              </>
            )}
            {l && <Metrics link={l} />}
          </div>
        </DialogContent>
      </Dialog>
    </>
  )
}
