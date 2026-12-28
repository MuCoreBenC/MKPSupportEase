/*
 * 无稀疏层图示共用的纯判据（俯视 / 侧面 / 高度对比三视图都用得到）。
 */
import type { CompactHeadLayer, CompactTowerCollisionFacts, CompactTowerShape, ReportSnapshot } from '../../api'
import type { StringKey } from '../../i18n'

/** 塔身边长（mm，与参数页 / `TowerCoreSvg` 同一个数）。 */
export const TOWER_BODY_MM = 19.58

/** 轴对齐矩形（机器坐标，mm）。 */
export interface LayerRect {
  xMin: number
  xMax: number
  yMin: number
  yMax: number
}

function finite(v: unknown): v is number {
  return typeof v === 'number' && Number.isFinite(v)
}

/** 校验并取出某档的扫掠矩形；缺字段/字段不全返回 `null`。 */
export function sweepRectOf(layer: CompactHeadLayer | null | undefined): LayerRect | null {
  const s = layer?.sweep
  if (s == null) return null
  const { xMin, xMax, yMin, yMax } = s
  if (!finite(xMin) || !finite(xMax) || !finite(yMin) || !finite(yMax)) return null
  if (xMax <= xMin || yMax <= yMin) return null
  return { xMin, xMax, yMin, yMax }
}

/** 事实里的分层扫掠范围（旧归档 / 其它机型缺字段 ⇒ 空数组，图示回退旧净空圈）。 */
export function headLayersOf(
  facts: Pick<CompactTowerCollisionFacts, 'headLayers'> | null | undefined,
): CompactHeadLayer[] {
  const raw = facts?.headLayers
  if (!Array.isArray(raw)) return []
  return raw.filter(
    (l): l is CompactHeadLayer =>
      l != null &&
      typeof l.id === 'string' &&
      typeof l.part === 'string' &&
      finite(l.fromZ) &&
      sweepRectOf(l) !== null,
  )
}

function rectArea(r: LayerRect): number {
  return Math.max(0, r.xMax - r.xMin) * Math.max(0, r.yMax - r.yMin)
}

/** 主工具头档（面积最大的 `toolhead` 档；实测为导风罩档）。没有返回 `null`。 */
export function primaryToolheadLayer(layers: readonly CompactHeadLayer[]): CompactHeadLayer | null {
  let best: CompactHeadLayer | null = null
  let bestArea = -1
  for (const l of layers) {
    if (l.part !== 'toolhead') continue
    const r = sweepRectOf(l)
    if (r === null) continue
    const a = rectArea(r)
    if (a > bestArea) {
      bestArea = a
      best = l
    }
  }
  return best
}

/** 模型俯视轮廓：优先真实外形 `modelOutlines`，旧归档没有时退回凸包 `modelPolygons`。 */
export function modelPolysOf(
  facts: Pick<CompactTowerCollisionFacts, 'modelOutlines' | 'modelPolygons'> | null | undefined,
): [number, number][][] {
  const outlines = facts?.modelOutlines
  if (Array.isArray(outlines) && outlines.length > 0) return outlines
  return Array.isArray(facts?.modelPolygons) ? facts.modelPolygons : []
}

/** 本次判定实际使用的模型四周安全余量（mm）；旧归档缺省按 0。 */
export function marginOf(
  facts:
    | Pick<CompactTowerCollisionFacts, 'collisionMargin' | 'clearance'>
    | null
    | undefined,
): number {
  const raw = facts?.collisionMargin ?? facts?.clearance?.collisionMargin
  return finite(raw) && raw > 0 ? raw : 0
}

/** 轴对齐矩形按余量四边外扩。 */
export function expandRect(rect: LayerRect, margin: number): LayerRect {
  const m = finite(margin) && margin > 0 ? margin : 0
  return {
    xMin: rect.xMin - m,
    xMax: rect.xMax + m,
    yMin: rect.yMin - m,
    yMax: rect.yMax + m,
  }
}

/** 净空档位族：A 系列分层 / P 系列整个热床范围 / 旧单档空串。 */
export function profileFamilyOf(
  facts: Pick<CompactTowerCollisionFacts, 'profileFamily' | 'headLayers'> | null | undefined,
): 'a' | 'p' | '' {
  const raw = (facts?.profileFamily ?? '').toLowerCase()
  if (raw === 'p' || raw === 'a') return raw
  const layers = headLayersOf(facts)
  if (layers.some((l) => l.id === 'range')) return 'p'
  return layers.length > 0 ? 'a' : ''
}

/** X 轴横梁档（`id === 'beam'`）。没有返回 `null`。 */
export function beamLayerOf(layers: readonly CompactHeadLayer[]): CompactHeadLayer | null {
  return layers.find((l) => l.id === 'beam') ?? null
}

/** 分层档位 → 文案键；未知 id 返回 `null`，由调用方退回部件名。 */
export function layerLabelKey(id: string): StringKey | null {
  switch (id) {
    case 'hotend':
      return 'compact.tier.hotend'
    case 'shroud':
      return 'compact.tier.shroud'
    case 'body':
      return 'compact.tier.body'
    case 'beam':
      return 'compact.tier.beam'
    default:
      return null
  }
}

/** 碰撞部件 → 文案键；未知部件返回 `null`，由调用方原样显示。 */
export function partKey(part: string | null | undefined): StringKey | null {
  switch (part) {
    case 'nozzle':
      return 'compact.part.nozzle'
    case 'toolhead':
      return 'compact.part.toolhead'
    case 'rod':
      return 'compact.part.rod'
    case 'lid':
      return 'compact.part.lid'
    default:
      return null
  }
}

/** 位移量：两点相同（含缺省）时返回 `null`，不画「旧→新」箭头/虚框。 */
export function shiftOf(
  from: readonly [number, number],
  to: readonly [number, number] | null | undefined,
): [number, number] | null {
  if (to == null) return null
  const dx = to[0] - from[0]
  const dy = to[1] - from[1]
  if (dx === 0 && dy === 0) return null
  return [dx, dy]
}

export type TowerOuter = 'brim' | 'rib' | 'sheath'

/** 画真实塔身（`TowerCoreSvg`）所需的塔形参数。 */
export interface TowerLook {
  outer: TowerOuter
  bodyMm: number
  ribWidth: number
  ribExtraLength: number
  ribFilletWall: boolean
}

function rec(v: unknown): Record<string, unknown> | null {
  return typeof v === 'object' && v !== null ? (v as Record<string, unknown>) : null
}

function num(v: unknown): number | null {
  return typeof v === 'number' && Number.isFinite(v) ? v : null
}

function bool(v: unknown): boolean | null {
  return typeof v === 'boolean' ? v : null
}

function parseNum(v: string | null): number | null {
  if (v === null) return null
  const n = Number(v)
  return Number.isFinite(n) ? n : null
}

function parseBool(v: string | null): boolean | null {
  if (v === null) return null
  const s = v.trim().toLowerCase()
  if (s === 'true' || s === '1') return true
  if (s === 'false' || s === '0') return false
  return null
}

function outerOf(v: string | null | undefined): TowerOuter | null {
  const s = v?.trim().toLowerCase()
  if (s === 'rib' || s === 'sheath' || s === 'brim') return s
  return null
}

function lookFrom(
  outerRaw: string | null | undefined,
  knock: {
    bodyMm?: unknown
    ribWidth?: unknown
    ribExtraLength?: unknown
    ribFilletWall?: unknown
    param?: (key: string) => string | null
  },
): TowerLook | null {
  const outer = outerOf(outerRaw)
  if (outer === null) return null
  const param = knock.param ?? (() => null)
  const bodyMmNum = num(knock.bodyMm)
  const ribWidth = num(knock.ribWidth) ?? parseNum(param('wiping.rib_width')) ?? 0
  const ribExtraLength =
    num(knock.ribExtraLength) ?? parseNum(param('wiping.rib_extra_length')) ?? 0
  const ribFilletWall =
    bool(knock.ribFilletWall) ?? parseBool(param('wiping.rib_fillet_wall')) ?? false
  return {
    outer,
    bodyMm: bodyMmNum !== null && bodyMmNum > 0 ? bodyMmNum : TOWER_BODY_MM,
    ribWidth: Math.max(0, ribWidth),
    ribExtraLength,
    ribFilletWall,
  }
}

/** 从碰撞事实里的 `towerShape` 解析（新归档与弹窗图示都带这一格）。 */
export function towerLookFromShape(shape: CompactTowerShape | null | undefined): TowerLook | null {
  if (shape == null) return null
  return lookFrom(shape.outerStructure, {
    bodyMm: shape.bodyMm,
    ribWidth: shape.ribWidth,
    ribExtraLength: shape.ribExtraLength,
    ribFilletWall: shape.ribFilletWall,
  })
}

/** 从报告快照 `snapshot.ir`（PascalCase）解析；缺字段时用 `snapshot.params` 兜底。 */
export function towerLookOf(snapshot: ReportSnapshot | null | undefined): TowerLook | null {
  const ir = rec(snapshot?.ir)
  const wiping = rec(ir?.Wiping)
  const rib = rec(ir?.Rib)
  const params = snapshot?.params
  const param = (key: string): string | null => {
    const v = params?.[key]
    return typeof v === 'string' && v.trim() !== '' ? v.trim() : null
  }
  const outerRaw =
    typeof wiping?.OuterStructure === 'string'
      ? wiping.OuterStructure
      : param('wiping.outer_structure')
  return lookFrom(outerRaw, {
    ribWidth: rib?.Width,
    ribExtraLength: rib?.ExtraLength,
    ribFilletWall: rib?.FilletWall,
    param,
  })
}

/** 塔形解析优先用事实里的 `towerShape`，拿不到再退回报告快照；都没有返回 `null`。 */
export function resolveTowerLook(
  shape: CompactTowerShape | null | undefined,
  snapshot: ReportSnapshot | null | undefined,
): TowerLook | null {
  return towerLookFromShape(shape) ?? towerLookOf(snapshot)
}
