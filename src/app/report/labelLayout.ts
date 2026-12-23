/*
 * 图示标签排版：在交给 SVG 前按保守估宽算包围盒，避开其它标签/障碍与边框。
 *
 * 纯函数：输入各标签的首选锚点与可用范围，输出最终 `x / y / anchor` 与包围盒。
 * 顶视 / 正视 / 左侧视与放大层共用这一处，避免各视图各写一段定位导致文字叠压。
 */
import { estimateTextWidth, fitLabelX } from './orthoView'

export type LabelAnchor = 'start' | 'middle' | 'end'

export interface LabelBox {
  x0: number
  x1: number
  y0: number
  y1: number
}

export interface LabelBounds {
  x0: number
  x1: number
  y0: number
  y1: number
}

export interface LabelRequest {
  id: string
  text: string
  fontSize: number
  anchor: LabelAnchor
  /** 首选文字锚点（baseline 位置，与 SVG text 的 x / y 同义） */
  x: number
  y: number
  bounds: LabelBounds
  /** 数值越大越先摆（先到先得不被后摆的挤走） */
  priority?: number
  /** 需要额外避开的矩形（如关键图框/红块）；不传则只避让已摆放的标签 */
  obstacles?: readonly LabelBox[]
}

export interface LabelPlacement {
  id: string
  x: number
  y: number
  anchor: LabelAnchor
  box: LabelBox
  /** 与其它标签/障碍仍有重叠时记下（单测/走查用；正常应为空） */
  overlaps: boolean
}

/** 文字包围盒：`y` 是 SVG 文本基线。 */
export function labelBoxOf(
  text: string,
  fontSize: number,
  x: number,
  y: number,
  anchor: LabelAnchor,
): LabelBox {
  const w = estimateTextWidth(text, fontSize)
  const x0 = anchor === 'start' ? x : anchor === 'middle' ? x - w / 2 : x - w
  return {
    x0,
    x1: x0 + w,
    y0: y - fontSize * 0.95,
    y1: y + fontSize * 0.3,
  }
}

function intersects(a: LabelBox, b: LabelBox, gap = 0.1): boolean {
  return (
    a.x0 < b.x1 + gap &&
    a.x1 > b.x0 - gap &&
    a.y0 < b.y1 + gap &&
    a.y1 > b.y0 - gap
  )
}

function overlapArea(a: LabelBox, b: LabelBox): number {
  const w = Math.min(a.x1, b.x1) - Math.max(a.x0, b.x0)
  const h = Math.min(a.y1, b.y1) - Math.max(a.y0, b.y0)
  return w > 0 && h > 0 ? w * h : 0
}

const OFFSETS: ReadonlyArray<readonly [number, number]> = [
  [0, 0],
  [0, -1.5],
  [0, 1.5],
  [-1, 0],
  [1, 0],
  [0, -3],
  [0, 3],
  [-1, -1.5],
  [1, -1.5],
  [-1, 1.5],
  [1, 1.5],
  [0, -4.5],
  [0, 4.5],
  [-2, 0],
  [2, 0],
]

/** 对一组标签做贪心避让排版；同一 `id` 只输出了首个请求的结果。 */
export function layoutLabels(requests: readonly LabelRequest[]): Record<string, LabelPlacement> {
  const ordered = [...requests]
    .map((r, i) => ({ r, i }))
    .sort((a, b) => (b.r.priority ?? 0) - (a.r.priority ?? 0) || a.i - b.i)
  const placed: LabelBox[] = []
  const out: Record<string, LabelPlacement> = {}
  for (const { r } of ordered) {
    if (out[r.id] !== undefined) continue
    const w = estimateTextWidth(r.text, r.fontSize)
    const bounds = r.bounds
    const padX = Math.max(2, r.fontSize * 0.35)
    const padY = Math.max(2, r.fontSize * 0.35)
    const obstacles = r.obstacles ?? []
    let best: LabelPlacement | null = null
    let bestScore = Number.POSITIVE_INFINITY
    for (const [ox, oy] of OFFSETS) {
      const rawX = r.x + ox * (w + r.fontSize * 0.5)
      const rawY = r.y + oy * r.fontSize
      const x = fitLabelX(
        rawX,
        r.text,
        r.fontSize,
        r.anchor,
        bounds.x0 + padX,
        bounds.x1 - padX,
      )
      const y = Math.min(
        Math.max(rawY, bounds.y0 + r.fontSize),
        Math.max(bounds.y0 + r.fontSize, bounds.y1 - padY),
      )
      const box = labelBoxOf(r.text, r.fontSize, x, y, r.anchor)
      const gap = Math.max(0.1, r.fontSize * 0.5)
      let overlap = 0
      let overlaps = false
      for (const other of placed) {
        if (intersects(box, other, gap)) {
          overlaps = true
          overlap += overlapArea(box, other)
        }
      }
      for (const other of obstacles) {
        if (intersects(box, other, gap)) {
          overlaps = true
          overlap += overlapArea(box, other) + 0.5
        }
      }
      const score = overlap * 1000 + Math.abs(ox) * 0.35 + Math.abs(oy) * 0.25
      if (score < bestScore) {
        bestScore = score
        best = { id: r.id, x, y, anchor: r.anchor, box, overlaps }
      }
    }
    if (best !== null) {
      out[r.id] = best
      placed.push(best.box)
    }
  }
  return out
}
