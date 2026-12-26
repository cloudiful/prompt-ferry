import { useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { Button, Input, Select, Textarea } from '@cloudiful/ui/controls'
import { formatApiError } from '@/api'
import type { ModelCatalogSettings } from '@/generated/admin-api'
import { meListModelsOptions } from '@/generated/admin-api/@tanstack/react-query.gen'
import { useLocale } from '@/lib/i18n'

type Group = NonNullable<ModelCatalogSettings['display_groups']>[number]

export function groupDraft(group: Group) {
  return { name: group.name, models: group.model_ids.join('\n') }
}

type Draft = ReturnType<typeof groupDraft>

export function modelIds(text: string) {
  return text
    .split('\n')
    .map((line) => line.trim())
    .filter(Boolean)
}

export function DisplayGroupFields({
  pending,
  groups,
  index,
  select,
  change,
}: {
  pending: boolean
  groups: Draft[]
  index: number
  select: (index: number) => void
  change: (next: Draft[]) => void
}) {
  const { t } = useLocale()
  const [first, setFirst] = useState(0)
  const choices = useQuery({
    ...meListModelsOptions({ query: { first, rows: 200 } }),
    enabled: groups.length > 0 && !pending,
    retry: false,
  })
  const page = choices.data
  const group = groups[index]
  const assigned = new Set(groups.flatMap((entry) => modelIds(entry.models)))
  function update(fields: Partial<Draft>) {
    change(
      groups.map((item, i) => (i === index ? { ...item, ...fields } : item)),
    )
  }
  function move(to: number) {
    const next = groups.slice()
    next.splice(index, 1)
    next.splice(to, 0, group)
    change(next)
    select(to)
  }
  return (
    <fieldset
      disabled={pending}
      className="grid min-w-0 grid-cols-1 gap-3 text-sm"
    >
      <div className="flex flex-wrap items-center gap-2">
        {group ? (
          <Select
            aria-label={t('catalogGroups')}
            className="min-w-0 flex-1 basis-40"
            value={index}
            onChange={(event) => select(Number(event.target.value))}
          >
            {groups.map((item, i) => (
              <option key={i} value={i}>
                {i + 1}. {item.name || t('catalogGroupName')} (
                {modelIds(item.models).length})
              </option>
            ))}
          </Select>
        ) : (
          <span className="flex-1">{t('catalogGroupEmpty')}</span>
        )}
        <Button
          variant="outline"
          onClick={() => {
            change([...groups, { name: '', models: '' }])
            select(groups.length)
          }}
        >
          {t('catalogGroupAdd')}
        </Button>
      </div>
      {group && (
        <>
          <div className="flex flex-wrap gap-2">
            <Button
              variant="outline"
              disabled={index === 0}
              onClick={() => move(index - 1)}
            >
              {t('catalogGroupUp')}
            </Button>
            <Button
              variant="outline"
              disabled={index === groups.length - 1}
              onClick={() => move(index + 1)}
            >
              {t('catalogGroupDown')}
            </Button>
            <Button
              className="ml-auto"
              variant="outline"
              onClick={() => {
                change(groups.filter((_, i) => i !== index))
                select(Math.max(0, index - 1))
              }}
            >
              {t('delete')}
            </Button>
          </div>
          <label className="grid min-w-0 gap-1">
            {t('catalogGroupName')}
            <Input
              value={group.name}
              onChange={(event) => update({ name: event.target.value })}
            />
          </label>
          <label className="grid min-w-0 gap-1">
            {t('catalogGroupIds')}
            <Textarea
              rows={6}
              spellCheck={false}
              value={group.models}
              onChange={(event) => update({ models: event.target.value })}
            />
          </label>
          <div className="flex min-w-0 flex-wrap items-center gap-2">
            <Select
              className="min-w-0 flex-1 basis-48"
              aria-label={t('catalogGroupPick')}
              disabled={!page?.models.length}
              value=""
              onChange={(event) =>
                update({
                  models: [...modelIds(group.models), event.target.value].join(
                    '\n',
                  ),
                })
              }
            >
              <option disabled value="">
                {choices.isPending
                  ? t('loading')
                  : page?.models.length
                    ? t('catalogGroupPick')
                    : t('noData')}
              </option>
              {page?.models.map(({ id }) => (
                <option key={id} value={id} disabled={assigned.has(id)}>
                  {id}
                </option>
              ))}
            </Select>
            {page && (page.first > 0 || page.total > page.rows) && (
              <>
                <Button
                  variant="outline"
                  disabled={!page.first}
                  onClick={() => setFirst(Math.max(0, page.first - page.rows))}
                >
                  {t('paginationPrevious')}
                </Button>
                <Button
                  variant="outline"
                  disabled={page.first + page.rows >= page.total}
                  onClick={() => setFirst(page.first + page.rows)}
                >
                  {t('paginationNext')}
                </Button>
              </>
            )}
            {choices.isError && (
              <div
                role="alert"
                className="w-full text-destructive wrap-anywhere"
              >
                {formatApiError(choices.error)}{' '}
                <Button
                  variant="outline"
                  loading={choices.isFetching}
                  onClick={() => choices.refetch()}
                >
                  {t('retry')}
                </Button>
              </div>
            )}
          </div>
        </>
      )}
    </fieldset>
  )
}
