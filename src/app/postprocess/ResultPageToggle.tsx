import { useCallback, useEffect, useRef, useState } from 'react'

import { useT } from '../../i18n'
import { PageToggle } from '../../components/modal'
import PageFanMenu from './PageFanMenu'
import type { PageFanAnchor, PageFanClip } from './PageFanMenu'
import { FAN_MENU_MIN_PAGES } from './pageFanLayout'

export interface ResultPageToggleItem {
  id: string
  label: string
}

interface Props {
  items: ResultPageToggleItem[]
  activeId: string
  onSelect: (id: string) => void
}

interface Placement {
  anchor: PageFanAnchor
  clip: PageFanClip
}

/** 收起动画时长，与 PageFanMenu.module.css 的 fan-stage-out 保持一致 */
const FAN_CLOSE_MS = 220

/**
 * 结果页左下角的页面切换器：
 * - 只有 2 页：保持点击直接翻页；
 * - 3 页及以上：点击展开扇形轮盘（PageFanMenu），直接点气泡跳到任意页；
 * - 所有页面（信息/说明/提问 1/提问 2/警告…）都来自 items，动态增删自动跟随；
 * - 关闭时先播收拢动画（scale 1 → 0.18），完了再卸载并把焦点还给触发钮。
 */
export default function ResultPageToggle({ items, activeId, onSelect }: Props) {
  const tr = useT()
  const [placement, setPlacement] = useState<Placement | null>(null)
  const [closing, setClosing] = useState(false)
  const closingRef = useRef(false)
  const closeTimerRef = useRef<number | null>(null)
  const triggerRef = useRef<HTMLButtonElement>(null)

  const canFan = items.length >= FAN_MENU_MIN_PAGES
  const activeItem = items.find((item) => item.id === activeId) ?? items[0]
  const activeLabel = activeItem?.label ?? ''

  const clearCloseTimer = useCallback(() => {
    if (closeTimerRef.current !== null) {
      window.clearTimeout(closeTimerRef.current)
      closeTimerRef.current = null
    }
  }, [])

  useEffect(() => clearCloseTimer, [clearCloseTimer])

  const requestClose = useCallback(
    (restoreFocus: boolean) => {
      if (closingRef.current) return
      closingRef.current = true
      setClosing(true)
      const finish = () => {
        closeTimerRef.current = null
        closingRef.current = false
        setPlacement(null)
        setClosing(false)
        if (restoreFocus) {
          requestAnimationFrame(() => {
            triggerRef.current?.focus()
          })
        }
      }
      const reduceMotion =
        typeof window !== 'undefined' &&
        typeof window.matchMedia === 'function' &&
        window.matchMedia('(prefers-reduced-motion: reduce)').matches
      clearCloseTimer()
      closeTimerRef.current = window.setTimeout(finish, reduceMotion ? 0 : FAN_CLOSE_MS)
    },
    [clearCloseTimer],
  )

  useEffect(() => {
    if (canFan) return
    clearCloseTimer()
    closingRef.current = false
    setClosing(false)
    setPlacement(null)
  }, [canFan, clearCloseTimer])

  if (items.length < 2) return null

  const open = placement !== null && !closing
  const nextIndex = Math.max(
    0,
    items.findIndex((item) => item.id === activeId),
  )
  const nextItem = items[(nextIndex + 1) % items.length]

  const onClick = () => {
    if (!canFan) {
      if (nextItem !== undefined) onSelect(nextItem.id)
      return
    }
    if (placement !== null) {
      requestClose(true)
      return
    }
    const el = triggerRef.current
    if (el === null) return
    const r = el.getBoundingClientRect()
    const dialog = el.closest<HTMLElement>('[role="dialog"]')
    const dr = dialog?.getBoundingClientRect() ?? null
    const clip: PageFanClip =
      dialog !== null && dr !== null
        ? {
            left: dr.left,
            top: dr.top,
            width: dr.width,
            height: dr.height,
            radius: getComputedStyle(dialog).borderRadius || '22px',
          }
        : {
            left: 0,
            top: 0,
            width: window.innerWidth,
            height: window.innerHeight,
            radius: '0px',
          }
    closingRef.current = false
    setClosing(false)
    setPlacement({
      anchor: { x: r.left + 8, y: r.bottom - 4 },
      clip,
    })
  }

  return (
    <>
      <PageToggle
        ref={triggerRef}
        label={activeLabel}
        hasPopup={canFan}
        expanded={open}
        ariaLabel={
          canFan
            ? tr('postproc.page.menuAria', { page: activeLabel })
            : tr('postproc.page.current', { page: activeLabel })
        }
        tip={
          canFan
            ? tr('postproc.page.menuAria', { page: activeLabel })
            : tr('postproc.page.current', { page: activeLabel })
        }
        onClick={onClick}
      />
      {canFan && placement !== null && (
        <PageFanMenu
          anchor={placement.anchor}
          clip={placement.clip}
          items={items}
          activeId={activeId}
          ariaLabel={tr('postproc.page.menuTitle')}
          closing={closing}
          onSelect={(id) => {
            onSelect(id)
            requestClose(true)
          }}
          onClose={() => requestClose(true)}
        />
      )}
    </>
  )
}
