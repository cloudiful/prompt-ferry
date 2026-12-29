import {
  createContext,
  useContext,
  useLayoutEffect,
  type Dispatch,
  type SetStateAction,
} from 'react'
import { useLocation } from 'react-router'
import type { HeaderPathItem } from '@cloudiful/ui'

export type HeaderPathOverride = {
  key: string
  items: readonly HeaderPathItem[]
}

export const HeaderPathOverrideContext = createContext<Dispatch<
  SetStateAction<HeaderPathOverride | null>
> | null>(null)

export function usePageHeaderPath(items: readonly HeaderPathItem[] | null) {
  const setOverride = useContext(HeaderPathOverrideContext)
  const location = useLocation()
  const key = `${location.pathname}${location.search}`
  useLayoutEffect(() => {
    if (!setOverride) return
    if (!items) {
      setOverride((current) => (current?.key === key ? null : current))
      return
    }
    setOverride({ key, items })
    return () => {
      setOverride((current) => (current?.key === key ? null : current))
    }
  }, [items, key, setOverride])
}
