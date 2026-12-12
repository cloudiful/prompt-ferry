import { Button } from '@/components/ui/button'
import { useLocale } from '@/lib/i18n'

export function LocaleToggle() {
  const { locale, setLocale, t } = useLocale()
  const nextLocale = locale === 'zh-CN' ? 'en-US' : 'zh-CN'

  return (
    <Button
      aria-label={t('language')}
      onClick={() => setLocale(nextLocale)}
      size="sm"
      type="button"
      variant="outline"
    >
      {nextLocale === 'en-US' ? 'English' : '中文'}
    </Button>
  )
}
