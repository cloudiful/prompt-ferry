import {
  createContext,
  useContext,
  useRef,
  useState,
  type ReactNode,
} from 'react'
import { useNavigate } from 'react-router'
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuPortal,
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuPortal,
  DropdownMenuTrigger,
  MenuTriggerButton,
  RowContextMenuTrigger,
  type RowContextMenuTriggerProps,
} from '@cloudiful/ui/menu'
import type { BillingUser } from '@/generated/admin-api'
import { useLocale } from '@/lib/i18n'
import { Adjustment } from './Adjustment'

const Actions = createContext<ReactNode>(null)

export function UserActions() {
  return useContext(Actions)
}

export function UserMenu({
  user,
  children,
}: {
  user: BillingUser
  children: RowContextMenuTriggerProps['children']
}) {
  const { t } = useLocale()
  const navigate = useNavigate()
  const trigger = useRef<HTMLButtonElement>(null)
  const [open, setOpen] = useState<boolean>()
  const items = (Item: typeof DropdownMenuItem | typeof ContextMenuItem) => (
    <>
      <Item onSelect={() => setOpen(true)}>{t('bwAdjust')}</Item>
      <Item onSelect={() => navigate(`?user=${user.id}`)}>{t('bwView')}</Item>
    </>
  )
  const actions = (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <MenuTriggerButton
          ref={trigger}
          data-theme="dark"
          aria-label={`${t('actions')} ${user.login} #${user.id}`}
        />
      </DropdownMenuTrigger>
      <DropdownMenuPortal>
        <DropdownMenuContent
          data-theme="dark"
          onContextMenu={(e) => e.stopPropagation()}
        >
          {items(DropdownMenuItem)}
        </DropdownMenuContent>
      </DropdownMenuPortal>
    </DropdownMenu>
  )
  return (
    <Actions.Provider value={actions}>
      <ContextMenu>
        <RowContextMenuTrigger>{children}</RowContextMenuTrigger>
        <ContextMenuPortal>
          <ContextMenuContent data-theme="dark">
            {items(ContextMenuItem)}
          </ContextMenuContent>
        </ContextMenuPortal>
      </ContextMenu>
      {open !== undefined && (
        <Adjustment
          id={user.id}
          direct={{
            login: user.login,
            open,
            setOpen,
            returnFocus: () => trigger.current?.focus(),
          }}
        />
      )}
    </Actions.Provider>
  )
}
