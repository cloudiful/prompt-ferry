import {
  useEffect,
  useRef,
  useState,
  type DragEvent as ReactDragEvent,
  type RefObject,
} from 'react'
import type {
  ModelCatalogSettings,
  ModelDisplayGroup,
} from '@/generated/admin-api'
import { useLocale } from '@/lib/i18n'
import {
  useModelGroupEditor,
  validateGroups,
  validateGroupIds,
} from '@/pages/ModelCatalogDialog'

export type GroupDraft = ModelDisplayGroup & { key: string }
export type CatalogGroupDialog =
  | { kind: 'create'; seedIds: string[] }
  | { kind: 'addIds'; key: string }
  | { kind: 'manage' }
  | null
export type CatalogDrag =
  { kind: 'group'; index: number } | { kind: 'model'; id: string } | null
export type CatalogDropTarget =
  | { kind: 'group'; index: number }
  | { kind: 'model'; modelId: string; position: 'before' | 'after' }
  | null

type DraftState = {
  base: ModelCatalogSettings
  groups: GroupDraft[]
}

let nextGroupKey = 0
function makeKey() {
  return `catalog-group-${++nextGroupKey}`
}
function draftGroup(group: ModelDisplayGroup): GroupDraft {
  return { key: makeKey(), name: group.name, model_ids: [...group.model_ids] }
}
function cloneGroups(
  groups: readonly ModelDisplayGroup[] | undefined,
): GroupDraft[] {
  return (groups ?? []).map(draftGroup)
}
function plainGroups(groups: readonly GroupDraft[]): ModelDisplayGroup[] {
  return groups.map(({ name, model_ids }) => ({
    name,
    model_ids: [...model_ids],
  }))
}
function sameGroupList(
  left: readonly GroupDraft[],
  right: readonly ModelDisplayGroup[] | undefined,
) {
  const groups = right ?? []
  return (
    left.length === groups.length &&
    left.every(
      (group, index) =>
        group.name === groups[index]?.name &&
        group.model_ids.length === groups[index]?.model_ids.length &&
        group.model_ids.every(
          (id, position) => id === groups[index]?.model_ids[position],
        ),
    )
  )
}
function resizeIds(value: string) {
  return value
    .split('\n')
    .map((line) => line.trim())
    .filter(Boolean)
}

export function useCatalogGroups(admin: boolean) {
  const { t } = useLocale()
  const editor = useModelGroupEditor({ enabled: admin })
  const [draft, setDraft] = useState<DraftState | null>(null)
  const [validation, setValidation] = useState<{
    index: number
    message: string
  } | null>(null)
  const [dialog, setDialog] = useState<CatalogGroupDialog>(null)
  const dialogReturn = useRef<HTMLElement | null>(null)
  const draggingRef = useRef<CatalogDrag>(null)
  const [dragging, setDragging] = useState<CatalogDrag>(null)
  const [dropTarget, setDropTarget] = useState<CatalogDropTarget>(null)

  useEffect(() => {
    if (!admin) {
      setDraft(null)
      setDialog(null)
      return
    }
    const settings = editor.settings
    if (!settings) return
    setDraft((current) => {
      if (!current)
        return { base: settings, groups: cloneGroups(settings.display_groups) }
      if (current.base.version === settings.version) return current
      if (sameGroupList(current.groups, current.base.display_groups))
        return { base: settings, groups: cloneGroups(settings.display_groups) }
      return current
    })
  }, [admin, editor.settings])

  const ready = admin && draft !== null
  const groups = admin && draft ? draft.groups : []
  const pending = editor.pending
  const dirty =
    !!draft && !sameGroupList(draft.groups, draft.base.display_groups)
  const error = admin ? editor.error : ''
  const conflict = admin && editor.conflict

  function clearValidation() {
    setValidation(null)
  }

  function updateGroups(next: GroupDraft[]) {
    if (!draft) return
    setDraft({ base: draft.base, groups: next })
    clearValidation()
  }

  function openDialog(
    next: Exclude<CatalogGroupDialog, null>,
    returnFocus?: HTMLElement | null,
  ) {
    if (!admin || pending) return
    dialogReturn.current =
      returnFocus ??
      (document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null)
    window.setTimeout(() => setDialog(next), 0)
  }

  function closeDialog() {
    if (pending) return
    setDialog(null)
  }

  function renameGroup(key: string, name: string) {
    if (!ready || pending || !draft) return
    updateGroups(
      draft.groups.map((group) =>
        group.key === key ? { ...group, name } : group,
      ),
    )
  }

  function reorderGroup(from: number, to: number) {
    if (!ready || pending || !draft) return false
    if (
      from === to ||
      from < 0 ||
      to < 0 ||
      from >= draft.groups.length ||
      to >= draft.groups.length
    )
      return false
    const next = draft.groups.slice()
    const [moving] = next.splice(from, 1)
    if (!moving) return false
    next.splice(to, 0, moving)
    updateGroups(next)
    return true
  }

  function deleteGroup(index: number) {
    if (!ready || pending || !draft) return false
    const group = draft.groups[index]
    if (!group) return false
    if (
      group.model_ids.length > 0 &&
      !window.confirm(
        t('catalogGroupDeleteConfirm', {
          name: group.name.trim() || t('catalogGroupName'),
          count: group.model_ids.length,
        }),
      )
    )
      return false
    updateGroups(draft.groups.filter((_, position) => position !== index))
    return true
  }

  function moveModel(id: string, destination: number, position?: number) {
    if (!ready || pending || !draft) return false
    const source = draft.groups.findIndex((group) =>
      group.model_ids.includes(id),
    )
    if (source === -1 && destination === -1) return false
    if (
      destination !== -1 &&
      (destination < 0 || destination >= draft.groups.length)
    )
      return false
    const sourceGroup = source >= 0 ? draft.groups[source] : undefined
    const sourcePosition = sourceGroup?.model_ids.indexOf(id) ?? -1
    const removesSource =
      source >= 0 &&
      source !== destination &&
      sourceGroup?.model_ids.length === 1
    if (
      removesSource &&
      !window.confirm(
        t('catalogGroupLastMemberConfirm', {
          id,
          name: sourceGroup?.name.trim() || t('catalogGroupName'),
        }),
      )
    )
      return false
    if (source === destination) {
      if (source === -1) return false
      if (position === undefined) return false
    }
    if (source === -1 && destination === -1) return false
    let next = draft.groups.map((group) => ({
      ...group,
      model_ids: group.model_ids.filter((modelId) => modelId !== id),
    }))
    let target = destination
    if (removesSource) {
      if (target > source) target -= 1
      next = next.filter((_, index) => index !== source)
    }
    if (target >= 0) {
      const targetGroup = next[target]
      if (!targetGroup) return false
      let insert =
        position === undefined ? targetGroup.model_ids.length : position
      if (
        position !== undefined &&
        source === destination &&
        source >= 0 &&
        sourcePosition < position
      )
        insert -= 1
      insert = Math.max(0, Math.min(insert, targetGroup.model_ids.length))
      targetGroup.model_ids.splice(insert, 0, id)
    }
    updateGroups(next)
    return true
  }

  function moveModelBy(id: string, delta: number) {
    if (!ready || pending || !draft) return false
    const groupIndex = draft.groups.findIndex((group) =>
      group.model_ids.includes(id),
    )
    const group = draft.groups[groupIndex]
    if (!group) return false
    const from = group.model_ids.indexOf(id)
    const to = from + delta
    if (to < 0 || to >= group.model_ids.length) return false
    const next = draft.groups.map((item, index) => {
      if (index !== groupIndex) return item
      const modelIds = item.model_ids.slice()
      modelIds.splice(from, 1)
      modelIds.splice(to, 0, id)
      return { ...item, model_ids: modelIds }
    })
    updateGroups(next)
    return true
  }

  function createGroup(name: string, rawIds: string[]): string | null {
    if (!admin || pending || !draft) return t('retry')
    const ids = rawIds.map((id) => id.trim()).filter(Boolean)
    const trimmedName = name.trim()
    const group = { name: trimmedName, model_ids: ids }
    if (
      draft.groups.some(
        (item) => item.name.trim() === trimmedName && trimmedName !== '',
      )
    )
      return t('catalogGroupNameError')
    const problem = validateGroups([group], t)
    if (problem) return problem.message
    const existingIds = new Set(draft.groups.flatMap((item) => item.model_ids))
    const idProblem = validateGroupIds(ids, existingIds, t)
    if (idProblem) return idProblem
    setDraft({
      base: draft.base,
      groups: [...draft.groups, draftGroup(group)],
    })
    clearValidation()
    return null
  }

  function addIds(key: string, rawIds: string[]): string | null {
    if (!admin || pending || !draft) return t('retry')
    const group = draft.groups.find((item) => item.key === key)
    if (!group) return t('catalogGroupNameError')
    const ids = rawIds.map((id) => id.trim()).filter(Boolean)
    if (!ids.length) return t('catalogGroupIdError')
    const existingIds = new Set(draft.groups.flatMap((item) => item.model_ids))
    const problem = validateGroupIds(ids, existingIds, t)
    if (problem) return problem
    updateGroups(
      draft.groups.map((item) =>
        item.key === key
          ? { ...item, model_ids: [...item.model_ids, ...ids] }
          : item,
      ),
    )
    return null
  }

  function setGroupIds(key: string, rawIds: string[]): string | null {
    if (!admin || pending || !draft) return t('retry')
    const ids = resizeIds(rawIds.join('\n'))
    if (!ids.length) return t('catalogGroupRequired')
    const existingIds = new Set(
      draft.groups
        .filter((item) => item.key !== key)
        .flatMap((item) => item.model_ids),
    )
    const problem = validateGroupIds(ids, existingIds, t)
    if (problem) return problem
    updateGroups(
      draft.groups.map((item) =>
        item.key === key ? { ...item, model_ids: ids } : item,
      ),
    )
    return null
  }

  async function save() {
    if (!ready || pending || !draft) return false
    const next = plainGroups(draft.groups).map((group) => ({
      name: group.name.trim(),
      model_ids: group.model_ids.map((id) => id.trim()),
    }))
    const problem = validateGroups(next, t)
    if (problem) {
      setValidation(problem)
      return false
    }
    const saved = await editor.saveGroups(draft.base, next)
    if (!saved) return false
    setDraft({
      base: saved,
      groups: cloneGroups(saved.display_groups),
    })
    setValidation(null)
    return true
  }

  function cancel() {
    if (pending || !draft) return false
    const latest = editor.settings ?? draft.base
    if (dirty && !window.confirm(t('catalogGroupDiscardConfirm'))) return false
    setDraft({
      base: latest,
      groups: cloneGroups(latest.display_groups),
    })
    setValidation(null)
    editor.clearError()
    return true
  }

  async function reload() {
    if (pending) return
    const result = await editor.retry()
    const latest = result.data ?? editor.settings
    if (!latest) return
    setDraft({
      base: latest,
      groups: cloneGroups(latest.display_groups),
    })
    setValidation(null)
  }

  function clearDrag() {
    draggingRef.current = null
    setDragging(null)
    setDropTarget(null)
  }

  function startGroupDrag(event: ReactDragEvent, index: number) {
    if (!ready || pending || index < 0) {
      event.preventDefault()
      return
    }
    draggingRef.current = { kind: 'group', index }
    setDragging(draggingRef.current)
    event.dataTransfer.effectAllowed = 'move'
    event.dataTransfer.setData('application/x-catalog-group', String(index))
    event.dataTransfer.setData(
      'text/plain',
      groups[index]?.name ?? 'model-group',
    )
  }

  function startModelDrag(event: ReactDragEvent, id: string) {
    if (!ready || pending) {
      event.preventDefault()
      return
    }
    draggingRef.current = { kind: 'model', id }
    setDragging(draggingRef.current)
    event.dataTransfer.effectAllowed = 'move'
    event.dataTransfer.setData('application/x-catalog-model', id)
    event.dataTransfer.setData('text/plain', id)
  }

  function groupDropHandlers(index: number) {
    return {
      onDragOver(event: ReactDragEvent) {
        const current = draggingRef.current
        if (!current || pending) return
        if (current.kind === 'group' && index < 0) return
        event.preventDefault()
        event.stopPropagation()
        event.dataTransfer.dropEffect = 'move'
        setDropTarget((existing) =>
          existing?.kind === 'group' && existing.index === index
            ? existing
            : { kind: 'group', index },
        )
      },
      onDragLeave(event: ReactDragEvent) {
        if (
          event.relatedTarget instanceof Node &&
          event.currentTarget.contains(event.relatedTarget)
        )
          return
        setDropTarget((existing) =>
          existing?.kind === 'group' && existing.index === index
            ? null
            : existing,
        )
      },
      onDrop(event: ReactDragEvent) {
        const current = draggingRef.current
        if (!current || pending) return
        event.preventDefault()
        event.stopPropagation()
        clearDrag()
        if (current.kind === 'group') {
          if (index >= 0) reorderGroup(current.index, index)
        } else moveModel(current.id, index)
      },
    }
  }

  function modelDropHandlers(groupIndex: number, modelId: string) {
    function placement(event: ReactDragEvent) {
      const rect = event.currentTarget.getBoundingClientRect()
      return event.clientY > rect.top + rect.height / 2 ? 'after' : 'before'
    }
    return {
      onDragOver(event: ReactDragEvent) {
        const current = draggingRef.current
        if (!current || current.kind !== 'model' || pending) return
        event.preventDefault()
        event.stopPropagation()
        event.dataTransfer.dropEffect = 'move'
        const position = placement(event)
        setDropTarget((existing) =>
          existing?.kind === 'model' &&
          existing.modelId === modelId &&
          existing.position === position
            ? existing
            : { kind: 'model', modelId, position },
        )
      },
      onDragLeave(event: ReactDragEvent) {
        if (
          event.relatedTarget instanceof Node &&
          event.currentTarget.contains(event.relatedTarget)
        )
          return
        setDropTarget((existing) =>
          existing?.kind === 'model' && existing.modelId === modelId
            ? null
            : existing,
        )
      },
      onDrop(event: ReactDragEvent) {
        const current = draggingRef.current
        if (!current || current.kind !== 'model' || pending) return
        event.preventDefault()
        event.stopPropagation()
        const position = placement(event)
        clearDrag()
        if (groupIndex < 0) {
          moveModel(current.id, -1)
          return
        }
        const group = groups[groupIndex]
        const targetPosition = group?.model_ids.indexOf(modelId) ?? -1
        const insert =
          targetPosition < 0
            ? undefined
            : targetPosition + (position === 'after' ? 1 : 0)
        moveModel(current.id, groupIndex, insert)
      },
    }
  }

  const dialogReturnFocus: RefObject<HTMLElement | null> = dialogReturn

  return {
    admin,
    ready,
    settings: editor.settings,
    groups,
    pending,
    loading: admin && editor.loading,
    dirty,
    error,
    conflict,
    validation,
    dialog,
    openDialog,
    closeDialog,
    dialogReturnFocus,
    renameGroup,
    reorderGroup,
    deleteGroup,
    moveModel,
    moveModelBy,
    createGroup,
    addIds,
    setGroupIds,
    save,
    cancel,
    reload,
    retryLoad: () => editor.retry(),
    clearError: editor.clearError,
    dragging,
    dropTarget,
    startGroupDrag,
    startModelDrag,
    endDrag: clearDrag,
    groupDropHandlers,
    modelDropHandlers,
  }
}

export type CatalogGroupsState = ReturnType<typeof useCatalogGroups>
