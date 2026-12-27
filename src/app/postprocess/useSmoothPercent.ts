/*
 * 进度数字与进度条的平滑（2026-12-20 改版：真实进度优先，去虚高和外推）。
 *
 * 旧版按「最近速率」把条子/数字往前外推，封顶最多超前 9 个百分点；实测卡在 16% 时
 * 弹窗被推到 22%，与标题栏的真实 16% 不一致，用户明确要求去掉这种虚高。
 *
 * 现在：
 * - **数字**始终显示真实事件百分比（`target`，收尾时 100）—— 标题栏胶囊与弹窗同一个数；
 * - **条子**只朝真实目标平滑逼近，绝不越过目标；目标不变时条子自然停住；
 * - 不学跨运行节奏、不写 localStorage（旧缓存不再参与显示）。
 *
 * 仍用命令式 DOM 写入（rAF 里只改 textContent / style.width），避免高频 React 重渲。
 */

import { useCallback, useEffect, useRef } from 'react'
import type { RefObject } from 'react'

/** 逼近系数（每秒）：差距越大走得越快；不再外推，所以只用于平滑追赶真实值 */
const APPROACH = 2.4
/** 收尾（`done` 之后）指数冲线的系数 */
const SETTLE_APPROACH = 8
const EPS = 0.05

/** 调用方在「条子到 100」之后停留的时长（ms） */
export const SETTLE_MS = 150

export function useSmoothPercent(
  target: number,
  done: boolean,
  _step: string | null,
  _sizeBytes: number | null,
  onSettled?: () => void,
): { numRef: RefObject<HTMLSpanElement>; fillRef: RefObject<HTMLSpanElement> } {
  const numRef = useRef<HTMLSpanElement>(null)
  const fillRef = useRef<HTMLSpanElement>(null)
  const shownRef = useRef(Math.max(0, Math.min(100, target)))
  const targetRef = useRef(target)
  const doneRef = useRef(done)
  targetRef.current = target
  doneRef.current = done

  const onSettledRef = useRef(onSettled)
  onSettledRef.current = onSettled
  const settledNotifiedRef = useRef(false)
  useEffect(() => {
    if (!done) settledNotifiedRef.current = false
  }, [done])

  const paint = useCallback((barValue: number, numberValue: number) => {
    if (numRef.current !== null) numRef.current.textContent = `${Math.round(numberValue)}%`
    if (fillRef.current !== null) {
      fillRef.current.style.width = `${Math.min(100, Math.max(0, barValue))}%`
    }
  }, [])

  /* 每次 React 重渲（例如每秒 tick）后补写回 DOM，避免 JSX 初值覆盖 */
  useEffect(() => {
    paint(shownRef.current, doneRef.current ? shownRef.current : targetRef.current)
  })

  useEffect(() => {
    let raf = 0
    let last = performance.now()

    const tick = (now: number) => {
      const dt = Math.min(0.12, Math.max(0, (now - last) / 1000))
      last = now
      const cur = shownRef.current
      const want = doneRef.current ? 100 : Math.min(100, Math.max(0, targetRef.current))
      const k = doneRef.current ? SETTLE_APPROACH : APPROACH
      let next = cur + (want - cur) * Math.min(1, k * dt)
      if (Math.abs(want - next) < EPS) next = want
      if (next < 0) next = 0
      if (next > 100) next = 100

      shownRef.current = next
      paint(next, doneRef.current ? next : want)

      if (doneRef.current && !settledNotifiedRef.current && Math.round(next) >= 100) {
        settledNotifiedRef.current = true
        onSettledRef.current?.()
      }
      if (Math.abs(next - want) > EPS) raf = requestAnimationFrame(tick)
    }

    raf = requestAnimationFrame(tick)
    return () => cancelAnimationFrame(raf)
  }, [target, done, paint])

  return { numRef, fillRef }
}
