import type { LucideIcon } from 'lucide-react'
import {
  Blocks,
  Cable,
  ChartColumn,
  Database,
  KeyRound,
  Plug,
  Settings,
  ShieldCheck,
  Users,
  Wallet,
  Coins,
} from 'lucide-react'
import type { MessageKey } from '@/i18n'

export type AppRoute = {
  id: string
  path: string
  titleKey: MessageKey
  adminOnly: boolean
}

export type NavSection = {
  id: string
  labelKey: MessageKey
  icon: LucideIcon
  adminOnly?: boolean
  routes: AppRoute[]
}

export const navSections: NavSection[] = [
  {
    id: 'api-keys',
    labelKey: 'apiKeys',
    icon: KeyRound,
    routes: [
      {
        id: 'R-API-KEYS',
        path: '/api-keys',
        titleKey: 'apiKeys',
        adminOnly: false,
      },
    ],
  },
  {
    id: 'available-models',
    labelKey: 'availableModels',
    icon: Database,
    routes: [
      {
        id: 'R-AVAILABLE-MODELS',
        path: '/available-models',
        titleKey: 'availableModels',
        adminOnly: false,
      },
    ],
  },
  {
    id: 'wallet',
    labelKey: 'myWallet',
    icon: Wallet,
    routes: [
      {
        id: 'R-WALLET',
        path: '/wallet',
        titleKey: 'myWallet',
        adminOnly: false,
      },
    ],
  },
  {
    id: 'billing',
    labelKey: 'adminBilling',
    icon: Coins,
    adminOnly: true,
    routes: [
      {
        id: 'R-BILLING',
        path: '/billing',
        titleKey: 'adminBilling',
        adminOnly: true,
      },
    ],
  },
  {
    id: 'users',
    labelKey: 'user',
    icon: Users,
    adminOnly: true,
    routes: [
      {
        id: 'R-USERS',
        path: '/users',
        titleKey: 'user',
        adminOnly: true,
      },
    ],
  },
  {
    id: 'endpoints',
    labelKey: 'upstream',
    icon: Cable,
    routes: [
      {
        id: 'R-ENDPOINTS-UPSTREAMS',
        path: '/endpoints/upstreams',
        titleKey: 'endpoint',
        adminOnly: false,
      },
      {
        id: 'R-ENDPOINTS-ROUTES',
        path: '/endpoints/routes',
        titleKey: 'modelRoute',
        adminOnly: false,
      },
    ],
  },
  {
    id: 'mcp',
    labelKey: 'mcp',
    icon: Blocks,
    routes: [{ id: 'R-MCP', path: '/mcp', titleKey: 'mcp', adminOnly: false }],
  },
  {
    id: 'nodes',
    labelKey: 'nodeGroups',
    icon: Plug,
    adminOnly: true,
    routes: [
      {
        id: 'R-NODES',
        path: '/nodes',
        titleKey: 'nodeGroups',
        adminOnly: true,
      },
    ],
  },

  {
    id: 'redaction',
    labelKey: 'redaction',
    icon: ShieldCheck,
    routes: [
      {
        id: 'R-REDACTION-RULES',
        path: '/redaction/rules',
        titleKey: 'redactionRules',
        adminOnly: false,
      },
      {
        id: 'R-REDACTION-PREVIEW',
        path: '/redaction/preview',
        titleKey: 'redactionPreview',
        adminOnly: false,
      },
    ],
  },
  {
    id: 'request-records',
    labelKey: 'requestRecords',
    icon: ChartColumn,
    routes: [
      {
        id: 'R-USAGE-AI',
        path: '/request-records/ai',
        titleKey: 'aiRequests',
        adminOnly: false,
      },
      {
        id: 'R-USAGE-MCP',
        path: '/request-records/mcp',
        titleKey: 'mcpCalls',
        adminOnly: false,
      },
    ],
  },
  {
    id: 'settings',
    labelKey: 'settings',
    icon: Settings,
    routes: [
      {
        id: 'R-SETTINGS-GENERAL',
        path: '/settings/general',
        titleKey: 'settingsGeneral',
        adminOnly: false,
      },
      {
        id: 'R-SECURITY',
        path: '/settings/security',
        titleKey: 'account',
        adminOnly: false,
      },
      {
        id: 'R-SETTINGS-REQUESTS',
        path: '/settings/requests',
        titleKey: 'settingsUsage',
        adminOnly: true,
      },
      {
        id: 'R-SETTINGS-NETWORK',
        path: '/settings/network',
        titleKey: 'settingsNetwork',
        adminOnly: true,
      },
      {
        id: 'R-SETTINGS-STORAGE',
        path: '/settings/storage',
        titleKey: 'settingsStorage',
        adminOnly: true,
      },
      {
        id: 'R-SETTINGS-CACHE-ALERT',
        path: '/settings/cache-alert',
        titleKey: 'settingsCacheAlert',
        adminOnly: true,
      },
      {
        id: 'R-SETTINGS-CONFIG-ARCHIVE',
        path: '/settings/config-archive',
        titleKey: 'settingsConfigArchive',
        adminOnly: true,
      },
    ],
  },
]

export const appRoutes = navSections.flatMap((section) => section.routes)

export function visibleNavSections(isAdmin: boolean): NavSection[] {
  return navSections.flatMap((section) => {
    if (section.adminOnly && !isAdmin) return []
    const routes = section.routes.filter((route) => isAdmin || !route.adminOnly)
    return routes.length > 0 ? [{ ...section, routes }] : []
  })
}

export function routeForPath(path: string): AppRoute | undefined {
  return appRoutes.find((route) => route.path === path)
}

export function routeHeaderPath(path: string): MessageKey[] {
  const route = routeForPath(path)
  if (!route) return ['workspaceTitle']
  const section = navSections.find((item) => item.routes.includes(route))
  if (
    section &&
    section.routes.length > 1 &&
    section.labelKey !== route.titleKey
  ) {
    return [section.labelKey, route.titleKey]
  }
  return [route.titleKey]
}

export function defaultNavPath(isAdmin: boolean): string {
  return visibleNavSections(isAdmin)[0]?.routes[0]?.path ?? '/settings/general'
}
