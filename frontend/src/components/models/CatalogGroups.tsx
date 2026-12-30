import {
  createContext,
  useContext,
  useEffect,
  useId,
  useRef,
  useState,
  type ComponentProps,
  type ReactNode,
  type RefObject,
} from 'react'
import { Alert } from '@cloudiful/ui/feedback'
import { Button, Input, Textarea } from '@cloudiful/ui/controls'
import { Dialog } from '@cloudiful/ui/overlay'
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuPortal,
  ContextMenuSeparator,
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuPortal,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
  MenuTriggerButton,
  RowContextMenuTrigger,
} from '@cloudiful/ui/menu'
import {
  ArrowDown,
  ArrowUp,
  Check,
  GripVertical,
  Plus,
  Trash2,
} from 'lucide-react'
import { useLocale } from '@/lib/i18n'
import type { CatalogGroupsState, GroupDraft } from './useCatalogGroups'

const CatalogGroupsContext = createContext<CatalogGroupsState | null>(null)

export function CatalogGroupsProvider({
  value,
  children,
}: {
  value: CatalogGroupsState
  children: ReactNode
}) {
  return (
    <CatalogGroupsContext.Provider value={value}>
      {children}
    </CatalogGroupsContext.Provider>
  )
}

export function useCatalogGroupsContext() {
  return useContext(CatalogGroupsContext)
}

function useGroups() {
  const value = useContext(CatalogGroupsContext)
  if (!value) throw new Error('CatalogGroupsContext is missing')
  return value
}

const iconClass =
  'size-7 min-h-7 min-w-7 shrink-0 p-0 text-muted-foreground enabled:hover:bg-muted enabled:hover:text-foreground pointer-coarse:size-9 pointer-coarse:min-h-9 pointer-coarse:min-w-9'
const dragClass =
  'size-6 min-h-6 min-w-6 shrink-0 cursor-grab p-0 text-muted-foreground active:cursor-grabbing pointer-coarse:size-8 pointer-coarse:min-h-8 pointer-coarse:min-w-8'

function parseIds(value: string) {
  return value
    .split('\n')
    .map((line) => line.trim())
    .filter(Boolean)
}

function focusGroupFallback() {
  requestAnimationFrame(() => {
    const triggers = Array.from(
      document.querySelectorAll<HTMLElement>('[data-catalog-group-trigger]'),
    ).filter((element) => element.offsetParent !== null)
    const global = Array.from(
      document.querySelectorAll<HTMLElement>('[data-catalog-group-global]'),
    ).find((element) => element.offsetParent !== null)
    ;(triggers[0] ?? global)?.focus({ preventScroll: true })
  })
}

export function CatalogModelGrip({ id }: { id: string }) {
  const state = useContext(CatalogGroupsContext)
  const { t } = useLocale()
  if (!state?.admin || !state.ready) return null
  const dragging = state.dragging?.kind === 'model' && state.dragging.id === id
  return (
    <Button
      type="button"
      variant="ghost"
      draggable={!state.pending}
      disabled={state.pending}
      aria-label={t('catalogModelDrag', { id })}
      title={t('catalogModelDrag', { id })}
      className={`${dragClass} ${dragging ? 'opacity-60' : ''}`}
      onDragStart={(event) => state.startModelDrag(event, id)}
      onDragEnd={state.endDrag}
    >
      <GripVertical className="size-3.5" aria-hidden="true" />
    </Button>
  )
}

function GroupFeedback() {
  const state = useGroups()
  const { t } = useLocale()
  if (!state.error && !state.validation) return null
  const loadError = !state.ready && !!state.error
  return (
    <>
      {state.error && (
        <Alert
          tone={state.conflict ? 'warning' : 'danger'}
          density="compact"
          action={
            state.conflict ? (
              <Button
                type="button"
                variant="outline"
                onClick={() => void state.reload()}
              >
                {t('catalogGroupReload')}
              </Button>
            ) : loadError ? (
              <Button
                type="button"
                variant="outline"
                loading={state.loading}
                onClick={() => void state.retryLoad()}
              >
                {t('retry')}
              </Button>
            ) : (
              <Button
                type="button"
                variant="outline"
                loading={state.pending}
                onClick={() => void state.save()}
              >
                {t('retry')}
              </Button>
            )
          }
        >
          {state.error}
        </Alert>
      )}
      {state.validation && (
        <Alert tone="danger" density="compact" role="alert">
          {`${state.validation.index + 1}. ${state.validation.message}`}
        </Alert>
      )}
    </>
  )
}

export function CatalogGroupToolbar() {
  const state = useGroups()
  const { t } = useLocale()
  if (!state.admin) return null
  if (!state.error && !state.validation && !state.dirty && !state.pending)
    return null
  return (
    <div className="grid gap-2">
      <GroupFeedback />
      {(state.dirty || state.pending) && (
        <div className="flex flex-wrap items-center justify-end gap-2">
          <Button
            type="button"
            variant="outline"
            disabled={state.pending}
            onClick={() => {
              state.cancel()
            }}
          >
            {t('cancel')}
          </Button>
          <Button
            type="button"
            loading={state.pending}
            disabled={state.pending}
            onClick={() => void state.save()}
          >
            {t('save')}
          </Button>
        </div>
      )}
    </div>
  )
}

type MenuItemComponent = typeof ContextMenuItem | typeof DropdownMenuItem

function GroupMenuItems({
  Item,
  index,
  beginRename,
  returnFocus,
}: {
  Item: MenuItemComponent
  index: number
  beginRename: (index: number) => void
  returnFocus: RefObject<HTMLButtonElement | null>
}) {
  const state = useGroups()
  const { t } = useLocale()
  const group = index >= 0 ? state.groups[index] : undefined
  const Separator =
    Item === ContextMenuItem ? ContextMenuSeparator : DropdownMenuSeparator
  const disabled = state.pending || !state.ready
  return (
    <>
      {group && (
        <Item
          disabled={disabled}
          onSelect={() => {
            beginRename(index)
          }}
        >
          {t('catalogGroupRename')}
        </Item>
      )}
      {group && (
        <Item
          disabled={disabled}
          onSelect={() => {
            state.openDialog(
              { kind: 'addIds', key: group.key },
              returnFocus.current,
            )
          }}
        >
          {t('catalogGroupAddIds')}
        </Item>
      )}
      <Item
        disabled={disabled}
        onSelect={() => {
          state.openDialog({ kind: 'create', seedIds: [] }, returnFocus.current)
        }}
      >
        {t('catalogNewGroup')}
      </Item>
      {group && (
        <>
          <Separator />
          <Item
            disabled={disabled || index === 0}
            onSelect={() => {
              state.reorderGroup(index, index - 1)
            }}
          >
            {t('catalogGroupUp')}
          </Item>
          <Item
            disabled={disabled || index === state.groups.length - 1}
            onSelect={() => {
              state.reorderGroup(index, index + 1)
            }}
          >
            {t('catalogGroupDown')}
          </Item>
          <Separator />
          <Item
            data-variant="destructive"
            disabled={disabled}
            onSelect={() => {
              if (state.deleteGroup(index)) focusGroupFallback()
            }}
          >
            {t('catalogGroupDelete')}
          </Item>
        </>
      )}
      <Separator />
      <Item
        disabled={state.pending}
        onSelect={() => {
          state.openDialog({ kind: 'manage' }, returnFocus.current)
        }}
      >
        {t('catalogManageGroups')}
      </Item>
    </>
  )
}

export function CatalogGroupHeader({
  index,
  title,
  variant,
}: {
  index: number
  title: string
  variant: 'table' | 'card'
}) {
  const state = useContext(CatalogGroupsContext)
  const { t } = useLocale()
  const trigger = useRef<HTMLButtonElement>(null)
  const input = useRef<HTMLInputElement>(null)
  const original = useRef('')
  const [editing, setEditing] = useState(false)
  const group = index >= 0 && state ? state.groups[index] : undefined
  const adminReady = !!state?.admin && state.ready
  const admin = adminReady && !!group
  const isDropTarget =
    state?.dropTarget?.kind === 'group' && state.dropTarget.index === index
  const dragging =
    state?.dragging?.kind === 'group' && state.dragging.index === index
  const drop = state?.admin && state.ready ? state.groupDropHandlers(index) : {}

  useEffect(() => {
    if (!editing) return
    const frame = requestAnimationFrame(() => {
      input.current?.focus()
      input.current?.select()
    })
    return () => cancelAnimationFrame(frame)
  }, [editing])

  function beginRename(target: number) {
    if (!state || state.pending || !state.ready) return
    const next = state.groups[target]
    if (!next) return
    original.current = next.name
    setEditing(true)
  }

  function finishRename(focusTrigger: boolean) {
    setEditing(false)
    if (focusTrigger)
      requestAnimationFrame(() =>
        trigger.current?.focus({ preventScroll: true }),
      )
  }

  function headerContent() {
    return (
      <div
        className={`flex min-w-0 flex-1 items-center gap-1 ${variant === 'card' ? 'mb-2 text-sm' : ''}`}
      >
        {admin && group && (
          <Button
            type="button"
            variant="ghost"
            draggable={!state.pending}
            disabled={state.pending}
            aria-label={t('catalogGroupDrag', {
              name: group.name.trim() || t('catalogGroupName'),
            })}
            title={t('catalogGroupDrag', {
              name: group.name.trim() || t('catalogGroupName'),
            })}
            className={`${dragClass} ${dragging ? 'opacity-60' : ''}`}
            onDragStart={(event) => state.startGroupDrag(event, index)}
            onDragEnd={state.endDrag}
          >
            <GripVertical className="size-3.5" aria-hidden="true" />
          </Button>
        )}
        {admin && group && editing ? (
          <>
            <Input
              ref={input}
              className="h-7 min-h-7 min-w-0 flex-1 text-sm"
              value={group.name}
              disabled={state.pending}
              aria-label={t('catalogGroupName')}
              onChange={(event) =>
                state.renameGroup(group.key, event.target.value)
              }
              onBlur={() => finishRename(false)}
              onKeyDown={(event) => {
                if (event.key === 'Enter' && !event.nativeEvent.isComposing) {
                  event.preventDefault()
                  finishRename(true)
                } else if (event.key === 'Escape') {
                  event.preventDefault()
                  event.stopPropagation()
                  state.renameGroup(group.key, original.current)
                  finishRename(true)
                }
              }}
            />
            <Button
              type="button"
              variant="ghost"
              className={iconClass}
              aria-label={t('save')}
              disabled={state.pending}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => finishRename(true)}
            >
              <Check className="size-4" aria-hidden="true" />
            </Button>
          </>
        ) : (
          <h2
            className="min-w-0 font-semibold wrap-anywhere"
            onDoubleClick={
              admin && group
                ? () => {
                    beginRename(index)
                  }
                : undefined
            }
          >
            {title}
          </h2>
        )}
        {adminReady && (
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <MenuTriggerButton
                data-theme="dark"
                data-catalog-group-trigger
                disabled={state.pending}
                aria-label={`${t('actions')} ${group ? group.name.trim() || t('catalogGroupName') : title}`}
                ref={trigger}
              />
            </DropdownMenuTrigger>
            <DropdownMenuPortal>
              <DropdownMenuContent
                data-theme="dark"
                onContextMenu={(event) => event.stopPropagation()}
                onCloseAutoFocus={(event) => {
                  event.preventDefault()
                  const active = document.activeElement
                  if (
                    active instanceof HTMLElement &&
                    active !== trigger.current &&
                    active !== document.body &&
                    !(
                      event.currentTarget instanceof Element &&
                      event.currentTarget.contains(active)
                    )
                  )
                    return
                  trigger.current?.focus({ preventScroll: true })
                }}
              >
                <GroupMenuItems
                  Item={DropdownMenuItem}
                  index={index}
                  beginRename={beginRename}
                  returnFocus={trigger}
                />
              </DropdownMenuContent>
            </DropdownMenuPortal>
          </DropdownMenu>
        )}
      </div>
    )
  }

  if (!state?.admin || !state.ready) {
    return (
      <div className={variant === 'card' ? 'mb-2 text-sm' : ''}>
        <h2 className="min-w-0 font-semibold wrap-anywhere">{title}</h2>
      </div>
    )
  }

  return (
    <div
      className={`min-w-0 rounded-sm transition-colors ${isDropTarget ? 'bg-primary/10 outline outline-1 outline-primary' : ''}`}
      {...drop}
    >
      <ContextMenu>
        <RowContextMenuTrigger>{headerContent()}</RowContextMenuTrigger>
        <ContextMenuPortal>
          <ContextMenuContent
            data-theme="dark"
            onCloseAutoFocus={(event) => {
              event.preventDefault()
              const active = document.activeElement
              if (
                active instanceof HTMLElement &&
                active !== trigger.current &&
                active !== document.body &&
                !(
                  event.currentTarget instanceof Element &&
                  event.currentTarget.contains(active)
                )
              )
                return
              trigger.current?.focus({ preventScroll: true })
            }}
          >
            <GroupMenuItems
              Item={ContextMenuItem}
              index={index}
              beginRename={beginRename}
              returnFocus={trigger}
            />
          </ContextMenuContent>
        </ContextMenuPortal>
      </ContextMenu>
    </div>
  )
}

export function CatalogGroupGlobalMenu() {
  const state = useContext(CatalogGroupsContext)
  const { t } = useLocale()
  const trigger = useRef<HTMLButtonElement>(null)
  if (!state?.admin) return null
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <MenuTriggerButton
          data-theme="dark"
          data-catalog-group-global
          disabled={state.pending}
          aria-label={t('catalogGroupActions')}
          ref={trigger}
        />
      </DropdownMenuTrigger>
      <DropdownMenuPortal>
        <DropdownMenuContent
          data-theme="dark"
          onContextMenu={(event) => event.stopPropagation()}
        >
          <DropdownMenuItem
            disabled={!state.ready || state.pending}
            onSelect={() => {
              state.openDialog({ kind: 'create', seedIds: [] }, trigger.current)
            }}
          >
            <Plus className="size-4" aria-hidden="true" />
            {t('catalogNewGroup')}
          </DropdownMenuItem>
          <DropdownMenuItem
            disabled={state.pending}
            onSelect={() => {
              state.openDialog({ kind: 'manage' }, trigger.current)
            }}
          >
            {t('catalogManageGroups')}
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenuPortal>
    </DropdownMenu>
  )
}

export function CatalogModelGroupMenuItems({
  Item,
  modelId,
  returnFocus,
}: {
  Item: MenuItemComponent
  modelId: string
  returnFocus: RefObject<HTMLButtonElement | null>
}) {
  const state = useContext(CatalogGroupsContext)
  const { t } = useLocale()
  if (!state?.admin || !state.ready) return null
  const current = state.groups.findIndex((group) =>
    group.model_ids.includes(modelId),
  )
  const currentGroup = current >= 0 ? state.groups[current] : undefined
  const position = currentGroup?.model_ids.indexOf(modelId) ?? -1
  const Separator =
    Item === ContextMenuItem ? ContextMenuSeparator : DropdownMenuSeparator
  const disabled = state.pending
  return (
    <>
      <Separator />
      {current === -1 && (
        <Item
          disabled={disabled}
          onSelect={() => {
            state.openDialog(
              { kind: 'create', seedIds: [modelId] },
              returnFocus.current,
            )
          }}
        >
          {t('catalogNewGroup')}
        </Item>
      )}
      {currentGroup && position > 0 && (
        <Item
          disabled={disabled}
          onSelect={() => {
            state.moveModelBy(modelId, -1)
          }}
        >
          {t('catalogEarlier')}
        </Item>
      )}
      {currentGroup &&
        position >= 0 &&
        position < currentGroup.model_ids.length - 1 && (
          <Item
            disabled={disabled}
            onSelect={() => {
              state.moveModelBy(modelId, 1)
            }}
          >
            {t('catalogLater')}
          </Item>
        )}
      {state.groups.map((group, index) =>
        index === current ? null : (
          <Item
            key={group.key}
            disabled={disabled}
            onSelect={() => {
              state.moveModel(modelId, index)
            }}
          >
            {t('catalogMoveToGroup', {
              name: group.name.trim() || t('catalogGroupName'),
            })}
          </Item>
        ),
      )}
      {currentGroup && (
        <Item
          disabled={disabled}
          onSelect={() => {
            state.moveModel(modelId, -1)
          }}
        >
          {t('catalogGroupRemove')}
        </Item>
      )}
    </>
  )
}

function DialogFocusReturn({
  state,
  children,
}: {
  state: CatalogGroupsState
  children: (
    onCloseAutoFocus: ComponentProps<typeof Dialog>['onCloseAutoFocus'],
  ) => ReactNode
}) {
  return children((event) => {
    const target = state.dialogReturnFocus.current
    state.dialogReturnFocus.current = null
    if (target?.isConnected) {
      event.preventDefault()
      target.focus({ preventScroll: true })
      return
    }
    const fallback =
      Array.from(
        document.querySelectorAll<HTMLElement>('[data-catalog-group-trigger]'),
      ).find((element) => element.offsetParent !== null) ??
      Array.from(
        document.querySelectorAll<HTMLElement>('[data-catalog-group-global]'),
      ).find((element) => element.offsetParent !== null)
    if (fallback) {
      event.preventDefault()
      fallback.focus({ preventScroll: true })
    }
  })
}

function GroupCreateDialog({
  state,
  seedIds,
}: {
  state: CatalogGroupsState
  seedIds: string[]
}) {
  const { t } = useLocale()
  const [name, setName] = useState('')
  const [ids, setIds] = useState(seedIds.join('\n'))
  const [error, setError] = useState('')
  const formId = useId()
  function submit() {
    const problem = state.createGroup(name, parseIds(ids))
    if (problem) {
      setError(problem)
      return
    }
    state.closeDialog()
  }
  return (
    <DialogFocusReturn state={state}>
      {(onCloseAutoFocus) => (
        <Dialog
          open
          title={t('catalogNewGroup')}
          closeLabel={t('close')}
          className="w-[min(32rem,calc(100vw-2rem))]!"
          onOpenChange={(open) => {
            if (!open) state.closeDialog()
          }}
          onCloseAutoFocus={onCloseAutoFocus}
          footer={
            <>
              <Button
                type="button"
                variant="outline"
                onClick={() => state.closeDialog()}
              >
                {t('cancel')}
              </Button>
              <Button type="submit" form={formId}>
                {t('create')}
              </Button>
            </>
          }
        >
          <form
            id={formId}
            className="grid min-w-0 gap-3 text-sm"
            onSubmit={(event) => {
              event.preventDefault()
              submit()
            }}
          >
            {error && (
              <Alert tone="danger" density="compact" role="alert">
                {error}
              </Alert>
            )}
            <label className="grid min-w-0 gap-1">
              <span>{t('catalogGroupName')}</span>
              <Input
                autoFocus
                value={name}
                onChange={(event) => setName(event.target.value)}
              />
            </label>
            <label className="grid min-w-0 gap-1">
              <span>{t('catalogGroupIds')}</span>
              <Textarea
                rows={4}
                spellCheck={false}
                value={ids}
                onChange={(event) => setIds(event.target.value)}
              />
            </label>
          </form>
        </Dialog>
      )}
    </DialogFocusReturn>
  )
}

function GroupAddIdsDialog({
  state,
  groupKey,
}: {
  state: CatalogGroupsState
  groupKey: string
}) {
  const { t } = useLocale()
  const [ids, setIds] = useState('')
  const [error, setError] = useState('')
  const formId = useId()
  const group = state.groups.find((item) => item.key === groupKey)
  if (!group) return null
  function submit() {
    const problem = state.addIds(groupKey, parseIds(ids))
    if (problem) {
      setError(problem)
      return
    }
    state.closeDialog()
  }
  return (
    <DialogFocusReturn state={state}>
      {(onCloseAutoFocus) => (
        <Dialog
          open
          title={`${t('catalogGroupAddIds')} · ${group.name.trim() || t('catalogGroupName')}`}
          closeLabel={t('close')}
          className="w-[min(32rem,calc(100vw-2rem))]!"
          onOpenChange={(open) => {
            if (!open) state.closeDialog()
          }}
          onCloseAutoFocus={onCloseAutoFocus}
          footer={
            <>
              <Button
                type="button"
                variant="outline"
                onClick={() => state.closeDialog()}
              >
                {t('cancel')}
              </Button>
              <Button type="submit" form={formId}>
                {t('catalogGroupAddConfirm')}
              </Button>
            </>
          }
        >
          <form
            id={formId}
            className="grid min-w-0 gap-3 text-sm"
            onSubmit={(event) => {
              event.preventDefault()
              submit()
            }}
          >
            {error && (
              <Alert tone="danger" density="compact" role="alert">
                {error}
              </Alert>
            )}
            <label className="grid min-w-0 gap-1">
              <span>{t('catalogGroupIds')}</span>
              <Textarea
                autoFocus
                rows={4}
                spellCheck={false}
                value={ids}
                onChange={(event) => setIds(event.target.value)}
              />
            </label>
          </form>
        </Dialog>
      )}
    </DialogFocusReturn>
  )
}

function ManagerGroupRow({
  state,
  group,
  index,
}: {
  state: CatalogGroupsState
  group: GroupDraft
  index: number
}) {
  const { t } = useLocale()
  const [raw, setRaw] = useState(group.model_ids.join('\n'))
  const [error, setError] = useState('')
  function apply() {
    const ids = parseIds(raw)
    const problem = state.setGroupIds(group.key, ids)
    if (problem) {
      setError(problem)
      return
    }
    setError('')
    setRaw(ids.join('\n'))
  }
  const name = group.name.trim() || t('catalogGroupName')
  return (
    <div
      data-manager-group-row
      className="grid min-w-0 gap-2 rounded-md border bg-card p-2"
    >
      <div className="flex min-w-0 items-center gap-1">
        <Input
          className="h-8 min-h-8 min-w-0 flex-1 text-sm"
          value={group.name}
          aria-label={`${t('catalogGroupName')} ${index + 1}`}
          disabled={state.pending}
          onChange={(event) => state.renameGroup(group.key, event.target.value)}
        />
        <Button
          type="button"
          variant="ghost"
          className={iconClass}
          aria-label={`${t('catalogGroupUp')} ${index + 1}`}
          disabled={state.pending || index === 0}
          onClick={() => {
            state.reorderGroup(index, index - 1)
          }}
        >
          <ArrowUp className="size-4" aria-hidden="true" />
        </Button>
        <Button
          type="button"
          variant="ghost"
          className={iconClass}
          aria-label={`${t('catalogGroupDown')} ${index + 1}`}
          disabled={state.pending || index === state.groups.length - 1}
          onClick={() => {
            state.reorderGroup(index, index + 1)
          }}
        >
          <ArrowDown className="size-4" aria-hidden="true" />
        </Button>
        <Button
          type="button"
          variant="ghost"
          className={iconClass}
          aria-label={`${t('catalogGroupDelete')} ${name}`}
          disabled={state.pending}
          onClick={() => {
            if (state.deleteGroup(index))
              requestAnimationFrame(() =>
                document
                  .querySelector<HTMLElement>('[data-catalog-manager-new]')
                  ?.focus({ preventScroll: true }),
              )
          }}
        >
          <Trash2 className="size-4" aria-hidden="true" />
        </Button>
      </div>
      <details className="min-w-0 text-xs">
        <summary className="cursor-pointer text-muted-foreground">
          {t('catalogGroupModels', { count: group.model_ids.length })}
        </summary>
        <div className="mt-2 grid min-w-0 gap-2">
          <Textarea
            rows={Math.min(6, Math.max(2, group.model_ids.length))}
            spellCheck={false}
            aria-label={`${t('catalogGroupIds')}: ${name}`}
            disabled={state.pending}
            value={raw}
            onChange={(event) => setRaw(event.target.value)}
          />
          {error && (
            <div role="alert" className="text-destructive wrap-anywhere">
              {error}
            </div>
          )}
          <div className="flex justify-end">
            <Button
              type="button"
              variant="outline"
              disabled={state.pending}
              onClick={apply}
            >
              {t('catalogGroupApply')}
            </Button>
          </div>
        </div>
      </details>
    </div>
  )
}

function GroupManagerDialog({ state }: { state: CatalogGroupsState }) {
  const { t } = useLocale()
  return (
    <DialogFocusReturn state={state}>
      {(onCloseAutoFocus) => (
        <Dialog
          open
          title={t('catalogManageGroups')}
          closeLabel={t('close')}
          className="w-[min(46rem,calc(100vw-2rem))]!"
          pending={state.pending}
          onOpenChange={(open) => {
            if (!open) state.closeDialog()
          }}
          onCloseAutoFocus={onCloseAutoFocus}
          footer={
            state.ready ? (
              <>
                <Button
                  type="button"
                  variant="outline"
                  disabled={state.pending}
                  onClick={() => {
                    if (state.cancel()) state.closeDialog()
                  }}
                >
                  {t('cancel')}
                </Button>
                <Button
                  type="button"
                  loading={state.pending}
                  disabled={state.pending || !state.dirty}
                  onClick={async () => {
                    if (await state.save()) state.closeDialog()
                  }}
                >
                  {t('save')}
                </Button>
              </>
            ) : (
              <Button
                type="button"
                variant="outline"
                onClick={() => state.closeDialog()}
              >
                {t('close')}
              </Button>
            )
          }
        >
          <div className="grid min-w-0 gap-3 text-sm">
            <GroupFeedback />
            {!state.ready && !state.error && (
              <div role="status" className="text-muted-foreground">
                {t('loading')}
              </div>
            )}
            {state.ready && (
              <>
                <div>
                  <Button
                    type="button"
                    variant="outline"
                    disabled={state.pending}
                    data-catalog-manager-new
                    onClick={() => {
                      state.openDialog({ kind: 'create', seedIds: [] })
                    }}
                  >
                    <Plus className="size-4" aria-hidden="true" />
                    {t('catalogNewGroup')}
                  </Button>
                </div>
                {!state.groups.length ? (
                  <p className="text-muted-foreground">
                    {t('catalogGroupEmpty')}
                  </p>
                ) : (
                  <div className="grid min-w-0 gap-2">
                    {state.groups.map((group, index) => (
                      <ManagerGroupRow
                        key={group.key}
                        state={state}
                        group={group}
                        index={index}
                      />
                    ))}
                  </div>
                )}
              </>
            )}
          </div>
        </Dialog>
      )}
    </DialogFocusReturn>
  )
}

export function CatalogGroupDialogs() {
  const state = useContext(CatalogGroupsContext)
  if (!state?.admin || !state.dialog) return null
  if (state.dialog.kind === 'create')
    return (
      <GroupCreateDialog
        key={state.dialog.seedIds.join('\n')}
        state={state}
        seedIds={state.dialog.seedIds}
      />
    )
  if (state.dialog.kind === 'addIds')
    return (
      <GroupAddIdsDialog
        key={state.dialog.key}
        state={state}
        groupKey={state.dialog.key}
      />
    )
  return <GroupManagerDialog state={state} />
}
