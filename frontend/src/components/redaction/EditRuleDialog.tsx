import { useState } from 'react'
import { useForm, useStore } from '@tanstack/react-form'
import { useMutation } from '@tanstack/react-query'
import { previewRedactionMutation } from '@/generated/admin-api/@tanstack/react-query.gen'
import { formatApiError } from '@/api'
import { Button, Input, Textarea } from '@cloudiful/ui/controls'
import { Checkbox } from '@/components/ui/checkbox'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import type { CustomStringRuleSchema } from '@/generated/admin-api'
import { useLocale } from '@/lib/i18n'
import { matchTypeHints, type RedactionWorkspaceView } from '@/models/redaction'
import { emptyRedactionDraft } from '@/lib/redaction'

export function EditRuleDialog({
  triggerId,
  rule,
  rules,
  workspace,
  onClose,
  onApply,
}: {
  triggerId: string
  rule: CustomStringRuleSchema
  rules: CustomStringRuleSchema[]
  workspace: RedactionWorkspaceView
  onClose: () => void
  onApply: (value: CustomStringRuleSchema) => void
}) {
  const { t } = useLocale()
  const [reveal, setReveal] = useState(false)
  const form = useForm({ defaultValues: rule })
  const value = useStore(form.store, (state) => state.values)
  const pattern = value.pattern.trim()
  const [sample, setSample] = useState('')
  const test = useMutation({ ...previewRedactionMutation(), gcTime: 0 })
  const submitted = test.variables?.body
  const testedRule = submitted?.custom_strings[0]
  const current =
    submitted?.text === sample &&
    testedRule?.pattern === pattern &&
    testedRule.match_type === value.match_type &&
    testedRule.scope === value.scope
  const result = current ? test.data?.preview : undefined
  function runTest() {
    if (test.isPending || !sample.trim() || !pattern || error) return
    test.mutate({
      body: {
        enabled: true,
        input_kind: 'text',
        text: sample,
        rules: {
          secret: false,
          email: false,
          ip: false,
          cidr: false,
          domain: false,
          url: false,
          phone: false,
          person: false,
          organization: false,
        },
        custom_strings: [
          { pattern, match_type: value.match_type, scope: value.scope },
        ],
      },
    })
  }
  const duplicate = rules.findIndex(
    (other) =>
      other !== rule &&
      other.pattern.trim() === pattern &&
      other.match_type === value.match_type &&
      other.scope === value.scope,
  )
  const error = pattern.includes('[[RDX:v2:')
    ? t('ruleReservedToken')
    : pattern && duplicate >= 0
      ? `${t('ruleDuplicateHint')} ${t('ruleNumbers')}${duplicate + 1}`
      : ''
  return (
    <Dialog open onOpenChange={(open) => !open && !test.isPending && onClose()}>
      <DialogContent
        className="max-h-[90dvh] overflow-y-auto"
        showCloseButton={!test.isPending}
        onCloseAutoFocus={(event) => {
          const trigger = document.getElementById(triggerId)
          if (trigger) {
            event.preventDefault()
            trigger.focus()
          }
        }}
      >
        <DialogHeader>
          <DialogTitle>{t('editCustomRule')}</DialogTitle>
          <DialogDescription>{t('ruleMetadataHint')}</DialogDescription>
        </DialogHeader>
        <label className="grid gap-1 text-sm">
          {t('name')}
          <Input
            autoComplete="off"
            value={value.name ?? ''}
            onChange={(event) => form.setFieldValue('name', event.target.value)}
          />
        </label>
        <label className="grid gap-1 text-sm">
          {t('pattern')}
          <Input
            autoComplete="off"
            spellCheck={false}
            type={reveal ? 'text' : 'password'}
            value={value.pattern}
            aria-invalid={Boolean(error)}
            onChange={(event) =>
              form.setFieldValue('pattern', event.target.value)
            }
          />
        </label>
        {error && (
          <p role="alert" className="text-sm text-destructive">
            {error}
          </p>
        )}
        <label className="flex items-center gap-2 text-sm">
          <Checkbox
            checked={reveal}
            onCheckedChange={(checked) => setReveal(checked === true)}
          />
          {t('showRulePattern')}
        </label>
        <fieldset className="flex flex-wrap gap-3 text-sm">
          <legend className="mb-2 font-medium">{t('matchType')}</legend>
          {workspace.match_type_options.map((option) => (
            <label key={option.value} className="flex items-center gap-1.5">
              <input
                type="radio"
                name="edit-match"
                checked={value.match_type === option.value}
                onChange={() => form.setFieldValue('match_type', option.value)}
              />
              {option.label}
            </label>
          ))}
        </fieldset>
        <p className="text-xs text-muted-foreground">
          {t(matchTypeHints[value.match_type])}
        </p>
        <fieldset className="flex gap-3 text-sm">
          <legend className="mb-2 font-medium">{t('scopeField')}</legend>
          {workspace.scope_options.map((option) => (
            <label key={option.value} className="flex items-center gap-1.5">
              <input
                type="radio"
                name="edit-scope"
                checked={value.scope === option.value}
                onChange={() => form.setFieldValue('scope', option.value)}
              />
              {option.label}
            </label>
          ))}
        </fieldset>
        <p className="text-xs text-muted-foreground">{t('scopeFieldHint')}</p>
        <label className="grid gap-1 text-sm">
          {t('ruleNote')}
          <Textarea
            autoComplete="off"
            value={value.note ?? ''}
            onChange={(event) => form.setFieldValue('note', event.target.value)}
          />
        </label>
        <label className="flex items-center gap-2 text-sm">
          <Checkbox
            checked={!value.disabled}
            onCheckedChange={(checked) =>
              form.setFieldValue('disabled', checked !== true)
            }
          />
          {t('ruleEnabled')}
        </label>
        <details className="min-w-0 rounded-md border p-3 text-sm">
          <summary className="cursor-pointer font-medium">
            {t('testSingleRule')}
          </summary>
          <div className="mt-3 grid min-w-0 gap-2">
            <p className="text-xs text-muted-foreground">
              {t('testSingleHint')}
            </p>
            <Textarea
              aria-label={t('redactionInput')}
              autoComplete="off"
              spellCheck={false}
              rows={3}
              value={sample}
              onChange={(event) => setSample(event.target.value)}
            />
            <Button
              variant="outline"
              loading={test.isPending}
              disabled={!sample.trim() || !pattern || Boolean(error)}
              onClick={runTest}
            >
              {t('testSingleRun')}
            </Button>
            {current && test.isError && (
              <p role="alert" className="break-all text-destructive">
                {formatApiError(test.error)}
              </p>
            )}
            {result && (
              <div role="status" className="grid min-w-0 gap-1">
                <span>
                  {t('testReplacementCount')}{' '}
                  {result.applied_replacements.length}
                </span>
                <pre className="max-h-40 overflow-auto rounded-md bg-muted p-2 text-xs break-all whitespace-pre-wrap">
                  {result.redacted_text}
                </pre>
              </div>
            )}
          </div>
        </details>
        {test.isError && !test.variables?.body.enabled && (
          <p role="alert">{formatApiError(test.error)}</p>
        )}
        <DialogFooter>
          <Button
            type="button"
            variant="outline"
            disabled={test.isPending}
            onClick={onClose}
          >
            {t('cancel')}
          </Button>
          <Button
            type="button"
            disabled={test.isPending || !pattern || Boolean(error)}
            onClick={() =>
              test.mutate(
                {
                  body: {
                    ...emptyRedactionDraft(),
                    enabled: false,
                    input_kind: 'text',
                    text: '',
                    custom_strings: [{ ...value, pattern }],
                  },
                },
                {
                  onSuccess: () => {
                    if (form.state.values === value)
                      onApply({ ...value, pattern })
                  },
                },
              )
            }
          >
            {t('updateRuleDraft')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
