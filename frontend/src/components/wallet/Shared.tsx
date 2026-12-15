import { ChevronLeft, ChevronRight, LoaderCircle } from 'lucide-react'
import { useState, type ReactNode } from 'react'
import { Alert, AlertDescription } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from '@/components/ui/dialog'
import { useLocale } from '@/lib/i18n'

export const pageSize = 20
export function Pager({
  page,
  more,
  next,
  back,
}: {
  page: number
  more: boolean
  next: () => void
  back: () => void
}) {
  const { t } = useLocale()
  if (!page && !more) return null
  return (
    <nav
      className="flex items-center justify-end gap-3 text-sm tabular-nums"
      aria-label={t('paginationPageCurrent', { page: page + 1 })}
    >
      <Button
        size="icon-sm"
        variant="outline"
        disabled={!page}
        aria-label={t('paginationPrevious')}
        onClick={back}
      >
        <ChevronLeft />
      </Button>
      {page + 1}
      <Button
        size="icon-sm"
        variant="outline"
        disabled={!more}
        aria-label={t('paginationNext')}
        onClick={next}
      >
        <ChevronRight />
      </Button>
    </nav>
  )
}
export function Loading() {
  const { t } = useLocale()
  return (
    <div className="grid gap-3" role="status" aria-label={t('loading')}>
      <Skeleton className="h-24" />
      <Skeleton className="h-10" />
      <Skeleton className="h-10" />
    </div>
  )
}
export function Retry({ retry }: { retry: () => Promise<unknown> }) {
  const { t } = useLocale()
  const [pending, setPending] = useState(false)
  return (
    <Alert variant="destructive">
      <AlertDescription className="flex flex-row items-center justify-between">
        {t('bwError')}
        <Button
          variant="outline"
          size="sm"
          disabled={pending}
          onClick={async () => {
            setPending(true)
            try {
              await retry()
            } finally {
              setPending(false)
            }
          }}
        >
          {pending && <LoaderCircle className="animate-spin" />}
          {t('retry')}
        </Button>
      </AlertDescription>
    </Alert>
  )
}
export function Timestamp({ value }: { value: string }) {
  const { locale } = useLocale()
  return (
    <time
      className="text-xs tabular-nums text-muted-foreground"
      dateTime={value}
    >
      {new Date(value).toLocaleString(locale, {
        timeZone: 'Asia/Shanghai',
        dateStyle: 'medium',
        timeStyle: 'medium',
        hour12: false,
      })}
    </time>
  )
}
export function EditDialog({
  trigger,
  returnFocus,
  title,
  submit,
  pending,
  error,
  children,
  onSubmit,
  open,
  onOpenChange,
}: {
  trigger?: string
  returnFocus?: () => void
  title: string
  submit: string
  pending: boolean
  error: string
  children: ReactNode
  onSubmit: () => Promise<void>
  open: boolean
  onOpenChange: (open: boolean) => void
}) {
  const { t } = useLocale()
  return (
    <Dialog
      open={open}
      onOpenChange={(v) => {
        if (!pending) onOpenChange(v)
      }}
    >
      {trigger && (
        <DialogTrigger asChild>
          <Button disabled={pending} size="sm">
            {trigger}
          </Button>
        </DialogTrigger>
      )}
      <DialogContent
        onCloseAutoFocus={(event) => {
          if (returnFocus) {
            event.preventDefault()
            returnFocus()
          }
        }}
        aria-describedby={undefined}
        showCloseButton={false}
        className="max-h-[90dvh] overflow-y-auto"
        onEscapeKeyDown={(e) => {
          if (pending) e.preventDefault()
        }}
        onPointerDownOutside={(e) => {
          if (pending) e.preventDefault()
        }}
      >
        <DialogHeader>
          <DialogTitle className="break-all">{title}</DialogTitle>
        </DialogHeader>
        <form
          className="grid min-w-0 gap-4"
          onSubmit={(e) => {
            e.preventDefault()
            if (!pending) void onSubmit()
          }}
        >
          <fieldset className="grid min-w-0 gap-4" disabled={pending}>
            {children}
          </fieldset>
          {error && (
            <Alert variant="destructive">
              <AlertDescription>{error}</AlertDescription>
            </Alert>
          )}
          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              disabled={pending}
              onClick={() => onOpenChange(false)}
            >
              {t('cancel')}
            </Button>
            <Button type="submit" disabled={pending}>
              {pending && <LoaderCircle className="animate-spin" />}
              {submit}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
