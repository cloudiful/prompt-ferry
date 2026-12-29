import type { ReactNode } from 'react'
import { Button } from '@cloudiful/ui/controls'
import { useNavigate, useSearchParams } from 'react-router'
import type { AvailableModel } from '@/generated/admin-api'
import { useLocale } from '@/lib/i18n'
import { useSessionStore } from '@/lib/session'
import { CatalogPrice } from './CatalogPrice'

export function ModelDetails({
  model,
  children,
}: {
  model: AvailableModel
  children: ReactNode
}) {
  const { t } = useLocale()
  const admin = useSessionStore((s) => s.me?.is_admin)
  const navigate = useNavigate()
  const [search] = useSearchParams()
  const params = new URLSearchParams(search)
  params.delete('model')
  params.delete('pricing')
  params.set('view', 'routes')
  const support = (value?: boolean | null) =>
    value == null ? null : t(value ? 'modelYes' : 'modelNo')
  const tokens = (value?: number | null) =>
    value == null ? null : t('routeExactTokens', { value })
  const fields = [
    [t('routeContext'), tokens(model.context_length)],
    [t('routeOutput'), tokens(model.max_completion_tokens)],
    [t('tools'), support(model.tools)],
    [t('modelReasoning'), support(model.reasoning)],
    [t('modelInputs'), model.input_modalities?.join(', ')],
    [t('modelOutputs'), model.output_modalities?.join(', ')],
  ]
  return (
    <article className="grid min-w-0 gap-4 rounded-lg border bg-card p-4 text-sm wrap-anywhere">
      {children}
      <div className="grid gap-1">
        <h2 className="font-semibold">{t('bwPrice')}</h2>
        <CatalogPrice model={model} exact />
      </div>
      <dl className="grid grid-cols-2 gap-3 sm:grid-cols-3">
        {fields.map(
          ([label, value]) =>
            value && (
              <div key={label}>
                <dt className="text-muted-foreground">{label}</dt>
                <dd>{value}</dd>
              </div>
            ),
        )}
      </dl>
      <div className="flex flex-wrap items-center gap-2">
        {model.model_pattern && (
          <span>
            {t('modelRoute')}: <strong>{model.model_pattern}</strong>
          </span>
        )}
        {admin && (
          <>
            <Button
              variant="outline"
              onClick={() =>
                navigate(
                  { search: params.toString() },
                  {
                    state: {
                      routeForModel: {
                        rule: model.winning_route_id,
                        model: model.id,
                      },
                    },
                  },
                )
              }
            >
              {t(model.winning_route_id ? 'editModelRoute' : 'newModelRoute')}
            </Button>
            <Button
              variant="outline"
              onClick={() => {
                params.set('pricing', model.id)
                void navigate({ search: params.toString() })
              }}
            >
              {t('bwPrices')}
            </Button>
          </>
        )}
      </div>
    </article>
  )
}
