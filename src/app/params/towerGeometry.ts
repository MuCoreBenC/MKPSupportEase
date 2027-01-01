/*
 * 擦料塔几何与两层坐标范围的唯一事实源。
 *
 * 参数页塔画布（TowerMap / PageParams）与坐标字段定义（useParams）都从这里取
 * 塔包围盒、可打印区尺寸和允许范围，避免两处各算一份后漂移。
 *
 * # 两层范围
 *
 *   allowMin / allowMax  输入确认后可保存的范围：塔整体不出热床，下限 0、
 *                        上限 bed - 塔包围盒。它进入 `field.min/max`，因此
 *                        NumberField 判据、保存确认弹层、兜底保存闸读同一套。
 *   safeMin / safeMax    注册表原范围（界面上的「范围 10 ~ 226」）：输入落在
 *                        允许范围内却越出它时，弹确认按钮，用户确认才生效。
 *
 * 画布拖动的钳位仍是 `[edgeZone, bed - edgeZone - towerSize]`，留在 TowerMap，
 * 不受输入放宽影响。
 */

import type { Plate } from '../../api'

/** 塔体固定 19.58mm —— 参考程序的原值；包围盒 = 塔体 + 外围结构最大扩展量 × 2 */
export const TOWER_BODY_MM = 19.58
/** 塔身画布固定画成 44px，mm → px 的比例由它定（TowerCoreSvg 的既定尺寸） */
export const TOWER_CORE_PX = 44

/** TOML 原文 → 数字。空着 / 不是数时给一个安全的默认，别让 NaN 进几何 */
export function towerNumOf(raw: string, fallback: number): number {
  const n = Number(raw)
  return Number.isFinite(n) ? n : fallback
}

/**
 * 统一包围盒相对塔体的单边扩展量（mm）。护套按底层膨胀量、斜肋按 45° 摆放的
 * 水平投影（额外长度 / √2 + 宽度 / 2√2），取两者较大值。
 *
 * `read` 由调用方提供：画布读草稿值、定义层读配方值，公式只此一份。
 */
export function towerMaxExpandOf(read: (key: string) => string): number {
  const ribWidthMm = Math.max(0, towerNumOf(read('wiping.rib_width'), 0))
  const ribExtraLengthMm = Math.max(0, towerNumOf(read('wiping.rib_extra_length'), 0))
  const sheathExpand = Math.max(0, towerNumOf(read('wiping.sheath_base_expand'), 5))
  const ribExpand = ribExtraLengthMm / Math.SQRT2 + ribWidthMm / (2 * Math.SQRT2)
  return Math.max(sheathExpand, ribExpand)
}

/** 统一包围盒边长 mm（塔体 + 外围结构最大扩展量 × 2） */
export function towerSizeOf(maxExpand: number): number {
  return TOWER_BODY_MM + maxExpand * 2
}

/** 画布定位用的可打印区尺寸：有板规格以 frame 为准，否则退回 bedW/bedD */
export function towerBedOf(
  plate: Plate | undefined,
  bedW: number,
  bedD: number,
): { w: number; h: number } {
  return plate ? { w: plate.frame.w, h: plate.frame.h } : { w: bedW, h: bedD }
}

export interface WiperRange {
  /** 确认后可保存的允许范围（塔整体不超热床） */
  allowMin: number
  allowMax: number
  /** 注册表原范围：触发提醒与确认按钮的界线 */
  safeMin?: number
  safeMax?: number
}

/**
 * 单轴的两层范围。
 *
 * `allowMax` 向下取整到整毫米，坐标与拖动吸附同一口径，且保证塔整体不越出热床；
 * `safeMin/safeMax` 原样透出注册表 min/max，即使它比 allowMax 宽也只作提醒界线
 * （超过 allowMax 的值先被硬边界拦住，不会误入待确认态）。
 */
export function wiperRangeOf(
  bedLen: number,
  towerSize: number,
  safe: { min?: number; max?: number },
): WiperRange {
  const allowMin = 0
  const allowMax = Math.max(allowMin, Math.floor(bedLen - towerSize))
  return { allowMin, allowMax, safeMin: safe.min, safeMax: safe.max }
}
