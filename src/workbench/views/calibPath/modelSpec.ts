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

export interface SlotLineH {
  y: number
  x1: number
  x2: number
}

export interface SlotLineV {
  x: number
  y1: number
  y2: number
}

export interface BoardSpec {
  /** 横槽（按 y 从小到大）：逐槽端点，EASE1 的右端呈扇形变化 */
  h: SlotLineH[]
  /** 竖槽（按 x 从小到大）：逐槽端点，EASE1 只有 9 根且上端呈扇形变化 */
  v: SlotLineV[]
}

export type BoardKey = 'ease1' | 'oldA' | 'oldB' | 'ring' | 'xrect' | 'zglue'

export const BOARD_KEYS: BoardKey[] = ['ease1', 'oldA', 'oldB', 'ring', 'xrect', 'zglue']

const range11 = (f: (i: number) => number): number[] =>
  Array.from({ length: LINE_N }, (_, i) => round2(f(i)))

/**
 * Precise EASE1（多合一第 4 盘 / 3MF `校准模型-Precise EASE1.stl`）：
 * - 横槽 11 根，中心 y=13.93+4i，左端 7.55，右端按当前 3MF 实测呈扇形（18.25→20.33→18.25）；
 * - 竖槽 9 根，中心 x=21.3+4i，下端 8.18，上端呈扇形（19.41→20.66→18.58）。
 */
const ease1H: SlotLineH[] = [
  18.25, 18.67, 19.06, 19.48, 19.9, 20.33, 19.9, 19.49, 19.08, 18.67, 18.25,
].map((x2, i) => ({ y: round2(13.93 + i * LINE_SPACING), x1: 7.55, x2 }))

const ease1V: SlotLineV[] = [19.41, 19.82, 20.24, 20.66, 20.24, 19.82, 19.41, 19.0, 18.58].map(
  (y2, i) => ({ x: round2(21.3 + i * LINE_SPACING), y1: 8.18, y2 }),
)

/** 旧板（规则网格）的规格：横竖各 11 根、端点固定。 */
const uniformSpec = (
  gridY: number[],
  gridX: number[],
  hx: [number, number],
  vy: [number, number],
): BoardSpec => ({
  h: gridY.map((y) => ({ y, x1: hx[0], x2: hx[1] })),
  v: gridX.map((x) => ({ x, y1: vy[0], y2: vy[1] })),
})

export const BOARD_SPECS: Record<Exclude<BoardKey, 'ring' | 'xrect' | 'zglue'>, BoardSpec> = {
  ease1: { h: ease1H, v: ease1V },
  /* 校准模型-Precise Calibration（旧版 XY 板；资产里 Precise_Calibration.3mf / 多合一盘 2） */
  oldA: uniformSpec(
    range11((i) => 13.93 + i * LINE_SPACING),
    range11((i) => 13.31 + i * LINE_SPACING),
    [3.31, 13.31],
    [3.93, 13.93],
  ),
  /* 校准模型-Precise Calibration.001（不在一体资产里，保留旧编辑器口径） */
  oldB: uniformSpec(
    range11((i) => 13.88 + i * LINE_SPACING),
    range11((i) => 13.26 + i * LINE_SPACING),
    [3.26, 13.26],
    [3.88, 13.88],
  ),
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
  const { W = 0, H = 0, zMax = 0 } = hint
  /* 多合一第 7 盘（独立 X 矩形涂胶盘）与第 5 盘同名 `wPlane.005`，必须先按外形定：
   * 143.5×27.062 × 0.996（模型网格口径）。否则会被 wplane 名称规则一并认成圆环板。 */
  if (Math.abs(W - 143.5) < 1.0 && Math.abs(H - 27.062) < 1.0) return 'xrect'

  const n = normName(plateName)
  /* Z 偏移涂胶盘（4 盘多合一的盘 1 / 盘 3 / 盘 4）：三盘统一认成 zglue，
   * 稳定键按盘序 #pN 走，与盘名解耦；这里只负责认形态，兼容改名前后两种盘名。 */
  if (
    n.includes('zoffset') ||
    n.includes('粗略校准') ||
    n.includes('粗略校正') ||
    (n.includes('v6 plate') && Math.abs(W - 115.8) < 1)
  ) {
    return 'zglue'
  }
  if (n.includes('wplane') || n.includes('wring')) return 'ring'
  if (n.includes('ease1') || n.includes('ease 1') || n.includes('precise ease')) return 'ease1'
  if (n.includes('calibration.001') || n.includes('calibration 001')) return 'oldB'
  if (n.includes('precise calibration')) return 'oldA'

  const a = normName(hint.assetKey ?? '')
  if (a.includes('wplane') || a.includes('wring')) return 'ring'
  if (a.includes('precise ease1') || a.includes('precise ease')) return 'ease1'
  if (a.includes('precise calibration ext')) return 'oldA'
  if (a.includes('precise calibration')) return 'oldB'

  /* wPlane.005 盘（55×55 底板 + 9×9 圆片，zMax≈0.8）与 wRing 盘（44×44 圆片，zMax≈0.4） */
  if (Math.abs(W - 55) < 0.5 && Math.abs(H - 55) < 0.5 && zMax > 0.5) return 'ring'
  if (Math.abs(W - 44) < 0.5 && Math.abs(H - 44) < 0.5 && zMax > 0.3 && zMax < 0.5) return 'ring'
  if (Math.abs(W - 58.545) < 0.3 && Math.abs(H - 59.18) < 0.3) return zMax > 0.55 ? 'ease1' : 'oldA'
  if (Math.abs(W - 53.545) < 0.3 && Math.abs(H - 54.18) < 0.3) return 'oldB'
  return null
}

export interface SlotSet {
  slotY: number[]
  slotX: number[]
  /** 逐槽参考线（与 slotY/slotX 同一份数据） */
  h: SlotLineH[]
  v: SlotLineV[]
}

/** 当前板可用的槽参考；认不出的板给空槽（用户可手动加线）。 */
export function slotsFor(key: BoardKey | null): SlotSet {
  if (!key || key === 'ring' || key === 'xrect' || key === 'zglue') {
    return { slotY: [], slotX: [], h: [], v: [] }
  }
  const s = BOARD_SPECS[key]
  return {
    slotY: s.h.map((l) => l.y),
    slotX: s.v.map((l) => l.x),
    h: s.h,
    v: s.v,
  }
}

/**
 * 按板规格生成默认线：各槽中心叠加居中阶梯 `(i − 中心) × 0.2`（Precise 中间那条零偏移）。
 * EASE1 为 11 横 + 9 竖（扇形端点）；旧板仍是 11 + 11；认不出则空。
 */
export function defaultLinesFor(key: BoardKey | null): Stroke[] {
  if (!key || key === 'ring' || key === 'xrect' || key === 'zglue') return []
  const s = BOARD_SPECS[key]
  const out: Stroke[] = []
  const hMid = (s.h.length - 1) / 2
  for (let i = 0; i < s.h.length; i++) {
    const seg = s.h[i]
    const y = round2(seg.y + (i - hMid) * CALI_STEP)
    out.push({ x1: seg.x1, y1: y, x2: seg.x2, y2: y })
  }
  const vMid = (s.v.length - 1) / 2
  for (let i = 0; i < s.v.length; i++) {
    const seg = s.v[i]
    const x = round2(seg.x + (i - vMid) * CALI_STEP)
    out.push({ x1: x, y1: seg.y1, x2: x, y2: seg.y2 })
  }
  return out
}

/** 圆环阵列默认参数（wPlane.005：9×9、间距 5、中心在板中心）。 */
export interface RingGridSpec {
  centerX: number
  centerY: number
  columns: number
  rows: number
  spacing: number
  radius: number
  /** 内部填充间距（mm）：0 = 只画外圈；>0 = 外圈闭合后向内螺线填到圆心 */
  fillGap: number
  offsetStepX: number
  offsetStepY: number
  segments: number
  order: 'shortest' | 'row' | 'col'
  start: 'center' | 'first'
}

export const DEFAULT_RING_GRID: Omit<RingGridSpec, 'centerX' | 'centerY'> = {
  columns: 9,
  rows: 9,
  spacing: 5,
  radius: 1.5,
  fillGap: 0.4,
  offsetStepX: 0.2,
  offsetStepY: 0.2,
  segments: 24,
  order: 'shortest',
  start: 'center',
}

/** 认得出的圆环板给一份默认圆环阵列；线条板 / 认不出的板返回 null。 */
export function defaultRingGridFor(
  key: BoardKey | null,
  size: { W: number; H: number },
): RingGridSpec | null {
  if (key !== 'ring') return null
  return {
    ...DEFAULT_RING_GRID,
    centerX: round2(size.W / 2),
    centerY: round2(size.H / 2),
  }
}

/**
 * 第 7 盘（xrect）矩形涂胶参数：坐标 = 3MF 网格归零后的模型局部 mm。
 *
 * 按四份参照 STL（`校准模型-带涂胶*.stl`）反推：四档共用 9 槽位布局
 * （中间 + 左 4 + 右 4）。`centerX=71.75` 是**中位锚点 / 中间矩形左缘**（对齐
 * 中间垫块中心，参照 STL 的矩形左缘落在中位上）；`centerY=13.5306` 是矩形中心 Y
 * （矩形自身中心在 `centerX + rectW/2 = 77.0895`）。`rectW/rectH` 就是给定路径
 * 外框宽高（10.679×21.674，不做线宽补偿）。左右按 `pitch + offsetStep` 的矩形
 * 中心距展开：`pitch = 15` 是模型垫块中心距，`offsetStep` 是每列相对垫块的偏移步距
 * （= 精度）。精度档与后处理一致：0.2 / 0.5 九格全画；1.0 / 2.0 最右 1 格
 * `reserveRight` 预留占位、实际涂 8 格。
 */
export interface RectGlueSpec {
  rectW: number
  rectH: number
  /** 总槽位数（含最右预留格）：四档统一 9 格 */
  count: number
  /** 中位锚点 X / 中间矩形左缘（对齐中间垫块中心） */
  centerX: number
  /** 矩形中心 Y */
  centerY: number
  /** 基准间距：模型垫块中心距（mm） */
  pitch: number
  /** 每列偏移步距（mm）：相邻矩形中心距 = pitch + offsetStep */
  offsetStep: number
  /** 最右槽位先预留（占位不涂胶；1.0 / 2.0 档为 true） */
  reserveRight: boolean
  loopInset: number
  fillInset: number
  fillStep: number
}

export interface RectPrecisionPreset {
  /** 校准精度 / 每列偏移步距（mm） */
  step: number
  /** 总槽位数 */
  slots: number
  /** 最右一格是否预留 */
  reserveRight: boolean
}

/** 精度档（与 Rust `X_CALIBRATION_LAYOUTS` / 后处理问句完全一致；按四份参照 STL） */
export const RECT_PRECISION_PRESETS = [
  { step: 0.2, slots: 9, reserveRight: false },
  { step: 0.5, slots: 9, reserveRight: false },
  { step: 1, slots: 9, reserveRight: true },
  { step: 2, slots: 9, reserveRight: true },
] as const satisfies readonly RectPrecisionPreset[]

export const RECT_OFFSET_STEPS = RECT_PRECISION_PRESETS.map((p) => p.step)

export const DEFAULT_RECT_GLUE: RectGlueSpec = {
  rectW: 10.679,
  rectH: 21.674,
  count: 9,
  centerX: 71.75,
  centerY: 13.5306,
  pitch: 15,
  offsetStep: 0.2,
  reserveRight: false,
  loopInset: 0.457,
  fillInset: 0.846,
  fillStep: 0.656,
}

/** 精度步距 → 槽位/预留档；不在四档内返回 null */
export function rectPrecisionPreset(step: number): RectPrecisionPreset | null {
  return RECT_PRECISION_PRESETS.find((p) => Math.abs(p.step - step) < 1e-9) ?? null
}

/** 认得出的矩形涂胶板给默认参数；其它板返回 null。 */
export function defaultRectGlueFor(key: BoardKey | null): RectGlueSpec | null {
  return key === 'xrect' ? { ...DEFAULT_RECT_GLUE } : null
}
