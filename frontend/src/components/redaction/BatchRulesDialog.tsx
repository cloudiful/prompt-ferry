import { useMemo, useState } from 'react'
import { useForm, useStore } from '@tanstack/react-form'
import { Button, Textarea } from '@cloudiful/ui/controls'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from '@/components/ui/dialog'
import type { CustomStringRuleSchema } from '@/generated/admin-api'
import { useLocale } from '@/lib/i18n'
import { matchTypeHints, type RedactionWorkspaceView } from '@/models/redaction'
import { prepareRuleBatch } from '@/redaction-rules'
import { useMutation } from '@tanstack/react-query'
import { previewRedactionMutation } from '@/generated/admin-api/@tanstack/react-query.gen'
import { emptyRedactionDraft } from '@/lib/redaction'
import { formatApiError } from '@/api'

export function BatchRulesDialog({
  existing,
  workspace,
  disabled,
  onAdd,
}: {
  existing: CustomStringRuleSchema[]
  workspace: RedactionWorkspaceView
  disabled: boolean
  onAdd: (rules: CustomStringRuleSchema[]) => void
}) {
  const { t } = useLocale()
  const [open, setOpen] = useState(false)
  const form = useForm({
    defaultValues: {
      pattern: '',
      match_type: 'contains',
      scope: 'text',
    } as CustomStringRuleSchema,
  })
  const values = useStore(form.store, (state) => state.values)
  const validation = useMutation({ ...previewRedactionMutation(), gcTime: 0 })
  const { additions, duplicates, invalidLines, sourceLines } = useMemo(
    () =>
      prepareRuleBatch(
        existing,
        values.pattern,
        values.match_type,
        values.scope,
      ),
    [existing, values],
  )
  function toggle(next: boolean) {
    if (validation.isPending) return
    if (!next) {
      form.reset()
      validation.reset()
    }
    setOpen(next)
  }
  return (
    <Dialog open={open} onOpenChange={toggle}>
      <DialogTrigger asChild>
        <Button type="button" variant="outline" disabled={disabled}>
          {t('batchRules')}
        </Button>
      </DialogTrigger>
      <DialogContent className="max-h-[90dvh] overflow-y-auto">
        <DialogHeader>
          <DialogTitle>{t('batchRules')}</DialogTitle>
          <DialogDescription>{t('batchHint')}</DialogDescription>
        </DialogHeader>
        <Textarea
          aria-label={t('pattern')}
          aria-invalid={invalidLines.length > 0}
          autoComplete="off"
          autoCapitalize="off"
          autoCorrect="off"
          spellCheck={false}
          className="min-h-36 font-mono text-sm"
          placeholder={'git.example.com\napi.example.com'}
          value={values.pattern}
          onChange={(event) =>
            form.setFieldValue('pattern', event.target.value)
          }
        />
        <fieldset className="flex flex-wrap gap-3 text-sm">
          <legend className="mb-2 font-medium">{t('matchType')}</legend>
          {workspace.match_type_options.map(({ label, value }) => (
            <label key={value} className="flex items-center gap-1.5">
              <input
                type="radio"
                name="batch-match"
                checked={values.match_type === value}
                onChange={() => form.setFieldValue('match_type', value)}
              />
              {label}
            </label>
          ))}
        </fieldset>
        <p className="text-xs text-muted-foreground">
          {t(matchTypeHints[values.match_type])}
        </p>
        <fieldset className="flex gap-3 text-sm">
          <legend className="mb-2 font-medium">{t('scopeField')}</legend>
          {workspace.scope_options.map(({ label, value }) => (
            <label key={value} className="flex items-center gap-1.5">
              <input
                type="radio"
                name="batch-scope"
                checked={values.scope === value}
                onChange={() => form.setFieldValue('scope', value)}
              />
              {label}
            </label>
          ))}
        </fieldset>
        <p className="text-xs text-muted-foreground">{t('scopeFieldHint')}</p>
        <div className="text-sm" aria-live="polite">
          {t('batchNew')} {additions.length} · {t('batchDuplicates')}{' '}
          {duplicates}
          {invalidLines.length > 0 && (
            <p className="text-destructive">
              {t('batchInvalid')}
              {invalidLines.join(', ')}
            </p>
          )}
        </div>
        {validation.isError &&
          validation.variables?.body.custom_strings === additions && (
            <p role="alert">
              {formatApiError(validation.error).replace(
                /rule (\d+):/,
                (_, index) =>
                  `${t('batchInvalid')}${sourceLines[Number(index) - 1]}: `,
              )}
            </p>
          )}
        <DialogFooter>
          <Button
            disabled={validation.isPending}
            type="button"
            variant="outline"
            onClick={() => toggle(false)}
          >
            {t('deleteRuleCancel')}
          </Button>
          <Button
            type="button"
            disabled={
              disabled ||
              validation.isPending ||
              !additions.length ||
              invalidLines.length > 0
            }
            onClick={() =>
              validation.mutate(
                {
                  body: {
                    ...emptyRedactionDraft(),
                    enabled: false,
                    input_kind: 'text',
                    text: '',
                    custom_strings: additions,
                  },
                },
                {
                  onSuccess: () => {
                    if (form.state.values !== values) return
                    onAdd(additions)
                    toggle(false)
                  },
                },
              )
            }
          >
            {t('batchApply')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
