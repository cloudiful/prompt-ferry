import { useState } from 'react'
import { useForm } from '@tanstack/react-form'
import { formatApiError } from '@/api'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { useWalletChange } from '@/lib/billing'
import { useLocale } from '@/lib/i18n'
import { useNotifier } from '@/lib/notifier'
import { EditDialog } from './Shared'

export function Adjustment({
  id,
  reset,
  direct,
}: {
  id: number
  reset?: () => void
  direct?: {
    login: string
    open: boolean
    setOpen: (open: boolean) => void
    returnFocus: () => void
  }
}) {
  const { t } = useLocale()
  const { notifySuccess } = useNotifier()
  const [localOpen, setLocalOpen] = useState(false)
  const open = direct?.open ?? localOpen
  const setOpen = direct?.setOpen ?? setLocalOpen
  const [error, setError] = useState('')
  const action = useWalletChange(id)
  const form = useForm({
    defaultValues: { direction: 'credit', amount: '', reason: '' },
    onSubmit: async ({ value, formApi }) => {
      if (!value.reason.trim() || !/[1-9]/.test(value.amount)) {
        setError(t('bwInvalid'))
        return
      }
      setError('')
      try {
        const outcome = await action.submit({ ...value })
        if (!outcome.executed) return
        formApi.reset()
        setOpen(false)
        reset?.()
        notifySuccess(t('bwSaved'))
      } catch (e) {
        const message = formatApiError(e).split(': ').at(-1)
        switch (message) {
          case 'insufficient available balance':
            return setError(t('bwInsufficient'))
          case 'wallet operation conflict':
            return setError(t('bwConflict'))
          case 'unknown user':
            return setError(t('bwUnknown'))
          case 'invalid amount':
          case 'invalid wallet adjustment':
            return setError(t('bwInvalid'))
          default:
            setError(t('bwRetry'))
        }
      }
    },
  })
  return (
    <EditDialog
      trigger={direct ? undefined : t('bwAdjust')}
      returnFocus={direct?.returnFocus}
      title={`${t('bwAdjust')} · ${direct?.login ?? t('user')} #${id}`}
      submit={t('bwSubmit')}
      pending={action.pending}
      error={error}
      open={open}
      onOpenChange={(v) => {
        if (!v && !error) form.reset()
        setOpen(v)
      }}
      onSubmit={form.handleSubmit}
    >
      <form.Field name="direction">
        {(f) => (
          <div className="grid gap-2">
            <Label htmlFor="wallet-direction">{t('bwDirection')}</Label>
            <Select
              value={f.state.value}
              onValueChange={f.handleChange}
              disabled={action.pending}
            >
              <SelectTrigger id="wallet-direction" className="w-full">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="credit">{t('bwCredit')}</SelectItem>
                <SelectItem value="debit">{t('bwDebit')}</SelectItem>
              </SelectContent>
            </Select>
          </div>
        )}
      </form.Field>
      <form.Field name="amount">
        {(f) => (
          <div className="grid gap-2">
            <Label htmlFor="wallet-amount">{t('bwAmount')}</Label>
            <Input
              id="wallet-amount"
              inputMode="decimal"
              required
              pattern="[0-9]+([.][0-9]{1,9})?"
              value={f.state.value}
              onChange={(e) => f.handleChange(e.target.value)}
            />
          </div>
        )}
      </form.Field>
      <form.Field name="reason">
        {(f) => (
          <div className="grid gap-2">
            <Label htmlFor="wallet-reason">{t('bwReason')}</Label>
            <Input
              id="wallet-reason"
              required
              value={f.state.value}
              onChange={(e) => f.handleChange(e.target.value)}
            />
          </div>
        )}
      </form.Field>
    </EditDialog>
  )
}
