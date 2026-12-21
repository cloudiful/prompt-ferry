import { useEffect, useRef, useState } from 'react'
import { ChevronDown, ChevronUp } from 'lucide-react'
import { Button, Input, Select } from '@cloudiful/ui/controls'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import type {
  NodeRoutingMode,
  NodeRoutingPolicyRequest,
} from '@/generated/admin-api'
import { formatApiError } from '@/api'
import { useLocale } from '@/lib/i18n'
import { hostname, type Machine } from '@/pages/NodeStatusPage'
import { canonicalNodeId, useNodeRoutingPolicy } from './useNodeRoutingPolicy'

type CandidateFact = {
  state: string
  lastSelected?: boolean | null
}

type Props = {
  source: Machine
  candidateIds: string[]
  candidateFacts?: ReadonlyMap<string, CandidateFact>
  nodes: Map<string, Machine>
  trigger: HTMLElement | null
  onOpenChange: (open: boolean) => void
}

export function NodeRoutingPolicyDialog({
  source,
  candidateIds,
  candidateFacts,
  nodes,
  trigger,
  onOpenChange,
}: Props) {
  const { t } = useLocale()
  const sourceId = canonicalNodeId(source.node_id)
  const { query, save, reset, isPending, pendingOrigin } =
    useNodeRoutingPolicy(sourceId)
  const [mode, setMode] = useState<NodeRoutingMode>('auto')
  const [order, setOrder] = useState<string[]>([])
  const [weights, setWeights] = useState<Record<string, string>>({})
  const [ready, setReady] = useState(false)
  const [initial, setInitial] = useState<{
    mode: NodeRoutingMode
    order: string[]
    weights: Record<string, string>
  } | null>(null)
  const [error, setError] = useState('')
  const initKeyRef = useRef('')

  const candidateIdsRef = useRef(candidateIds)
  candidateIdsRef.current = candidateIds
  const candidateKey = candidateIds.join(',')
  const dataKey = query.data
    ? JSON.stringify([
        query.data.configured,
        query.data.mode ?? 'auto',
        query.data.priority ?? [],
        query.data.weights ?? [],
      ])
    : ''
  useEffect(() => {
    const data = query.data
    if (!data || !dataKey || initKeyRef.current === dataKey) return
    const first = initKeyRef.current === ''
    const userDirty =
      !first &&
      initial !== null &&
      (mode !== initial.mode ||
        order.join(',') !== initial.order.join(',') ||
        (mode === 'weighted' &&
          order.some((id) => weights[id] !== initial.weights[id])))
    initKeyRef.current = dataKey
    if (userDirty) return
    const weightMap: Record<string, string> = {}
    for (const w of data.weights ?? []) weightMap[w.node_id] = String(w.weight)
    const merged: string[] = []
    for (const id of [
      ...(data.priority ?? []),
      ...(data.weights ?? []).map((w) => w.node_id),
      ...candidateIdsRef.current,
    ]) {
      const canonical = canonicalNodeId(id)
      if (canonical === sourceId || merged.includes(canonical)) continue
      merged.push(canonical)
      if (!(canonical in weightMap)) weightMap[canonical] = '1'
    }
    setMode(data.mode ?? 'auto')
    setOrder(merged)
    setWeights(weightMap)
    setInitial({
      mode: data.mode ?? 'auto',
      order: [...merged],
      weights: { ...weightMap },
    })
    setReady(true)
  }, [dataKey, query.data, sourceId, mode, order, weights, initial])

  useEffect(() => {
    if (!ready) return
    setOrder((prev) => {
      const fresh = candidateIds.filter(
        (id) => !prev.includes(id) && id !== sourceId,
      )
      return fresh.length ? [...prev, ...fresh] : prev
    })
    setWeights((prev) => {
      const next = { ...prev }
      let changed = false
      for (const id of candidateIds) {
        if (!(id in next)) {
          next[id] = '1'
          changed = true
        }
      }
      return changed ? next : prev
    })
  }, [candidateKey, ready, sourceId])

  const returnFocus = () => {
    if (trigger?.isConnected) trigger.focus()
  }
  function closeIfAllowed(open: boolean) {
    if (!open && isPending) return
    onOpenChange(open)
  }
  function weightInvalid(id: string) {
    const raw = weights[id] ?? ''
    if (!/^\d+$/.test(raw.trim())) return true
    const value = Number(raw)
    return !Number.isInteger(value) || value < 1 || value > 10000
  }
  const anyWeightInvalid = mode === 'weighted' && order.some(weightInvalid)
  const dirty =
    ready &&
    initial !== null &&
    (mode !== initial.mode ||
      order.join(',') !== initial.order.join(',') ||
      (mode === 'weighted' &&
        order.some((id) => weights[id] !== initial.weights[id])))
  const modeLabel = (value: NodeRoutingMode) =>
    value === 'failover'
      ? t('nodeRoutingModeFailover')
      : value === 'weighted'
        ? t('nodeRoutingModeWeighted')
        : t('nodeRoutingModeAuto')
  const savedSummary = query.isPending
    ? t('loading')
    : query.isError
      ? ''
      : query.data?.configured
        ? `${t('nodeRoutingSaved')} · ${modeLabel(query.data.mode ?? 'auto')}`
        : ''

  async function onSave() {
    setError('')
    const body: NodeRoutingPolicyRequest =
      mode === 'auto'
        ? { mode: 'auto', priority: [], weights: [] }
        : mode === 'failover'
          ? { mode: 'failover', priority: [...order], weights: [] }
          : {
              mode: 'weighted',
              priority: [],
              weights: order.map((id) => ({
                node_id: id,
                weight: Number(weights[id]),
              })),
            }
    try {
      const outcome = await save(body)
      if (outcome.executed) onOpenChange(false)
    } catch (cause) {
      setError(formatApiError(cause))
    }
  }
  async function onReset() {
    setError('')
    try {
      const outcome = await reset()
      if (outcome.executed) onOpenChange(false)
    } catch (cause) {
      setError(formatApiError(cause))
    }
  }
  function move(index: number, delta: number, name: string) {
    setError('')
    const target = index + delta
    if (target < 0 || target >= order.length) return
    setOrder((prev) => {
      const next = [...prev]
      const [item] = next.splice(index, 1)
      next.splice(target, 0, item)
      return next
    })
    const focusUp = delta < 0 ? target !== 0 : target === order.length - 1
    const label = `${t(focusUp ? 'nodeRoutingMoveUp' : 'nodeRoutingMoveDown')} ${name}`
    requestAnimationFrame(() => {
      document
        .querySelector<HTMLButtonElement>(
          `button[aria-label="${CSS.escape(label)}"]`,
        )
        ?.focus()
    })
  }

  return (
    <Dialog open onOpenChange={closeIfAllowed}>
      <DialogContent
        className="max-h-[85dvh] overflow-y-auto wrap-anywhere"
        showCloseButton={!isPending}
        onEscapeKeyDown={(event) => {
          if (isPending) event.preventDefault()
        }}
        onInteractOutside={(event) => {
          if (isPending) event.preventDefault()
        }}
        onCloseAutoFocus={(event) => {
          event.preventDefault()
          returnFocus()
        }}
      >
        <DialogHeader>
          <DialogTitle>
            {t('nodeRoutingSettings')} · {hostname(source)}
          </DialogTitle>
          <DialogDescription className={savedSummary ? undefined : 'hidden'}>
            {savedSummary}
          </DialogDescription>
        </DialogHeader>
        {query.isPending ? (
          <p className="text-sm text-muted-foreground">{t('loading')}</p>
        ) : query.isError ? (
          <div className="flex flex-wrap items-center gap-3" role="alert">
            <span className="text-sm text-destructive">
              {formatApiError(query.error)}
            </span>
            <Button
              type="button"
              variant="outline"
              className="text-sm"
              disabled={isPending}
              onClick={() => void query.refetch()}
            >
              {t('retry')}
            </Button>
          </div>
        ) : (
          <>
            <div className="grid gap-2">
              <label htmlFor="node-routing-mode" className="text-sm">
                {t('mode')}
              </label>
              <Select
                id="node-routing-mode"
                value={mode}
                disabled={isPending}
                onChange={(event) => {
                  setError('')
                  setMode(event.target.value as NodeRoutingMode)
                }}
              >
                <option value="auto">{t('nodeRoutingModeAuto')}</option>
                <option value="failover">{t('nodeRoutingModeFailover')}</option>
                <option value="weighted">{t('nodeRoutingModeWeighted')}</option>
              </Select>
            </div>
            {order.length === 0 ? (
              <p className="m-0 text-sm text-muted-foreground">
                {t('nodeRoutingNoCandidates')}
              </p>
            ) : (
              <div className="grid gap-2">
                <span className="text-sm">
                  {mode === 'failover'
                    ? t('nodeRoutingPriority')
                    : mode === 'weighted'
                      ? t('nodeRoutingCandidates')
                      : t('nodeRoutingCandidates')}
                </span>
                <ul className="m-0 grid list-none gap-0 p-0">
                  {order.map((id, index) => {
                    const known = nodes.get(id)
                    const name = known
                      ? hostname(known)
                      : hostname({ node_id: id })
                    const invalid = mode === 'weighted' && weightInvalid(id)
                    const fact =
                      candidateFacts?.get(`${sourceId}:${id}`) ??
                      candidateFacts?.get(`${id}:${sourceId}`)
                    const statusText = !nodes.has(id)
                      ? t('nodeRoutingNotInTopology')
                      : fact?.state === 'offline'
                        ? t('nodeGroupOffline')
                        : fact?.state === 'past'
                          ? t('nodeHistory')
                          : fact?.state === 'current' &&
                              fact.lastSelected === true
                            ? t('nodeLastSelected')
                            : ''
                    return (
                      <li
                        key={id}
                        className="flex min-w-0 items-center gap-2 border-b border-border px-1 py-2 last:border-b-0"
                      >
                        {mode === 'failover' && (
                          <span className="w-6 shrink-0 text-sm text-muted-foreground tabular-nums">
                            {index + 1}
                          </span>
                        )}
                        <span className="min-w-0 flex-1">
                          <span className="block truncate text-sm" title={id}>
                            {name}
                          </span>
                          {statusText && (
                            <span className="block truncate text-xs text-muted-foreground">
                              {statusText}
                            </span>
                          )}
                        </span>
                        {mode === 'failover' && (
                          <span className="flex shrink-0 items-center gap-1">
                            <Button
                              type="button"
                              variant="outline"
                              className="shrink-0 px-2"
                              disabled={isPending || index === 0}
                              aria-label={`${t('nodeRoutingMoveUp')} ${name}`}
                              onClick={() => move(index, -1, name)}
                            >
                              <ChevronUp />
                            </Button>
                            <Button
                              type="button"
                              variant="outline"
                              className="shrink-0 px-2"
                              disabled={isPending || index === order.length - 1}
                              aria-label={`${t('nodeRoutingMoveDown')} ${name}`}
                              onClick={() => move(index, 1, name)}
                            >
                              <ChevronDown />
                            </Button>
                          </span>
                        )}
                        {mode === 'weighted' && (
                          <span className="flex shrink-0 items-center gap-1.5">
                            <label
                              htmlFor={`node-routing-weight-${index}`}
                              className="shrink-0 text-xs text-muted-foreground"
                            >
                              {t('nodeRoutingWeight')}
                            </label>
                            <Input
                              id={`node-routing-weight-${index}`}
                              className="w-20 shrink-0"
                              inputMode="numeric"
                              value={weights[id] ?? ''}
                              disabled={isPending}
                              aria-label={`${name} ${t('nodeRoutingWeight')}`}
                              aria-invalid={invalid}
                              onChange={(event) => {
                                setError('')
                                const next = event.target.value
                                setWeights((prev) => ({
                                  ...prev,
                                  [id]: next,
                                }))
                              }}
                            />
                          </span>
                        )}
                      </li>
                    )
                  })}
                </ul>
                {anyWeightInvalid && (
                  <p className="m-0 text-sm text-destructive" role="alert">
                    {t('nodeRoutingInvalidWeight')}
                  </p>
                )}
              </div>
            )}
          </>
        )}
        {error && (
          <p
            className="m-0 rounded-md border border-destructive/30 bg-destructive/10 px-3 py-2 text-sm text-destructive"
            role="alert"
          >
            {error}
          </p>
        )}
        <DialogFooter>
          {query.data?.configured && (
            <Button
              type="button"
              variant="outline"
              loading={pendingOrigin === 'reset'}
              disabled={isPending || !ready}
              onClick={() => void onReset()}
            >
              {t('nodeRoutingRestoreDefault')}
            </Button>
          )}
          <Button
            type="button"
            variant="outline"
            disabled={isPending}
            onClick={() => onOpenChange(false)}
          >
            {t('cancel')}
          </Button>
          <Button
            type="button"
            loading={pendingOrigin === 'save'}
            disabled={isPending || !ready || !dirty || anyWeightInvalid}
            onClick={() => void onSave()}
          >
            {t('save')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
