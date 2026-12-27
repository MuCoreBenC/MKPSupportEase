/*
 * **引导提示层**（2026-11-30）：贴着当前步骤的锚点浮一张带序号的小卡，目标外圈一道柔光。
 *
 * # 只认指定按钮
 *
 * 点在卡片上、页面空白上、别的按钮上，提示**都不消失**（整层 `pointer-events: none`，
 * 只有「跳过」那一颗放开）。推进只有一条路：`document` 捕获阶段看到点击落在
 * `[data-tour="<当前锚点>"]` 上 —— 作者原话：「点了我们指定的它这个按钮才消失」。
 *
 * # 跟随显隐，不记住"显示过"
 *
 * 每一步的锚点是不是**现在真的可达**由 `dom.ts` 现算：模态框一关，框里那颗按钮就没了
 * ⇒ 提示自己收起来，`step` 一步不退；再打开框，提示原样回来。
 *
 * # 位置为什么是命令式写的
 *
 * 提示要跟住会动的目标（滑块、翻页动画、窗口缩放）。走 state 就是每帧一次 React 渲染；
 * 这里只在"出现 / 消失"时 `setState`，逐帧只读一次矩形、直接改两个 `style`。
 * 没有提示可见时 rAF 停掉，DOM 变化由 `MutationObserver` 合并到下一帧查一次。
 */

import { useEffect, useMemo, useRef, useState } from 'react'
import { createPortal } from 'react-dom'

import { useT } from '../../i18n'
import { findAnchor, topModal } from './dom'
import { advance, finish, isRunning, progressIn, stepAt } from './engine'
import { setTourProgress, useOnboardPref, useTourMap } from './onboardPref'
import { clampToView, parseRadius, placeTip, ringRadius, RING_PAD } from './placement'
import { TOURS } from './tours'
import type { TourDef } from './types'
import s from './TourLayer.module.css'

/**
 * 高亮那圈比目标外扩多少 —— **裙边**，不是贴纸（常量在 `placement.ts`，那里也测圆角）。
 *
 * 作者 2026-11-30：「它不应该是紧贴着的，它应该首先对齐我的按钮……然后稍微向外扩一点点，
 * 出现那种描边，就像 skirt」。所以是"先把矩形对准控件（每帧现量，控件一动就跟着动），
 * 再整体外扩 4px 画一条细线" —— 紧贴在按钮边上那条会被按钮自己的绿色吞掉，看着像描歪了。
 */

/**
 * 目标**真正画出来的控件**的圆角：包装层（如 `<span data-tour>` 包着 `<Btn>`）自身没有圆角时，
 * 往里找第一个有圆角的元素 —— 不然胶囊按钮会被描成方框（作者 2026-12-21 当场指出）。
 */
function targetRadiusOf(el: HTMLElement): number {
  const own = parseRadius(getComputedStyle(el).borderTopLeftRadius)
  if (own > 0) return own
  for (const node of el.querySelectorAll<HTMLElement>('*')) {
    const r = parseRadius(getComputedStyle(node).borderTopLeftRadius)
    if (r > 0) return r
  }
  return 0
}

export default function TourLayer() {
  const tr = useT()
  const [enabled] = useOnboardPref()
  const map = useTourMap()

  /* 注册表顺序里第一趟"开着且没走完"的。现在只有一趟；不做成 hook 循环 */
  const tour: TourDef | null = useMemo(() => {
    for (const t of TOURS) {
      if (isRunning(progressIn(map, t.id, t.steps.length), enabled)) return t
    }
    return null
  }, [map, enabled])

  const total = tour === null ? 0 : tour.steps.length
  const progress = tour === null ? null : progressIn(map, tour.id, total)
  const step = tour !== null && progress !== null ? stepAt(tour, progress) : null
  const stepAnchor = step === null ? null : step.anchor
  const prefer = step === null ? undefined : step.side

  /* 锚点**元素**（只在出现 / 换元素 / 消失时变）；位置逐帧写样式，不进 state */
  const [anchor, setAnchor] = useState<HTMLElement | null>(null)
  /* 锚点自报的那一档状态（`data-tour-variant`）—— 换档要换一句文案 */
  const [variant, setVariant] = useState<string | undefined>(undefined)
  const ringRef = useRef<HTMLSpanElement>(null)
  const tipRef = useRef<HTMLDivElement>(null)

  useEffect(() => {
    setAnchor(null)
    setVariant(undefined)
    if (!enabled || stepAnchor === null) return

    let raf = 0
    let running = false
    let current: HTMLElement | null = null
    let currentVariant: string | undefined
    /** 当前锚点自身的圆角（px；百分比按全圆处理）—— 换元素时读一次，外扩后按它自己的形状描边 */
    let currentRadius = 0

    /** 逐帧：重新找锚点 → 不可达就收手，可达就把环与卡片摆上去 */
    const tick = () => {
      const el = findAnchor(stepAnchor, topModal())
      if (el === null) {
        running = false
        if (current !== null) {
          current = null
          setAnchor(null)
        }
        return
      }
      if (el !== current) {
        current = el
        setAnchor(el)
        currentRadius = targetRadiusOf(el)
      }
      /* 状态档可能比元素晚一步就位（先出"正在查"，再出"已有缓存"） */
      const v = el.dataset.tourVariant
      if (v !== currentVariant) {
        currentVariant = v
        setVariant(v)
      }

      const r = el.getBoundingClientRect()
      const ring = ringRef.current
      if (ring !== null) {
        const w = Math.round(r.width + RING_PAD * 2)
        const h = Math.round(r.height + RING_PAD * 2)
        ring.style.width = `${w}px`
        ring.style.height = `${h}px`
        ring.style.left = `${Math.round(r.left - RING_PAD)}px`
        ring.style.top = `${Math.round(r.top - RING_PAD)}px`
        /* 描边跟随控件自己的圆角（外扩 RING_PAD 后半径同加）：药丸控件全圆，下拉框按它的 r-sm */
        ring.style.borderRadius = `${ringRadius(currentRadius, r.height)}px`
        /* 第一次量到位置才显形（此前它落在 0,0，见 CSS 那条 `visibility`） */
        if (ring.dataset.placed !== 'true') ring.dataset.placed = 'true'
      }

      const tip = tipRef.current
      if (tip !== null) {
        const size = { width: tip.offsetWidth, height: tip.offsetHeight }
        const view = { width: window.innerWidth, height: window.innerHeight }
        const pos = clampToView(
          placeTip(
            { left: r.left, top: r.top, width: r.width, height: r.height },
            size,
            view,
            prefer,
          ),
          size,
          view,
        )
        tip.style.left = `${Math.round(pos.left)}px`
        tip.style.top = `${Math.round(pos.top)}px`
        tip.dataset.side = pos.side
        if (tip.dataset.placed !== 'true') tip.dataset.placed = 'true'
      }

      raf = requestAnimationFrame(tick)
    }

    /** 下一次布局之后再查（DOM 刚变过时布局还没落定） */
    const kick = () => {
      if (running) return
      running = true
      raf = requestAnimationFrame(tick)
    }

    /*
     * 目标可能是"刚被插进来的"（打开模态框）或"刚被藏起来的"（关模态框 / 切页签）——
     * 都是 DOM 变化，不用定时器。合并到下一帧：一帧最多查一次。
     *
     * ★ 属性也要盯：锚点常常是**同一颗元素换了状态**（`data-tour` 由宿主按"缓存查没查回来"
     *   挂上 / 摘掉，`data-tour-variant` 跟着状态换，教程入口按页 `data-on` 淡入淡出），
     *   那不是 childList 变化，漏了它提示就永远等不到。
     *   只看这四个，别把整棵树的 class / style 都收进来。
     */
    const mo = new MutationObserver(kick)
    mo.observe(document.body, {
      childList: true,
      subtree: true,
      attributes: true,
      attributeFilter: ['data-tour', 'data-tour-variant', 'data-hidden', 'data-on', 'data-busy'],
    })
    window.addEventListener('resize', kick)
    window.addEventListener('scroll', kick, true)
    kick()

    return () => {
      cancelAnimationFrame(raf)
      mo.disconnect()
      window.removeEventListener('resize', kick)
      window.removeEventListener('scroll', kick, true)
    }
  }, [enabled, stepAnchor, prefer])

  /* 点中目标才推进一步（捕获阶段：目标的 onClick 照常跑） */
  useEffect(() => {
    if (!enabled || tour === null || progress === null || step === null) return
    const on = (e: MouseEvent) => {
      const t = e.target
      if (!(t instanceof Element)) return
      /* 锚点值是我们自己写的标识符（见 `tours.ts`），不带选择器元字符，不用转义 */
      if (t.closest(`[data-tour="${step.anchor}"]`) === null) return
      setTourProgress(tour.id, advance(progress, tour.steps.length))
    }
    document.addEventListener('click', on, true)
    return () => document.removeEventListener('click', on, true)
  }, [enabled, tour, progress, step])

  if (tour === null || step === null || progress === null || anchor === null) return null

  /* 「同一站按状态换一句」：没有这一档就用正文那句 */
  const variantKey = variant === undefined ? undefined : step.variants?.[variant]
  const textKey = variantKey ?? step.text

  return createPortal(
    <div className={s.layer} data-onboard-layer="true">
      <span ref={ringRef} className={s.ring} aria-hidden="true" />
      <div ref={tipRef} className={s.tip} role="status" data-side="right">
        <div className={s.row}>
          <span className={s.no}>
            {progress.step + 1}
            <i aria-hidden="true">/</i>
            {tour.steps.length}
          </span>
          <p className={s.text}>{tr(textKey)}</p>
        </div>
        <button
          type="button"
          className={s.skip}
          onClick={() => setTourProgress(tour.id, finish())}
          data-tip={tr('onboard.skipTip')}
        >
          {tr('onboard.skip')}
        </button>
      </div>
    </div>,
    document.body,
  )
}
