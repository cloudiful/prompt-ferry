import type { RequestRecordFullResponse } from '@/generated/admin-api'
import { Badge } from '@cloudiful/ui/controls'
import { CopyButton } from '@cloudiful/ui/feedback'
import { useLocale } from '@/lib/i18n'
import {
  usageReasoningEffortDisplay,
  type UsageDetailView,
} from '@/lib/usage-detail-model'

type UsageContextSectionProps = {
  detail: UsageDetailView
  requestFull: RequestRecordFullResponse | null
}

/**
 * The AI request context: model, upstream identity, client key, conversation
 * identity, session header and the reasoning effort when it is known.
 */
export function UsageContextSection({
  detail,
  requestFull,
}: UsageContextSectionProps) {
  const { t } = useLocale()
  const reasoning = usageReasoningEffortDisplay(detail, requestFull)
  const identifiers = [
    [t('upstreamId'), detail.endpoint_id],
    [t('upstreamKey'), detail.endpoint_key_id],
    [t('conversationId'), detail.conversation_id],
    [t('sessionHeaderId'), detail.session_header_id],
    [t('sessionParentId'), detail.session_parent_id],
  ] as const
  const key = detail.endpoint_key_label || detail.endpoint_key_id
  const source = detail.conversation_source_label
  return (
    <section
      className="grid min-w-0 grid-cols-1 gap-2 rounded border p-3 [overflow-wrap:anywhere]"
      data-usage-context-section
    >
      <h2 className="text-sm font-semibold">{t('requestContext')}</h2>
      <div className="grid gap-2 sm:grid-cols-2 lg:grid-cols-3">
        <Field label={t('model')}>{detail.model_display}</Field>
        <Field label={t('upstream')}>{detail.target}</Field>
        {key && <Field label={t('upstreamKey')}>{key}</Field>}
        {detail.client_key_label && (
          <Field label={t('clientKey')}>{detail.client_key_label}</Field>
        )}
        {reasoning && <Field label={t('reasoningEffort')}>{reasoning}</Field>}
        {(detail.conversation_seq != null ||
          detail.is_first_turn ||
          detail.is_sub_session) && (
          <Field label={t('conversationSeq')}>
            <span className="flex flex-wrap gap-1">
              {detail.conversation_seq != null && (
                <Badge>#{detail.conversation_seq}</Badge>
              )}
              {detail.is_first_turn && <Badge>{t('firstTurn')}</Badge>}
              {detail.is_sub_session && <Badge>{t('subSession')}</Badge>}
            </span>
          </Field>
        )}
        {source !== 'none' && (
          <Field label={t('conversationSource')}>{source}</Field>
        )}
      </div>
      {identifiers.some(([, value]) => value) && (
        <details key={detail.record_id}>
          <summary className="cursor-pointer py-1 text-sm font-medium">
            {t('contextIdentifiers')}
          </summary>
          <div className="grid gap-2 pt-1">
            {identifiers.map(
              ([label, value]) =>
                value && (
                  <div
                    key={label}
                    className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-2"
                  >
                    <Field label={label}>{value}</Field>
                    <CopyButton
                      value={value}
                      labels={{
                        idle: `${t('copy')} ${label}`,
                        copied: t('copyDone'),
                        failed: t('copyFailed'),
                      }}
                    />
                  </div>
                ),
            )}
          </div>
        </details>
      )}
    </section>
  )
}

function Field({
  children,
  label,
}: {
  children: React.ReactNode
  label: string
}) {
  return (
    <div className="grid min-w-0 content-start gap-px">
      <span className="text-[0.72rem] text-muted-foreground">{label}</span>
      <strong className="text-[0.8rem] leading-[1.45] font-semibold">
        {children}
      </strong>
    </div>
  )
}
