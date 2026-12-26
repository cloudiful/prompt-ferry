import type {
  RedactionConfigSchema,
  RedactionInputKindSchema,
  RedactionPreviewSchema,
} from '../generated/admin-api'

export const matchTypeHints = {
  exact: 'matchTypeExactHint',
  contains: 'matchTypeContainsHint',
  regex: 'matchTypeRegexHint',
  word: 'matchTypeWordHint',
  whole_line: 'matchTypeWholeLineHint',
  wildcard: 'matchTypeWildcardHint',
} as const

export type RedactionRuleOptionView = {
  key: keyof RedactionConfigSchema['rules']
  label: string
  example: string
}

export type RedactionOptionView<T = string> = {
  label: string
  value: T
}

export type RedactionPreviewStatView = {
  label: string
  value: string
}

export type RedactionWorkspaceView = {
  enabled_rule_count: number
  rule_options: RedactionRuleOptionView[]
  input_kind_options: RedactionOptionView<RedactionInputKindSchema>[]
  match_type_options: RedactionOptionView<
    'exact' | 'contains' | 'regex' | 'word' | 'whole_line' | 'wildcard'
  >[]
  scope_options: RedactionOptionView<'text' | 'line'>[]
  preview_stats: RedactionPreviewStatView[]
  findings_count: number
  replacements_count: number
}

export function createRedactionWorkspaceView(options: {
  config: RedactionConfigSchema
  previewResult: RedactionPreviewSchema | null
  t: TranslateFn
}): RedactionWorkspaceView {
  const ruleOptions: RedactionRuleOptionView[] = [
    {
      key: 'secret',
      label: options.t('ruleSecret'),
      example: 'Authorization: Bearer …',
    },
    {
      key: 'email',
      label: options.t('ruleEmail'),
      example: 'alice@example.com',
    },
    { key: 'ip', label: options.t('ruleIp'), example: '192.168.1.10' },
    { key: 'cidr', label: options.t('ruleCidr'), example: '10.0.0.0/8' },
  ]
  const stats = options.previewResult?.stats
  return {
    enabled_rule_count: ruleOptions.filter(
      (rule) => options.config.rules[rule.key],
    ).length,
    rule_options: ruleOptions,
    input_kind_options: [
      { label: options.t('textScope'), value: 'text' },
      { label: 'Git diff', value: 'git_diff' },
    ],
    match_type_options: [
      { label: options.t('exact'), value: 'exact' },
      { label: options.t('contains'), value: 'contains' },
      { label: options.t('regex'), value: 'regex' },
      { label: options.t('wordMatch'), value: 'word' },
      { label: options.t('wholeLineMatch'), value: 'whole_line' },
      { label: options.t('wildcardMatch'), value: 'wildcard' },
    ],
    scope_options: [
      { label: options.t('textScope'), value: 'text' },
      { label: options.t('lineScope'), value: 'line' },
    ],
    preview_stats: [
      {
        label: options.t('findings'),
        value: String(stats?.total_findings ?? 0),
      },
      {
        label: options.t('replacements'),
        value: String(stats?.applied_replacements ?? 0),
      },
      {
        label: options.t('failed'),
        value: String(stats?.dropped_findings ?? 0),
      },
      {
        label: 'LLM',
        value: stats
          ? stats.llm_configured
            ? options.t('active')
            : options.t('disabled')
          : '-',
      },
    ],
    findings_count: options.previewResult?.findings.length ?? 0,
    replacements_count: options.previewResult?.applied_replacements.length ?? 0,
  }
}
