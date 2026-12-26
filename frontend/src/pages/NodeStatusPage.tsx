import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from 'react'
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
import { NodeMenu } from '@/components/nodes/NodeMenu'
import { NodeRoutingPolicyDialog } from '@/components/nodes/NodeRoutingPolicyDialog'
import { canonicalNodeId } from '@/components/nodes/useNodeRoutingPolicy'
import { copyText } from '@/lib/clipboard'
import { useLocale } from '@/lib/i18n'
import { useNotifier } from '@/lib/notifier'
import { useSessionStore } from '@/lib/session'
import '@/components/nodes/pipeline.css'

export type Machine = {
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
      case 'serial':
        return t('nodeSerial')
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
      ['websocket', 'http_polling', 'serial'].includes(
        l.sample?.transport ?? '',
      )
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
      {h?.transport !== 'serial' && (
        <Fact label={t('nodeConfiguredTransport')}>
          {h?.configured_transport === 'auto'
            ? t('nodeAuto')
            : h?.configured_transport === 'websocket'
              ? 'WebSocket'
              : h?.configured_transport === 'http_polling'
                ? t('nodePolling')
                : t('nodeUnknown')}
        </Fact>
      )}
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
      <Fact label={t('nodeRoutingAvailability')}>
        {link.state !== 'current'
          ? t('nodeRoutingEligibilityUnknown')
          : h?.routing_eligible === true
            ? t('nodeRoutingEligible')
            : h?.routing_eligible === false
              ? t('nodeRoutingNotEligible')
              : t('nodeRoutingEligibilityUnknown')}
      </Fact>
      <Fact label={t('nodeLastSelected')}>
        {link.state !== 'current'
          ? t('nodeUnknown')
          : h?.last_selected_by_source === true
            ? t('nodeYes')
            : h?.last_selected_by_source === false
              ? t('nodeNo')
              : t('nodeUnknown')}
      </Fact>
      <Fact label={t('nodeDispatched')}>
        {link.state === 'current' ? number(h?.dispatched_requests) : '—'}
      </Fact>
      <Fact label={t('nodeLinkGeneration')}>{h?.link_generation ?? '—'}</Fact>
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
  const isAdmin = useSessionStore((state) => state.me?.is_admin === true)
  const [selected, select] = useState('')
  const [routingTarget, setRoutingTarget] = useState<{
    machine: Machine
    trigger: HTMLElement | null
  } | null>(null)
  const trigger = useRef<HTMLButtonElement>(null)
  const peers = [
    ...(status?.peers ?? []),
    ...(status?.disconnected_peers ?? []),
  ]
  const machines = new Map<string, Machine>()
  const nodeOrder: string[] = []
  function registerMachine(m: Machine) {
    const id = canonicalNodeId(m.node_id)
    const existing = machines.get(id)
    if (!existing) {
      machines.set(id, m)
      nodeOrder.push(id)
      return
    }
    machines.set(id, {
      ...existing,
      machine: existing.machine ?? m.machine,
      runtime_version: existing.runtime_version ?? m.runtime_version,
      protocol_version: existing.protocol_version ?? m.protocol_version,
      has_database: existing.has_database || m.has_database,
    })
  }
  if (status) registerMachine(status)
  for (const p of peers) registerMachine(p)
  for (const p of peers) {
    for (const r of p.health?.reported_links ?? []) {
      registerMachine({ ...r, runtime_version: r.sample.runtime_version })
    }
  }
  const edgeMap = new Map<string, Link>()
  function addLink(l: Link) {
    const fromId = canonicalNodeId(l.from.node_id)
    const toId = canonicalNodeId(l.to.node_id)
    if (fromId === toId) return
    const key = `${fromId}:${toId}`
    const rank = (state: Link['state']) =>
      state === 'current'
        ? 3
        : state === 'offline'
          ? 2
          : state === 'past'
            ? 1
            : 0
    const existing = edgeMap.get(key)
    if (!existing || rank(l.state) > rank(existing.state)) {
      edgeMap.set(key, l)
      return
    }
    if (rank(l.state) === rank(existing.state)) {
      const incoming = l.observed ?? l.connected ?? ''
      const current = existing.observed ?? existing.connected ?? ''
      if (incoming > current) edgeMap.set(key, l)
    }
  }
  if (status) {
    peers.forEach((p, i) => {
      const active = i < status.peers.length
      const peerMachine = machines.get(canonicalNodeId(p.node_id)) ?? p
      for (const r of p.health?.reported_links ?? []) {
        const until = reportDeadline(r.reported_at)
        const from =
          machines.get(canonicalNodeId(r.node_id)) ??
          ({ ...r, runtime_version: r.sample.runtime_version } as Machine)
        addLink({
          from,
          to: peerMachine,
          sample: r.sample,
          observed: r.reported_at,
          forwarded: p.health.indirect_origins?.find(
            (o) => canonicalNodeId(o.node_id) === canonicalNodeId(r.node_id),
          )?.last_seen_at,
          state: !Number.isFinite(until)
            ? 'unknown'
            : active && r.current && props.now < until
              ? 'current'
              : 'past',
        })
      }
      addLink({
        from: peerMachine,
        to: status,
        sample: p.health,
        connected: p.connected_at,
        state: active ? 'current' : 'offline',
      })
    })
  }
  const edgeList = [...edgeMap.values()]
  const adjacency = new Map<string, Set<string>>()
  for (const l of edgeList) {
    const left = canonicalNodeId(l.from.node_id)
    const right = canonicalNodeId(l.to.node_id)
    if (!adjacency.has(left)) adjacency.set(left, new Set())
    if (!adjacency.has(right)) adjacency.set(right, new Set())
    adjacency.get(left)?.add(right)
    adjacency.get(right)?.add(left)
  }
  function candidatesFor(source: Machine) {
    const sourceId = canonicalNodeId(source.node_id)
    const neighbors = [...(adjacency.get(sourceId) ?? [])]
    if (!neighbors.length || !status) return []
    const statusId = canonicalNodeId(status.node_id)
    if (sourceId === statusId) return neighbors
    const dbIds = [...machines.entries()]
      .filter(([, m]) => m.has_database === true)
      .map(([id]) => id)
    const roots = dbIds.length ? dbIds : [statusId]
    const depth = new Map<string, number>(roots.map((id) => [id, 0]))
    const queue = [...roots]
    while (queue.length) {
      const current = queue.shift()!
      const nextDepth = (depth.get(current) ?? 0) + 1
      for (const next of adjacency.get(current) ?? []) {
        if (!depth.has(next)) {
          depth.set(next, nextDepth)
          queue.push(next)
        }
      }
    }
    const sourceDepth = depth.get(sourceId)
    if (sourceDepth == null) return neighbors
    return neighbors.filter((id) => {
      const d = depth.get(id)
      return d != null && d < sourceDepth
    })
  }
  const links = edgeMap
  const nameCounts = new Map<string, number>()
  for (const m of machines.values()) {
    const name = hostname(m)
    nameCounts.set(name, (nameCounts.get(name) ?? 0) + 1)
  }
  function shortId(m: Machine) {
    const id = canonicalNodeId(m.node_id)
    return `${id.slice(0, 5)}…${id.slice(-6)}`
  }
  function displayName(m: Machine) {
    const name = hostname(m)
    return (nameCounts.get(name) ?? 0) > 1 ? `${name} (${shortId(m)})` : name
  }
  function machine(n: Machine) {
    const merged = machines.get(canonicalNodeId(n.node_id)) ?? n
    const db = merged.has_database
    const Icon = db ? Database : Server
    const routable = merged.has_database !== true && isAdmin
    return (
      <NodeMenu
        label={hostname(merged)}
        routable={routable}
        onDetails={(el) => {
          trigger.current = el as HTMLButtonElement | null
          select(canonicalNodeId(merged.node_id))
        }}
        onRouting={(el) => setRoutingTarget({ machine: merged, trigger: el })}
      >
        <button
          data-node-main="true"
          data-node-id={canonicalNodeId(merged.node_id)}
          className={`machine flex items-center gap-2 rounded-lg border px-3 py-3 pr-9 text-left shadow-sm hover:bg-accent ${db ? 'border-primary/50 bg-primary/5' : 'bg-card'}`}
          title={merged.node_id}
          onClick={(e) => {
            trigger.current = e.currentTarget
            select(canonicalNodeId(merged.node_id))
          }}
        >
          <Icon className="size-4 shrink-0 text-muted-foreground" />
          <span className="min-w-0">
            <span
              className="block truncate text-sm font-semibold"
              title={hostname(merged)}
            >
              {hostname(merged)}
            </span>
            <span className="block truncate text-xs text-muted-foreground">
              {[db && 'DB', platform(merged)].filter(Boolean).join(' · ') ||
                '—'}
              {(nameCounts.get(hostname(merged)) ?? 0) > 1 && (
                <> · {shortId(merged)}</>
              )}
            </span>
          </span>
        </button>
      </NodeMenu>
    )
  }
  const { transport, duration, timestamp, rtt } = useFormats()
  function label(l: Link) {
    if (l.state === 'unknown') return t('nodeUnknown')
    return l.state === 'current'
      ? transport(l)
      : t(l.state === 'past' ? 'nodeHistory' : 'nodeGroupOffline')
  }
  const graphRef = useRef<HTMLDivElement>(null)
  type Point = { left: number; right: number; y: number }
  const [layout, setLayout] = useState<{
    width: number
    height: number
    points: Record<string, Point>
  }>({ width: 0, height: 0, points: {} })
  function measure() {
    const graph = graphRef.current
    if (!graph) return
    const base = graph.getBoundingClientRect()
    const points: Record<string, Point> = {}
    graph.querySelectorAll<HTMLElement>('[data-node-id]').forEach((el) => {
      const id = el.dataset.nodeId
      if (!id) return
      const rect = el.getBoundingClientRect()
      points[id] = {
        left: Math.round(rect.left - base.left),
        right: Math.round(rect.right - base.left),
        y: Math.round((rect.top + rect.bottom) / 2 - base.top),
      }
    })
    const next = {
      width: graph.offsetWidth,
      height: graph.offsetHeight,
      points,
    }
    setLayout((prev) =>
      JSON.stringify(prev) === JSON.stringify(next) ? prev : next,
    )
  }
  useLayoutEffect(() => {
    measure()
  })
  useEffect(() => {
    const graph = graphRef.current
    if (!graph) return
    const observer = new ResizeObserver(() => measure())
    observer.observe(graph)
    return () => observer.disconnect()
  }, [status])
  function edgeIcon(l: Link) {
    const h = l.sample
    if (l.state === 'unknown') return CircleHelp
    if (l.state === 'offline') return Unplug
    if (l.state !== 'current') return History
    if (h?.transport === 'reconnecting') return RefreshCw
    if (h?.transport === 'http_polling') return Repeat2
    if (h?.transport === 'websocket' || h?.transport === 'serial')
      return Activity
    return CircleHelp
  }
  function edgeColor(l: Link) {
    const Icon = edgeIcon(l)
    return Icon === Activity
      ? 'text-emerald-700 dark:text-emerald-400'
      : Icon === Repeat2
        ? 'text-amber-700 dark:text-amber-400'
        : Icon === RefreshCw
          ? 'text-blue-700 dark:text-blue-400'
          : 'text-muted-foreground'
  }
  const depthByNode = new Map<string, number>()
  if (status) {
    const statusId = canonicalNodeId(status.node_id)
    depthByNode.set(statusId, 0)
    const queue = [statusId]
    while (queue.length) {
      const current = queue.shift()!
      const nextDepth = (depthByNode.get(current) ?? 0) + 1
      for (const next of adjacency.get(current) ?? []) {
        if (!depthByNode.has(next)) {
          depthByNode.set(next, nextDepth)
          queue.push(next)
        }
      }
    }
  }
  const maxDepth = Math.max(0, ...depthByNode.values())
  const chipPos = new Map<string, { x: number; y: number }>()
  {
    const groups = new Map<string, Link[]>()
    for (const l of edgeList) {
      const fromId = canonicalNodeId(l.from.node_id)
      const toId = canonicalNodeId(l.to.node_id)
      if (!layout.points[fromId] || !layout.points[toId]) continue
      const groupKey = `${depthByNode.get(fromId) ?? -1}>${depthByNode.get(toId) ?? -1}`
      if (!groups.has(groupKey)) groups.set(groupKey, [])
      groups.get(groupKey)?.push(l)
    }
    const cubic = (p0: number, p1: number, p2: number, p3: number, t: number) =>
      (1 - t) ** 3 * p0 +
      3 * (1 - t) ** 2 * t * p1 +
      3 * (1 - t) * t ** 2 * p2 +
      t ** 3 * p3
    for (const group of groups.values()) {
      const sources = new Set(group.map((l) => canonicalNodeId(l.from.node_id)))
      const targets = new Set(group.map((l) => canonicalNodeId(l.to.node_id)))
      const t =
        sources.size > targets.size
          ? 0.22
          : targets.size > sources.size
            ? 0.78
            : 0.5
      const placed = group
        .map((l) => {
          const a = layout.points[canonicalNodeId(l.from.node_id)]!
          const b = layout.points[canonicalNodeId(l.to.node_id)]!
          const bend = Math.max(24, (b.left - a.right) / 2)
          const rawX = cubic(a.right, a.right + bend, b.left - bend, b.left, t)
          const lo = a.right + 64
          const hi = b.left - 64
          return {
            key: `${canonicalNodeId(l.from.node_id)}:${canonicalNodeId(l.to.node_id)}`,
            x: hi >= lo ? Math.min(Math.max(rawX, lo), hi) : rawX,
            y: cubic(a.y, a.y, b.y, b.y, t),
          }
        })
        .sort((x, y) => x.y - y.y)
      const minSep = 58
      const need = Math.max(0, (placed.length - 1) * minSep)
      const span =
        placed.length > 1 ? placed[placed.length - 1].y - placed[0].y : 0
      let cursor = placed.length
        ? placed[0].y - Math.max(0, (need - span) / 2)
        : 0
      for (const item of placed) {
        cursor = Math.max(item.y, cursor)
        chipPos.set(item.key, { x: item.x, y: cursor })
        cursor += minSep
      }
    }
  }
  function edgeChip(l: Link) {
    const fromId = canonicalNodeId(l.from.node_id)
    const toId = canonicalNodeId(l.to.node_id)
    const a = layout.points[fromId]
    const b = layout.points[toId]
    if (!a || !b) return null
    const key = `${fromId}:${toId}`
    const midX = (a.right + b.left) / 2
    const lo = a.right + 64
    const hi = b.left - 64
    const pos = chipPos.get(key) ?? {
      x: hi >= lo ? Math.min(Math.max(midX, lo), hi) : midX,
      y: (a.y + b.y) / 2,
    }
    const h = l.sample
    const past = l.state !== 'current'
    const Icon = edgeIcon(l)
    const at = l.observed ?? h?.last_disconnected_at
    const detail = past
      ? at && duration(Math.max(0, props.now - Date.parse(at)), 1)
      : rtt(l)
    return (
      <button
        key={key}
        className={`wire-chip ${edgeColor(l)}`}
        style={{ left: pos.x, top: pos.y }}
        aria-label={`${displayName(l.from)} → ${displayName(l.to)} · ${label(l)}`}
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
        {!past && h?.last_selected_by_source === true && (
          <span className="font-medium">{t('nodeLastSelected')}</span>
        )}
      </button>
    )
  }
  const columns = new Map<number, Machine[]>()
  for (const id of nodeOrder) {
    const depth = depthByNode.get(id) ?? maxDepth + 1
    if (!columns.has(depth)) columns.set(depth, [])
    columns.get(depth)?.push(machines.get(id)!)
  }
  const depths = [...columns.keys()].sort((a, b) => b - a)
  const graph = status && (
    <div className="pipeline rounded-xl border bg-muted/20 p-4">
      <div className="pipeline-scroll">
        <div
          className="pipeline-graph"
          ref={graphRef}
          style={{
            minWidth: `${depths.length * 9 + Math.max(0, depths.length - 1) * 10 + 1}rem`,
          }}
        >
          {depths.map((depth) => (
            <div className="pipeline-col" key={depth}>
              {(columns.get(depth) ?? []).map((m) => (
                <div key={m.node_id}>{machine(m)}</div>
              ))}
            </div>
          ))}
          {layout.width > 0 && (
            <svg
              className="pipeline-svg"
              width={layout.width}
              height={layout.height}
              viewBox={`0 0 ${layout.width} ${layout.height}`}
              aria-hidden="true"
            >
              {edgeList.map((l) => {
                const a = layout.points[canonicalNodeId(l.from.node_id)]
                const b = layout.points[canonicalNodeId(l.to.node_id)]
                if (!a || !b) return null
                const bend = Math.max(24, (b.left - a.right) / 2)
                const past = l.state !== 'current'
                return (
                  <path
                    key={`${canonicalNodeId(l.from.node_id)}:${canonicalNodeId(l.to.node_id)}`}
                    d={`M ${a.right} ${a.y} C ${a.right + bend} ${a.y}, ${b.left - bend} ${b.y}, ${b.left} ${b.y}`}
                    fill="none"
                    stroke="currentColor"
                    strokeWidth="2"
                    strokeDasharray={past ? '6 5' : undefined}
                    opacity={past ? 0.65 : 0.9}
                    className={edgeColor(l)}
                  />
                )
              })}
            </svg>
          )}
          {edgeList.map((l) => edgeChip(l))}
        </div>
      </div>
      <p className="pipeline-hint">{t('nodeScrollHint')}</p>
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
                  ? `${displayName(l.from)} → ${displayName(l.to)}`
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
            {n &&
              status &&
              canonicalNodeId(n.node_id) ===
                canonicalNodeId(status.node_id) && (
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
      {routingTarget && (
        <NodeRoutingPolicyDialog
          source={routingTarget.machine}
          candidateIds={candidatesFor(routingTarget.machine)}
          candidateFacts={
            new Map(
              edgeList.map((l) => [
                `${canonicalNodeId(l.from.node_id)}:${canonicalNodeId(l.to.node_id)}`,
                {
                  state: l.state,
                  lastSelected: l.sample?.last_selected_by_source ?? null,
                },
              ]),
            )
          }
          nodes={machines}
          trigger={routingTarget.trigger}
          onOpenChange={(open) => {
            if (!open) setRoutingTarget(null)
          }}
        />
      )}
    </>
  )
}
