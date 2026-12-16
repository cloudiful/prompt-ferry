import type { CustomStringRuleSchema } from './generated/admin-api'

export type CustomStringRuleWarning = {
  duplicate: boolean
  conflict: boolean
  invalidPattern: boolean
}

export const EMPTY_RULE_WARNING: CustomStringRuleWarning = {
  duplicate: false,
  conflict: false,
  invalidPattern: false,
}

function ruleSignature(rule: {
  pattern: string
  match_type: string
  scope: string
}): string {
  return `${rule.pattern.trim()}::${rule.match_type}::${rule.scope}`
}

export function prepareRuleBatch(
  existing: CustomStringRuleSchema[],
  text: string,
  match_type: CustomStringRuleSchema['match_type'],
  scope: CustomStringRuleSchema['scope'],
) {
  const seen = new Set(existing.map(ruleSignature))
  const additions: CustomStringRuleSchema[] = []
  const invalidLines: number[] = []
  const sourceLines: number[] = []
  let duplicates = 0
  text.split(/\r\n?|\n/).forEach((line, index) => {
    const pattern = line.trim()
    if (!pattern) return
    if (pattern.includes('[[RDX:v2:')) {
      invalidLines.push(index + 1)
      return
    }
    const rule = { pattern, match_type, scope }
    const key = ruleSignature(rule)
    if (seen.has(key)) {
      duplicates++
      return
    }
    seen.add(key)
    additions.push(rule)
    sourceLines.push(index + 1)
  })
  return { additions, duplicates, invalidLines, sourceLines }
}

function rulePatternKey(rule: { pattern: string }): string {
  return rule.pattern.trim()
}

export function findRuleWarnings(
  rules: CustomStringRuleSchema[],
): CustomStringRuleWarning[] {
  const signatures = new Map<string, number>()
  const patterns = new Map<string, number>()
  for (const rule of rules) {
    if (!rule.pattern.trim()) continue
    const signature = ruleSignature(rule)
    signatures.set(signature, (signatures.get(signature) ?? 0) + 1)
    const key = rulePatternKey(rule)
    patterns.set(key, (patterns.get(key) ?? 0) + 1)
  }
  return rules.map((rule) => {
    const trimmed = rule.pattern.trim()
    if (!trimmed) return { ...EMPTY_RULE_WARNING, invalidPattern: true }
    const invalidPattern = trimmed.includes('[[RDX:v2:')
    const signature = ruleSignature(rule)
    const pattern = rulePatternKey(rule)
    const signatureCount = signatures.get(signature) ?? 0
    const patternCount = patterns.get(pattern) ?? 0
    return {
      duplicate: signatureCount > 1,
      conflict:
        !signatureCount || signatureCount === 1 ? patternCount > 1 : false,
      invalidPattern,
    }
  })
}
