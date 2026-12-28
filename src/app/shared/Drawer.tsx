/*
 * 右抽屉的外壳。
 *
 * # 一律 absolute，不用 fixed
 *
 * 窗口外壳上只要有一层 `transform`，它就成了 `position: fixed` 的包含块：
 * 浮层量的是视口坐标、却被当成局部坐标用，偏移一百多像素之后再被 `overflow: hidden`
 * 裁掉 —— 试验场里那两个「点了没反应」的浮层就栽在这上面。
 * 所以抽屉与浮层全部 absolute，挂在页面自己的定位祖先上（页面根节点是 relative）。
 *
 * # 遮罩只盖内容区
 *
 * 由调用方决定挂在哪一层：参数页把它挂在 `.main` 里，于是底栏与窗口右下角那个 resize 手柄
 * 还点得到 —— 这是特意调过的，别改成整页遮罩。
 */

import { useEffect, useRef } from 'react'
import type { ReactNode } from 'react'
import { FocusScope } from '@radix-ui/react-focus-scope'
import { hasVisibleModal } from '../../components/modal/modalSession'
import { applyBackgroundInert } from '../../components/a11y/focusBoundary'
import { useT } from '../../i18n'
import Icon from '../shell/icons'
import type { DrawerWidth } from './useDrawerWidth'
import s from './Drawer.module.css'

/**
 * 悬浮抽屉与窗口左缘之间必须留出的空隙。
 *
 * 真软件里窗口最左、最下那几条边是**拖拽改窗口尺寸**的热区（Wails / Electron 的
 * resize 边框），而抽屉自己的左缘也是一条拖宽热区（`.grip`）—— 抽屉贴到窗口左缘，
 * 这两条就叠在一起：想拖窗口会变成拖抽屉。作者：「不要到最最左边，要给一定的空间，
 * 不然它最左边是拖这个软件的，跟它自己的这个宽度就冲突了」。
 *
 * 56px：比两条热区加起来宽得多，一眼也看得出抽屉没贴着边。
 * 由 `.hold` 与这里的宽度上限共同保证 —— 抽屉再宽也要先让出这一段。
 */
const EDGE_GAP = 56

interface Props {
  open: boolean
  title: string
  /** 标题下面那行小字 */
  subtitle?: string
  /** 标题右边的附加动作（如「固定在右侧」），关闭按钮由抽屉自己画 */
  actions?: ReactNode
  /** `pinned` = 占住右侧一条、不带遮罩；`float` = 盖在内容上、带遮罩 */
  mode?: 'float' | 'pinned'
  /**
   * 悬浮抽屉的受控宽度（px）+ 左缘拖宽热区（`shared/useDrawerWidth` 的返回值）。
   * 传了才启用：面板宽度跟着走、左缘多出一条 6px 的拖宽热区。不传 = 维持默认 380px。
   */
  width?: number
  drag?: DrawerWidth
  footer?: ReactNode
  onClose: () => void
  children: ReactNode
}

export default function Drawer({
  open,
  title,
  subtitle,
  actions,
  mode = 'float',
  width,
  drag,
  footer,
  onClose,
  children,
}: Props) {
  const tr = useT()
  const panelRef = useRef<HTMLDivElement>(null)
  const scrimRef = useRef<HTMLDivElement>(null)
  const returnTo = useRef<HTMLElement | null>(null)
  /* float 档带遮罩 = 模态：焦点锁在抽屉内、背景 inert、关掉还焦；
     pinned 档是常驻侧栏，左侧页面还要能操作，不锁焦点也不 inert 背景 */
  const modal = mode === 'float'

  useEffect(() => {
    if (!open) return
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return
      if (modal && hasVisibleModal()) return
      onClose()
    }
    document.addEventListener('keydown', onKey)
    return () => document.removeEventListener('keydown', onKey)
  }, [open, onClose, modal])

  useEffect(() => {
    if (!open) {
      const back = returnTo.current
      returnTo.current = null
      if (back !== null && document.body.contains(back)) back.focus()
      return
    }
    if (!modal) return
    const active = document.activeElement
    returnTo.current = active instanceof HTMLElement ? active : null
    panelRef.current?.focus()
    applyBackgroundInert(scrimRef.current)
    return () => applyBackgroundInert(null)
  }, [open, modal])

  if (!open) return null

  const panel = (
    <FocusScope
      ref={panelRef}
      className={mode === 'pinned' ? s.pinned : s.panel}
      role="dialog"
      aria-modal={modal ? 'true' : undefined}
      aria-label={title}
      tabIndex={-1}
      trapped={modal}
      loop={modal}
      onMountAutoFocus={(e) => e.preventDefault()}
      onUnmountAutoFocus={(e) => e.preventDefault()}
      style={mode === 'float' && width != null ? { width: '100%' } : undefined}
    >
      {mode === 'float' && drag !== undefined && (
        <span className={s.grip} {...drag.gripProps} />
      )}
      <header className={s.head}>
        <span className={s.headText}>
          <strong className={s.title}>{title}</strong>
          {subtitle !== undefined && <span className={s.sub}>{subtitle}</span>}
        </span>
        <span className={s.headActs}>
          {actions}
          <button type="button" className={s.close} aria-label={tr('common.close')} onClick={onClose}>
            <Icon name="close" size={15} />
          </button>
        </span>
      </header>

      <div className={s.body}>{children}</div>

      {footer !== undefined && <footer className={s.foot}>{footer}</footer>}
    </FocusScope>
  )

  if (mode === 'pinned') return panel

  return (
    <div ref={scrimRef} className={s.scrim} role="presentation" onClick={onClose}>
      <div
        className={s.hold}
        role="presentation"
        onClick={(e) => e.stopPropagation()}
        style={
          width != null ? { width: `min(${width}px, calc(100% - ${EDGE_GAP}px))` } : undefined
        }
      >
        {panel}
      </div>
    </div>
  )
}
