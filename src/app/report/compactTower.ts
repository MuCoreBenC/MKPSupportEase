/*
 * 无稀疏层图示共用的纯判据（俯视 / 侧面 / 高度对比三视图都用得到）。
 */
import type { CompactTowerShape, ReportSnapshot } from '../../api'
import type { StringKey } from '../../i18n'

/** 塔身边长（mm，与参数页 / `TowerCoreSvg` 同一个数）。 */
export const TOWER_BODY_MM = 19.58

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
