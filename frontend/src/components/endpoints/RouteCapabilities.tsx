import { Button, Checkbox, Input, Select } from '@cloudiful/ui/controls'
import { RotateCcw } from 'lucide-react'
import type { RouteCapabilities } from '@/generated/admin-api'
import { useLocale } from '@/lib/i18n'
import {
  limits,
  displayValue,
  type CapabilityDraft,
  type CapabilityKey,
  type useRoutePreview,
  type capabilityPatch,
} from '@/lib/route-capabilities'

const labels = {
  context_length: 'discoveryContext',
  max_completion_tokens: 'discoveryOutput',
  name: 'discoveryName',
  tools: 'discoveryTools',
  reasoning: 'discoveryReason',
  input_modalities: 'discoveryInput',
  output_modalities: 'discoveryModalities',
  prompt: 'discoveryPrompt',
  completion: 'discoveryCompletion',
} as const

export function PreviewStatus({
  preview,
}: {
  preview: ReturnType<typeof useRoutePreview>
}) {
  const { t } = useLocale()
  if (preview.loading)
    return (
      <span role="status" className="text-xs">
        {t('loading')}
      </span>
    )
  if (!preview.retry) return null
  return (
    <div role="status" className="flex items-center gap-2 text-sm">
      {t('routePartial')}{' '}
      <Button type="button" variant="outline" onClick={() => preview.retry?.()}>
        {t('retry')}
      </Button>
    </div>
  )
}

export function RouteLimits({
  original,
  inherited,
}: {
  original?: RouteCapabilities
  inherited?: RouteCapabilities
}) {
  const { t } = useLocale()
  return (
    <div className="flex flex-wrap gap-x-3 gap-y-1 text-xs text-muted-foreground">
      {limits.map((key) => (
        <span key={key}>
          {t(key === 'context_length' ? 'routeContext' : 'routeOutput')}{' '}
          <strong className="font-medium text-foreground">
            {original?.[key] ?? inherited?.[key] ?? '—'}
          </strong>{' '}
          {original?.[key] != null
            ? t('routeManual')
            : inherited?.[key] != null
              ? t('routeAuto')
              : t('routeUnknown')}
        </span>
      ))}
    </div>
  )
}

export function CapabilityEditor({
  original,
  inherited,
  draft,
  setDraft,
  patch,
  preview,
}: {
  original: RouteCapabilities
  inherited: RouteCapabilities
  draft: CapabilityDraft
  setDraft: (value: CapabilityDraft) => void
  patch: ReturnType<typeof capabilityPatch>
  preview: ReturnType<typeof useRoutePreview>
}) {
  const { t } = useLocale()
  function field(key: CapabilityKey) {
    const label = t(labels[key])
    const edited = draft[key] !== undefined
    const manual =
      patch.invalid.has(key) ||
      (key in (patch.changes ?? {})
        ? patch.changes?.[key] != null
        : original[key] != null)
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
        className={`grid min-w-0 content-start gap-1 ${modes ? 'sm:col-span-2' : ''}`}
      >
        <div className="flex min-h-6 flex-wrap items-center gap-x-2">
          <span>{label}</span>
          <span className="text-xs text-muted-foreground">
            {manual ? t('routeManual') : t('routeAuto')}
          </span>
          {manual && (
            <Button
              type="button"
              variant="ghost"
              className="size-6 min-h-6 min-w-6 p-0"
              aria-label={`${t('routeRestore')} ${label}`}
              title={`${t('routeRestore')}: ${auto || t('routeUnknown')}`}
              onClick={reset}
            >
              <RotateCcw className="size-3.5" />
            </Button>
          )}
        </div>
        {modes ? (
          <div className="flex flex-wrap gap-2" role="group" aria-label={label}>
            {[
              'text',
              'image',
              'audio',
              'video',
              ...(key === 'input_modalities' ? ['file'] : []),
            ].map((mode) => (
              <label key={mode} className="flex items-center gap-1">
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
  return (
    <section className="grid min-w-0 gap-2 text-sm">
      <PreviewStatus preview={preview} />
      <div className="grid min-w-0 gap-2 sm:grid-cols-2">
        {limits.map(field)}
      </div>
      <details>
        <summary className="cursor-pointer font-medium">
          {t('routeMore')}
          {Array.from(patch.invalid).some(
            (key) =>
              key !== 'context_length' && key !== 'max_completion_tokens',
          ) && (
            <span className="ml-2 text-xs text-destructive">
              {t('routeInvalid')}
            </span>
          )}
        </summary>
        <div className="mt-2 grid min-w-0 gap-2 sm:grid-cols-2">
          {field('name')}
          {field('tools')}
          {field('reasoning')}
          {field('input_modalities')}
          {field('output_modalities')}
          <p className="text-muted-foreground sm:col-span-2">
            {t('routePrice')}
          </p>
          {field('prompt')}
          {field('completion')}
        </div>
      </details>
    </section>
  )
}
