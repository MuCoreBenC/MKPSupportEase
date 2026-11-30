/*
 * 提示条摆在目标的哪一边 —— **纯几何**（视口坐标里算，不读 DOM）。
 *
 * 顺序：先试这一步**点名要的那一边**（`prefer`，注册表里给），放不下再按
 * 右 → 左 → 下 → 上 找一边能放下的；四边都不行就按下边算，由 `clampToView` 夹回视口。
 *
 * 为什么允许点名：两个目标的体量完全不同 —— 卡片右上角那颗「打开模型」下面就是空白，
 * 摆下方最自然；模态框页脚那颗「从云端获取」底下只剩一窄条，摆上方才不压住别的东西。
 * 单靠"优先右"一条规则会把它盖在旁边那颗按钮上。
 */

export interface Rect {
  left: number
  top: number
  width: number
  height: number
}

export interface Size {
  width: number
  height: number
}

export type TipSide = 'right' | 'left' | 'bottom' | 'top'

export interface Placement {
  left: number
  top: number
  side: TipSide
}

/**
 * 提示条与目标之间那道缝（箭头住在这里）。
 *
 * 12：控件外面还有一圈 4px 的裙边，箭头尖（伸出 ~7px）正好停在裙边外面 ——
 * 再近就会压在那条线上（作者 2026-11-30 要的是"裙边 + 箭头"，不是两个挤在一起）。
 */
export const TIP_GAP = 12
/** 提示条离视口边缘至少这么远 */
export const TIP_MARGIN = 8

/** 兜底的尝试顺序 */
const ORDER: readonly TipSide[] = ['right', 'left', 'bottom', 'top']

function at(anchor: Rect, tip: Size, side: TipSide): Placement {
  const midX = anchor.left + anchor.width / 2 - tip.width / 2
  const midY = anchor.top + anchor.height / 2 - tip.height / 2
  switch (side) {
    case 'right':
      return { left: anchor.left + anchor.width + TIP_GAP, top: midY, side }
    case 'left':
      return { left: anchor.left - TIP_GAP - tip.width, top: midY, side }
    case 'bottom':
      return { left: midX, top: anchor.top + anchor.height + TIP_GAP, side }
    case 'top':
      return { left: midX, top: anchor.top - TIP_GAP - tip.height, side }
  }
}

function fits(p: Placement, tip: Size, view: Size): boolean {
  return (
    p.left >= TIP_MARGIN &&
    p.top >= TIP_MARGIN &&
    p.left + tip.width <= view.width - TIP_MARGIN &&
    p.top + tip.height <= view.height - TIP_MARGIN
  )
}

/**
 * 算位置。`anchor` / `tip` / `view` 全是视口坐标与像素。
 *
 * 提示条自己还没量出来（`tip.width === 0`）时按"点名那一边放得下"试算，
 * 下一帧量到真宽会纠正 —— 帧内的抖动只有一次，观感上看不见。
 */
export function placeTip(
  anchor: Rect,
  tip: Size,
  view: Size,
  prefer?: TipSide,
): Placement {
  const tries = prefer === undefined ? ORDER : [prefer, ...ORDER.filter((s) => s !== prefer)]
  for (const side of tries) {
    const p = at(anchor, tip, side)
    if (fits(p, tip, view)) return p
  }
  return at(anchor, tip, 'bottom')
}

/** 夹回视口（上下那两档居中之后可能伸出去；左右同理） */
export function clampToView(p: Placement, tip: Size, view: Size): Placement {
  const maxLeft = Math.max(TIP_MARGIN, view.width - tip.width - TIP_MARGIN)
  const maxTop = Math.max(TIP_MARGIN, view.height - tip.height - TIP_MARGIN)
  return {
    left: Math.min(Math.max(p.left, TIP_MARGIN), maxLeft),
    top: Math.min(Math.max(p.top, TIP_MARGIN), maxTop),
    side: p.side,
  }
}
