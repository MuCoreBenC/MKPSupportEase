/*
 * 通用右键菜单（A34）。任何列表都能用，这一轮先用在用户端的预设页。
 *
 * # 一律 absolute，绝不用 fixed
 *
 * 预览外壳 `src/App.module.css` 的 `.window` 上有一个永不为 none 的 transform，
 * 它让 `.window` 成了 fixed 的包含块 —— #33 那两个「点了没反应」的浮层就栽在这上面：
 * 量的是视口坐标、被当成局部坐标用，偏移一百多像素之后再被 overflow 裁掉。
 * 所以坐标一律换算成**层内坐标**：`left = point.x - layer.left`。
 *
 * # 复用 FieldLayer，不自己造一个层
 *
 * `components/field` 的 `FieldLayer` 已经解决了三件事：portal 的落点、同层只留一个浮层、
 * 层自己的尺寸（翻边的判据）。再写一个层就等于同一件事有两套实现 ——
 * #33 定的「控件只能一套」对浮层同样成立。代价是宿主要包一层 `<FieldLayer>`，它本来就包了。
 *
 * # 量完才显形
 *
 * 翻边要先知道菜单自己多高，所以第一帧画在 (0,0) 且 visibility: hidden，量完再定位。
 *
 * # 二次确认**不**长在菜单里
 *
 * 不可逆的确认由调用方用居中模态框问（预设页的 `removeAsk`）：
 * 位置固定、遮罩铺满内容区、Esc / 取消能退；菜单点完就关，不再挡路。
 *
 * # 二级子菜单（Hover Intent + 安全三角 + 点击钉住）
 *
 * 悬停带 `submenu` 的项经过约 110ms Hover Intent 展开，指针离开安全走廊就关；
 * 点击那一项（或键盘右方向键 / 回车）展开则钉住，鼠标移开也不收，
 * 再点一次 / Esc / 左方向键 / 点外面才收。钉住时不设悬停锚点，走廊判据不参与。
 * 子菜单优先向右展开、右侧放不下翻到左侧，并向内压住父菜单一段。
 *
 * # 图标悬停放大
 *
 * ① 用 **WAAPI**（`el.animate`）而不是 CSS `transition` —— 这台机器的 WKWebView 上
 *    CSS 动画/过渡那条管线就是不播；
 * ② 放大的**只有图标**，不是整行；
 * ③ 只动 `transform`，**绝不动 `opacity`**；
 * ④ 从哪放大就从哪缩回：起始值取自 `dataset.scale`。
 * 倍数 118%，时长 160ms。
 */

import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'
import type { KeyboardEvent as ReactKeyboardEvent, MouseEvent as ReactMouseEvent } from 'react'
import { createPortal } from 'react-dom'
import Icon from '../Icon'
import { useFieldLayer } from '../field'
import { useT } from '../../i18n'
import { isSeparator } from './types'
import type { ContextMenuEntry, ContextMenuItem, ContextMenuPoint } from './types'
import { inSafeCorridor, placeSubmenu, rectOf } from './menuGeometry'
import type { MenuPoint, SubmenuSide } from './menuGeometry'
import s from './ContextMenu.module.css'

interface Props {
  /** null = 不画。视口坐标，由 `useContextMenu` 给 */
  at: ContextMenuPoint | null
  entries: ContextMenuEntry[]
  onClose: () => void
}

/** 贴边的安全边距。和 FieldPopover 用同一个数 */
const EDGE = 6

/** 图标悬停的放大倍数与时长 */
const ICON_HOVER = 1.18
const ICON_MS = 160

/** Hover Intent：悬停多久才展开二级菜单 */
const SUBMENU_HOVER_MS = 110

/** 二级菜单向内压住父菜单的宽度 */
const SUBMENU_OVERLAP = 12

interface OpenSub {
  itemId: string
  entries: ContextMenuEntry[]
  side: SubmenuSide
  left: number
  top: number
  ready: boolean
  byKeyboard: boolean
  /** 点击 / 键盘展开：不按悬停走廊关闭 */
  pinned: boolean
}

function scaleIcon(row: HTMLElement | null, to: number): void {
  const el = row?.querySelector<HTMLElement>('[data-ico]')
  if (el === null || el === undefined) return
  const from = el.dataset.scale ?? '1'
  if (from === String(to)) return
  el.dataset.scale = String(to)
  el.getAnimations().forEach((a) => a.cancel())
  el.animate([{ transform: `scale(${from})` }, { transform: `scale(${to})` }], {
    duration: ICON_MS,
    easing: 'ease-out',
    fill: 'forwards',
  })
}

function enabledButtons(root: HTMLElement | null): HTMLButtonElement[] {
  if (root === null) return []
  return [...root.querySelectorAll<HTMLButtonElement>('button[data-on="1"]')]
}

function buttonOf(root: HTMLElement | null, itemId: string): HTMLButtonElement | null {
  if (root === null) return null
  return (
    [...root.querySelectorAll<HTMLButtonElement>('button[data-menu-id]')].find(
      (b) => b.dataset.menuId === itemId,
    ) ?? null
  )
}

export default function ContextMenu({ at, entries, onClose }: Props) {
  const tr = useT()
  const layer = useFieldLayer()
  const ref = useRef<HTMLDivElement>(null)
  const subRef = useRef<HTMLDivElement>(null)
  const [box, setBox] = useState<{ left: number; top: number } | null>(null)
  const [openSub, setOpenSub] = useState<OpenSub | null>(null)
  /*
   * 键盘选中项（与 DOM 焦点分开的那一事实）。
   * 高亮认它、方向键改它；DOM 的 focus() 只是跟着走，好让 onKeyDown 接到键、读屏念到项。
   * 不靠 :focus-visible —— WKWebView 里那套不稳定，鼠标点出来的焦点不一定算数。
   */
  const [activeId, setActiveId] = useState<string | null>(null)
  const activeRef = useRef<string | null>(null)
  activeRef.current = activeId
  const openSubRef = useRef<OpenSub | null>(null)
  openSubRef.current = openSub
  const hoverTimer = useRef<number | null>(null)
  const pendingItem = useRef<string | null>(null)
  /** 指针最后一次停在触发项上的位置（视口坐标）；键盘打开时为 null */
  const anchorRef = useRef<MenuPoint | null>(null)

  /* onClose 每帧都是新函数，登记/卸载不该跟着重跑 */
  const closeRef = useRef(onClose)
  closeRef.current = onClose

  /* 关掉之后焦点要还回去，不然键盘用户会掉到文档开头 */
  const returnTo = useRef<HTMLElement | null>(null)

  const open = at !== null

  const clearHoverTimer = useCallback(() => {
    if (hoverTimer.current !== null) {
      window.clearTimeout(hoverTimer.current)
      hoverTimer.current = null
    }
    pendingItem.current = null
  }, [])

  const closeSub = useCallback(() => {
    clearHoverTimer()
    setOpenSub(null)
  }, [clearHoverTimer])

  /* 同层只留一个浮层：登记自己，顺手关掉上一个（下拉开着时右键，下拉该消失） */
  useEffect(() => {
    if (!open) return
    return layer.open(() => closeRef.current())
  }, [layer, open])

  useEffect(() => {
    if (!open) {
      setBox(null)
      setOpenSub(null)
      setActiveId(null)
      clearHoverTimer()
      anchorRef.current = null
      const back = returnTo.current
      returnTo.current = null
      if (back !== null && document.body.contains(back)) back.focus()
      return
    }
    const active = document.activeElement
    returnTo.current = active instanceof HTMLElement ? active : null
    return () => {
      clearHoverTimer()
    }
  }, [open, clearHoverTimer])

  const items = entries.filter((e): e is ContextMenuItem => !isSeparator(e))
  const enabled = items.filter((i) => i.disabled === undefined)

  /* 主菜单定位（翻边判据是层的尺寸，不是视口） */
  useLayoutEffect(() => {
    const el = ref.current
    const host = layer.el
    if (el === null || host === null || at === null) return
    const l = host.getBoundingClientRect()
    const w = el.offsetWidth
    const h = el.offsetHeight

    let left = at.x - l.left
    if (left + w > l.width - EDGE) left = at.x - l.left - w
    left = Math.max(EDGE, Math.min(left, Math.max(EDGE, l.width - EDGE - w)))

    let top = at.y - l.top
    if (top + h > l.height - EDGE) top = at.y - l.top - h
    top = Math.max(EDGE, Math.min(top, Math.max(EDGE, l.height - EDGE - h)))

    setBox({ left, top })
  }, [at, layer.el, entries])

  /* 数据集变了就收起二级菜单，避免挂着上一张表的子项 */
  useEffect(() => {
    closeSub()
  }, [entries, closeSub])

  /* 子菜单定位：量完自己的尺寸再算翻转与夹边 */
  useLayoutEffect(() => {
    const cur = openSub
    if (cur === null || cur.ready) return
    const subEl = subRef.current
    const popEl = ref.current
    const host = layer.el
    if (subEl === null || popEl === null || host === null) return
    const triggerEl = buttonOf(popEl, cur.itemId)
    if (triggerEl === null) return
    const placement = placeSubmenu({
      trigger: rectOf(triggerEl),
      pop: rectOf(popEl),
      container: rectOf(host),
      submenu: { width: subEl.offsetWidth, height: subEl.offsetHeight },
      edge: EDGE,
      gap: 2,
      overlap: SUBMENU_OVERLAP,
    })
    setOpenSub((latest) =>
      latest === null || latest.itemId !== cur.itemId
        ? latest
        : {
            ...latest,
            side: placement.side,
            left: placement.left,
            top: placement.top,
            ready: true,
          },
    )
  }, [openSub, layer.el])

  /* 键盘展开：子菜单显形后把焦点交给第一个能点的子项 */
  useEffect(() => {
    if (openSub === null || !openSub.ready || !openSub.byKeyboard) return
    const first = enabledButtons(subRef.current)[0]
    if (first === undefined) return
    setActiveId(first.dataset.menuId ?? null)
    first.focus()
    // 只在键盘展开并量完位置那一刻做一次
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [openSub?.ready, openSub?.itemId, openSub?.byKeyboard])

  const openSubmenu = useCallback(
    (item: ContextMenuItem, byKeyboard: boolean, anchor: MenuPoint | null, pinned = false) => {
      if (item.submenu === undefined || item.submenu.length === 0) return
      clearHoverTimer()
      /* 钉住与键盘展开都没有悬停锚点：走廊判据不参与关闭 */
      anchorRef.current = byKeyboard || pinned ? null : anchor
      const subEntries = item.submenu
      const firstActionable = subEntries.some(
        (e) => !isSeparator(e) && e.disabled === undefined,
      )
      if (!firstActionable) {
        /* 子项全都不可用：仍展开让用户看到每项禁用原因 */
      }
      setOpenSub({
        itemId: item.id,
        entries: subEntries,
        side: 'right',
        left: 0,
        top: 0,
        ready: false,
        byKeyboard,
        pinned,
      })
    },
    [clearHoverTimer],
  )

  /* 开着的时候：点外面 / 滚轮 / 缩放就关；子菜单打开时按安全走廊决定去留 */
  useEffect(() => {
    if (!open) return
    const onDown = (e: globalThis.MouseEvent) => {
      if (ref.current?.contains(e.target as Node) === true) return
      closeRef.current()
    }
    const onScroll = () => closeRef.current()
    window.addEventListener('mousedown', onDown)
    window.addEventListener('scroll', onScroll, true)
    window.addEventListener('resize', onScroll)
    return () => {
      window.removeEventListener('mousedown', onDown)
      window.removeEventListener('scroll', onScroll, true)
      window.removeEventListener('resize', onScroll)
    }
  }, [open])

  /* 悬停展开的子菜单：走廊内保持，离开走廊关闭；钉住的按显式动作收 */
  useEffect(() => {
    if (!open || openSub === null || !openSub.ready) return
    const onMove = (e: globalThis.MouseEvent) => {
      const cur = openSubRef.current
      const popEl = ref.current
      const subEl = subRef.current
      if (cur === null || popEl === null || subEl === null) return
      const triggerEl = buttonOf(popEl, cur.itemId)
      if (triggerEl === null) return
      const pointer: MenuPoint = { x: e.clientX, y: e.clientY }
      const inTrigger = triggerEl.contains(e.target as Node)
      if (inTrigger && !cur.pinned) anchorRef.current = pointer
      /* 钉住 / 键盘展开没有鼠标锚点：交给再次点击 / 方向键 / Esc / 点外面 */
      if (cur.pinned || anchorRef.current === null) return
      const ok = inSafeCorridor({
        pointer,
        anchor: anchorRef.current,
        trigger: rectOf(triggerEl),
        submenu: rectOf(subEl),
        side: cur.side,
        gap: 8,
      })
      if (!ok) closeSub()
    }
    document.addEventListener('mousemove', onMove, true)
    return () => document.removeEventListener('mousemove', onMove, true)
  }, [open, openSub, closeSub])

  /* 定位完成：第一项既设为键盘选中态，也让 DOM 焦点跟过去（onKeyDown 挂在菜单上，
     焦点必须在里面）。只在 box 从无到有那一刻做一次；条目刷新不抢用户已走到的位置。
     ★ focus 连做两次（当下 + 下一帧）：行上的 triggerProps 也在抢焦点，一帧后补一次
     才保证键盘打开时方向键一定打在菜单上，不会留在行上。 */
  const focusedOnce = useRef(false)
  useEffect(() => {
    if (!open) {
      focusedOnce.current = false
      return
    }
    if (box === null || focusedOnce.current) return
    const first = ref.current?.querySelector<HTMLButtonElement>('button[data-on="1"]')
    if (first === null || first === undefined) return
    focusedOnce.current = true
    setActiveId(first.dataset.menuId ?? null)
    first.focus()
    const raf = requestAnimationFrame(() => first.focus())
    return () => cancelAnimationFrame(raf)
  }, [box, open])

  if (!open || layer.el === null) return null

  const pick = (item: ContextMenuItem) => {
    if (item.disabled !== undefined) return
    if (item.submenu !== undefined && item.submenu.length > 0) {
      const cur = openSubRef.current
      if (cur !== null && cur.itemId === item.id && cur.pinned) {
        closeSub()
        return
      }
      /* 点开即钉住：鼠标移开不收，再点一次才收 */
      openSubmenu(item, false, null, true)
      return
    }
    onClose()
    item.onSelect()
  }

  /** 二级菜单项的鼠标进入 / 离开（Hover Intent） */
  const onItemEnter = (e: ReactMouseEvent<HTMLButtonElement>, item: ContextMenuItem) => {
    scaleIcon(e.currentTarget, ICON_HOVER)
    /* 鼠标走到哪一项，键盘选中态就跟过去 —— 两种输入方式共用一份 activeId */
    setActiveId(e.currentTarget.dataset.menuId ?? null)
    const point: MenuPoint = { x: e.clientX, y: e.clientY }
    const cur = openSubRef.current
    /* 钉住期间悬停不改状态：鼠标路过别的一级项也不收、不切 */
    if (cur?.pinned === true) return
    if (item.submenu !== undefined && item.submenu.length > 0) {
      if (item.disabled !== undefined) return
      if (cur !== null && cur.itemId === item.id) {
        anchorRef.current = point
        return
      }
      if (cur !== null) {
        /* 切换其他一级项：旧子菜单不在安全走廊时立即关掉（用旧锚点判断） */
        const popEl = ref.current
        const subEl = subRef.current
        const oldTrigger = popEl !== null ? buttonOf(popEl, cur.itemId) : null
        if (oldTrigger !== null && subEl !== null) {
          const still = inSafeCorridor({
            pointer: point,
            anchor: anchorRef.current,
            trigger: rectOf(oldTrigger),
            submenu: rectOf(subEl),
            side: cur.side,
            gap: 8,
          })
          if (!still) closeSub()
        } else {
          closeSub()
        }
      }
      anchorRef.current = point
      clearHoverTimer()
      pendingItem.current = item.id
      hoverTimer.current = window.setTimeout(() => {
        hoverTimer.current = null
        if (pendingItem.current !== item.id) return
        openSubmenu(item, false, anchorRef.current)
      }, SUBMENU_HOVER_MS)
      return
    }
    /* 无子菜单的一级项：已开着的子菜单若不在走廊里就关 */
    if (cur !== null) {
      const popEl = ref.current
      const subEl = subRef.current
      const oldTrigger = popEl !== null ? buttonOf(popEl, cur.itemId) : null
      if (oldTrigger !== null && subEl !== null) {
        const still = inSafeCorridor({
          pointer: point,
          anchor: anchorRef.current,
          trigger: rectOf(oldTrigger),
          submenu: rectOf(subEl),
          side: cur.side,
          gap: 8,
        })
        if (!still) closeSub()
      } else {
        closeSub()
      }
    }
  }

  const onItemLeave = (e: ReactMouseEvent<HTMLButtonElement>, item: ContextMenuItem) => {
    scaleIcon(e.currentTarget, 1)
    if (item.submenu !== undefined && pendingItem.current === item.id) clearHoverTimer()
  }

  /** 二级菜单自身悬停：只清掉等待中的一级展开计时 */
  const onSubEnter = () => {
    clearHoverTimer()
  }

  /** 方向键走「键盘选中态」activeId，再让 DOM 焦点跟过去；Esc 关，Tab 不陷进去 */
  const onKeyDown = (e: ReactKeyboardEvent<HTMLDivElement>) => {
    const popEl = ref.current
    const subEl = subRef.current
    const cur = openSubRef.current
    const inSub = subEl !== null && subEl.contains(document.activeElement)
    /* 选中态是唯一真值；DOM 焦点只用来接键，不拿来反推选中是谁 */
    const active = activeRef.current

    const moveActiveTo = (id: string | null) => {
      setActiveId(id)
      const target = id === null ? null : buttonOf(inSub ? subEl : popEl, id)
      target?.focus()
    }

    if (e.key === 'Escape') {
      e.preventDefault()
      if (inSub && cur !== null) {
        closeSub()
        moveActiveTo(cur.itemId)
      } else if (cur !== null) {
        closeSub()
      } else {
        onClose()
      }
      return
    }
    if (e.key === 'ArrowRight' && !inSub) {
      const item = items.find((i) => i.id === active)
      if (item !== undefined && item.submenu !== undefined && item.disabled === undefined) {
        e.preventDefault()
        openSubmenu(item, true, null, true)
      }
      return
    }
    if (e.key === 'Enter' || e.key === ' ') {
      if (!inSub && active !== null) {
        const item = items.find((i) => i.id === active)
        if (item !== undefined && item.submenu !== undefined && item.disabled === undefined) {
          e.preventDefault()
          openSubmenu(item, true, null, true)
        }
      }
      return
    }
    if (e.key === 'ArrowLeft' && inSub && cur !== null) {
      e.preventDefault()
      closeSub()
      moveActiveTo(cur.itemId)
      return
    }
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return
    e.preventDefault()
    const btns = enabledButtons(inSub ? subEl : popEl).filter(
      (b) => inSub || !subEl?.contains(b),
    )
    if (btns.length === 0) return
    /* 键盘打开子菜单后选中态要落到子项；active 不在这一层时从头开始 */
    const now = btns.findIndex((b) => b.dataset.menuId === active)
    const step = e.key === 'ArrowDown' ? 1 : -1
    const next = now === -1 ? 0 : (now + step + btns.length) % btns.length
    moveActiveTo(btns[next]?.dataset.menuId ?? null)
  }

  const renderEntries = (list: ContextMenuEntry[], menuId: string, inSub: boolean) => (
    <ul className={s.list} role="menu">
      {list.map((entry, i) =>
        isSeparator(entry) ? (
          <li key={`${menuId}-sep-${String(i)}`} className={s.sep} role="separator" />
        ) : (
          <li key={`${menuId}-${entry.id}`} className={s.row} role="none">
            <button
              type="button"
              role="menuitem"
              className={entry.danger === true ? s.danger : s.item}
              data-on={entry.disabled === undefined ? '1' : '0'}
              data-menu-id={inSub ? `sub:${entry.id}` : entry.id}
              data-active={
                activeId !== null && activeId === (inSub ? `sub:${entry.id}` : entry.id)
                  ? 'true'
                  : undefined
              }
              disabled={entry.disabled !== undefined}
              data-tip={entry.disabled}
              aria-haspopup={
                !inSub && entry.submenu !== undefined && entry.submenu.length > 0
                  ? 'menu'
                  : undefined
              }
              aria-expanded={
                !inSub && openSub?.itemId === entry.id ? true : undefined
              }
              tabIndex={-1}
              onClick={() => pick(entry)}
              onMouseEnter={(e) => {
                if (inSub) {
                  scaleIcon(e.currentTarget, ICON_HOVER)
                  if (entry.submenu !== undefined && entry.submenu.length > 0) {
                    /* 二级里不再嵌套更深一层，按普通项处理 */
                  }
                  return
                }
                onItemEnter(e, entry)
              }}
              onMouseLeave={(e) => {
                scaleIcon(e.currentTarget, 1)
                if (!inSub) onItemLeave(e, entry)
              }}
              onFocus={(e) => scaleIcon(e.currentTarget, ICON_HOVER)}
              onBlur={(e) => scaleIcon(e.currentTarget, 1)}
            >
              <span className={s.ico} data-ico={entry.icon === undefined ? undefined : '1'}>
                {entry.icon !== undefined && <Icon name={entry.icon} />}
              </span>
              <span className={s.label}>{entry.label}</span>
              {!inSub && entry.submenu !== undefined && entry.submenu.length > 0 && (
                <span className={s.chev} aria-hidden="true">
                  ›
                </span>
              )}
              {entry.disabled !== undefined && entry.submenu !== undefined && (
                <span className={s.chev} aria-hidden="true">
                  ›
                </span>
              )}
            </button>
          </li>
        ),
      )}
    </ul>
  )

  return createPortal(
    <div
      ref={ref}
      className={s.pop}
      data-ready={box !== null}
      style={box === null ? undefined : { left: box.left, top: box.top }}
      onKeyDown={onKeyDown}
    >
      {enabled.length === 0 && items.length > 0 && (
        <p className={s.none}>{tr('menu.noActions')}</p>
      )}
      {renderEntries(entries, 'main', false)}
      {openSub !== null && (
        <div
          ref={subRef}
          className={`${s.pop} ${s.sub}`}
          data-ready={openSub.ready}
          data-sub="1"
          style={{ left: openSub.left, top: openSub.top }}
          onMouseEnter={onSubEnter}
        >
          {renderEntries(openSub.entries, 'sub', true)}
        </div>
      )}
    </div>,
    layer.el,
  )
}
