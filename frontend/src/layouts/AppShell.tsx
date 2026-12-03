import { useState } from 'react'
import { Link, Outlet, useLocation, useNavigate } from 'react-router'
import { AppShell as SharedAppShell, type NavItem } from '@cloudiful/ui'
import { LogOut } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { HeaderActionsContext } from '@/components/layout/HeaderActions'
import { defaultNavPath, routeForPath, visibleNavSections } from '@/lib/nav'
import { useAsyncAction } from '@/lib/use-async-action'
import { useLocale } from '@/lib/i18n'
import { usePageTitle } from '@/lib/router'
import { SESSION_AUTH_KEY, useSessionStore } from '@/lib/session'
import { useNotifier } from '@/lib/notifier'
import { useThemeMode } from '@/lib/theme'

function WorkerLogoutButton({
  disabled,
  pending,
  onLogout,
}: {
  disabled: boolean
  pending: boolean
  onLogout: () => void
}) {
  const { t } = useLocale()

  return (
    <Button
      aria-label={t('logout')}
      className="pf-logout w-full justify-start"
      disabled={disabled}
      onClick={onLogout}
      title={t('logout')}
      type="button"
      variant="ghost"
    >
      <LogOut aria-hidden="true" />
      <span className="pf-logout-label">{t('logout')}</span>
      {pending && (
        <span className="pf-logout-pending ml-auto size-3 animate-spin rounded-full border-2 border-current border-r-transparent" />
      )}
    </Button>
  )
}

export function AppShell() {
  const { t, locale } = useLocale()
  const { mode } = useThemeMode()
  const location = useLocation()
  const navigate = useNavigate()
  const { isPending, pendingOrigin } = useAsyncAction()
  const { notifyApiError } = useNotifier()
  const me = useSessionStore((state) => state.me)
  const logout = useSessionStore((state) => state.logout)
  const [headerActions, setHeaderActions] = useState<HTMLDivElement | null>(
    null,
  )
  const isAdmin = me?.is_admin ?? false
  const currentRoute = routeForPath(location.pathname)
  const titleKey = currentRoute?.titleKey ?? 'workspaceTitle'
  const workerBusy = isPending(SESSION_AUTH_KEY)
  const items: NavItem[] = visibleNavSections(isAdmin).flatMap((section) => {
    const Icon = section.icon
    const nested = [
      'endpoints',
      'redaction',
      'request-records',
      'settings',
    ].includes(section.id)
    return section.routes.map((route) => ({
      key: route.id,
      href: route.path,
      label: t(route.titleKey),
      icon: <Icon aria-hidden="true" />,
      group: nested ? t(section.labelKey) : undefined,
      match: nested ? 'prefix' : 'exact',
    }))
  })

  usePageTitle(titleKey)

  async function handleWorkerLogout(): Promise<void> {
    try {
      const outcome = await logout()
      if (outcome.executed) navigate('/login', { replace: true })
    } catch (cause) {
      notifyApiError(cause)
    }
  }

  return (
    <SharedAppShell
      brand="Prompt Ferry"
      brandHref={defaultNavPath(isAdmin)}
      className="pf-shell"
      footer={
        me && (
          <div className="grid gap-2">
            <span
              className="pf-user truncate text-xs text-muted-foreground"
              title={me.display_name || me.login_name}
            >
              {me.display_name || me.login_name}
            </span>
            <WorkerLogoutButton
              disabled={workerBusy}
              onLogout={() => void handleWorkerLogout()}
              pending={pendingOrigin(SESSION_AUTH_KEY) === 'logout'}
            />
          </div>
        )
      }
      header={
        <>
          <h1 className="min-w-0 flex-1 truncate text-sm font-semibold sm:text-base">
            {t(titleKey)}
          </h1>
          <div
            className="flex min-w-0 max-w-full flex-wrap items-center justify-end gap-2"
            ref={setHeaderActions}
          />
        </>
      }
      items={items}
      locale={locale}
      mobileDismissible={!workerBusy}
      pathname={location.pathname}
      renderLink={(_item, children, { href, ...anchorProps }) => (
        <Link {...anchorProps} to={href}>
          {children}
        </Link>
      )}
      theme={mode}
    >
      <HeaderActionsContext.Provider value={headerActions}>
        <Outlet />
      </HeaderActionsContext.Provider>
    </SharedAppShell>
  )
}
