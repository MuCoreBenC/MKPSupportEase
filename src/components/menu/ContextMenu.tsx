/*
 * 通用右键菜单（A34）。菜单的无障碍交互全部交给 Radix UI 的 Menu 原语
 * （`@radix-ui/react-menu`，与 Radix 的 ContextMenu / DropdownMenu 同一套实现）：
 * 键盘导航（上下左右 / Home / End / Enter / Esc）、roving focus、typeahead、
 * 子菜单悬停、焦点管理与碰撞翻转都由它负责。这里只做两件事：
 *   1. 把 `ContextMenuEntry[]` 渲染成 Radix 的 Item / Sub / Separator；
 *   2. 把调用方给的视口坐标 `at` 变成虚拟锚点，菜单仍 portal 到 FieldLayer。
 *
 * # 定位
 *
 * Radix Popper 默认用 `position: fixed` 相对视口定位；客户端外壳 `.shell` 自己没有
 * transform（只有 `::before/::after` 有，不建立 fixed 包含块），所以 fixed 坐标正确。
 * 锚点是 `at` 处的 0×0 虚拟矩形（`Menu.Anchor virtualRef`）。
 *
 * # 默认不高亮、键盘与鼠标共用一份高亮
 *
 * Radix 打开时把焦点放在菜单容器上，不选中任何项；方向键或鼠标移到某项才移动焦点。
 * 高亮由 `data-highlighted` 驱动，键盘移动焦点后鼠标悬停那一项自然失去高亮 ——
 * 不再需要自己维护 activeId / 悬停变量。
 */
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import type { ReactNode } from 'react'
import * as Menu from '@radix-ui/react-menu'
import Icon from '../Icon'
import { useFieldLayer } from '../field'
import { isSeparator } from './types'
import type { ContextMenuEntry, ContextMenuItem, ContextMenuPoint } from './types'
import s from './ContextMenu.module.css'

interface Props {
  /** null = 不画。视口坐标，由 `useContextMenu` 给 */
  at: ContextMenuPoint | null
  entries: ContextMenuEntry[]
  onClose: () => void
}

/** 贴边的安全边距 */
const EDGE = 6

/** 二级菜单与父菜单的横向重叠（压进父菜单约 10px） */
const SUBMENU_SIDE_OFFSET = -10

/** 浮层内容自己的滚轮不穿透到页面：能滚就滚自己，到头或不能滚就吞掉 */
function useWheelGuard(ref: { current: HTMLElement | null }, active: boolean): void {
  useEffect(() => {
    if (!active) return
    const el = ref.current
    if (el === null) return
    const onWheel = (e: WheelEvent) => {
      e.stopPropagation()
      const canScroll = el.scrollHeight > el.clientHeight + 1
      if (!canScroll) {
        e.preventDefault()
        return
      }
      const atTop = el.scrollTop <= 0 && e.deltaY < 0
      const atBottom =
        el.scrollTop + el.clientHeight >= el.scrollHeight - 1 && e.deltaY > 0
      if (atTop || atBottom) e.preventDefault()
    }
    el.addEventListener('wheel', onWheel, { passive: false })
    return () => el.removeEventListener('wheel', onWheel)
  }, [ref, active])
}

/** 图标悬停的放大倍数与时长 */
const ICON_HOVER = 1.18
const ICON_MS = 160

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

function itemLabel(item: ContextMenuItem): ReactNode {
  return (
    <>
      <span className={s.ico} data-ico={item.icon === undefined ? undefined : '1'}>
        {item.icon !== undefined && <Icon name={item.icon} />}
      </span>
      <span className={s.label}>{item.label}</span>
    </>
  )
}

/*
 * 底层 `Menu.Sub` 是受控组件，这里补一份自己的 open 状态；
 * 悬停、点击、方向键/回车打开新的一层都由 Radix 的 SubTrigger / SubContent 负责。
 */
function SubMenu({
  item,
  container,
  collisionPadding,
  renderEntries,
}: {
  item: ContextMenuItem
  container: HTMLElement | null
  collisionPadding: { top: number; right: number; bottom: number; left: number }
  renderEntries: (list: ContextMenuEntry[]) => ReactNode
}) {
  const [open, setOpen] = useState(false)
  const subRef = useRef<HTMLDivElement>(null)
  useWheelGuard(subRef, open)
  const className = item.danger === true ? s.danger : s.item
  return (
    <Menu.Sub open={open} onOpenChange={setOpen}>
      <Menu.SubTrigger
        className={className}
        data-menu-id={item.id}
        disabled={item.disabled !== undefined}
        data-tip={item.disabled}
        onFocus={(e) => scaleIcon(e.currentTarget, ICON_HOVER)}
        onBlur={(e) => scaleIcon(e.currentTarget, 1)}
      >
        {itemLabel(item)}
        <span className={s.chev} aria-hidden="true">
          ›
        </span>
      </Menu.SubTrigger>
      <Menu.Portal container={container}>
        <Menu.SubContent
          ref={subRef}
          className={`${s.pop} ${s.sub}`}
          sideOffset={SUBMENU_SIDE_OFFSET}
          collisionPadding={collisionPadding}
        >
          {renderEntries(item.submenu ?? [])}
        </Menu.SubContent>
      </Menu.Portal>
    </Menu.Sub>
  )
}

export default function ContextMenu({ at, entries, onClose }: Props) {
  const layer = useFieldLayer()
  const open = at !== null
  const closeRef = useRef(onClose)
  closeRef.current = onClose
  const contentRef = useRef<HTMLDivElement>(null)
  useWheelGuard(contentRef, open)
  const [side, setSide] = useState<'bottom' | 'top'>('bottom')
  /* 菜单的安全区域是 FieldLayer 所在的内容区（标题栏以下），不是整扇窗：
     collisionPadding 把安全边距换算成相对视口的四边内缩，Radix 的翻边与
     --radix-popper-available-height 都据此计算，菜单不会压到标题栏或窗口边。 */
  const [pad, setPad] = useState({ top: EDGE, right: EDGE, bottom: EDGE, left: EDGE })

  useLayoutEffect(() => {
    if (!open || at === null || layer.el === null) return
    const host = layer.el
    const r = host.getBoundingClientRect()
    const nextPad = {
      top: r.top + EDGE,
      right: window.innerWidth - r.right + EDGE,
      bottom: window.innerHeight - r.bottom + EDGE,
      left: r.left + EDGE,
    }
    setPad((prev) =>
      prev.top === nextPad.top &&
      prev.right === nextPad.right &&
      prev.bottom === nextPad.bottom &&
      prev.left === nextPad.left
        ? prev
        : nextPad,
    )
    const el = contentRef.current
    if (el === null) return
    const h = el.offsetHeight
    const below = r.bottom - EDGE - at.y
    const above = at.y - (r.top + EDGE)
    const next: 'bottom' | 'top' = below < h && above > below ? 'top' : 'bottom'
    setSide((prev) => (prev === next ? prev : next))
  }, [open, at, entries, layer.el])

  /* 同层只留一个浮层：登记自己，顺手关掉上一个（下拉开着时右键，下拉该消失） */
  useEffect(() => {
    if (!open) return
    return layer.open(() => closeRef.current())
  }, [layer, open])

  /* 页面滚动/窗口缩放时收起：锚点是固定视口坐标，滚动后会错位。
     菜单自己的内容滚动不算（否则窗口太矮时一滚就关） */
  useEffect(() => {
    if (!open) return
    const close = () => closeRef.current()
    const onScroll = (e: Event) => {
      const target = e.target
      if (target instanceof Element && target.closest('[data-radix-menu-content]') !== null) return
      close()
    }
    window.addEventListener('scroll', onScroll, true)
    window.addEventListener('resize', close)
    return () => {
      window.removeEventListener('scroll', onScroll, true)
      window.removeEventListener('resize', close)
    }
  }, [open])

  const anchorRef = useMemo(
    () => ({
      current: {
        getBoundingClientRect: () =>
          DOMRect.fromRect({ width: 0, height: 0, x: at?.x ?? 0, y: at?.y ?? 0 }),
      },
    }),
    [at],
  )

  const renderEntries = (list: ContextMenuEntry[]): ReactNode =>
    list.map((entry, i) => {
      if (isSeparator(entry)) {
        return <Menu.Separator key={`sep-${String(i)}`} className={s.sep} />
      }
      const item: ContextMenuItem = entry
      if (item.submenu !== undefined && item.submenu.length > 0) {
        return (
          <SubMenu
            key={item.id}
            item={item}
            container={layer.el}
            collisionPadding={pad}
            renderEntries={renderEntries}
          />
        )
      }
      const className = item.danger === true ? s.danger : s.item
      return (
        <Menu.Item
          key={item.id}
          className={className}
          data-menu-id={item.id}
          disabled={item.disabled !== undefined}
          data-tip={item.disabled}
          onSelect={() => {
            onClose()
            item.onSelect()
          }}
          onFocus={(e) => scaleIcon(e.currentTarget, ICON_HOVER)}
          onBlur={(e) => scaleIcon(e.currentTarget, 1)}
        >
          {itemLabel(item)}
        </Menu.Item>
      )
    })

  if (layer.el === null) return null

  return (
    <Menu.Root
      open={open}
      onOpenChange={(next) => {
        if (!next) onClose()
      }}
    >
      <Menu.Anchor virtualRef={anchorRef} />
      <Menu.Portal container={layer.el}>
        <Menu.Content
          ref={contentRef}
          className={s.pop}
          side={side}
          align="start"
          sideOffset={0}
          collisionPadding={pad}
        >
          {renderEntries(entries)}
        </Menu.Content>
      </Menu.Portal>
    </Menu.Root>
  )
}
