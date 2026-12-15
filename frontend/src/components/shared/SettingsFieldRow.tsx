import type { ReactNode } from 'react'
import { FormField } from '@cloudiful/ui/form'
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
  if (htmlFor && !hint)
    return (
      <FormField layout="row" label={label} htmlFor={htmlFor}>
        <div className="w-full">{children}</div>
      </FormField>
    )
  return (
    <div className="grid min-w-0 gap-1 md:grid-cols-[9rem_minmax(0,1fr)] md:items-center">
      <div className="flex min-w-0 items-center gap-1">
        {htmlFor ? (
          <label className="text-xs font-medium" htmlFor={htmlFor}>
            {label}
          </label>
        ) : (
          <span className="text-xs font-medium">{label}</span>
        )}
        {hint ? (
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
        ) : null}
      </div>
      <div className="min-w-0">{children}</div>
    </div>
  )
}
