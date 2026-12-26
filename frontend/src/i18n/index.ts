import { publicAccountMessages } from './modules/public-accounts'
import { walletMessages } from './modules/wallet'
import { authMessages } from './modules/auth'
import { coreMessages } from './modules/core'
import { endpointMessages } from './modules/endpoints'
import { endpointOpenAiMessages } from './modules/endpoints.openai'
import { mcpMessages } from './modules/mcp'
import { nodeMessages } from './modules/node'
import { redactionMessages } from './modules/redaction'
import { settingsMessages } from './modules/settings'
import { usageMessages } from './modules/usage'
import { userMessages } from './modules/users'

export type Locale = 'zh-CN' | 'en-US'

export const localeOptions: Array<{ label: string; value: Locale }> = [
  { label: '中文', value: 'zh-CN' },
  { label: 'English', value: 'en-US' },
]

const modules = [
  publicAccountMessages,
  walletMessages,
  coreMessages,
  authMessages,
  userMessages,
  endpointMessages,
  endpointOpenAiMessages,
  mcpMessages,
  nodeMessages,
  redactionMessages,
  settingsMessages,
  usageMessages,
] as const

function mergeLocale(locale: Locale) {
  return Object.assign({}, ...modules.map((module) => module[locale]))
}

export const messages = {
  'zh-CN': mergeLocale('zh-CN'),
  'en-US': mergeLocale('en-US'),
} as const

export type MessageKey = keyof (typeof messages)['zh-CN']
export type TranslateFn = (key: MessageKey, ...args: unknown[]) => string

export function normalizeLocale(value: string | null): Locale {
  return value === 'en-US' ? 'en-US' : 'zh-CN'
}
