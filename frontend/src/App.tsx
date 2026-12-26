import { useState } from 'react'
import {
  BrowserRouter,
  Navigate,
  Route,
  Routes,
  useLocation,
} from 'react-router'
import { LoginPage } from '@/pages/LoginPage'
import { ConsentPage } from '@/pages/ConsentPage'
import { SetupPage } from '@/pages/SetupPage'
import { NodesPage } from '@/pages/NodesPage'
import { AppShell } from '@/layouts/AppShell'
import { ApiKeysPage } from '@/pages/ApiKeysPage'
import { AvailableModelsPage } from '@/pages/AvailableModelsPage'
import { WalletPage, BillingPage } from '@/pages/WalletPage'
import { UsersPage } from '@/pages/UsersPage'
import { PublicAccountsPage } from '@/pages/PublicAccountsPage'
import { EndpointsPage } from '@/pages/EndpointsPage'
import { ModelRoutesPage } from '@/pages/ModelRoutesPage'
import { McpPage } from '@/pages/McpPage'
import { AccountPage } from '@/pages/AccountPage'
import { RedactionPage } from '@/pages/RedactionPage'
import { SettingsPage } from '@/pages/SettingsPage'
import { UsagePage } from '@/pages/UsagePage'
import { appRoutes, type AppRoute } from '@/lib/nav'
import { createAppQueryClient } from '@/lib/query'
import {
  AdminGuard,
  GuardedFoundationRoute,
  SessionAuthGate,
} from '@/lib/router'
import { LocaleProvider } from '@/lib/i18n'
import { NotifierProvider } from '@/lib/notifier'
import { QueryClientProvider } from '@tanstack/react-query'

function LegacyPools() {
  const { search, hash } = useLocation()
  return (
    <Navigate replace to={{ pathname: '/endpoints/accounts', search, hash }} />
  )
}

function AppRouteElement({ route }: { route: AppRoute }) {
  switch (route.id) {
    case 'R-API-KEYS':
      return <ApiKeysPage />
    case 'R-AVAILABLE-MODELS':
      return <AvailableModelsPage />
    case 'R-WALLET':
      return <WalletPage />
    case 'R-BILLING':
      return (
        <AdminGuard>
          <BillingPage />
        </AdminGuard>
      )
    case 'R-USERS':
      return (
        <AdminGuard>
          <UsersPage />
        </AdminGuard>
      )
    case 'R-ENDPOINTS-UPSTREAMS':
      return <EndpointsPage />
    case 'R-PUBLIC-ACCOUNTS':
      return <PublicAccountsPage />
    case 'R-ENDPOINTS-ROUTES':
      return <ModelRoutesPage />
    case 'R-MCP':
      return <McpPage />
    case 'R-SECURITY':
      return <AccountPage />
    case 'R-REDACTION-RULES':
    case 'R-REDACTION-PREVIEW':
      return <RedactionPage />
    case 'R-USAGE-AI':
    case 'R-USAGE-MCP':
      return <UsagePage />
    case 'R-SETTINGS-GENERAL':
      return <SettingsPage />
    case 'R-SETTINGS-REQUESTS':
      return (
        <AdminGuard>
          <SettingsPage />
        </AdminGuard>
      )
    case 'R-SETTINGS-NETWORK':
    case 'R-SETTINGS-STORAGE':
    case 'R-SETTINGS-CACHE-ALERT':
    case 'R-SETTINGS-CONFIG-ARCHIVE':
      return (
        <AdminGuard>
          <SettingsPage />
        </AdminGuard>
      )
    case 'R-NODES':
      return (
        <AdminGuard>
          <NodesPage />
        </AdminGuard>
      )
    default:
      return <GuardedFoundationRoute route={route} />
  }
}

export default function App() {
  const [queryClient] = useState(createAppQueryClient)

  return (
    <QueryClientProvider client={queryClient}>
      <LocaleProvider>
        <NotifierProvider>
          <BrowserRouter>
            <Routes>
              <Route element={<LoginPage />} path="/login" />
              <Route element={<SetupPage />} path="/setup" />
              <Route element={<SessionAuthGate />}>
                <Route element={<ConsentPage />} path="/oauth/consent" />
                <Route element={<AppShell />}>
                  <Route
                    element={<Navigate replace to="/api-keys" />}
                    path="/"
                  />
                  <Route
                    element={<Navigate replace to="/endpoints/upstreams" />}
                    path="/endpoints"
                  />
                  <Route
                    element={<Navigate replace to="/redaction/rules" />}
                    path="/redaction"
                  />
                  <Route
                    element={<Navigate replace to="/request-records/ai" />}
                    path="/request-records"
                  />
                  <Route
                    element={<Navigate replace to="/settings/general" />}
                    path="/settings"
                  />
                  <Route
                    element={
                      <Navigate
                        replace
                        to="/settings/security?tab=authorized-apps"
                      />
                    }
                    path="/mcp-grants"
                  />
                  <Route
                    path="/node"
                    element={
                      <AdminGuard>
                        <Navigate replace to="/nodes" />
                      </AdminGuard>
                    }
                  />
                  <Route
                    path="/endpoints/account-pools"
                    element={<LegacyPools />}
                  />
                  {appRoutes.map((route) => (
                    <Route
                      element={<AppRouteElement route={route} />}
                      key={route.id}
                      path={route.path}
                    />
                  ))}
                  <Route
                    element={<Navigate replace to="/api-keys" />}
                    path="*"
                  />
                </Route>
              </Route>
              <Route element={<Navigate replace to="/api-keys" />} path="*" />
            </Routes>
          </BrowserRouter>
        </NotifierProvider>
      </LocaleProvider>
    </QueryClientProvider>
  )
}
