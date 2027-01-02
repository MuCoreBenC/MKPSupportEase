import { useEffect, useMemo, useRef } from 'react'
import type { CSSProperties } from 'react'

import { layoutPageFan } from './pageFanLayout'
import s from './PageFanMenu.module.css'

export interface PageFanMenuItem {
  id: string
  label: string
}

export interface PageFanAnchor {
  /** 扇形原点在视口中的位置（px），原点在触发钮的左下区域 */
  x: number
  y: number
}

export interface PageFanClip {
  left: number
  top: number
  width: number
  height: number
  /** 模态框圆角，扇面按模态框轮廓裁切 */
  radius: string
}

interface Props {
  anchor: PageFanAnchor
  clip: PageFanClip
  items: PageFanMenuItem[]
  activeId: string
  ariaLabel: string
  /** 正在播收起动画：禁点击、禁用键盘，等父级卸载 */
  closing?: boolean
  onSelect: (id: string) => void
  onClose: () => void
}

/**
 * 结果页左下角页面的扇形切换菜单：
 * - 扇面是一个以触发钮为圆心的模糊圆盘，按模态框圆角轮廓**裁切**（超出框外的部分不画）；
 * - 气泡沿 1/4 象限弧线排列，从原点从小到大展开；
 * - 不画任何描边，使用较实的磨砂底保证文字/气泡清晰可读。
 *
 * 挂载在模态框 footer 内（FocusScope 里）；外层 root 是 fixed 透明遮罩负责“点外面关闭”，
 * 不参与文档流，因此 `.fixedBox` 的固定高度不受影响。
 */
export default function PageFanMenu({
  anchor,
  clip,
  items,
  activeId,
  ariaLabel,
  closing = false,
  onSelect,
  onClose,
}: Props) {
  const layout = useMemo(() => layoutPageFan(items.length), [items.length])
  const itemRefs = useRef<Array<HTMLButtonElement | null>>([])
  const onCloseRef = useRef(onClose)
  onCloseRef.current = onClose
  const activeIndex = Math.max(
    0,
    items.findIndex((item) => item.id === activeId),
  )

  const focusAt = (index: number) => {
    if (items.length === 0) return
    const next = ((index % items.length) + items.length) % items.length
    itemRefs.current[next]?.focus()
  }

  useEffect(() => {
    /* 打开后把焦点放到当前页气泡上；收起动画期间不再抢焦点 */
    if (!closing) itemRefs.current[activeIndex]?.focus()
    // 只在当前页索引变化时重新落焦，避免父级重渲染（计时/动画）抢走键盘焦点
  }, [activeIndex, closing])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return
      /* 先于 Modal 的 document Esc 监听：只收菜单，不收整个结果框 */
      e.preventDefault()
      e.stopPropagation()
      onCloseRef.current()
    }
    window.addEventListener('keydown', onKey, true)
    return () => window.removeEventListener('keydown', onKey, true)
  }, [])

  const onMenuKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    if (closing) return
    const current = itemRefs.current.findIndex((el) => el === document.activeElement)
    if (e.key === 'ArrowRight' || e.key === 'ArrowDown') {
      e.preventDefault()
      focusAt(current < 0 ? 0 : current + 1)
    } else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') {
      e.preventDefault()
      focusAt(current < 0 ? items.length - 1 : current - 1)
    } else if (e.key === 'Home') {
      e.preventDefault()
      focusAt(0)
    } else if (e.key === 'End') {
      e.preventDefault()
      focusAt(items.length - 1)
    } else if (e.key === 'Tab') {
      e.preventDefault()
      focusAt(current < 0 ? 0 : current + (e.shiftKey ? -1 : 1))
    }
  }

  const originLeft = anchor.x - clip.left
  const originTop = anchor.y - clip.top
  /* 磨砂范围比气泡最外沿再放宽一圈：更大、更柔和，并被模态框轮廓自然截断 */
  const fanRadius = Math.max(300, Math.ceil(layout.maxRadius) + 100)
  const stageStyle = {
    '--fan-x': `${originLeft}px`,
    '--fan-y': `${originTop}px`,
    '--fan-r': `${fanRadius}px`,
  } as CSSProperties

  return (
    <div
      className={s.fanRoot}
      role="presentation"
      data-closing={closing ? 'true' : undefined}
      onClick={(e) => {
        if (e.target === e.currentTarget && !closing) onClose()
      }}
    >
      <div
        className={s.fanClip}
        style={{
          left: clip.left,
          top: clip.top,
          width: clip.width,
          height: clip.height,
          borderRadius: clip.radius,
        }}
      >
        <div className={s.fanStage} style={stageStyle}>
          <div className={s.fanBackdrop} aria-hidden="true" />
          <div
            className={s.fanMenu}
            role="menu"
            aria-label={ariaLabel}
            onKeyDown={onMenuKeyDown}
          >
            {items.map((item, index) => {
              const pos = layout.items[index]
              if (pos === undefined) return null
              const active = item.id === activeId
              return (
                <button
                  key={item.id}
                  ref={(el) => {
                    itemRefs.current[index] = el
                  }}
                  type="button"
                  role="menuitemradio"
                  aria-checked={active}
                  data-active={active ? 'true' : undefined}
                  className={active ? `${s.fanItem} ${s.fanItemActive}` : s.fanItem}
                  style={{
                    left: originLeft + pos.x,
                    top: originTop - pos.y,
                    animationDelay: `${60 + Math.min(index, 10) * 22}ms`,
                  }}
                  onClick={(e) => {
                    e.stopPropagation()
                    if (!closing) onSelect(item.id)
                  }}
                >
                  <span className={s.fanItemLabel}>{item.label}</span>
                </button>
              )
            })}
          </div>
        </div>
      </div>
    </div>
  )
}
