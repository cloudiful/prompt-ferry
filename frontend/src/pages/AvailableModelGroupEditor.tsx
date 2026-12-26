import { type ReactNode, useRef, useState } from 'react'
import { useForm, useStore } from '@tanstack/react-form'
import { Button, Input, Select } from '@cloudiful/ui/controls'
import {
  ArrowDown,
  ArrowUp,
  Check,
  ChevronLeft,
  ChevronRight,
  GripVertical,
  Pencil,
  Plus,
  Trash2,
} from 'lucide-react'
import { HeaderActions } from '@/components/layout/HeaderActions'
import type {
  AvailableModel,
  ModelCatalogSettings,
  ModelDisplayGroup,
} from '@/generated/admin-api'
import { useLocale } from '@/lib/i18n'
import { pageChange, type TablePageChange } from '@/models/pagination'
import { useModelGroupEditor, validateGroups } from '@/pages/ModelCatalogDialog'

type EditorProps = {
  models: AvailableModel[]
  pagination: {
    first: number
    rows: number
    total: number
    onChange: (page: TablePageChange) => void
  }
  loadingPage: boolean
  retryPage?: () => Promise<unknown>
  close: () => void
}

const iconClass =
  'size-8 min-h-8 min-w-8 shrink-0 p-0 text-muted-foreground enabled:hover:bg-muted enabled:hover:text-foreground pointer-coarse:size-10'

export function AvailableModelGroupEditor(props: EditorProps) {
  const { t } = useLocale()
  const editor = useModelGroupEditor()
  if (!editor.settings)
    return (
      <div className="flex flex-wrap items-center gap-2 text-sm">
        {editor.error ? (
          <>
            <span role="alert" className="text-destructive wrap-anywhere">
              {editor.error}
            </span>
            <Button
              variant="outline"
              loading={editor.loading}
              onClick={editor.retry}
            >
              {t('retry')}
            </Button>
          </>
        ) : (
          <span role="status">{t('loading')}</span>
        )}
        <HeaderActions>
          <Button variant="outline" onClick={props.close}>
            {t('cancel')}
          </Button>
        </HeaderActions>
      </div>
    )
  return <GroupBoard {...props} {...editor} settings={editor.settings} />
}

function SourcePager({
  pagination: { first, rows, total, onChange },
}: Pick<EditorProps, 'pagination'>) {
  const { t } = useLocale()
  if (total <= rows && !first) return null
  const page = Math.floor(first / rows) + 1
  return (
    <footer className="flex items-center justify-center gap-2 border-t px-2 py-1 text-xs text-muted-foreground tabular-nums">
      <Button
        variant="ghost"
        className={iconClass}
        aria-label={t('paginationPrevious')}
        disabled={!first}
        onClick={() => onChange(pageChange(page - 1, rows))}
      >
        <ChevronLeft className="size-4" />
      </Button>
      <span>
        {page} / {Math.ceil(total / rows)}
      </span>
      <Button
        variant="ghost"
        className={iconClass}
        aria-label={t('paginationNext')}
        disabled={first + rows >= total}
        onClick={() => onChange(pageChange(page + 1, rows))}
      >
        <ChevronRight className="size-4" />
      </Button>
    </footer>
  )
}

function GroupBoard({
  models,
  pagination,
  loadingPage,
  retryPage,
  close,
  pending,
  error,
  saveGroups,
  settings,
}: EditorProps &
  ReturnType<typeof useModelGroupEditor> & { settings: ModelCatalogSettings }) {
  const { t } = useLocale()
  const [snapshot] = useState(settings)
  const [validation, setValidation] =
    useState<ReturnType<typeof validateGroups>>(null)
  const [removed, setRemoved] = useState<string[]>([])
  const [selected, setSelected] = useState<string | null>(null)
  const [editing, setEditing] = useState<number | null>(null)
  const dragging = useRef<string | null>(null)
  const [target, setTarget] = useState<number | null>(null)
  const nameInput = useRef<HTMLInputElement>(null)
  const pencils = useRef<Array<HTMLButtonElement | null>>([])
  const selectedRow = useRef<HTMLButtonElement>(null)
  const form = useForm({
    defaultValues: { groups: snapshot.display_groups ?? [] },
    onSubmit: async ({ value }) => {
      const next = value.groups.map((group) => ({
        ...group,
        name: group.name.trim(),
      }))
      const problem = validateGroups(next, t)
      setValidation(problem)
      if (problem) {
        editName(problem.index)
        return
      }
      if (await saveGroups(snapshot, next)) close()
    },
  })
  const groups = useStore(form.store, (state) => state.values.groups)
  const assigned = new Set(groups.flatMap((group) => group.model_ids))
  const ungrouped = [
    ...new Set([...models.map((model) => model.id), ...removed]),
  ].filter((id) => !assigned.has(id))

  function update(next: ModelDisplayGroup[]) {
    setValidation(null)
    form.setFieldValue('groups', next)
  }

  function editName(index: number) {
    setEditing(index)
    requestAnimationFrame(() => nameInput.current?.focus())
  }

  function addGroup() {
    update([...groups, { name: '', model_ids: [] }])
    editName(groups.length)
  }

  function finishName(index: number) {
    setEditing(null)
    requestAnimationFrame(() => pencils.current[index]?.focus())
  }

  function reorder(index: number, to: number) {
    const next = groups.slice()
    next.splice(index, 1)
    next.splice(to, 0, groups[index])
    update(next)
    finishName(to)
  }

  function move(id: string, destination: number, position?: number) {
    if (pending) return
    const next = groups.map((group) => ({
      ...group,
      model_ids: group.model_ids.filter((model) => model !== id),
    }))
    if (destination === -1)
      setRemoved((previous) => Array.from(new Set([...previous, id])))
    else {
      const ids = next[destination].model_ids
      ids.splice(position ?? ids.length, 0, id)
    }
    update(next)
    if (selected === id)
      requestAnimationFrame(() => selectedRow.current?.focus())
  }

  function section(index: number, ids: string[], title: ReactNode) {
    const source = index === -1
    return (
      <section
        key={index}
        className={`min-w-0 rounded-lg border bg-card ${target === index ? 'border-primary ring-2 ring-primary/30' : ''}`}
        onDragOver={(event) => {
          if (!dragging.current || pending) return
          event.preventDefault()
          event.dataTransfer.dropEffect = 'move'
          setTarget(index)
        }}
        onDragLeave={(event) => {
          if (!(
            event.relatedTarget instanceof Node &&
            event.currentTarget.contains(event.relatedTarget)
          ))
            setTarget(null)
        }}
        onDrop={(event) => {
          const id = dragging.current
          if (!id) return
          event.preventDefault()
          dragging.current = null
          setTarget(null)
          const slot = (event.target as Element).closest<HTMLElement>(
            '[data-slot-index]',
          )?.dataset.slotIndex
          move(id, index, slot === undefined ? undefined : Number(slot))
        }}
      >
        <header className="flex min-h-11 items-center gap-1 rounded-t-lg border-b bg-muted/30 py-1 pr-1.5 pl-3">
          {title}
        </header>
        {validation?.index === index && (
          <div
            role="alert"
            className="px-3 py-2 text-destructive wrap-anywhere"
          >
            {validation.message}
          </div>
        )}
        <div
          className={`max-h-[42dvh] divide-y divide-border/60 overflow-y-auto rounded-b-lg @min-[40rem]:max-h-[65dvh] ${target === index ? 'bg-primary/10' : ''}`}
        >
          {source && loadingPage ? (
            <div role="status" className="p-3 text-muted-foreground">
              {t('loading')}
            </div>
          ) : source && retryPage ? (
            <Button variant="ghost" onClick={retryPage}>
              {t('retry')}
            </Button>
          ) : (
            !ids.length && (
              <div className="px-3 py-6 text-center text-sm text-muted-foreground">
                {t('catalogDrop')}
              </div>
            )
          )}
          {ids.map((id, position) => (
            <div
              key={id}
              className={selected === id ? 'bg-accent' : ''}
              data-slot-index={position}
            >
              <Button
                ref={selected === id ? selectedRow : null}
                variant="ghost"
                className="min-h-9 w-full cursor-grab justify-start gap-2 rounded-none px-2 text-left font-normal hover:bg-muted/50 focus-visible:-outline-offset-2 active:cursor-grabbing pointer-coarse:min-h-11"
                aria-expanded={selected === id}
                onClick={() => setSelected(selected === id ? null : id)}
                draggable={!pending}
                onDragStart={(event) => {
                  dragging.current = id
                  event.dataTransfer.effectAllowed = 'move'
                  event.dataTransfer.setData('application/x-model-id', id)
                }}
                onDragEnd={() => {
                  dragging.current = null
                  setTarget(null)
                }}
              >
                <GripVertical
                  aria-hidden
                  className="size-4 shrink-0 text-muted-foreground"
                />
                <span className="min-w-0 wrap-anywhere">{id}</span>
              </Button>
              {selected === id && (
                <div className="flex items-center gap-1 px-2 pb-2">
                  <Select
                    aria-label={`${t('catalogMoveTo')}: ${id}`}
                    className="min-w-0 flex-1 text-sm"
                    value={index}
                    onChange={(event) => move(id, Number(event.target.value))}
                  >
                    <option value={-1}>{t('catalogUngrouped')}</option>
                    {groups.map((group, i) => (
                      <option value={i} key={i}>
                        {i + 1}. {group.name || t('catalogGroupName')}
                      </option>
                    ))}
                  </Select>
                  {!source && (
                    <>
                      <Button
                        variant="ghost"
                        className={iconClass}
                        aria-label={t('catalogEarlier')}
                        disabled={position === 0}
                        onClick={() => move(id, index, position - 1)}
                      >
                        <ArrowUp className="size-4" />
                      </Button>
                      <Button
                        variant="ghost"
                        className={iconClass}
                        aria-label={t('catalogLater')}
                        disabled={position === ids.length - 1}
                        onClick={() => move(id, index, position + 1)}
                      >
                        <ArrowDown className="size-4" />
                      </Button>
                    </>
                  )}
                </div>
              )}
            </div>
          ))}
        </div>
        {source && !loadingPage && <SourcePager pagination={pagination} />}
      </section>
    )
  }

  function heading(name: string, count: number) {
    return (
      <>
        <h2 className="min-w-0 font-semibold wrap-anywhere">{name}</h2>
        <span className="mr-auto ml-1 text-xs text-muted-foreground tabular-nums">
          {count}
        </span>
      </>
    )
  }

  return (
    <fieldset
      disabled={pending}
      className="@container grid min-w-0 grid-cols-1 gap-3 text-sm"
    >
      <HeaderActions>
        <div className="flex items-center gap-1.5 text-sm">
          <Button variant="outline" disabled={pending} onClick={addGroup}>
            <Plus className="size-4" />
            {t('catalogNewGroup')}
          </Button>
          <Button variant="ghost" disabled={pending} onClick={close}>
            {t('cancel')}
          </Button>
          <Button loading={pending} onClick={() => form.handleSubmit()}>
            {t('save')}
          </Button>
        </div>
      </HeaderActions>
      {error && (
        <div role="alert" className="text-destructive wrap-anywhere">
          {error}
        </div>
      )}
      <p className="text-sm text-muted-foreground">{t('catalogGroupHint')}</p>
      <div
        className={`grid grid-cols-1 items-start gap-3 @min-[40rem]:grid-cols-2 ${groups.length > 1 ? '@min-[58rem]:grid-cols-[31%_minmax(0,1fr)]' : ''}`}
      >
        {section(
          -1,
          ungrouped,
          heading(t('catalogUngrouped'), ungrouped.length),
        )}
        <div
          className={`grid min-w-0 grid-cols-1 items-start gap-3 ${groups.length > 1 ? '@min-[58rem]:grid-cols-2' : ''}`}
        >
          {!groups.length && (
            <Button
              variant="outline"
              className="min-h-20 border-dashed text-muted-foreground"
              onClick={addGroup}
            >
              <Plus className="size-4" />
              {t('catalogNewGroup')}
            </Button>
          )}
          {groups.map((group, index) =>
            section(
              index,
              group.model_ids,
              <>
                {editing === index ? (
                  <>
                    <Input
                      ref={nameInput}
                      className="min-h-8 min-w-0 flex-1"
                      placeholder={t('catalogGroupName')}
                      aria-label={`${t('catalogGroupName')} ${index + 1}`}
                      aria-invalid={validation?.index === index}
                      value={group.name}
                      onKeyDown={(event) => {
                        if (
                          event.key === 'Enter' &&
                          !event.nativeEvent.isComposing
                        )
                          finishName(index)
                      }}
                      onChange={(event) =>
                        update(
                          groups.map((item, i) =>
                            i === index
                              ? { ...item, name: event.target.value }
                              : item,
                          ),
                        )
                      }
                    />
                    <Button
                      variant="ghost"
                      className={iconClass}
                      aria-label={t('close')}
                      onClick={() => finishName(index)}
                    >
                      <Check className="size-4" />
                    </Button>
                  </>
                ) : (
                  <>
                    {heading(
                      group.name.trim() || t('catalogGroupName'),
                      group.model_ids.length,
                    )}
                    <Button
                      ref={(node) => {
                        pencils.current[index] = node
                      }}
                      variant="ghost"
                      className={iconClass}
                      aria-label={`${t('edit')} ${t('catalogGroupName')} ${index + 1}`}
                      onClick={() => editName(index)}
                    >
                      <Pencil className="size-3.5" />
                    </Button>
                  </>
                )}
                {groups.length > 1 && editing !== index && (
                  <>
                    <Button
                      variant="ghost"
                      className={iconClass}
                      aria-label={`${t('catalogGroupUp')} ${index + 1}`}
                      disabled={!index}
                      onClick={() => reorder(index, index - 1)}
                    >
                      <ArrowUp className="size-4" />
                    </Button>
                    <Button
                      variant="ghost"
                      className={iconClass}
                      aria-label={`${t('catalogGroupDown')} ${index + 1}`}
                      disabled={index === groups.length - 1}
                      onClick={() => reorder(index, index + 1)}
                    >
                      <ArrowDown className="size-4" />
                    </Button>
                  </>
                )}
                {!group.model_ids.length && (
                  <Button
                    variant="ghost"
                    className={iconClass}
                    aria-label={`${t('delete')} ${index + 1}`}
                    onClick={() => {
                      setEditing(null)
                      update(groups.filter((_, i) => i !== index))
                    }}
                  >
                    <Trash2 className="size-4" />
                  </Button>
                )}
              </>,
            ),
          )}
        </div>
      </div>
    </fieldset>
  )
}
