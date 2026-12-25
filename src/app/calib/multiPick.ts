/*
 * 一次性校准板的多选 → 偏移归约（纯函数，规则集中在这一处便于以后调）。
 *
 * 作者口径（2026-12-25）：
 *   · 一次性 Z 板：把「能翻开」的格子都点上，按从左上往右下排序，
 *     取选到的第 1 个（或第 2 个）格所对应的偏移值。
 *     例如选了第 4、5 个及之后，取第 4 个 = +0.8，或第 5 个 = +0.7。
 *   · 一次性 XY 板：X 条与 Y 条分开算；同一轴选中奇数个取正中那条，
 *     偶数个取中间两条的平均。
 *
 * 归约只产出「相对当前已保存偏移的增量」，与单选路径的 delta 语义一致，
 * 由 useCalibration 合并进 draft 并走同一套 clamp / 保存。
 */

import type { Axis } from './calibAxes'

export type DeltaByAxis = Partial<Record<Axis, number>>

export interface ReduceSpec {
  deltaOf: (id: string) => number | undefined
  axisOf: (id: string) => Axis
  /** 从左上往右下的序号，一次性 Z 板按它排序 */
  orderOf?: (id: string) => number
  /** 一次性 Z 板取第几个（0 = 第一个，1 = 第二个），默认第一个 */
  zRank?: number
}

/** 奇数取正中一个，偶数取中间两个平均；空集返回 undefined */
export function medianOrMean(values: readonly number[]): number | undefined {
  if (values.length === 0) return undefined
  const sorted = [...values].sort((a, b) => a - b)
  const mid = Math.floor(sorted.length / 2)
  if (sorted.length % 2 === 1) return sorted[mid]
  return Number(((sorted[mid - 1] + sorted[mid]) / 2).toFixed(2))
}

/** 一次性 Z 板：按从左上往右下排序后取第 rank 个选中格的偏移值 */
export function reduceZMulti(
  ids: readonly string[],
  deltaOf: (id: string) => number | undefined,
  orderOf: (id: string) => number,
  rank = 0,
): number | undefined {
  const valid = ids
    .filter((id) => deltaOf(id) !== undefined)
    .sort((a, b) => orderOf(a) - orderOf(b))
  if (valid.length === 0) return undefined
  const idx = Math.min(Math.max(rank, 0), valid.length - 1)
  return deltaOf(valid[idx])
}

/** 一次性 XY 板：按轴分组，各轴独立做「奇取中、偶取平均」 */
export function reduceXYMulti(
  ids: readonly string[],
  deltaOf: (id: string) => number | undefined,
  axisOf: (id: string) => Axis,
): { x?: number; y?: number } {
  const byAxis: Record<'x' | 'y', number[]> = { x: [], y: [] }
  for (const id of ids) {
    const d = deltaOf(id)
    if (d === undefined) continue
    const axis = axisOf(id)
    if (axis === 'x' || axis === 'y') byAxis[axis].push(d)
  }
  const x = medianOrMean(byAxis.x)
  const y = medianOrMean(byAxis.y)
  return { ...(x === undefined ? {} : { x }), ...(y === undefined ? {} : { y }) }
}

/** 归约入口：返回按轴记的增量，交给 useCalibration 合并进 draft */
export function reduceMultiPick(
  axis: 'z' | 'xy',
  ids: readonly string[],
  spec: ReduceSpec,
): DeltaByAxis {
  if (ids.length === 0) return {}
  if (axis === 'z') {
    const d = reduceZMulti(ids, spec.deltaOf, spec.orderOf ?? (() => 0), spec.zRank ?? 0)
    return d === undefined ? {} : { z: d }
  }
  return reduceXYMulti(ids, spec.deltaOf, spec.axisOf)
}
