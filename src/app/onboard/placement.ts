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
/** 引导高亮环相对目标外扩多少（裙边），描边圆角也按同一圈外扩 */
export const RING_PAD = 4

/**
 * 解析 `border-radius` 的计算值：`8px` → 8，`999px` → 999，`50%` → Infinity（全圆）。
 * 空值 / 0 / 非法 → 0。
 */
export function parseRadius(raw: string): number {
  const trimmed = raw.trim()
  if (trimmed === '') return 0
  if (trimmed.endsWith('%')) return Number.POSITIVE_INFINITY
  const n = Number.parseFloat(trimmed)
  return Number.isFinite(n) && n > 0 ? n : 0
}

/**
 * 引导高亮环自己的圆角：**跟随目标控件自身的形状**，外扩 `RING_PAD` 后半径同步加大；
 * 胶囊（999px / 50%）或圆角 ≥ 半高按全圆算（半高 + 外扩）。
 *
 * 不能按高度统一取半高/封顶：下拉框是 `r-sm`（8px）的圆角矩形，胶囊按钮才是全圆；
 * 包按钮的 `<span data-tour>` 自身没有圆角，传进来的必须是内层真实控件的圆角。
 */
export function ringRadius(targetRadius: number, height: number): number {
  const half = height / 2
  const inner =
    !Number.isFinite(targetRadius) || targetRadius >= half
      ? half
      : Math.max(0, targetRadius)
  return Math.round(inner + RING_PAD)
}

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
