import { useRef, type ReactElement } from 'react'
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuPortal,
  ContextMenuTrigger,
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuPortal,
  DropdownMenuTrigger,
  MenuTriggerButton,
} from '@cloudiful/ui/menu'
import { useLocale } from '@/lib/i18n'

type NodeMenuProps = {
  label: string
  routable: boolean
  onDetails: (trigger: HTMLElement | null) => void
  onRouting: (trigger: HTMLElement | null) => void
  children: ReactElement
}

export function NodeMenu({
  label,
  routable,
  onDetails,
  onRouting,
  children,
}: NodeMenuProps) {
  const { t } = useLocale()
  const wrapRef = useRef<HTMLDivElement>(null)
  const ellipsisRef = useRef<HTMLButtonElement>(null)
  const mainTrigger = () =>
    wrapRef.current?.querySelector<HTMLElement>('[data-node-main="true"]') ??
    ellipsisRef.current
  const items = (
    Item: typeof ContextMenuItem | typeof DropdownMenuItem,
    fromEllipsis: boolean,
  ) => (
    <>
      <Item
        onSelect={() =>
          onDetails(fromEllipsis ? ellipsisRef.current : mainTrigger())
        }
      >
        {t('nodeDetails')}
      </Item>
      {routable && (
        <Item
          onSelect={() =>
            onRouting(fromEllipsis ? ellipsisRef.current : mainTrigger())
          }
        >
          {t('nodeRoutingSettings')}
        </Item>
      )}
    </>
  )
  return (
    <div ref={wrapRef} className="machine-wrap">
      <ContextMenu>
        <ContextMenuTrigger asChild>{children}</ContextMenuTrigger>
        <ContextMenuPortal>
          <ContextMenuContent data-theme="dark">
            {items(ContextMenuItem, false)}
          </ContextMenuContent>
        </ContextMenuPortal>
      </ContextMenu>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <MenuTriggerButton
            ref={ellipsisRef}
            data-theme="dark"
            className="machine-ellipsis"
            aria-label={`${t('actions')} ${label}`}
          />
        </DropdownMenuTrigger>
        <DropdownMenuPortal>
          <DropdownMenuContent
            data-theme="dark"
            onContextMenu={(event) => event.stopPropagation()}
          >
            {items(DropdownMenuItem, true)}
          </DropdownMenuContent>
        </DropdownMenuPortal>
      </DropdownMenu>
    </div>
  )
}
