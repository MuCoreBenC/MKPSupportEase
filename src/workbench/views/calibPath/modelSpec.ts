/**
 * XY 校准板的刻度基准（STL 原始 mm，与资产里 3MF 网格归零后的坐标一致）。
 *
 * `gridY` / `gridX` 是刻度槽中线（“0 对齐”的格子）；线 i 再叠加 `(i-5)*0.2` 的阶梯
 * （Precise：−1.0 ~ +1.0，中间第 6 条零偏移）。数据与旧独立编辑器一致。
 */
import type { Stroke } from './strokes'

export const LINE_N = 11
export const LINE_SPACING = 4.0
export const CALI_STEP = 0.2

export const round1 = (v: number): number => Math.round(v * 100) / 100
export const round2 = (v: number): number => Math.round(v * 100) / 100

export interface BoardSpec {
  gridY: number[]
  gridX: number[]
  hx: [number, number]
  vy: [number, number]
}

export type BoardKey = 'ease1' | 'oldA' | 'oldB'

export const BOARD_KEYS: BoardKey[] = ['ease1', 'oldA', 'oldB']

const range11 = (f: (i: number) => number): number[] =>
  Array.from({ length: LINE_N }, (_, i) => round2(f(i)))

/**
 * Precise EASE1：横齿 11 根（13.93..53.93），竖齿只有 9 根（21.3..53.3）。
 * gridX 取「以中间齿 37.3 为中心、两侧每格 4」的 11 格基准（17.3..57.3）：
 * 索引 1..9 落在 9 根竖齿上，索引 0/10（17.3/57.3）处没有齿，属正常。
 */
export const BOARD_SPECS: Record<BoardKey, BoardSpec> = {
  ease1: {
    gridY: range11((i) => 13.93 + i * LINE_SPACING),
    gridX: range11((i) => 37.3 + (i - 5) * LINE_SPACING),
    hx: [7.55, 18.25],
    vy: [8.2, 19.4],
  },
  /* 校准模型-Precise Calibration（旧版 XY 板；资产里 Precise_Calibration.3mf / 多合一盘 2） */
  oldA: {
    gridY: range11((i) => 13.93 + i * LINE_SPACING),
    gridX: range11((i) => 13.31 + i * LINE_SPACING),
    hx: [3.31, 13.31],
    vy: [3.93, 13.93],
  },
  /* 校准模型-Precise Calibration.001（不在一体资产里，保留旧编辑器口径） */
  oldB: {
    gridY: range11((i) => 13.88 + i * LINE_SPACING),
    gridX: range11((i) => 13.26 + i * LINE_SPACING),
    hx: [3.26, 13.26],
    vy: [3.88, 13.88],
  },
}

export interface BoardIdentifyHint {
  /** 归零后的网格尺寸与最高点（盘名认不出时按外形兜底） */
  W?: number
  H?: number
  zMax?: number
  /** 资产 id / path（如 `precise-calibration-ext` / `models/Precise_Calibration_ext.3mf`） */
  assetKey?: string | null
}

const normName = (s: string): string => s.replace(/[\s_-]+/g, ' ').toLowerCase().trim()

/**
 * 认板：先按盘名（多合一 3MF 的盘名带 `Precise EASE1` / `Precise Calibration`），
 * 再按资产名（单盘 3MF 的盘名可能只是 `XY.stl`），最后按外形尺寸兜底。
 * 认不出返回 null（例如 Z 偏移板、支撑测试模型）。
 */
export function matchBoardKey(plateName: string, hint: BoardIdentifyHint = {}): BoardKey | null {
  const n = normName(plateName)
  if (n.includes('ease1') || n.includes('ease 1')) return 'ease1'
  if (n.includes('calibration.001') || n.includes('calibration 001')) return 'oldB'
  if (n.includes('precise calibration')) return 'oldA'

  const a = normName(hint.assetKey ?? '')
  if (a.includes('precise ease1')) return 'ease1'
  if (a.includes('precise calibration ext')) return 'oldA'
  if (a.includes('precise calibration')) return 'oldB'

  const { W = 0, H = 0, zMax = 0 } = hint
  if (Math.abs(W - 58.545) < 0.3 && Math.abs(H - 59.18) < 0.3) return zMax > 0.55 ? 'ease1' : 'oldA'
  if (Math.abs(W - 53.545) < 0.3 && Math.abs(H - 54.18) < 0.3) return 'oldB'
  return null
}

export interface SlotSet {
  slotY: number[]
  slotX: number[]
  hx: [number, number]
  vy: [number, number]
}

/** 当前板可用的槽参考；认不出的板给空槽（用户可手动加线）。 */
export function slotsFor(key: BoardKey | null): SlotSet {
  if (!key) return { slotY: [], slotX: [], hx: [0, 0], vy: [0, 0] }
  const s = BOARD_SPECS[key]
  return { slotY: s.gridY, slotX: s.gridX, hx: s.hx, vy: s.vy }
}

/** 按板规格生成默认 11 横 + 11 竖（阶梯 (i−5)×0.2）；认不出则空。 */
export function defaultLinesFor(key: BoardKey | null): Stroke[] {
  if (!key) return []
  const s = BOARD_SPECS[key]
  const out: Stroke[] = []
  for (let i = 0; i < LINE_N; i++) {
    const y = round2(s.gridY[i] + (i - 5) * CALI_STEP)
    out.push({ x1: s.hx[0], y1: y, x2: s.hx[1], y2: y })
  }
  for (let i = 0; i < LINE_N; i++) {
    const x = round2(s.gridX[i] + (i - 5) * CALI_STEP)
    out.push({ x1: x, y1: s.vy[0], x2: x, y2: s.vy[1] })
  }
  return out
}
