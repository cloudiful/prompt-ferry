import { useLayoutEffect, useState, type ReactNode } from 'react'
import { Button } from '@cloudiful/ui/controls'
import { Alert } from '@cloudiful/ui/feedback'
import { client } from '@/api'
import { useLocale } from '@/lib/i18n'
import { useSessionStore } from '@/lib/session'

let deniedEpoch: number | null = null

export function EndpointAccess({ children }: { children: ReactNode }) {
  const { t } = useLocale()
  const epoch = useSessionStore((state) => state.epoch)
  const admin = useSessionStore((state) => state.me?.is_admin)
  const [denied, setDenied] = useState(() => deniedEpoch === epoch)
  useLayoutEffect(() => {
    if (denied) return
    const requests = new WeakSet<Request>()
    const track = client.interceptors.request.use((request) => {
      const path = new URL(request.url).pathname
      if (
        /^\/api\/v1\/me\/(public-accounts|endpoint-catalog)(\/|$)/.test(path) ||
        (admin &&
          /^\/api\/v1\/admin\/(public-accounts|endpoints|users\/options)(\/|$)/.test(
            path,
          ))
      ) {
        requests.add(request)
      }
      return request
    })
    const check = client.interceptors.response.use((response, request) => {
      const session = useSessionStore.getState()
      if (
        requests.has(request) &&
        session.epoch === epoch &&
        !session.bootstrapping &&
        (response.status === 401 || response.status === 403)
      ) {
        setDenied(true)
        deniedEpoch = epoch + 1
        void session.bootstrapAuth(true)
      }
      return response
    })
    return () => {
      client.interceptors.request.eject(track)
      client.interceptors.response.eject(check)
    }
  }, [admin, denied, epoch])
  if (!denied) return children
  return (
    <Alert tone="danger">
      {t('endpointAccessDenied')}{' '}
      <Button
        onClick={() => {
          deniedEpoch = null
          setDenied(false)
        }}
      >
        {t('retry')}
      </Button>
    </Alert>
  )
}
