import {
  createContext,
  useContext,
  useRef,
  useState,
  type RefObject,
} from 'react'
import { useSearchParams } from 'react-router'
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
import { useLocale } from '@/lib/i18n'
import type { AvailableModel } from '@/generated/admin-api'
import { CatalogModelGroupMenuItems } from './CatalogGroups'

type Commands = {
  model: AvailableModel
  edit?: (model: AvailableModel, trigger: HTMLButtonElement) => void
  pending: boolean
}
const Menu = createContext<
  | (Commands & {
      trigger: RefObject<HTMLButtonElement | null>
      hovered: boolean
      setHovered: (hovered: boolean) => void
    })
  | null
>(null)

function Items({
  Item,
}: {
  Item: typeof ContextMenuItem | typeof DropdownMenuItem
}) {
  const { t } = useLocale()
  const [search, setSearch] = useSearchParams()
  const menu = useContext(Menu)!
  const { model, edit, pending, trigger } = menu
  function routes(pricing?: string) {
    const next = new URLSearchParams(search)
    next.set('view', 'routes')
    if (pricing) next.set('pricing', pricing)
    else next.delete('pricing')
    setSearch(next)
  }
  return (
    <>
      {edit && (
        <>
          <Item
            disabled={pending}
            onSelect={() => {
              if (trigger.current) edit(model, trigger.current)
            }}
          >
            {t(model.winning_route_id ? 'editModelRoute' : 'newModelRoute')}
          </Item>
          <Item onSelect={() => routes(model.id)}>{t('bwPrices')}</Item>
        </>
      )}
      <Item onSelect={() => routes()}>{t('modelAllRules')}</Item>
      <CatalogModelGroupMenuItems
        Item={Item}
        modelId={model.id}
        returnFocus={trigger}
      />
    </>
  )
}

export function CatalogTrigger() {
  const { t } = useLocale()
  const menu = useContext(Menu)!
  return (
    <DropdownMenu
      onOpenChange={(open) => {
        if (!open) menu.setHovered(false)
      }}
    >
      <DropdownMenuTrigger asChild>
        <MenuTriggerButton
          data-theme="dark"
          aria-label={`${t('actions')} ${menu.model.id}`}
          ref={menu.trigger}
        />
      </DropdownMenuTrigger>
      <DropdownMenuPortal>
        <DropdownMenuContent
          data-theme="dark"
          onContextMenu={(event) => event.stopPropagation()}
        >
          <Items Item={DropdownMenuItem} />
        </DropdownMenuContent>
      </DropdownMenuPortal>
    </DropdownMenu>
  )
}

export function useModelHover() {
  return useContext(Menu)?.hovered
}

type Row = RowContextMenuTriggerProps['children']
export function CatalogMenu({
  children,
  extra = [],
  ...commands
}: Commands & { children: Row; extra?: Row[] }) {
  const trigger = useRef<HTMLButtonElement>(null)
  const [hovered, setHovered] = useState(false)
  return (
    <Menu.Provider value={{ ...commands, trigger, hovered, setHovered }}>
      <ContextMenu
        onOpenChange={(open) => {
          if (!open) setHovered(false)
        }}
      >
        {[children, ...extra].map((row, index) => (
          <RowContextMenuTrigger
            key={index === 0 ? 'main' : `candidate-${row.key}`}
            className="pf-catalog-row"
            onMouseEnter={() => setHovered(true)}
            onMouseLeave={() => setHovered(false)}
          >
            {row}
          </RowContextMenuTrigger>
        ))}
        <ContextMenuPortal>
          <ContextMenuContent
            data-theme="dark"
            onCloseAutoFocus={(event) => {
              if (
                document.activeElement === document.body ||
                (event.currentTarget instanceof Element &&
                  event.currentTarget.contains(document.activeElement))
              ) {
                event.preventDefault()
                trigger.current?.focus({ preventScroll: true })
              }
            }}
          >
            <Items Item={ContextMenuItem} />
          </ContextMenuContent>
        </ContextMenuPortal>
      </ContextMenu>
    </Menu.Provider>
  )
}
