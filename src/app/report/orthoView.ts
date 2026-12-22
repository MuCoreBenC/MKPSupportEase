/*
 * 正视图（X-Z）/ 左侧视图（Y-Z）共用的纯判据：模型剪影、碰撞红块、塔块、工具头分层矩形。
 *
 * 事实字段来自 `CompactTowerCollisionFacts`（`frontProfile` / `sideProfile` / `offenders` / `headLayers` …）。
 * 旧归档缺 `frontProfile` / `sideProfile` 时退回按 `modelPolygons` + `modelMaxZ` 画等高灰块。
 */
import type { CompactTowerCollisionFacts } from '../../api'
import { headLayersOf, sweepRectOf } from './compactTower'

export type Pair = [number, number]

/** 水平轴：`x` = 正视（X 方向）；`y` = 左侧视（热床 Y 方向）。 */
export type OrthoAxis = 'x' | 'y'

export interface AxisRect {
  h0: number
  h1: number
  z0: number
  z1: number
}

export interface ProfilePoint {
  h: number
  z: number
}

function finite(v: unknown): v is number {
  return typeof v === 'number' && Number.isFinite(v)
}

/** 打印区（缺字段退回 0..256 方形，仅用于画图）。 */
export function printableBoxOf(facts: CompactTowerCollisionFacts): {
  xMin: number
  xMax: number
  yMin: number
  yMax: number
} {
  const pr = facts.printable
  const xMin = finite(pr?.xMin) ? pr.xMin : 0
  const xMax = finite(pr?.xMax) ? pr.xMax : xMin + 256
  const yMin = finite(pr?.yMin) ? pr.yMin : 0
  const yMax = finite(pr?.yMax) ? pr.yMax : yMin + 256
  return { xMin, xMax, yMin, yMax }
}

/** 校验事实里的剪影折线（旧归档 / 非法数据 ⇒ 空数组）。 */
export function profileOf(raw: unknown): ProfilePoint[] {
  if (!Array.isArray(raw)) return []
  const pts: ProfilePoint[] = []
  for (const item of raw) {
    if (!Array.isArray(item) || item.length < 2) continue
    const [h, z] = item
    if (!finite(h) || !finite(z)) continue
    pts.push({ h, z: Math.max(0, z) })
  }
  pts.sort((a, b) => a.h - b.h)
  return pts.length >= 2 ? pts : []
}

/** 模型高度剪影（优先事实折线；缺/空返回 `null`，由调用方退回等高块）。 */
export function modelProfileOf(facts: CompactTowerCollisionFacts, axis: OrthoAxis): ProfilePoint[] | null {
  const pts = profileOf(axis === 'x' ? facts.frontProfile : facts.sideProfile)
  return pts.length >= 2 ? pts : null
}

function boundsOfPoly(poly: readonly Pair[]): { h0: number; h1: number } | null {
  let lo = Infinity
  let hi = -Infinity
  for (const p of poly) {
    if (!Array.isArray(p) || !finite(p[0]) || !finite(p[1])) continue
    if (p[0] < lo) lo = p[0]
    if (p[0] > hi) hi = p[0]
  }
  if (!(hi > lo)) return null
  return { h0: lo, h1: hi }
}

/** 旧归档回退：每个模型多边形在轴线上的投影范围 × [0, modelMaxZ] 的等高灰块。 */
export function fallbackModelBlocks(facts: CompactTowerCollisionFacts, axis: OrthoAxis): AxisRect[] {
  const top = finite(facts.modelMaxZ) ? Math.max(0, facts.modelMaxZ) : 0
  if (!(top > 0) || !Array.isArray(facts.modelPolygons)) return []
  const k = axis === 'x' ? 0 : 1
  const out: AxisRect[] = []
  for (const poly of facts.modelPolygons) {
    const b = boundsOfPoly(poly.map((p) => [p[k], 0] as Pair))
    if (b === null) continue
    out.push({ h0: b.h0, h1: b.h1, z0: 0, z1: top })
  }
  return out
}

/** 碰撞红块：越界区的水平投影 × [塔顶+允许上升, 塔顶+实际上升]。 */
export function offenderBlocks(facts: CompactTowerCollisionFacts, axis: OrthoAxis): AxisRect[] {
  const k = axis === 'x' ? 0 : 1
  const out: AxisRect[] = []
  if (!Array.isArray(facts.offenders)) return out
  for (const off of facts.offenders) {
    if (!off || !Array.isArray(off.outline)) continue
    const b = boundsOfPoly(off.outline.map((p) => [p[k], 0] as Pair))
    if (b === null) continue
    const base = finite(off.towerZ) && off.towerZ > 0 ? off.towerZ : 0
    const allowed = finite(off.allowedRise) ? off.allowedRise : 0
    const maxRise = finite(off.maxRise)
      ? off.maxRise
      : finite(off.allowedRise) && finite(off.excess)
        ? off.allowedRise + off.excess
        : allowed
    const z0 = Math.max(0, base + allowed)
    const z1 = Math.max(z0, base + maxRise)
    if (!(z1 > z0)) continue
    out.push({ h0: b.h0, h1: b.h1, z0, z1 })
  }
  return out
}

/** 塔块（水平范围 × 0..compactedTopZ）。 */
export function towerBlock(facts: CompactTowerCollisionFacts, axis: OrthoAxis): AxisRect | null {
  const b = facts.towerBbox
  if (!b) return null
  const v0 = axis === 'x' ? b.xMin : b.yMin
  const v1 = axis === 'x' ? b.xMax : b.yMax
  const top = finite(facts.compactedTopZ) ? Math.max(0, facts.compactedTopZ) : 0
  if (!finite(v0) || !finite(v1) || !(v1 > v0)) return null
  return { h0: v0, h1: v1, z0: 0, z1: top }
}

/** 碰撞层对应的喷嘴高度 Z（塔顶在那一层的高度）。 */
export function nozzleZOf(facts: CompactTowerCollisionFacts): number {
  const z = facts.worst?.towerZ
  if (finite(z) && z > 0) return z
  return finite(facts.compactedTopZ) ? Math.max(0, facts.compactedTopZ) : 0
}

/** 塔中心（放工具头剪影用）。 */
export function towerCenterOf(facts: CompactTowerCollisionFacts): Pair {
  const b = facts.towerBbox
  if (!b) return [0, 0]
  const x0 = finite(b.xMin) ? b.xMin : 0
  const x1 = finite(b.xMax) ? b.xMax : x0
  const y0 = finite(b.yMin) ? b.yMin : 0
  const y1 = finite(b.yMax) ? b.yMax : y0
  return [(x0 + x1) / 2, (y0 + y1) / 2]
}

/** 塔足迹外框（`hull`，扫掠框减它得到工具头相对喷嘴的偏移）。 */
export function hullBoundsOf(facts: CompactTowerCollisionFacts): {
  xMin: number
  xMax: number
  yMin: number
  yMax: number
} | null {
  const pts = facts.towerHull
  if (!Array.isArray(pts) || pts.length === 0) return null
  let xMin = Infinity
  let xMax = -Infinity
  let yMin = Infinity
  let yMax = -Infinity
  for (const p of pts) {
    if (!Array.isArray(p) || !finite(p[0]) || !finite(p[1])) continue
    xMin = Math.min(xMin, p[0])
    xMax = Math.max(xMax, p[0])
    yMin = Math.min(yMin, p[1])
    yMax = Math.max(yMax, p[1])
  }
  return xMax > xMin && yMax > yMin ? { xMin, xMax, yMin, yMax } : null
}

/** 工具头分层矩形（相对塔/喷嘴的偏移）：`rx*` 相对塔中心，`fromZ` 相对喷嘴。 */
export interface ToolheadBox {
  id: string
  part: string
  fromZ: number
  rx0: number
  rx1: number
  ry0: number
  ry1: number
}

export function toolheadBoxesOf(facts: CompactTowerCollisionFacts): ToolheadBox[] {
  const hull = hullBoundsOf(facts)
  if (hull === null) return []
  const out: ToolheadBox[] = []
  for (const l of headLayersOf(facts)) {
    if (l.id === 'beam' || l.part === 'rod') continue
    const s = sweepRectOf(l)
    if (s === null) continue
    out.push({
      id: l.id,
      part: l.part,
      fromZ: l.fromZ,
      rx0: s.xMin - hull.xMin,
      rx1: s.xMax - hull.xMax,
      ry0: s.yMin - hull.yMin,
      ry1: s.yMax - hull.yMax,
    })
  }
  out.sort((a, b) => a.fromZ - b.fromZ)
  return out
}

/** 没有分层数据的旧归档：按 clearance 参数给一个简化工具头盒（宽 ±36.4 / 高 nozzleHeight→+70）。 */
export function fallbackToolheadBox(facts: CompactTowerCollisionFacts): ToolheadBox | null {
  const c = facts.clearance
  if (!c) return null
  const half = Math.max(4, (finite(c.bodyRadius) ? c.bodyRadius : 73) / 2)
  const fromZ = finite(c.nozzleHeight) ? Math.max(0, c.nozzleHeight) : 0
  return { id: 'toolhead', part: 'toolhead', fromZ, rx0: -half, rx1: half, ry0: -half, ry1: half }
}

/** 可视化高度上界：模型最高点 / 碰撞层工具头上沿 / 横梁与上盖等。 */
export function sceneTopZ(facts: CompactTowerCollisionFacts): number {
  const nozzleZ = nozzleZOf(facts)
  const modelTop = finite(facts.modelMaxZ) ? facts.modelMaxZ : 0
  const worstTop = nozzleZ + (finite(facts.worst?.maxRise) ? facts.worst.maxRise : 0)
  return Math.max(modelTop, worstTop, nozzleZ + 60, 1)
}

/** X 轴横杆自身相对喷嘴的位置（实测：Y 向约 22mm 厚，Z 向约 26mm 高）。 */
export const ROD_REL_Y: [number, number] = [35.2, 57.1]
export const ROD_REL_Z: [number, number] = [26, 52]
/** 单块工具头示意高度（从最低工具头档再往上画这么高）。 */
export const TOOLHEAD_TAIL_MM = 62

/** 单个长方形工具头块（相对喷嘴针尖）：合并所有工具头档的外包。 */
export interface ToolheadBlock {
  rx0: number
  rx1: number
  ry0: number
  ry1: number
  fromZ: number
  topZ: number
}

export function toolheadBlockOf(facts: CompactTowerCollisionFacts): ToolheadBlock | null {
  const boxes = toolheadBoxesOf(facts)
  if (boxes.length > 0) {
    let rx0 = Infinity
    let rx1 = -Infinity
    let ry0 = Infinity
    let ry1 = -Infinity
    let fromZ = Infinity
    let maxFromZ = -Infinity
    for (const b of boxes) {
      rx0 = Math.min(rx0, b.rx0)
      rx1 = Math.max(rx1, b.rx1)
      ry0 = Math.min(ry0, b.ry0)
      ry1 = Math.max(ry1, b.ry1)
      fromZ = Math.min(fromZ, b.fromZ)
      maxFromZ = Math.max(maxFromZ, b.fromZ)
    }
    return {
      rx0,
      rx1,
      ry0,
      ry1,
      fromZ: Math.max(0, fromZ),
      topZ: Math.max(0, fromZ) + TOOLHEAD_TAIL_MM,
    }
  }
  const fb = fallbackToolheadBox(facts)
  if (fb === null) return null
  return {
    rx0: fb.rx0,
    rx1: fb.rx1,
    ry0: fb.ry0,
    ry1: fb.ry1,
    fromZ: Math.max(0, fb.fromZ),
    topZ: Math.max(0, fb.fromZ) + TOOLHEAD_TAIL_MM,
  }
}

/** 视图外框（mm）：统一留一点空白，标签贴边也不会被裁掉。 */
export interface ViewFrame {
  a0: number
  a1: number
  z0: number
  z1: number
}

function axisSpanOf(facts: CompactTowerCollisionFacts, axis: OrthoAxis): [number, number] {
  const pr = printableBoxOf(facts)
  const span = axis === 'x' ? pr.xMax - pr.xMin : pr.yMax - pr.yMin
  /* 留足文字安全边：图框每边多留 ~9% 行程，标签缩小后不再贴边截断。 */
  const pad = Math.max(22, span * 0.12)
  return axis === 'x' ? [pr.xMin - pad, pr.xMax + pad] : [pr.yMin - pad, pr.yMax + pad]
}

/** 按估算文字宽度把标签夹在 [lo, hi] 内（保守估宽：中文 1.02em、ASCII 0.66em，另加余量）。 */
export function estimateTextWidth(text: string, fontSize: number): number {
  let w = 0
  for (const ch of [...text]) {
    if (ch === ' ') w += fontSize * 0.36
    else w += ch.charCodeAt(0) > 0xff ? fontSize * 1.02 : fontSize * 0.66
  }
  return w * 1.12 + fontSize * 0.6
}

export function fitLabelX(
  x: number,
  text: string,
  fontSize: number,
  anchor: 'start' | 'middle' | 'end',
  lo: number,
  hi: number,
): number {
  const tw = estimateTextWidth(text, fontSize)
  if (anchor === 'start') return Math.min(Math.max(x, lo), Math.max(lo, hi - tw))
  if (anchor === 'end') return Math.max(Math.min(x, hi), Math.min(hi, lo + tw))
  return Math.min(Math.max(x, lo + tw / 2), Math.max(lo + tw / 2, hi - tw / 2))
}

function viewZOf(facts: CompactTowerCollisionFacts): [number, number] {
  const nozzleZ = nozzleZOf(facts)
  const block = toolheadBlockOf(facts)
  const top = Math.max(
    sceneTopZ(facts),
    nozzleZ + ROD_REL_Z[1],
    block !== null ? nozzleZ + block.topZ : 0,
    finite(facts.compactedTopZ) ? facts.compactedTopZ : 0,
  )
  return [-14, top + 14]
}

export function frontFrameOf(facts: CompactTowerCollisionFacts): ViewFrame {
  const [a0, a1] = axisSpanOf(facts, 'x')
  const [z0, z1] = viewZOf(facts)
  return { a0, a1, z0, z1 }
}

export function leftFrameOf(facts: CompactTowerCollisionFacts): ViewFrame {
  const [a0, a1] = axisSpanOf(facts, 'y')
  const [z0, z1] = viewZOf(facts)
  return { a0, a1, z0, z1 }
}

/** X 轴横杆在各视图里的水平范围与移动范围（虚线用）。 */
export interface RodGeometry {
  /** 横杆自身在当前喷嘴位置处的水平截面（正视 = X 长度；左视 = Y 厚度） */
  barH: [number, number]
  /** 横杆在正/左视里的水平扫掠范围（正视 = X 长度；左视 = 随喷嘴 Y 移动后的范围） */
  sweepH: [number, number]
  /** 俯视：一根横杆当前所在 Y 区间（塔中心 + 相对喷嘴偏移） */
  topBarY: [number, number]
  /** 俯视：横杆随喷嘴在塔足迹内移动的 Y 范围（上下虚线边界） */
  topSweepY: [number, number]
  /** 正/左视：横杆当前 Z 区间与上下扫掠 Z 区间 */
  currentZ: [number, number]
  sweepZ: [number, number]
}

export function rodGeometryOf(facts: CompactTowerCollisionFacts, axis: OrthoAxis): RodGeometry {
  const pr = printableBoxOf(facts)
  const hull = hullBoundsOf(facts)
  const tb = facts.towerBbox
  const hullY0 = hull ? hull.yMin : tb && finite(tb.yMin) ? tb.yMin : pr.yMin
  const hullY1 = hull ? hull.yMax : tb && finite(tb.yMax) ? tb.yMax : pr.yMax
  const [, cy] = towerCenterOf(facts)
  const nozzleZ = nozzleZOf(facts)
  const barY: [number, number] = [cy + ROD_REL_Y[0], cy + ROD_REL_Y[1]]
  const topSweepY: [number, number] = [
    hullY0 + ROD_REL_Y[0],
    hullY1 + ROD_REL_Y[1],
  ]
  return {
    barH: axis === 'x' ? [pr.xMin, pr.xMax] : barY,
    sweepH: axis === 'x' ? [pr.xMin, pr.xMax] : topSweepY,
    topBarY: barY,
    topSweepY,
    currentZ: [nozzleZ + ROD_REL_Z[0], nozzleZ + ROD_REL_Z[1]],
    sweepZ: [ROD_REL_Z[0], nozzleZ + ROD_REL_Z[1]],
  }
}

/** 喷嘴点与打印笔尖点（相差 `frontExtra` = `toolhead.offset_y`，−Y 前侧）。 */
export interface TouchPoints {
  nozzle: Pair
  pen: Pair
  offset: number
}

export function touchPointsOf(facts: CompactTowerCollisionFacts): TouchPoints {
  const [cx, cy] = towerCenterOf(facts)
  const extra = facts.clearance && finite(facts.clearance.frontExtra) ? Math.max(0, facts.clearance.frontExtra) : 0
  return { nozzle: [cx, cy], pen: [cx, cy - extra], offset: extra }
}
