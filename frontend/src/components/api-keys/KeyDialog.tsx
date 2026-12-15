import { useEffect, type ComponentProps } from 'react'
import { useForm } from '@tanstack/react-form'
import { Copy, LoaderCircle, X } from 'lucide-react'
import { Button, Input, Label } from '@cloudiful/ui/controls'
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { useLocale } from '@/lib/i18n'

type KeyDialogProps = {
  generatedSecret: string
  onCloseAutoFocus?: ComponentProps<typeof DialogContent>['onCloseAutoFocus']
  onCopySecret: () => void
  onOpenChange: (open: boolean) => void
  onSubmit: (label: string) => void
  open: boolean
  pending: boolean
}

export function KeyDialog({
  generatedSecret,
  onCloseAutoFocus,
  onCopySecret,
  onOpenChange,
  onSubmit,
  open,
  pending,
}: KeyDialogProps) {
  const { t } = useLocale()

  const form = useForm({
    defaultValues: { label: '' },
    onSubmit: async ({ value }) => {
      onSubmit(value.label)
    },
  })

  useEffect(() => {
    if (open) form.reset({ label: '' })
  }, [open])

  return (
    <Dialog onOpenChange={onOpenChange} open={open}>
      <DialogContent
        onCloseAutoFocus={onCloseAutoFocus}
        showCloseButton={false}
      >
        <DialogHeader>
          <DialogTitle>{t('generateKey')}</DialogTitle>
        </DialogHeader>
        <DialogClose asChild>
          <Button
            aria-label={t('cancel')}
            className="[&_svg:not([class*='size-'])]:size-4 p-0 size-8 min-h-8 min-w-8 absolute right-4 top-4"
            disabled={pending}
            type="button"
            variant="ghost"
          >
            <X aria-hidden="true" />
          </Button>
        </DialogClose>
        <form
          className="grid gap-4"
          noValidate
          onSubmit={(event) => {
            event.preventDefault()
            event.stopPropagation()
            void form.handleSubmit()
          }}
        >
          {generatedSecret ? (
            <div className="grid min-w-0 gap-3">
              <code className="max-h-40 overflow-auto break-all rounded-md bg-muted p-3 text-sm">
                {generatedSecret}
              </code>
              <Button
                className="[&_svg:not([class*='size-'])]:size-4 text-sm justify-self-start"
                onClick={onCopySecret}
                type="button"
                variant="outline"
              >
                <Copy aria-hidden="true" />
                <span>{t('copy')}</span>
              </Button>
            </div>
          ) : (
            <div className="grid gap-2">
              <Label htmlFor="client-key-label">{t('keyLabel')}</Label>
              <form.Field name="label">
                {(field) => (
                  <Input
                    className="w-full md:text-sm"
                    autoFocus
                    disabled={pending}
                    id="client-key-label"
                    onChange={(event) =>
                      field.handleChange(event.currentTarget.value)
                    }
                    value={field.state.value}
                  />
                )}
              </form.Field>
            </div>
          )}
          {!generatedSecret && (
            <DialogFooter>
              <Button className="text-sm" disabled={pending} type="submit">
                {pending && (
                  <LoaderCircle
                    aria-hidden="true"
                    className="size-4 animate-spin"
                  />
                )}
                <span>{t('generateKey')}</span>
              </Button>
            </DialogFooter>
          )}
        </form>
      </DialogContent>
    </Dialog>
  )
}
