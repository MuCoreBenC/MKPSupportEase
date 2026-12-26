/*
 * 校准板面图案清单（可扩展）。
 *
 * 「Z 校准 / XY 校准」两步各有一组可切换的板面图案：默认「新型」沿用原板与单选，
 * 「一次性」是用户把轮廓做成 SVG 后生成的板（多选）。以后新增图案只需：
 *   1. 用 scripts/stl-calib-svg.mjs 生成 src/calib/*.generated.ts；
 *   2. 在 CalibPlate.tsx 的 PLATES 里登记；
 *   3. 在下面 PATTERNS 里加一条 + 四语言文案键。
 *
 * 这里只描述「板面长什么样、热区怎么换算成偏移」，与「打开模型」的版本清单
 * （calibVersions.ts，管 3mf 文件）是两件事，别混。
 */

import type { StringKey } from '../../i18n'
import type { Axis } from './calibAxes'
import { ringHitLabel, xyHitLabel, zHitLabel, Z_SPOT } from './calibAxes'
import { LADDER, RING_DELTA } from './plateLadder'
import { HOTSPOTS as Z_ONCE_SPOTS, VIEW_BOX as Z_ONCE_VIEW_BOX } from '../../calib/ease2-zoffset.generated'
import { HOTSPOTS as XY_ONCE_SPOTS, VIEW_BOX as XY_ONCE_VIEW_BOX } from '../../calib/ease1-precise.generated'
import { VIEW_BOX as Z_NEW_VIEW_BOX } from '../../calib/zoffset-calibration-v2.generated'
import { VIEW_BOX as XY_NEW_VIEW_BOX } from '../../calib/precise-calibration.generated'
import { VIEW_BOX as XY_RING_VIEW_BOX } from '../../calib/xy-ring.generated'
import type { PlateModel } from './CalibPlate'

export type CalibStep = 'z' | 'xy'
export type PickMode = 'single' | 'multi'

type Spot = { id: string; axis?: string; value?: number; label?: string; index?: number }

/** 把生成的 HOTSPOTS 建成 id → spot 的查询表 */
const spotMap = (spots: readonly Spot[]) => new Map(spots.map((s) => [s.id, s]))

const Z_ONCE = spotMap(Z_ONCE_SPOTS)
const XY_ONCE = spotMap(XY_ONCE_SPOTS)

export interface CalibPattern {
  /** 稳定 id，切图案时做 key / 样式锚点 */
  id: string
  step: CalibStep
  /** 选择器里的短名 */
  label: StringKey
  /** 单选（新型）还是多选（一次性） */
  pickMode: PickMode
  model: PlateModel
  mm: { w: number; h: number }
  /** 热区的可读名字（aria-label） */
  hitLabel: (id: string) => string
  /** 热区 id → 偏移增量（mm） */
  deltaOf: (id: string) => number | undefined
  /** 热区 id → 归属轴（归约时按轴分组） */
  axisOf: (id: string) => Axis
  /** 热区 id → 从左上往右下的序号（一次性 Z 板取"第一个/第二个"用） */
  orderOf?: (id: string) => number
  /** 2D 点选（圆环阵列）：点一格同时给出 X 与 Y 增量；有它时 pickXY 走 2D 路径 */
  delta2DOf?: (id: string) => { x: number; y: number } | undefined
}

const zHitLabelOf = (id: string) => zHitLabel(id)
const xyHitLabelOf = (id: string) => xyHitLabel(id)

export const PATTERNS: readonly CalibPattern[] = [
  {
    id: 'z-new',
    step: 'z',
    label: 'calib.pattern.standard',
    pickMode: 'single',
    model: 'zoffset',
    mm: { w: Z_NEW_VIEW_BOX[2], h: Z_NEW_VIEW_BOX[3] },
    hitLabel: zHitLabelOf,
    deltaOf: (id) => Z_SPOT.get(id)?.value,
    axisOf: () => 'z',
  },
  {
    id: 'z-once',
    step: 'z',
    label: 'calib.pattern.once',
    pickMode: 'multi',
    model: 'ease2-zoffset',
    mm: { w: Z_ONCE_VIEW_BOX[2], h: Z_ONCE_VIEW_BOX[3] },
    hitLabel: (id) => Z_ONCE.get(id)?.label ?? id,
    deltaOf: (id) => Z_ONCE.get(id)?.value,
    axisOf: () => 'z',
    orderOf: (id) => Z_ONCE.get(id)?.index ?? 0,
  },
  {
    id: 'xy-new',
    step: 'xy',
    label: 'calib.pattern.standard',
    pickMode: 'single',
    model: 'precise',
    mm: { w: XY_NEW_VIEW_BOX[2], h: XY_NEW_VIEW_BOX[3] },
    hitLabel: xyHitLabelOf,
    deltaOf: (id) => LADDER[id]?.delta,
    axisOf: (id) => LADDER[id]?.axis ?? 'x',
  },
  {
    id: 'xy-once',
    step: 'xy',
    label: 'calib.pattern.once',
    pickMode: 'multi',
    model: 'ease1-precise',
    mm: { w: XY_ONCE_VIEW_BOX[2], h: XY_ONCE_VIEW_BOX[3] },
    hitLabel: (id) => XY_ONCE.get(id)?.label ?? id,
    deltaOf: (id) => XY_ONCE.get(id)?.value,
    axisOf: (id) => (XY_ONCE.get(id)?.axis === 'y' ? 'y' : 'x'),
  },
  {
    /* 2026-12-26：第三项 —— 9×9 圆环阵列（wPlane.005），点一环同时得 X/Y 偏移 */
    id: 'xy-ring',
    step: 'xy',
    label: 'calib.pattern.ring',
    pickMode: 'single',
    model: 'xy-ring',
    mm: { w: XY_RING_VIEW_BOX[2], h: XY_RING_VIEW_BOX[3] },
    hitLabel: ringHitLabel,
    deltaOf: () => undefined,
    axisOf: () => 'x',
    delta2DOf: (id) => RING_DELTA[id],
  },
]

/** 某一步可选的全部图案（顺序即选择器顺序，第一项是默认） */
export const patternsFor = (step: CalibStep): readonly CalibPattern[] =>
  PATTERNS.filter((p) => p.step === step)

/** 某一步的默认图案 id */
export const defaultPatternId = (step: CalibStep): string => patternsFor(step)[0].id

/** 按 id 取图案；找不到退回默认 */
export const patternById = (id: string, step: CalibStep): CalibPattern =>
  PATTERNS.find((p) => p.id === id && p.step === step) ?? patternsFor(step)[0]
