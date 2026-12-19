import type { ReactNode } from 'react'
import { Button, Checkbox, Input, Select } from '@cloudiful/ui/controls'
import { ChevronRight, LoaderCircle, RotateCcw } from 'lucide-react'
import type { RouteCapabilities } from '@/generated/admin-api'
import { useLocale } from '@/lib/i18n'
import { useOpenRouterCatalog } from '@/lib/openrouter-catalog'
import { OpenRouterModelSelect } from '@/components/endpoints/OpenRouterModelSelect'
import {
  displayValue,
  formatTokenCount,
  routeLimit,
  type CapabilityDraft,
  type CapabilityKey,
  type RouteLimitKey,
  type useRoutePreview,
  type capabilityPatch,
} from '@/lib/route-capabilities'

type FieldKey = Exclude<CapabilityKey, 'openrouter_model'>

const labels = {
  context_length: 'routeContext',
  max_completion_tokens: 'routeOutput',
  name: 'discoveryName',
  tools: 'discoveryTools',
  reasoning: 'discoveryReason',
  input_modalities: 'discoveryInput',
  output_modalities: 'discoveryModalities',
  prompt: 'discoveryPrompt',
  completion: 'discoveryCompletion',
} as const

const advancedKeys: FieldKey[] = [
  'name',
  'tools',
  'reasoning',
  'input_modalities',
  'output_modalities',
  'prompt',
  'completion',
]

export function PreviewStatus({
  preview,
}: {
  preview: ReturnType<typeof useRoutePreview>
}) {
  const { t } = useLocale()
  if (!preview.retry) return null
  return (
    <div
      role="status"
      className="flex min-w-0 flex-wrap items-center gap-2 text-xs text-muted-foreground"
    >
      <span>
        {preview.failed ? t('routePreviewFailed') : t('routePartial')}
      </span>
      <Button
        className="min-h-7 px-2 py-0 text-xs"
        onClick={() => void preview.retry?.()}
        type="button"
        variant="outline"
      >
        {t('retry')}
      </Button>
    </div>
  )
}

function limitAria(
  t: ReturnType<typeof useLocale>['t'],
  key: RouteLimitKey,
  limit: ReturnType<typeof routeLimit>,
) {
  const label = t(key === 'context_length' ? 'routeContext' : 'routeOutput')
  if (!limit) return { label, text: t('routeLimitUnknownAria', { label }) }
  const source = limit.source === 'manual' ? t('routeManual') : t('routeAuto')
  return {
    label,
    text: t('routeLimitAria', {
      label,
      value: limit.value,
      source,
    }),
  }
}

export function RouteLimitsSummary({
  original,
  inherited,
}: {
  original?: RouteCapabilities
  inherited?: RouteCapabilities
}) {
  const { t } = useLocale()
  const context = routeLimit({ original, inherited }, 'context_length')
  const output = routeLimit({ original, inherited }, 'max_completion_tokens')
  if (!context && !output) return null
  return (
    <div className="flex min-w-0 flex-wrap items-center gap-x-1.5 text-xs">
      {context ? (
        <LimitText
          aria={limitAria(t, 'context_length', context).text}
          label={t('routeContext')}
          limit={context}
        />
      ) : null}
      {context && output ? (
        <span aria-hidden="true" className="text-muted-foreground/60">
          ·
        </span>
      ) : null}
      {output ? (
        <LimitText
          aria={limitAria(t, 'max_completion_tokens', output).text}
          label={t('routeOutputShort')}
          limit={output}
        />
      ) : null}
    </div>
  )
}

function LimitText({
  aria,
  label,
  limit,
}: {
  aria: string
  label: string
  limit: NonNullable<ReturnType<typeof routeLimit>>
}) {
  return (
    <span
      aria-label={aria}
      className={
        limit.source === 'manual' ? 'text-foreground' : 'text-muted-foreground'
      }
      title={aria}
    >
      {label} {formatTokenCount(limit.value)}
    </span>
  )
}

export function CapabilityEditor({
  original,
  inherited,
  draft,
  setDraft,
  patch,
  preview,
  disabled = false,
}: {
  original: RouteCapabilities
  inherited: RouteCapabilities
  draft: CapabilityDraft
  setDraft: (value: CapabilityDraft) => void
  patch: ReturnType<typeof capabilityPatch>
  preview: ReturnType<typeof useRoutePreview>
  disabled?: boolean
}) {
  const { t } = useLocale()
  const catalogState = useOpenRouterCatalog({ poll: false })
  const reference =
    draft.openrouter_model !== undefined
      ? draft.openrouter_model
      : (original.openrouter_model ?? null)
  const previewResult = preview.data?.[0]
  const status = previewResult?.openrouter_status ?? null

  function setReference(value: string | null): void {
    setDraft({ ...draft, openrouter_model: value })
  }

  function isManual(key: FieldKey): boolean {
    if (patch.invalid.has(key)) return true
    if (key in (patch.changes ?? {})) return patch.changes?.[key] != null
    return original[key] != null
  }

  function field(key: FieldKey) {
    const label = t(labels[key])
    const edited = draft[key] !== undefined
    const manual = isManual(key)
    const auto = displayValue(key, inherited)
    const value = draft[key] ?? (manual ? displayValue(key, original) : auto)
    const reset = () => setDraft({ ...draft, [key]: null })
    const modes = key === 'input_modalities' || key === 'output_modalities'
    const selected = value.split(',').filter(Boolean)
    const update = (text: string) => {
      if (modes || key === 'tools' || key === 'reasoning') {
        if (
          !text ||
          text.split(',').sort().join(',') === auto.split(',').sort().join(',')
        )
          return reset()
      }
      setDraft({ ...draft, [key]: text })
    }
    const limit = key === 'context_length' || key === 'max_completion_tokens'
    return (
      <div
        key={key}
        className={`grid min-w-0 content-start gap-1 ${key === 'name' ? 'sm:col-span-2' : ''}`}
      >
        <div className="flex min-h-6 min-w-0 items-end gap-1.5">
          <span className="text-xs font-medium">{label}</span>
          {manual && (
            <Button
              type="button"
              variant="ghost"
              className="size-6 min-h-6 min-w-6 shrink-0 p-0"
              aria-label={`${t('routeRestore')} ${label}`}
              title={`${t('routeRestore')}: ${auto || t('routeUnknown')}`}
              onClick={reset}
            >
              <RotateCcw className="size-3.5" />
            </Button>
          )}
        </div>
        {modes ? (
          <div
            className="flex min-h-9 min-w-0 flex-wrap items-center gap-x-2 gap-y-1"
            role="group"
            aria-label={label}
          >
            {[
              'text',
              'image',
              'audio',
              'video',
              ...(key === 'input_modalities' ? ['file'] : []),
            ].map((mode) => (
              <label key={mode} className="flex items-center gap-1 text-sm">
                <Checkbox
                  checked={selected.includes(mode)}
                  onChange={(event) => {
                    update(
                      (event.target.checked
                        ? [...selected, mode]
                        : selected.filter((v) => v !== mode)
                      ).join(','),
                    )
                  }}
                />
                {mode}
              </label>
            ))}
          </div>
        ) : key === 'tools' || key === 'reasoning' ? (
          <Select
            aria-label={label}
            className="w-full min-w-0"
            value={value}
            onChange={(event) => update(event.target.value)}
          >
            <option value="">{t('discoveryInherit')}</option>
            <option value="true">{t('discoveryYes')}</option>
            <option value="false">{t('discoveryNo')}</option>
          </Select>
        ) : (
          <Input
            aria-label={label}
            aria-invalid={patch.invalid.has(key)}
            className="w-full min-w-0"
            placeholder={limit ? t('routeHint') : t('routeUnknown')}
            value={value}
            onChange={(event) => update(event.target.value)}
            onBlur={() => {
              if (edited && !manual) reset()
            }}
          />
        )}
        {patch.invalid.has(key) && (
          <span role="alert" className="text-xs text-destructive">
            {t(limit ? 'discoveryLimit' : 'routeInvalid')}
          </span>
        )}
      </div>
    )
  }

  const modifiedCount = advancedKeys.filter(isManual).length
  const invalidAdvanced = advancedKeys.some((key) => patch.invalid.has(key))
  const retryAction = (
    <Button
      className="min-h-6 px-2 py-0 text-xs"
      onClick={() => void (preview.refetch ?? preview.retry)?.()}
      type="button"
      variant="outline"
    >
      {t('retry')}
    </Button>
  )
  const catalogRetryAction = (
    <Button
      aria-busy={catalogState.pending}
      className="min-h-6 gap-1 px-2 py-0 text-xs [&_svg]:size-3.5"
      disabled={catalogState.pending || catalogState.cooldownRemaining > 0}
      onClick={() => void catalogState.refresh('notice')}
      title={
        catalogState.cooldownRemaining > 0
          ? t('routeReferenceRateLimited', {
              seconds: catalogState.cooldownRemaining,
            })
          : undefined
      }
      type="button"
      variant="outline"
    >
      {catalogState.pending && catalogState.pendingOrigin === 'notice' ? (
        <LoaderCircle aria-hidden="true" className="animate-spin" />
      ) : null}
      {catalogState.cooldownRemaining > 0
        ? t('routeReferenceRetrySeconds', {
            seconds: catalogState.cooldownRemaining,
          })
        : t('retry')}
    </Button>
  )
  let notice: {
    error: boolean
    text: string
    actions: ReactNode
  } | null = null
  if (preview.failed) {
    notice = {
      error: true,
      text: t('routeReferencePreviewHint'),
      actions: retryAction,
    }
  } else if (status === 'catalog_unavailable') {
    notice = {
      error: true,
      text: t('routeReferenceCatalogHint'),
      actions: catalogRetryAction,
    }
  } else if (status === 'manual_missing') {
    notice = {
      error: true,
      text: t('routeReferenceMissingHint'),
      actions: (
        <>
          <Button
            className="min-h-6 px-2 py-0 text-xs"
            onClick={() => setReference(null)}
            type="button"
            variant="outline"
          >
            {t('routeReferenceUseAuto')}
          </Button>
          <Button
            className="min-h-6 px-2 py-0 text-xs"
            onClick={() => setReference('off')}
            type="button"
            variant="outline"
          >
            {t('routeReferenceUseOff')}
          </Button>
        </>
      ),
    }
  } else if (status === 'global_disabled') {
    notice = {
      error: false,
      text: t('routeReferenceGlobalHint'),
      actions: (
        <a
          className="text-primary underline underline-offset-2"
          href="/settings/requests"
          rel="noreferrer"
          target="_blank"
        >
          {t('routeReferenceOpenSettings')}
        </a>
      ),
    }
  } else if (previewResult?.incomplete) {
    notice = {
      error: false,
      text: t('routePartial'),
      actions: retryAction,
    }
  }
  if (catalogState.refreshFailed) {
    const text = t('routeReferenceRefreshFailed')
    notice = notice
      ? {
          ...notice,
          error: true,
          text: `${notice.text} · ${text}`,
        }
      : {
          error: true,
          text,
          actions: catalogRetryAction,
        }
  }

  return (
    <section
      className="grid min-w-0 gap-2"
      aria-label={t('routeCapabilitiesTitle')}
    >
      <h3 className="font-medium">{t('routeCapabilitiesTitle')}</h3>
      <div className="grid min-w-0 grid-cols-2 gap-2 sm:grid-cols-[minmax(0,2fr)_minmax(0,1fr)_minmax(0,1fr)] sm:items-start">
        <div className="col-span-2 grid min-w-0 content-start gap-1 sm:col-span-1">
          <OpenRouterModelSelect
            disabled={disabled}
            id="model-route-openrouter-reference"
            onChange={setReference}
            preview={preview}
            value={reference}
          />
          {patch.invalid.has('openrouter_model') && (
            <span role="alert" className="text-xs text-destructive">
              {t('routeInvalid')}
            </span>
          )}
        </div>
        {field('context_length')}
        {field('max_completion_tokens')}
      </div>
      {notice ? (
        <div
          className={`flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-xs ${notice.error ? 'text-destructive' : 'text-muted-foreground'}`}
          role="status"
        >
          <span>{notice.text}</span>
          {notice.actions}
        </div>
      ) : null}
      <details className="group">
        <summary className="-mx-1.5 flex min-h-7 cursor-pointer list-none items-center gap-x-2 rounded-md px-1.5 text-sm font-medium transition-colors hover:bg-muted/50 focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none [&::-webkit-details-marker]:hidden">
          <ChevronRight
            aria-hidden="true"
            className="size-4 shrink-0 text-muted-foreground transition-transform group-open:rotate-90"
          />
          <span>{t('routeMore')}</span>
          {modifiedCount > 0 ? (
            <span className="text-xs font-normal text-muted-foreground">
              {t('routeMoreModified', { count: modifiedCount })}
            </span>
          ) : null}
          {invalidAdvanced ? (
            <span className="text-xs font-normal text-destructive">
              {t('routeInvalid')}
            </span>
          ) : null}
        </summary>
        <div className="mt-2 grid min-w-0 gap-x-3 gap-y-2 sm:grid-cols-2">
          {field('name')}
          {field('tools')}
          {field('reasoning')}
          {field('input_modalities')}
          {field('output_modalities')}
          <div
            className="grid min-w-0 gap-2 sm:col-span-2"
            role="group"
            aria-label={t('routePriceCompact')}
          >
            <p className="text-xs text-muted-foreground">
              {t('routePriceCompact')}
            </p>
            <div className="grid min-w-0 gap-x-3 gap-y-2 sm:grid-cols-2">
              {field('prompt')}
              {field('completion')}
            </div>
          </div>
        </div>
      </details>
    </section>
  )
}
