import { useEffect, useId, useRef, type ReactNode } from 'react'
import { Button, Checkbox } from '@cloudiful/ui/controls'
import { PermissionOption } from '@cloudiful/ui/auth'
import { ChevronDown, ChevronRight, LoaderCircle } from 'lucide-react'
import { useLocale } from '@/lib/i18n'

export type ServiceChoice =
  { mode: 'service' } | { mode: 'tools'; tools: string[] }

export type CatalogState = {
  status: 'idle' | 'loading' | 'loaded' | 'error'
  tools: string[]
}

export const idleCatalog: CatalogState = { status: 'idle', tools: [] }

export function GrantAllServicesRow({
  active,
  expanded,
  disabled,
  label,
  hint,
  history,
  expandLabel,
  collapseLabel,
  onChange,
  onToggleExpanded,
  children,
}: {
  active: boolean
  expanded: boolean
  disabled: boolean
  label: string
  hint: string
  history?: ReactNode
  expandLabel: string
  collapseLabel: string
  onChange: (active: boolean) => void
  onToggleExpanded: () => void
  children: ReactNode
}) {
  const panelId = useId()
  return (
    <li className="min-w-0">
      <div className="flex min-w-0 items-center gap-2 px-3">
        <label className="flex min-h-10 min-w-0 flex-1 cursor-pointer items-start gap-2 py-1.5">
          <Checkbox
            checked={active}
            disabled={disabled}
            onChange={(event) => onChange(event.target.checked)}
          />
          <span className="grid min-w-0 gap-0.5">
            <span className="flex min-w-0 flex-wrap items-center gap-1.5">
              <span className="min-w-0 break-words font-medium">{label}</span>
              {history}
            </span>
            <span className="min-w-0 break-words text-xs text-muted-foreground">
              {hint}
            </span>
          </span>
        </label>
        <div className="flex shrink-0 items-center gap-1">
          <Button
            aria-controls={panelId}
            aria-expanded={expanded}
            aria-label={expanded ? collapseLabel : expandLabel}
            className="size-10 min-h-10 min-w-10 shrink-0 p-0"
            disabled={disabled}
            onClick={onToggleExpanded}
            type="button"
            variant="ghost"
          >
            {expanded ? (
              <ChevronDown aria-hidden="true" className="size-4" />
            ) : (
              <ChevronRight aria-hidden="true" className="size-4" />
            )}
          </Button>
        </div>
      </div>
      {expanded && (
        <div className="border-t px-3 py-2" id={panelId}>
          {children}
        </div>
      )}
    </li>
  )
}

export function GrantServiceRow({
  service,
  choice,
  catalog,
  expanded,
  disabled,
  wholeAllowed = true,
  showModeActions = false,
  history,
  onChange,
  onToggleExpanded,
  onLoadTools,
}: {
  service: { server_id: string; name: string }
  choice: ServiceChoice | null
  catalog: CatalogState
  expanded: boolean
  disabled: boolean
  wholeAllowed?: boolean
  showModeActions?: boolean
  history?: ReactNode
  onChange: (choice: ServiceChoice | null) => void
  onToggleExpanded: () => void
  onLoadTools: () => void
}) {
  const { t } = useLocale()
  const panelId = useId()
  const checkboxRef = useRef<HTMLInputElement>(null)
  const whole = choice?.mode === 'service'
  const selectedTools = choice?.mode === 'tools' ? choice.tools : []
  const mixed = choice?.mode === 'tools' && choice.tools.length > 0
  const allCurrentTools =
    choice?.mode === 'tools' &&
    catalog.status === 'loaded' &&
    catalog.tools.length > 0 &&
    catalog.tools.every((tool) => selectedTools.includes(tool))
  const summary = whole
    ? t('grantWholeService')
    : mixed
      ? selectedTools.length === 1
        ? t('grantToolCountOne')
        : t('grantToolCount', { count: selectedTools.length })
      : null

  useEffect(() => {
    if (checkboxRef.current) checkboxRef.current.indeterminate = mixed
  }, [mixed])

  function toggleTool(tool: string, checked: boolean) {
    if (choice?.mode === 'service') {
      const remaining = catalog.tools.filter((name) => name !== tool)
      onChange(
        remaining.length > 0 ? { mode: 'tools', tools: remaining } : null,
      )
      return
    }
    const current = choice?.mode === 'tools' ? choice.tools : []
    const next = checked
      ? current.includes(tool)
        ? current
        : [...current, tool]
      : current.filter((name) => name !== tool)
    onChange(next.length > 0 ? { mode: 'tools', tools: next } : null)
  }

  return (
    <li className="min-w-0">
      <div className="flex min-w-0 items-center gap-2 px-3">
        <label className="flex min-h-10 min-w-0 flex-1 cursor-pointer items-center gap-2 py-1.5">
          <Checkbox
            checked={whole}
            disabled={disabled}
            onChange={() => {
              if (whole || mixed) onChange(null)
              else if (wholeAllowed) onChange({ mode: 'service' })
              else onChange({ mode: 'tools', tools: [...catalog.tools] })
            }}
            ref={checkboxRef}
          />
          <span className="grid min-w-0 gap-0.5">
            <span className="min-w-0 break-words font-medium">
              {service.name}
            </span>
            {history}
          </span>
        </label>
        <div className="flex shrink-0 items-center gap-1">
          {summary && (
            <span className="text-right text-xs text-muted-foreground sm:text-sm">
              {summary}
            </span>
          )}
          <Button
            aria-controls={panelId}
            aria-expanded={expanded}
            aria-label={t(
              expanded ? 'grantCollapseTools' : 'grantExpandTools',
              { name: service.name },
            )}
            className="size-10 min-h-10 min-w-10 shrink-0 p-0"
            disabled={disabled}
            onClick={onToggleExpanded}
            type="button"
            variant="ghost"
          >
            {expanded ? (
              <ChevronDown aria-hidden="true" className="size-4" />
            ) : (
              <ChevronRight aria-hidden="true" className="size-4" />
            )}
          </Button>
        </div>
      </div>
      {expanded && (
        <div className="border-t px-3 py-2" id={panelId}>
          {showModeActions && catalog.status === 'loaded' && (
            <div className="flex flex-wrap gap-2 pb-2">
              <Button
                disabled={disabled || !!allCurrentTools}
                onClick={() =>
                  onChange({ mode: 'tools', tools: [...catalog.tools] })
                }
                type="button"
                variant="outline"
              >
                {t('grantSelectAllCurrentTools')}
              </Button>
              {wholeAllowed && choice?.mode === 'tools' && (
                <Button
                  disabled={disabled}
                  onClick={() => onChange({ mode: 'service' })}
                  type="button"
                  variant="outline"
                >
                  {t('grantWholeService')}
                </Button>
              )}
            </div>
          )}
          {catalog.status === 'loading' && (
            <p className="flex items-center gap-2 text-sm" role="status">
              <LoaderCircle
                aria-hidden="true"
                className="size-4 animate-spin"
              />
              {t('loadingTools')}
            </p>
          )}
          {catalog.status === 'error' && (
            <div className="flex flex-wrap items-center gap-2">
              <p className="text-sm text-destructive" role="alert">
                {t('grantToolsLoadFailed')}
              </p>
              <Button
                disabled={disabled}
                onClick={onLoadTools}
                type="button"
                variant="outline"
              >
                {t('retry')}
              </Button>
            </div>
          )}
          {catalog.status === 'loaded' &&
            (catalog.tools.length === 0 ? (
              <p className="text-sm text-muted-foreground">{t('mcpNoTools')}</p>
            ) : (
              <fieldset className="min-w-0 border-0 p-0">
                <legend className="sr-only">{t('grantSpecificTools')}</legend>
                <div className="grid min-w-0 gap-0.5">
                  {catalog.tools.map((tool) => (
                    <PermissionOption
                      key={tool}
                      checked={whole || selectedTools.includes(tool)}
                      disabled={disabled}
                      onChange={(event) =>
                        toggleTool(tool, event.target.checked)
                      }
                    >
                      <span className="min-w-0 break-all font-mono text-sm">
                        {tool}
                      </span>
                    </PermissionOption>
                  ))}
                </div>
              </fieldset>
            ))}
        </div>
      )}
    </li>
  )
}
