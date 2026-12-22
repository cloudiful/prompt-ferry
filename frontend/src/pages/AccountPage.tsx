import { SettingsLayout } from '@cloudiful/ui/form'
import { Tabs, TabsList, TabsContent, TabsTrigger } from '@cloudiful/ui/tabs'
import { useSearchParams } from 'react-router'
import { useLocale } from '@/lib/i18n'
import { SecurityPage } from '@/pages/SecurityPage'
import { McpGrantsPage } from '@/pages/McpGrants'

export function AccountPage() {
  const { t } = useLocale()
  const [params, setParams] = useSearchParams()
  const tab =
    params.get('tab') === 'authorized-apps' ? 'authorized-apps' : 'security'
  return (
    <Tabs
      value={tab}
      onValueChange={(id) => setParams(id === 'security' ? {} : { tab: id })}
      data-foundation-route-id="R-SECURITY"
    >
      <SettingsLayout>
        <TabsList aria-label={t('account')}>
          <TabsTrigger value="security">{t('accountSecurity')}</TabsTrigger>
          <TabsTrigger value="authorized-apps">
            {t('authorizedApps')}
          </TabsTrigger>
        </TabsList>
        <TabsContent value="security">
          <SecurityPage />
        </TabsContent>
        <TabsContent value="authorized-apps">
          <McpGrantsPage />
        </TabsContent>
      </SettingsLayout>
    </Tabs>
  )
}
