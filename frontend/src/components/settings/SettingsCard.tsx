import type { ReactNode } from 'react'
import { SettingsCard as SharedCard } from '@cloudiful/ui/form'
import type { LucideIcon } from 'lucide-react'

type SettingsCardProps = {
  children: ReactNode
  icon: LucideIcon
  title: string
}

/**
 * One dense preference card: an icon-labelled header above its control.
 *
 * The card is presentation only; the control inside owns the value and the
 * write, so a card can never hold a hidden second copy of a preference.
 */
export function SettingsCard({
  children,
  icon: Icon,
  title,
}: SettingsCardProps) {
  return (
    <SharedCard compact heading={title} icon={<Icon size={16} />}>
      {children}
    </SharedCard>
  )
}
