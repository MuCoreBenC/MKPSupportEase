/*
 * 参数卡的版面工具 —— 「修改参数」页与「当时的参数」快照弹框共用同一套分列。
 *
 * 两处摆的是同一种卡片：宽档贪心分两列、窄档单列。分列规则只许一处，
 * 否则同一份参数在两个入口里会长得不一样。
 */

import { useCallback, useRef, useState } from 'react'

/** 卡片区多宽才分两列（实测阈值，见 `PageParams` 里那段注释） */
export const DUAL_MIN_WIDTH = Number.POSITIVE_INFINITY

/**
 * 量一个元素有多宽 —— 用**回调 ref**，不用 `useEffect + RefObject`。
 *
 * 回调 ref 由 React 在**元素每次挂载 / 卸载时**调用，晚出现也会被接上，
 * 不存在「跑太早、之后不再重试」这件事（参数页因为这个坑双列常年没开过）。
 */
export function useWidth(): [(el: HTMLElement | null) => void, number] {
  const [width, setWidth] = useState(0)
  const roRef = useRef<ResizeObserver | null>(null)

  const attach = useCallback((el: HTMLElement | null) => {
    /* 换元素（或卸载）时先断开上一个，免得留着观察一个已经不在的节点 */
    roRef.current?.disconnect()
    roRef.current = null
    if (el === null) return
    setWidth(el.getBoundingClientRect().width)
    const ro = new ResizeObserver((entries) => setWidth(entries[0].contentRect.width))
    ro.observe(el)
    roRef.current = ro
  }, [])

  return [attach, width]
}

/** 双列：贪心按高度平衡，卡片高度用字段数近似 */
export function splitDualColumns<T extends { fields: unknown[] }>(cards: T[]): [T[], T[]] {
  const left: T[] = []
  const right: T[] = []
  let lh = 0
  let rh = 0
  for (const item of cards) {
    const h = item.fields.length + 1
    if (lh <= rh) {
      left.push(item)
      lh += h
    } else {
      right.push(item)
      rh += h
    }
  }
  return [left, right]
}
