/*
 * 后处理胶囊的**起点记录**。
 *
 * 这里不再放动画控制器 —— 那一份已经搬进 `components/modal/morph.ts`，通用、可单测。
 * 本文件只做一件事：点胶囊那一刻把它的视口矩形记下来。等 `reopen` 引起重渲染，
 * 胶囊自己就卸载了，那时候再量就晚了。
 *
 * 自动弹出（钩子刚跑完就弹框）没有胶囊可点，用标题栏里那枚常驻测量锚当终点。
 */

export interface ChipRect {
  x: number
  y: number
  w: number
  h: number
}

let chipRect: ChipRect | null = null

/** 点胶囊那一刻记下它的视口矩形（之后胶囊会被卸载） */
export function rememberChip(el: HTMLElement | null): void {
  if (el === null) return
  const r = el.getBoundingClientRect()
  chipRect = { x: r.left, y: r.top, w: r.width, h: r.height }
}

/** 自动弹出那一趟没有胶囊可量：退回标题栏里的常驻锚点 */
function anchorRect(): ChipRect | null {
  const el = document.querySelector<HTMLElement>('[data-testid="postprocess-anchor"]')
  if (el === null) return null
  const r = el.getBoundingClientRect()
  return { x: r.left, y: r.top, w: r.width, h: r.height }
}

/** 这一趟 morph 的胶囊终点（视口坐标）；没有锚点就返回 null，调用方直落 */
export function getChipRect(): ChipRect | null {
  return chipRect ?? anchorRect()
}

/** 有没有终点可量 */
export function hasChipRect(): boolean {
  return getChipRect() !== null
}

/** 收起动画结束后清掉旧胶囊位置，免得下一趟拿错 */
export function forgetChip(): void {
  chipRect = null
}
