import { useSearchParams } from 'react-router'
import { useLocale } from '@/lib/i18n'
import { SecurityPage } from '@/pages/SecurityPage'
import { McpGrantsPage } from '@/pages/McpGrants'

export function AccountPage() {
  const { t } = useLocale()
  const [params, setParams] = useSearchParams()
  const tab =
    params.get('tab') === 'authorized-apps' ? 'authorized-apps' : 'security'
  const tabs = [
    { id: 'security', label: t('accountSecurity') },
    { id: 'authorized-apps', label: t('authorizedApps') },
  ] as const
  type TabId = (typeof tabs)[number]['id']
  function activate(id: TabId) {
    setParams(id === 'security' ? {} : { tab: id })
  }
  return (
    <section
      className="grid min-w-0 gap-3"
      data-foundation-route-id="R-SECURITY"
    >
      <div
        aria-label={t('account')}
        className="flex min-w-0 flex-wrap gap-1 border-b"
        role="tablist"
      >
        {tabs.map((item) => {
          const selected = tab === item.id
          return (
            <button
              aria-controls={`account-panel-${item.id}`}
              aria-selected={selected}
              className={
                selected
                  ? 'min-h-10 border-b-2 border-primary px-3 py-2 text-sm font-medium'
                  : 'min-h-10 border-b-2 border-transparent px-3 py-2 text-sm text-muted-foreground'
              }
              id={`account-tab-${item.id}`}
              key={item.id}
              onClick={() => activate(item.id)}
              onKeyDown={(event) => {
                const index = tabs.findIndex((entry) => entry.id === item.id)
                let next: TabId | null = null
                if (event.key === 'ArrowRight')
                  next = tabs[(index + 1) % tabs.length]?.id ?? null
                else if (event.key === 'ArrowLeft')
                  next =
                    tabs[(index + tabs.length - 1) % tabs.length]?.id ?? null
                else if (event.key === 'Home') next = tabs[0]?.id ?? null
                else if (event.key === 'End')
                  next = tabs[tabs.length - 1]?.id ?? null
                if (!next) return
                event.preventDefault()
                activate(next)
                document.getElementById(`account-tab-${next}`)?.focus()
              }}
              role="tab"
              tabIndex={selected ? 0 : -1}
              type="button"
            >
              {item.label}
            </button>
          )
        })}
      </div>
      {tab === 'security' ? (
        <div
          aria-labelledby="account-tab-security"
          id="account-panel-security"
          role="tabpanel"
        >
          <SecurityPage />
        </div>
      ) : (
        <div
          aria-labelledby="account-tab-authorized-apps"
          id="account-panel-authorized-apps"
          role="tabpanel"
        >
          <McpGrantsPage />
        </div>
      )}
    </section>
  )
}
