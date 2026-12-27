import { Button, Switch } from '@cloudiful/ui/controls'
import { LoaderCircle, MessagesSquare } from 'lucide-react'
import { SettingsCard } from '@/components/settings/SettingsCard'
import { useLocale } from '@/lib/i18n'
import { useCrossModelReplay } from '@/lib/settings-cross-model-replay'

export function CrossModelReplayCard() {
  const { t } = useLocale()
  const replay = useCrossModelReplay()

  return (
    <SettingsCard icon={MessagesSquare} title={t('crossModelReplay')}>
      <div className="grid min-w-0 gap-2 text-xs">
        <div className="flex items-center gap-2">
          {replay.enabled !== undefined ? (
            <Switch
              aria-describedby="cross-model-replay-effect"
              aria-label={t('crossModelReplay')}
              checked={replay.enabled}
              disabled={replay.saving || replay.fetching || replay.loadFailed}
              onChange={(event) => replay.save(event.currentTarget.checked)}
            />
          ) : !replay.loadFailed ? (
            <span role="status">{t('loading')}</span>
          ) : null}
          {replay.saving && (
            <LoaderCircle
              aria-hidden
              className="size-4 motion-safe:animate-spin"
            />
          )}
          {replay.loadFailed ? (
            <>
              <span role="alert">{t('crossModelReplayLoadFailed')}</span>
              <Button
                loading={replay.fetching}
                onClick={() => replay.retry()}
                variant="outline"
              >
                {t('retry')}
              </Button>
            </>
          ) : replay.saveFailed ? (
            <span role="alert">{t('crossModelReplaySaveFailed')}</span>
          ) : null}
        </div>
        <p className="m-0 text-muted-foreground" id="cross-model-replay-effect">
          {t('crossModelReplayEffect')}
        </p>
      </div>
    </SettingsCard>
  )
}
