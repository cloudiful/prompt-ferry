import type { ReactNode } from 'react'
import { SettingsFieldRow as SharedRow } from '@cloudiful/ui/form'
import { Info } from 'lucide-react'
import { Button } from '@cloudiful/ui/controls'
import {
  Tooltip,
  TooltipContent,
  TooltipProvider,
  TooltipTrigger,
} from '@cloudiful/ui/tooltip'

type SettingsFieldRowProps = {
  children: ReactNode
  hint?: string
  label: string
  htmlFor?: string
}

export function SettingsFieldRow({
  children,
  hint,
  label,
  htmlFor,
}: SettingsFieldRowProps) {
  return (
    <SharedRow
      htmlFor={htmlFor}
      label={label}
      labelAction={
        hint ? (
          <TooltipProvider delayDuration={250}>
            <Tooltip>
              <TooltipTrigger asChild>
                <Button
                  aria-label={hint}
                  className="[&_svg:not([class*='size-'])]:size-4 p-0 size-6 min-h-6 min-w-6"
                  type="button"
                  variant="ghost"
                >
                  <Info aria-hidden="true" />
                </Button>
              </TooltipTrigger>
              <TooltipContent>{hint}</TooltipContent>
            </Tooltip>
          </TooltipProvider>
        ) : null
      }
    >
      <div className="min-w-0 w-full">{children}</div>
    </SharedRow>
  )
}
