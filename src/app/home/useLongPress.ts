/*
 * 指针对目标元素的长按（首页文件名 → 打开「修改参数」）。
 *
 * 数值与后处理结果四格的 hero 长按同一套（见 `PostProcessModal.tsx` 的 `LONG_PRESS_*`）：
 *   · 按住满 `LONG_PRESS_MS` 才开始填进度；
 *   · 底边进度线再填 `LONG_PRESS_FILL_MS` 才触发 `onComplete`；
 *   · 填满后定格 `LONG_PRESS_CONFIRM_MS` 再回调（让满格看得见），回调前把进度线归零；
 *   · 按住期间位移超过 `LONG_PRESS_SLOP`、提前松手、pointercancel / leave / 丢焦点都取消，
 *     进度线按 `LONG_PRESS_RELEASE_MS` 自己缩回 0（与后处理长按同一档时长）。
 *
 * 进度只直写目标元素上的 CSS 变量 `--lp`（0→1），由元素的 CSS 画底边进度线；
 * 全部状态住在 ref 里，手势过程不触发 React 重渲染。松手在窗口外也收得到
 * （window 上挂 pointerup / pointercancel / blur 兜底），不会把进度线留在半截。
 */

import { useEffect, useRef } from 'react'
import type { PointerEvent as ReactPointerEvent } from 'react'

/** 按住满这么久才算进入长按（此后进度线才开始填） */
export const LONG_PRESS_MS = 420
/** 进度线从 0 填到 1 的时长 */
export const LONG_PRESS_FILL_MS = 580
/** 填满后定格多久再回调（让满格看得见） */
export const LONG_PRESS_CONFIRM_MS = 140
/** 取消后进度线缩回 0 的时长 */
export const LONG_PRESS_RELEASE_MS = 220
/** 按住期间位移超过这个距离（px）算拖开，取消本次长按 */
export const LONG_PRESS_SLOP = 10

export interface LongPressOptions {
  /** 是否接手势；false 时按下直接忽略（例如还没取到预设 / 当前位置没有可改的那一份） */
  enabled: boolean
  /** 进度线填满（并定格）之后回调 */
  onComplete: () => void
}

export interface LongPressHandlers<T extends HTMLElement> {
  onPointerDown: (e: ReactPointerEvent<T>) => void
  onPointerMove: (e: ReactPointerEvent<T>) => void
  onPointerUp: (e: ReactPointerEvent<T>) => void
  onPointerCancel: (e: ReactPointerEvent<T>) => void
  onPointerLeave: (e: ReactPointerEvent<T>) => void
}

interface LongPressState<T extends HTMLElement> {
  pointerId: number
  el: T | null
  phase: 'idle' | 'hold' | 'done' | 'release'
  startAt: number
  downX: number
  downY: number
  raf: number
  confirm: number
  /** 进度线当前值（0→1），缩回动画从它起算 */
  lp: number
  fromLp: number
  releaseStart: number
}

function writeLp<T extends HTMLElement>(st: LongPressState<T>, v: number): void {
  st.lp = v
  st.el?.style.setProperty('--lp', v.toFixed(4))
}

function stopRaf<T extends HTMLElement>(st: LongPressState<T>): void {
  if (st.raf !== 0) {
    cancelAnimationFrame(st.raf)
    st.raf = 0
  }
}

function clearConfirm<T extends HTMLElement>(st: LongPressState<T>): void {
  if (st.confirm !== 0) {
    window.clearTimeout(st.confirm)
    st.confirm = 0
  }
}

/** 立即归零（卸载 / 完成后）：不留任何计时或中间值 */
function hardReset<T extends HTMLElement>(st: LongPressState<T>): void {
  stopRaf(st)
  clearConfirm(st)
  writeLp(st, 0)
  st.phase = 'idle'
  st.pointerId = -1
}

/** 取消后自己缩回去：从当前进度按 `LONG_PRESS_RELEASE_MS` 线性退到 0 */
function releaseTick<T extends HTMLElement>(st: LongPressState<T>, ts: number): void {
  if (st.phase !== 'release') return
  const t = Math.min(1, (ts - st.releaseStart) / LONG_PRESS_RELEASE_MS)
  writeLp(st, st.fromLp * (1 - t))
  if (t >= 1) {
    st.phase = 'idle'
    st.raf = 0
    return
  }
  st.raf = requestAnimationFrame((next) => releaseTick(st, next))
}

/** 没到触发点就收手：停掉填充与定格计时，进度线自己缩回 0 */
function shrinkBack<T extends HTMLElement>(st: LongPressState<T>): void {
  stopRaf(st)
  clearConfirm(st)
  st.pointerId = -1
  if (st.lp <= 0.0001) {
    writeLp(st, 0)
    st.phase = 'idle'
    return
  }
  st.phase = 'release'
  st.fromLp = st.lp
  st.releaseStart = performance.now()
  st.raf = requestAnimationFrame((ts) => releaseTick(st, ts))
}

function fillTick<T extends HTMLElement>(
  st: LongPressState<T>,
  optsRef: { current: LongPressOptions },
  ts: number,
): void {
  if (st.phase !== 'hold') return
  const elapsed = ts - st.startAt
  /* 按住越久 `--lp` 越大（整个按住过程一条 ramp，供文字颜色渐深），填满即触发 */
  const total = LONG_PRESS_MS + LONG_PRESS_FILL_MS
  const v = elapsed <= 0 ? 0 : Math.min(1, elapsed / total)
  writeLp(st, v)
  if (v >= 1) {
    st.phase = 'done'
    st.raf = 0
    st.confirm = window.setTimeout(() => {
      st.confirm = 0
      st.phase = 'idle'
      st.pointerId = -1
      /* 先归零再回调：长按完成后换页 / 弹框，进度线不能留在原地 */
      writeLp(st, 0)
      optsRef.current.onComplete()
    }, LONG_PRESS_CONFIRM_MS)
    return
  }
  st.raf = requestAnimationFrame((next) => fillTick(st, optsRef, next))
}

export function useLongPress<T extends HTMLElement>(
  options: LongPressOptions,
): LongPressHandlers<T> {
  const optsRef = useRef(options)
  optsRef.current = options
  const stRef = useRef<LongPressState<T>>({
    pointerId: -1,
    el: null,
    phase: 'idle',
    startAt: 0,
    downX: 0,
    downY: 0,
    raf: 0,
    confirm: 0,
    lp: 0,
    fromLp: 0,
    releaseStart: 0,
  })

  /* 卸载时把计时与进度线收干净 */
  useEffect(
    () => () => {
      hardReset(stRef.current)
    },
    [],
  )

  /* 窗口级兜底：松手落在窗口外 / 切走焦点时，把按住中的手势取消并缩回 */
  useEffect(() => {
    const release = (e: PointerEvent) => {
      const st = stRef.current
      if (st.phase !== 'hold') return
      if (st.pointerId !== -1 && e.pointerId !== st.pointerId) return
      shrinkBack(st)
    }
    const blur = () => {
      const st = stRef.current
      if (st.phase === 'hold') shrinkBack(st)
    }
    window.addEventListener('pointerup', release)
    window.addEventListener('pointercancel', release)
    window.addEventListener('blur', blur)
    return () => {
      window.removeEventListener('pointerup', release)
      window.removeEventListener('pointercancel', release)
      window.removeEventListener('blur', blur)
    }
  }, [])

  /* 处理器只碰 ref，函数身份做稳（挂在 useMemo 依赖里不会每帧重算外层卡片） */
  const handlersRef = useRef<LongPressHandlers<T> | null>(null)
  if (handlersRef.current === null) {
    handlersRef.current = {
      onPointerDown: (e) => {
        if (!optsRef.current.enabled) return
        /* 只认主键 / 首个触点；已经有一根手指 / 一次按下在计时就不抢 */
        if (e.pointerType === 'mouse' && e.button !== 0) return
        const st = stRef.current
        /* 还缩回半路时按下：直接收掉缩回动画，开始新一次 */
        if (st.phase === 'release') {
          stopRaf(st)
          st.phase = 'idle'
        }
        if (st.phase !== 'idle') return
        st.pointerId = e.pointerId
        st.el = e.currentTarget
        st.phase = 'hold'
        st.startAt = performance.now()
        st.downX = e.clientX
        st.downY = e.clientY
        writeLp(st, 0)
        st.raf = requestAnimationFrame((ts) => fillTick(st, optsRef, ts))
      },
      onPointerMove: (e) => {
        const st = stRef.current
        if (st.phase !== 'hold' || e.pointerId !== st.pointerId) return
        if (Math.hypot(e.clientX - st.downX, e.clientY - st.downY) > LONG_PRESS_SLOP) {
          shrinkBack(st)
        }
      },
      onPointerUp: (e) => {
        const st = stRef.current
        if (st.pointerId !== e.pointerId) return
        /* 已经填满（正在定格）就让它照常回调；还没到触发点松手 = 取消并缩回 */
        if (st.phase === 'hold') shrinkBack(st)
      },
      onPointerCancel: (e) => {
        const st = stRef.current
        if (st.pointerId !== e.pointerId) return
        if (st.phase === 'hold') shrinkBack(st)
      },
      onPointerLeave: () => {
        const st = stRef.current
        if (st.phase !== 'hold') return
        shrinkBack(st)
      },
    }
  }
  return handlersRef.current
}
