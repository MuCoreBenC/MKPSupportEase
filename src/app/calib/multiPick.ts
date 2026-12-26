/*
 * 一次性校准板的多选 → 偏移归约（纯函数，规则集中在这一处便于以后调）。
 *
 * 作者口径（2026-12-26）：
 *   · 一次性 Z 板：把「能翻开」的格子都点上，按从左上往右下排序，
 *     取**最左侧两个**选中格所对应偏移值的平均（只选一个就取它自己）。
 *     例如选了 -0.1、-0.2、-0.3、-0.4，取最左两个 = (-0.1 + -0.2)/2 = -0.15。
 *   · 一次性 XY 板：X 条与 Y 条分开算；以刻字「0」那条为正中，
 *     同一轴选中奇数个取正中那条，偶数个取中间两条的平均。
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
}

/** 奇数取正中一个，偶数取中间两个平均；空集返回 undefined */
export function medianOrMean(values: readonly number[]): number | undefined {
  if (values.length === 0) return undefined
  const sorted = [...values].sort((a, b) => a - b)
  const mid = Math.floor(sorted.length / 2)
  if (sorted.length % 2 === 1) return sorted[mid]
  return Number(((sorted[mid - 1] + sorted[mid]) / 2).toFixed(2))
}

/** 一次性 Z 板：按从左上往右下排序，取最左侧两个选中格偏移值的平均（只选一个就取它） */
export function reduceZMulti(
  ids: readonly string[],
  deltaOf: (id: string) => number | undefined,
  orderOf: (id: string) => number,
): number | undefined {
  const valid = ids
    .filter((id) => deltaOf(id) !== undefined)
    .sort((a, b) => orderOf(a) - orderOf(b))
  if (valid.length === 0) return undefined
  const first = valid.slice(0, 2).map((id) => deltaOf(id) as number)
  return Number((first.reduce((s, v) => s + v, 0) / first.length).toFixed(2))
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
    const d = reduceZMulti(ids, spec.deltaOf, spec.orderOf ?? (() => 0))
    return d === undefined ? {} : { z: d }
  }
  return reduceXYMulti(ids, spec.deltaOf, spec.axisOf)
}
