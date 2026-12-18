import { useEffect, useId, useMemo, useRef, useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { Check, ChevronsUpDown, Search } from 'lucide-react'
import { Button, Input } from '@cloudiful/ui/controls'
import { listOpenrouterModelsOptions } from '@/generated/admin-api/@tanstack/react-query.gen'
import type { OpenRouterCatalogModel } from '@/generated/admin-api'
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from '@/components/ui/popover'
import { useLocale } from '@/lib/i18n'
import { useSessionStore } from '@/lib/session'
import {
  formatTokenCount,
  openRouterReferenceMode,
  type useRoutePreview,
} from '@/lib/route-capabilities'

type OpenRouterModelOption =
  | { key: 'auto'; kind: 'auto' }
  | { key: 'off'; kind: 'off' }
  | { key: string; kind: 'model'; model: OpenRouterCatalogModel }

type OpenRouterModelSelectProps = {
  disabled?: boolean
  id: string
  onChange: (value: string | null) => void
  preview: ReturnType<typeof useRoutePreview>
  value: string | null | undefined
}

const CATALOG_STALE_MS = 5 * 60 * 1000
const FIRST_SEARCH_RESULT = 'search:first'

export function OpenRouterModelSelect({
  disabled = false,
  id,
  onChange,
  preview,
  value,
}: OpenRouterModelSelectProps) {
  const { t } = useLocale()
  const isAdmin = useSessionStore((state) => state.me?.is_admin === true)
  const [open, setOpen] = useState(false)
  const [query, setQuery] = useState('')
  const [activeKey, setActiveKey] = useState('auto')
  const listId = useId()
  const searchId = useId()
  const triggerRef = useRef<HTMLButtonElement>(null)
  const searchRef = useRef<HTMLInputElement>(null)
  const listRef = useRef<HTMLUListElement>(null)
  const restoreFocusRef = useRef(false)

  const reference = openRouterReferenceMode(value)
  const previewResult = preview.data?.[0]
  const status = previewResult?.openrouter_status ?? null

  const catalogQuery = useQuery({
    ...listOpenrouterModelsOptions(),
    enabled: open && isAdmin,
    staleTime: CATALOG_STALE_MS,
    retry: false,
    refetchOnWindowFocus: false,
  })
  const catalog = catalogQuery.data
  const catalogLoading = open && isAdmin && catalogQuery.isPending
  const globalDisabled = catalog?.automatic === false
  const catalogFailed =
    catalogQuery.isError ||
    (catalog?.automatic === true && catalog.available === false)
  const models = catalog?.models ?? []

  const normalizedQuery = query.trim().toLocaleLowerCase()
  const matchingModels = useMemo(() => {
    if (!normalizedQuery) return models
    return models.filter((model) => {
      const modelId = model.id.toLocaleLowerCase()
      const name = (model.name || model.id).toLocaleLowerCase()
      const provider = (model.id.split('/')[0] ?? '').toLocaleLowerCase()
      return (
        name.includes(normalizedQuery) ||
        modelId.includes(normalizedQuery) ||
        provider.includes(normalizedQuery)
      )
    })
  }, [models, normalizedQuery])

  const options = useMemo(() => {
    const next: OpenRouterModelOption[] = [
      { key: 'auto', kind: 'auto' },
      { key: 'off', kind: 'off' },
      ...matchingModels.map((model): OpenRouterModelOption => ({
        key: `model:${model.id}`,
        kind: 'model',
        model,
      })),
    ]
    if (!normalizedQuery && reference.mode === 'manual') {
      const selectedId = reference.model
      if (
        !next.some(
          (option) => option.kind === 'model' && option.model.id === selectedId,
        )
      ) {
        const current = models.find((model) => model.id === selectedId)
        next.splice(2, 0, {
          key: `model:${selectedId}`,
          kind: 'model',
          model: current ?? {
            id: selectedId,
            name: selectedId,
            context_length: null,
          },
        })
      }
    }
    return next
  }, [matchingModels, models, normalizedQuery, reference.mode, reference.model])

  const activeIndex =
    activeKey === FIRST_SEARCH_RESULT
      ? normalizedQuery && matchingModels.length > 0
        ? 2
        : -1
      : options.findIndex((option) => option.key === activeKey)

  function initialActiveKey(): string {
    if (reference.mode === 'off') return 'off'
    if (reference.mode === 'manual') return `model:${reference.model}`
    return 'auto'
  }

  useEffect(() => {
    if (!open) return
    setQuery('')
    setActiveKey(initialActiveKey())
    const frame = requestAnimationFrame(() => searchRef.current?.focus())
    return () => cancelAnimationFrame(frame)
  }, [open])

  useEffect(() => {
    if (disabled) setOpen(false)
  }, [disabled])

  useEffect(() => {
    if (!open || activeIndex < 0) return
    const node = listRef.current?.querySelector<HTMLElement>(
      `[data-option-index="${activeIndex}"]`,
    )
    node?.scrollIntoView({ block: 'nearest' })
  }, [activeIndex, open, options.length])

  const autoText = (() => {
    if (preview.failed)
      return `${t('routeReferenceAuto')} · ${t('routeReferencePreviewFailed')}`
    switch (status) {
      case 'auto_matched':
        return previewResult?.openrouter_model
          ? `${t('routeReferenceAuto')} · ${previewResult.openrouter_model}`
          : t('routeReferenceAuto')
      case 'auto_no_match':
        return `${t('routeReferenceAuto')} · ${t('routeReferenceUnmatched')}`
      case 'auto_multiple':
        return `${t('routeReferenceAuto')} · ${t('routeReferenceMultiple')}`
      case 'global_disabled':
        return `${t('routeReferenceAuto')} · ${t('routeReferenceGlobalDisabled')}`
      case 'catalog_unavailable':
        return `${t('routeReferenceAuto')} · ${t('routeReferenceCatalogUnavailable')}`
      default:
        if (preview.loading)
          return `${t('routeReferenceAuto')} · ${t('routeReferenceChecking')}`
        return t('routeReferenceAuto')
    }
  })()

  const triggerLabel =
    reference.mode === 'off'
      ? t('routeReferenceOff')
      : reference.mode === 'manual'
        ? reference.model
        : autoText

  function closePopover(refocus: boolean): void {
    restoreFocusRef.current = refocus
    setOpen(false)
  }

  function choose(option: OpenRouterModelOption): void {
    if (option.kind === 'auto') onChange(null)
    else if (option.kind === 'off') onChange('off')
    else onChange(option.model.id)
    closePopover(true)
  }

  function move(delta: number): void {
    if (options.length === 0) return
    if (activeIndex < 0) {
      setActiveKey(
        delta > 0 ? options[0]!.key : options[options.length - 1]!.key,
      )
      return
    }
    const next = (activeIndex + delta + options.length) % options.length
    setActiveKey(options[next]!.key)
  }

  function moveFocusOut(backward: boolean): void {
    const trigger = triggerRef.current
    if (!trigger) return
    const root = trigger.closest('form') ?? document
    const focusables = Array.from(
      root.querySelectorAll<HTMLElement>(
        'a[href],button:not([disabled]),input:not([disabled]),select:not([disabled]),textarea:not([disabled]),[tabindex]:not([tabindex="-1"])',
      ),
    ).filter((element) => element.offsetParent !== null)
    const index = focusables.indexOf(trigger)
    const target =
      index < 0 ? trigger : (focusables[index + (backward ? -1 : 1)] ?? trigger)
    requestAnimationFrame(() => target.focus())
  }

  function handleSearchKeyDown(
    event: React.KeyboardEvent<HTMLInputElement>,
  ): void {
    if (event.nativeEvent.isComposing || event.keyCode === 229) return
    if (event.key === 'ArrowDown') {
      event.preventDefault()
      move(1)
      return
    }
    if (event.key === 'ArrowUp') {
      event.preventDefault()
      move(-1)
      return
    }
    if (event.key === 'Home') {
      event.preventDefault()
      if (options.length) setActiveKey(options[0]!.key)
      return
    }
    if (event.key === 'End') {
      event.preventDefault()
      if (options.length) setActiveKey(options[options.length - 1]!.key)
      return
    }
    if (event.key === 'Enter') {
      event.preventDefault()
      const option = activeIndex >= 0 ? options[activeIndex] : undefined
      if (option) choose(option)
      return
    }
    if (event.key === 'Escape') {
      event.preventDefault()
      event.stopPropagation()
      closePopover(true)
      return
    }
    if (event.key === 'Tab') {
      event.preventDefault()
      closePopover(false)
      moveFocusOut(event.shiftKey)
    }
  }

  const selectedOption = (option: OpenRouterModelOption): boolean => {
    if (option.kind === 'auto') return reference.mode === 'auto'
    if (option.kind === 'off') return reference.mode === 'off'
    return reference.mode === 'manual' && reference.model === option.model.id
  }

  return (
    <div className="grid min-w-0 gap-1">
      <label
        className="flex min-h-6 items-end text-xs font-medium"
        htmlFor={id}
      >
        {t('routeReference')}
      </label>
      <Popover
        open={open}
        onOpenChange={(next) => {
          if (disabled) return
          if (next) restoreFocusRef.current = false
          setOpen(next)
        }}
      >
        <PopoverTrigger asChild>
          <Button
            aria-controls={listId}
            aria-expanded={open}
            aria-haspopup="listbox"
            className="w-full min-w-0 justify-between gap-2 px-2.5 text-left text-sm font-normal"
            disabled={disabled}
            id={id}
            ref={triggerRef}
            title={triggerLabel}
            type="button"
            variant="outline"
          >
            <span className="min-w-0 truncate">{triggerLabel}</span>
            <ChevronsUpDown
              aria-hidden="true"
              className="size-3.5 shrink-0 opacity-60"
            />
          </Button>
        </PopoverTrigger>
        <PopoverContent
          align="start"
          className="w-[min(28rem,calc(100vw-2rem))] max-w-[calc(100vw-2rem)] p-2"
          collisionPadding={8}
          onCloseAutoFocus={(event) => {
            event.preventDefault()
            if (!restoreFocusRef.current) return
            restoreFocusRef.current = false
            triggerRef.current?.focus()
          }}
          onEscapeKeyDown={() => {
            restoreFocusRef.current = true
          }}
          onOpenAutoFocus={(event) => {
            event.preventDefault()
            requestAnimationFrame(() => searchRef.current?.focus())
          }}
          sideOffset={4}
        >
          <div className="relative">
            <Search
              aria-hidden="true"
              className="pointer-events-none absolute top-1/2 left-2 size-3.5 -translate-y-1/2 text-muted-foreground"
            />
            <Input
              aria-activedescendant={
                activeIndex >= 0 ? `${listId}-option-${activeIndex}` : undefined
              }
              aria-autocomplete="list"
              aria-controls={listId}
              aria-expanded={open}
              aria-label={t('routeReferenceSearchLabel')}
              autoComplete="off"
              className="w-full pl-7 text-sm"
              id={searchId}
              onChange={(event) => {
                const next = event.target.value
                setQuery(next)
                setActiveKey(
                  next.trim() === '' ? initialActiveKey() : FIRST_SEARCH_RESULT,
                )
              }}
              onKeyDown={handleSearchKeyDown}
              placeholder={t('routeReferenceSearchLabel')}
              ref={searchRef}
              role="combobox"
              spellCheck={false}
              value={query}
            />
          </div>
          <ul
            aria-busy={catalogLoading}
            aria-label={t('routeReference')}
            className="mt-2 grid max-h-[min(20rem,50dvh)] gap-0.5 overflow-y-auto overscroll-contain"
            id={listId}
            ref={listRef}
            role="listbox"
          >
            {options.map((option, index) => {
              const selected = selectedOption(option)
              return (
                <li
                  aria-selected={selected}
                  className={`grid min-w-0 cursor-pointer grid-cols-[auto_minmax(0,1fr)_auto] items-center gap-2 rounded px-2 py-1.5 text-sm ${
                    index === activeIndex
                      ? 'bg-accent text-accent-foreground'
                      : ''
                  }`}
                  data-option-index={index}
                  id={`${listId}-option-${index}`}
                  key={option.key}
                  onClick={() => choose(option)}
                  onMouseDown={(event) => event.preventDefault()}
                  onMouseEnter={() => setActiveKey(option.key)}
                  role="option"
                  title={option.kind === 'model' ? option.model.id : undefined}
                >
                  <Check
                    aria-hidden="true"
                    className={`size-3.5 shrink-0 ${
                      selected ? 'opacity-100' : 'opacity-0'
                    }`}
                  />
                  {option.kind === 'model' ? (
                    <span className="grid min-w-0 gap-0.5">
                      <span className="truncate">
                        {option.model.name || option.model.id}
                      </span>
                      {option.model.name &&
                      option.model.name !== option.model.id ? (
                        <span className="truncate text-xs text-muted-foreground">
                          {option.model.id}
                        </span>
                      ) : null}
                    </span>
                  ) : (
                    <span className="min-w-0 truncate">
                      {option.kind === 'auto'
                        ? t('routeReferenceOptionAuto')
                        : t('routeReferenceOff')}
                    </span>
                  )}
                  {option.kind === 'model' &&
                  option.model.context_length != null ? (
                    <span
                      aria-label={t('routeExactTokens', {
                        value: option.model.context_length,
                      })}
                      className="justify-self-end text-xs tabular-nums text-muted-foreground"
                      title={t('routeExactTokens', {
                        value: option.model.context_length,
                      })}
                    >
                      {formatTokenCount(option.model.context_length)}
                    </span>
                  ) : (
                    <span aria-hidden="true" />
                  )}
                </li>
              )
            })}
          </ul>
          {catalogLoading ? (
            <p
              className="px-2 pt-2 text-xs text-muted-foreground"
              role="status"
            >
              {t('routeReferenceLoading')}
            </p>
          ) : catalogFailed ? (
            <div
              className="flex flex-wrap items-center gap-2 px-2 pt-2 text-xs text-destructive"
              role="status"
            >
              <span>{t('routeReferenceLoadFailed')}</span>
              <Button
                className="min-h-6 px-2 py-0 text-xs"
                onClick={() => void catalogQuery.refetch()}
                type="button"
                variant="outline"
              >
                {t('retry')}
              </Button>
            </div>
          ) : globalDisabled ? (
            <p
              className="px-2 pt-2 text-xs text-muted-foreground"
              role="status"
            >
              {t('routeReferenceGlobalHint')}
            </p>
          ) : !catalogLoading && matchingModels.length === 0 ? (
            <p
              className="px-2 pt-2 text-xs text-muted-foreground"
              role="status"
            >
              {t('routeReferenceNoResults')}
            </p>
          ) : null}
        </PopoverContent>
      </Popover>
    </div>
  )
}
