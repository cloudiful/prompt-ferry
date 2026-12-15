import { Button } from '@cloudiful/ui/controls'
import { useLocale } from '@/lib/i18n'

export function LocaleToggle() {
  const { locale, setLocale, t } = useLocale()
  const nextLocale = locale === 'zh-CN' ? 'en-US' : 'zh-CN'

  return (
    <Button
      className="text-sm"
      aria-label={t('language')}
      onClick={() => setLocale(nextLocale)}
      type="button"
      variant="outline"
    >
      {nextLocale === 'en-US' ? 'English' : '中文'}
    </Button>
  )
}
