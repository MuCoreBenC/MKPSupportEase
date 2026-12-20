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
import type { CSSProperties, ReactNode } from 'react'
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

/** 菜单与鼠标点之间留的空隙：不贴着光标，避免松手/微动就误触第一项 */
const MENU_GAP = 4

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
  maxH,
  renderEntries,
}: {
  item: ContextMenuItem
  container: HTMLElement | null
  collisionPadding: { top: number; right: number; bottom: number; left: number }
  /** 整层可用高度（CSS 像素）—— 二级菜单同样不超过内容区，放不下才滚 */
  maxH: number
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
          /* 二级菜单是左右侧放置：默认 flip 管左右，mainAxis shift 管上下；
             只去掉 partial 的位移上限（sticky=always），放不下时整块挪进内容区 */
          sticky="always"
          style={
            maxH > 0
              ? ({ '--ctx-menu-max-h': `${maxH}px` } as CSSProperties)
              : undefined
          }
        >
          <div className={s.scroll}>{renderEntries(item.submenu ?? [])}</div>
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
  /* 菜单的安全区域是 FieldLayer 所在的内容区（标题栏以下），不是整扇窗：
     collisionPadding 把安全边距换算成相对视口的四边内缩，Radix 的翻边与
     平移都据此计算，菜单不会压到标题栏或窗口边。 */
  const [pad, setPad] = useState({ top: EDGE, right: EDGE, bottom: EDGE, left: EDGE })
  /* 内容区自己的可用高度（CSS 像素）—— 菜单最多长到这么高，超过才滚动 */
  const [boundH, setBoundH] = useState(0)
  /* 方向算好之前先藏着：否则菜单会先按上一次（或默认右下）的方向露出半帧再跳到正确位置 —— 闪一下 */
  const [placed, setPlaced] = useState(false)
  /*
   * 菜单从鼠标哪一侧展开（2026-12-21 作者：「不只是往下往右，可以往左往上呀」）：
   * 下面放得下才向下，否则向上；右边放得下才向右，否则向左 —— 这样鼠标点只在菜单
   * 外侧角落附近，而不是因为整体被平移而压在菜单项上误触。
   * 两侧都不够时取空间大的一侧，再由 Radix 的 shift（`collisionStrategy="shift"`）平移进内容区。
   */
  const [place, setPlace] = useState<{ side: 'bottom' | 'top'; align: 'start' | 'end' }>({
    side: 'bottom',
    align: 'start',
  })

  useLayoutEffect(() => {
    if (!open || at === null || layer.el === null) {
      setPlaced(false)
      return
    }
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
    const nextH = host.clientHeight
    setBoundH((prev) => (prev === nextH ? prev : nextH))

    /*
     * 量菜单自己的尺寸，决定朝哪边展开。菜单内容由 Radix portal + Presence 挂进
     * `layer.el`，第一次 layout 时可能还没落盘 —— 所以这里做成「量不到就下一帧再量」，
     * 不依赖 React ref（组合 ref 在某些渲染时序里也还没赋上）。
     */
    const computePlace = (): boolean => {
      const el = layer.el?.querySelector('[data-radix-menu-content]') as HTMLElement | null
      if (el === null || el === undefined) {
        setPlaced(false)
        return false
      }
      const zoom = host.offsetWidth > 0 ? r.width / host.offsetWidth : 1
      const mr = el.getBoundingClientRect()
      const maxHView = Math.max(120, host.clientHeight - EDGE * 2) * (zoom > 0 ? zoom : 1)
      const menuW = mr.width
      const menuH = Math.min(mr.height, maxHView)
      const gap = MENU_GAP * (zoom > 0 ? zoom : 1)
      const topEdge = r.top + EDGE * (zoom > 0 ? zoom : 1)
      const bottomEdge = r.bottom - EDGE * (zoom > 0 ? zoom : 1)
      const leftEdge = r.left + EDGE * (zoom > 0 ? zoom : 1)
      const rightEdge = r.right - EDGE * (zoom > 0 ? zoom : 1)
      const below = bottomEdge - at.y - gap
      const above = at.y - topEdge - gap
      const fitsBelow = menuH <= below
      const fitsAbove = menuH <= above
      const side = fitsBelow
        ? 'bottom'
        : fitsAbove
          ? 'top'
          : above > below
            ? 'top'
            : 'bottom'
      const right = rightEdge - at.x - gap
      const left = at.x - leftEdge - gap
      /*
       * 水平避让（2026-12-21 作者：「一松手就点上了，它往左避让可以吗？」）：
       * 菜单在竖向已经放不下、必须上下压过鼠标那一行时，**优先整个放到鼠标左侧**
       * （`align='end'`，菜单右缘离鼠标 `gap`），鼠标在菜单外面就不会松手误触；
       * 左边不够再退回右侧（`start`）。竖向放得下时按空间选右/左。
       */
      const verticalFits = fitsBelow || fitsAbove
      const startOk = menuW <= right
      const endOk = menuW <= left
      const align = !verticalFits
        ? endOk || left >= right
          ? 'end'
          : 'start'
        : startOk
          ? 'start'
          : endOk
            ? 'end'
            : left > right
              ? 'end'
              : 'start'
      setPlace((prev) =>
        prev.side === side && prev.align === align ? prev : { side, align },
      )
      /* 方向定好后才显形（与上面的 setPlace 同一批提交，不会先露旧位置） */
      setPlaced(true)
      return true
    }
    let raf = 0
    if (!computePlace()) {
      raf = window.requestAnimationFrame(() => {
        computePlace()
      })
    }
    return () => {
      if (raf !== 0) window.cancelAnimationFrame(raf)
    }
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
            maxH={boundH > 0 ? Math.max(120, boundH - EDGE * 2) : 0}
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
          /*
           * 成熟的定位交给 Radix/Floating UI 做：
           *   · 固定锚在鼠标点（bottom 优先），放不下它自己翻到上面；
           *   · `sticky="always"` 去掉默认 partial 的位移上限 —— 鼠标在很靠下/靠上时，
           *     菜单可以整体挪进内容区，而不是「以鼠标为顶边/底边」被截断或顶出窗口；
           *   · 安全边距见 `pad`：内容区四周各留 EDGE，不压标题栏；
           *   · 只有内容区本身比菜单还矮时，才用 `--ctx-menu-max-h` 限高滚动兜底。
           */
          side={place.side}
          align={place.align}
          /* 与鼠标上下留 `MENU_GAP`、左右也留同样的空隙。
             Radix/Floating UI 的 alignmentAxis 偏移对 start 往右加、对 end 自动反向（往左让），
             所以两种对齐都给同一个正值即可。 */
          sideOffset={MENU_GAP}
          alignOffset={MENU_GAP}
          collisionPadding={pad}
          /*
           * `collisionStrategy="shift"`：这个版本的 Radix/Floating UI 里，默认的 flip 方案
           * 只对主侧轴翻边，`sticky="always"` 的平移只作用在另一条轴上 —— 竖向压根不挪。
           * 改用 shift 策略：菜单永远从鼠标下方出发，上下（和左右）自动平移到可见内容区内，
           * 放不下就整体往上/下挪，不再贴着鼠标被截断。
           */
          collisionStrategy="shift"
          sticky="always"
          /* 方向测量完之前先藏着，避免第一次右键闪一下 / 先露在旧位置（见 CSS 的 data-ready） */
          data-ready={placed ? 'true' : 'false'}
          /*
           * 圆角 / 投影 / 显隐除了 CSS 那份之外，**内联再写一遍**（2026-12-21）：
           * 作者那边 WebView 里 CSS 版的 `border-radius` / `box-shadow` 没画出来（直角、无投影），
           * 且旧的 `corner-shape: squircle` 可能还留在缓存的 CSS 里 —— 内联值能盖住它，
           * 保证任何 WebView / 缓存状态下都是圆角 + 投影。`corner-shape: round` 显式压掉 squircle。
           */
          style={
            {
              borderRadius: '24px',
              boxShadow: 'var(--shadow-lift, 0 18px 50px rgb(20 32 45 / 0.12))',
              visibility: placed ? 'visible' : 'hidden',
              ...(boundH > 0
                ? { '--ctx-menu-max-h': `${Math.max(120, boundH - EDGE * 2)}px` }
                : {}),
            } as unknown as CSSProperties
          }
        >
          {/* 滚动放在内层：外框只负责圆角 / 投影 / 背景，不再和 `overflow-y:auto` 同一个元素
              （WebKit 下滚动容器 + 圆角 + 投影在变换层里会偶发只画直角、不画投影） */}
          <div className={s.scroll}>{renderEntries(entries)}</div>
        </Menu.Content>
      </Menu.Portal>
    </Menu.Root>
  )
}
