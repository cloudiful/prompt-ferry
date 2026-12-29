import { useId, useMemo, useState } from 'react'
import { useStore, type ReactFormExtendedApi } from '@tanstack/react-form'
import { Eye, EyeOff, Plus, Trash2 } from 'lucide-react'
import type {
  RedactionConfigSchema,
  RedactionCustomStringRuleRowSchema,
} from '@/generated/admin-api'
import { formatDateTime } from '@/format/datetime-core'
import {
  DataTable,
  type DataTableColumnDef,
} from '@/components/shared/DataTable'
import { TablePagination } from '@/components/shared/TablePagination'
import { Button, Input } from '@cloudiful/ui/controls'
import { Checkbox } from '@/components/ui/checkbox'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { useLocale } from '@/lib/i18n'
import type { CustomStringRuleWarning } from '@/redaction-rules'
import { createRedactionWorkspaceView } from '@/models/redaction'
import { STANDARD_PAGE_SIZE_OPTIONS } from '@/models/pagination'
import { BatchRulesDialog } from './BatchRulesDialog'
import { DeleteRuleConfirmDialog } from './DeleteRuleConfirmDialog'
import { EditRuleDialog } from './EditRuleDialog'
import { RuleWarningBadge } from './RuleWarningBadge'

export type RedactionRulesForm = ReactFormExtendedApi<
  RedactionConfigSchema,
  undefined,
  undefined,
  undefined,
  undefined,
  undefined,
  undefined,
  undefined,
  undefined,
  undefined,
  undefined,
  undefined
>

type RedactionRulesPanelProps = {
  customStringDirty: boolean
  customStringFirst: number
  customStringRevealAll: boolean
  customStringRows: number
  customStringSearch: string
  form: RedactionRulesForm
  addingDisabled: boolean
  onAddRules: (rules: RedactionConfigSchema['custom_strings']) => void
  onUpdateRule: (
    index: number,
    patch: Partial<RedactionConfigSchema['custom_strings'][number]>,
  ) => void
  onEditRule: () => void
  onPage: (first: number, rows: number) => void
  onRemoveRule: (arrayIndex: number) => void
  onSearch: (search: string) => void
  onToggleReveal: () => void
  pageError: boolean
  rows: RedactionCustomStringRuleRowSchema[]
  total: number
  validationError: boolean
  warnings: CustomStringRuleWarning[]
}

export function RedactionRulesPanel({
  customStringDirty,
  customStringFirst,
  customStringRevealAll,
  customStringRows,
  customStringSearch,
  form,
  addingDisabled,
  onAddRules,
  onUpdateRule,
  onEditRule,
  onPage,
  onRemoveRule,
  onSearch,
  onToggleReveal,
  pageError,
  rows,
  total,
  validationError,
  warnings,
}: RedactionRulesPanelProps) {
  const { locale, t } = useLocale()
  const editTriggerId = useId()
  const [editIndex, setEditIndex] = useState<number | null>(null)
  const [deleteIndex, setDeleteIndex] = useState<number | null>(null)
  const config = useStore(form.store, (state) => state.values)
  const workspace = useMemo(
    () =>
      createRedactionWorkspaceView({
        config,
        previewResult: null,
        t: (key) => t(key),
      }),
    [config, t],
  )

  function confirmDelete(): void {
    if (deleteIndex !== null) onRemoveRule(deleteIndex)
    setDeleteIndex(null)
  }

  const columns: Array<DataTableColumnDef<RedactionCustomStringRuleRowSchema>> =
    [
      {
        id: 'ruleEnabled',
        header: t('ruleEnabled'),
        cell: ({ row }) => {
          const index = row.original.array_index
          const rule = config.custom_strings[index]
          return (
            <Checkbox
              aria-label={`${t('ruleEnabled')} ${rule?.name || index + 1}`}
              checked={!!rule && !rule.disabled}
              disabled={addingDisabled || !rule}
              onCheckedChange={(checked) =>
                onUpdateRule(index, { disabled: checked !== true })
              }
            />
          )
        },
      },
      {
        id: 'ruleName',
        header: t('name'),
        cell: ({ row }) => {
          const index = row.original.array_index
          const rule = config.custom_strings[index]
          return (
            <Button
              type="button"
              variant="ghost"
              className="min-w-28 max-w-48 text-sm"
              disabled={addingDisabled || !rule}
              aria-label={`${t('editCustomRule')} ${rule?.name || index + 1}`}
              id={`${editTriggerId}-${index}`}
              onClick={() => setEditIndex(index)}
            >
              <span className="shrink-0 text-muted-foreground tabular-nums whitespace-nowrap">
                #{index + 1}
              </span>
              <span className="truncate">{rule?.name || t('edit')}</span>
            </Button>
          )
        },
      },
      {
        id: 'pattern',
        header: t('pattern'),
        cell: ({ row }) => {
          const arrayIndex = row.original.array_index
          const warning = warnings[arrayIndex] ?? {
            duplicate: false,
            conflict: false,
            invalidPattern: false,
          }
          const errorId = `redaction-invalid-regex-${arrayIndex}`
          return (
            <div className="min-w-64">
              <form.Field name={`custom_strings[${arrayIndex}].pattern`}>
                {(field) => (
                  <Input
                    disabled={addingDisabled}
                    aria-describedby={
                      warning.invalidPattern ? errorId : undefined
                    }
                    aria-invalid={warning.invalidPattern || undefined}
                    aria-label={`${t('pattern')} ${arrayIndex + 1}`}
                    autoComplete="off"
                    className="w-full md:text-sm font-mono"
                    name="redaction-custom-pattern"
                    onChange={(event) => {
                      field.handleChange(event.currentTarget.value)
                      onEditRule()
                    }}
                    type={customStringRevealAll ? 'text' : 'password'}
                    value={field.state.value}
                  />
                )}
              </form.Field>
              {warning.invalidPattern && (
                <span className="sr-only" id={errorId} role="alert">
                  {t('ruleInvalidRegex')}
                </span>
              )}
            </div>
          )
        },
      },
      {
        id: 'matchType',
        header: t('matchType'),
        cell: ({ row }) => {
          const arrayIndex = row.original.array_index
          return (
            <form.Field name={`custom_strings[${arrayIndex}].match_type`}>
              {(field) => (
                <Select
                  disabled={addingDisabled}
                  onValueChange={(value) => {
                    if (
                      value !== 'exact' &&
                      value !== 'contains' &&
                      value !== 'word' &&
                      value !== 'whole_line' &&
                      value !== 'wildcard' &&
                      value !== 'regex'
                    )
                      return
                    field.handleChange(value)
                    onEditRule()
                  }}
                  value={field.state.value}
                >
                  <SelectTrigger
                    aria-label={`${t('matchType')} ${arrayIndex + 1}`}
                    className="min-w-28"
                  >
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {workspace.match_type_options.map((option) => (
                      <SelectItem key={option.value} value={option.value}>
                        {option.label}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              )}
            </form.Field>
          )
        },
      },
      {
        id: 'scope',
        header: t('scopeField'),
        cell: ({ row }) => {
          const arrayIndex = row.original.array_index
          return (
            <form.Field name={`custom_strings[${arrayIndex}].scope`}>
              {(field) => (
                <Select
                  disabled={addingDisabled}
                  onValueChange={(value) => {
                    if (value !== 'text' && value !== 'line') return
                    field.handleChange(value)
                    onEditRule()
                  }}
                  value={field.state.value}
                >
                  <SelectTrigger
                    aria-label={`${t('scopeField')} ${arrayIndex + 1}`}
                    className="min-w-24"
                  >
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {workspace.scope_options.map((option) => (
                      <SelectItem key={option.value} value={option.value}>
                        {option.label}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              )}
            </form.Field>
          )
        },
      },
      {
        id: 'createdAt',
        header: t('createdAt'),
        cell: ({ row }) => formatDateTime(row.original.created_at, locale),
      },
      {
        id: 'updatedAt',
        header: t('updatedAt'),
        cell: ({ row }) => formatDateTime(row.original.updated_at, locale),
      },
      {
        id: 'warnings',
        header: t('warnings'),
        cell: ({ row }) => (
          <div className="min-w-44 whitespace-normal">
            <RuleWarningBadge
              warning={
                warnings[row.original.array_index] ?? {
                  duplicate: false,
                  conflict: false,
                  invalidPattern: false,
                }
              }
            />
          </div>
        ),
      },
      {
        id: 'actions',
        header: () => <span className="sr-only">{t('actions')}</span>,
        cell: ({ row }) => (
          <Button
            className="shrink-0 p-0 size-8 min-h-8 min-w-8 [&_svg]:size-4"
            aria-label={`${t('deleteRuleConfirmSubmit')} ${row.original.array_index + 1}`}
            disabled={addingDisabled}
            onClick={() => setDeleteIndex(row.original.array_index)}
            type="button"
            variant="ghost"
          >
            <Trash2 aria-hidden="true" />
          </Button>
        ),
      },
    ]

  return (
    <div className="grid min-w-0 gap-4">
      <section
        aria-labelledby="redaction-built-in-heading"
        className="grid gap-3"
      >
        <h2
          className="m-0 text-base font-semibold"
          id="redaction-built-in-heading"
        >
          {t('redactionRules')}
        </h2>
        <div className="grid grid-cols-1 gap-2 sm:grid-cols-2 xl:grid-cols-4">
          {workspace.rule_options.map((option) => (
            <form.Field key={option.key} name={`rules.${option.key}`}>
              {(field) => (
                <label className="flex cursor-pointer items-center gap-3 rounded-md border px-3 py-2 text-sm hover:bg-muted/50">
                  <Checkbox
                    aria-label={option.label}
                    checked={field.state.value}
                    disabled={addingDisabled}
                    onCheckedChange={(checked) => {
                      onEditRule()
                      field.handleChange(checked === true)
                    }}
                  />
                  <span className="grid min-w-0 gap-0.5">
                    <span className="font-medium">{option.label}</span>
                    <code className="break-all text-xs text-muted-foreground">
                      {option.example}
                    </code>
                  </span>
                </label>
              )}
            </form.Field>
          ))}
        </div>
      </section>

      <section
        aria-labelledby="redaction-custom-strings-heading"
        className="grid min-w-0 gap-3"
      >
        <div className="flex min-w-0 flex-wrap items-end justify-between gap-3">
          <div className="flex min-w-0 flex-wrap items-center gap-2">
            <h2
              className="m-0 text-base font-semibold"
              id="redaction-custom-strings-heading"
            >
              {t('customStrings')}
            </h2>
            {customStringDirty && (
              <span className="rounded border border-warning/40 bg-warning/10 px-1.5 py-0.5 text-xs text-warning">
                {t('ruleDirtyBadge')}
              </span>
            )}
            <Button
              className="shrink-0 p-0 size-8 min-h-8 min-w-8 [&_svg]:size-4"
              aria-label={t(
                customStringRevealAll ? 'hideAllPlaintext' : 'showAllPlaintext',
              )}
              aria-pressed={customStringRevealAll}
              onClick={onToggleReveal}
              type="button"
              variant="ghost"
            >
              {customStringRevealAll ? (
                <EyeOff aria-hidden="true" />
              ) : (
                <Eye aria-hidden="true" />
              )}
            </Button>
          </div>
          <div className="flex min-w-0 flex-wrap items-end gap-2">
            <label className="grid min-w-40 gap-1 text-xs text-muted-foreground max-sm:basis-full">
              <span>{t('searchRules')}</span>
              <Input
                className="w-full md:text-sm"
                aria-label={t('searchRules')}
                autoComplete="off"
                onChange={(event) => onSearch(event.currentTarget.value)}
                type="search"
                value={customStringSearch}
              />
            </label>
            <Button
              className="text-sm [&_svg]:size-4"
              disabled={addingDisabled}
              onClick={() =>
                onAddRules([
                  { match_type: 'contains', pattern: '', scope: 'text' },
                ])
              }
              type="button"
              variant="outline"
            >
              <Plus aria-hidden="true" />
              {t('addRule')}
            </Button>
            <BatchRulesDialog
              disabled={addingDisabled}
              existing={config.custom_strings}
              workspace={workspace}
              onAdd={onAddRules}
            />
          </div>
        </div>

        {validationError && (
          <p
            className="m-0 rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2 text-sm text-destructive"
            id="redaction-save-validation-error"
            role="alert"
          >
            {t('ruleInvalidRegex')}
          </p>
        )}
        {pageError && (
          <p className="m-0 text-sm text-destructive" role="alert">
            {t('failed')}
          </p>
        )}

        {rows.length === 0 ? (
          <p className="m-0 py-5 text-center text-sm text-muted-foreground">
            {t('noCustomStrings')}
          </p>
        ) : (
          <DataTable
            className="relative min-w-[900px]"
            columns={columns}
            data={rows}
            getRowId={(row) =>
              config.custom_strings[row.array_index]?.id ??
              String(row.array_index)
            }
            label={t('customStrings')}
            rowAttributes={(row) => ({
              'data-redaction-array-index': row.array_index,
            })}
          />
        )}

        <TablePagination
          first={customStringFirst}
          onChange={({ first: nextFirst, rows: pageRows }) =>
            onPage(nextFirst, pageRows)
          }
          pageSizeOptions={STANDARD_PAGE_SIZE_OPTIONS}
          rows={customStringRows}
          total={total}
        />
      </section>

      {editIndex !== null && config.custom_strings[editIndex] && (
        <EditRuleDialog
          triggerId={`${editTriggerId}-${editIndex}`}
          rule={config.custom_strings[editIndex]}
          rules={config.custom_strings}
          workspace={workspace}
          onClose={() => setEditIndex(null)}
          onApply={(value) => {
            onUpdateRule(editIndex, value)
            setEditIndex(null)
          }}
        />
      )}
      <DeleteRuleConfirmDialog
        onConfirm={confirmDelete}
        onOpenChange={(open) => {
          if (!open) setDeleteIndex(null)
        }}
        open={deleteIndex !== null}
      />
    </div>
  )
}
