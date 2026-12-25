import { describe, expect, it } from 'vitest'
import { reduceMultiPick, reduceXYMulti, reduceZMulti, medianOrMean } from './multiPick'

/*
 * 归约纯函数本身与板上产物解耦：用合成数据测规则，
 * 板的数据变了（STL 换版重生成）这里不需要跟着改。
 */
const Z_ROWS: [string, number, number][] = [
  // id, delta, order（左上→右下）
  ['z1', 1.1, 0], ['z2', 1.0, 1], ['z3', 0.9, 2], ['z4', 0.8, 3], ['z5', 0.7, 4],
  ['z6', 0.1, 10], ['z7', -0.4, 14], ['z8', -0.8, 19],
]
const zDelta = (id: string) => Z_ROWS.find(([k]) => k === id)?.[1]
const zOrder = (id: string) => Z_ROWS.find(([k]) => k === id)?.[2] ?? 0

const XY: Record<string, { value: number; axis: 'x' | 'y' }> = {
  hy0: { value: -1.0, axis: 'y' }, hy1: { value: -0.8, axis: 'y' }, hy2: { value: -0.6, axis: 'y' }, hy3: { value: -0.4, axis: 'y' },
  vx0: { value: -0.8, axis: 'x' }, vx1: { value: -0.6, axis: 'x' }, vx2: { value: 0.0, axis: 'x' }, vx3: { value: 0.2, axis: 'x' },
}
const xyDelta = (id: string) => XY[id]?.value
const xyAxis = (id: string) => XY[id]?.axis ?? 'x'

describe('medianOrMean', () => {
  it('空集返回 undefined', () => expect(medianOrMean([])).toBeUndefined())
  it('奇数取正中', () => expect(medianOrMean([0.8, 0.2, 0.5])).toBe(0.5))
  it('偶数取中间两个平均', () => expect(medianOrMean([0.2, 0.4, 0.6, 0.8])).toBe(0.5))
})

describe('一次性 Z 板归约', () => {
  it('选第 4、5 个及之后 → 默认取第 4 个 +0.8', () => {
    expect(reduceZMulti(['z4', 'z5', 'z6'], zDelta, zOrder)).toBe(0.8)
  })
  it('zRank=1 → 取第 5 个 +0.7', () => {
    expect(reduceZMulti(['z4', 'z5'], zDelta, zOrder, 1)).toBe(0.7)
  })
  it('乱序输入仍按从左上往右下取第一个', () => {
    expect(reduceZMulti(['z8', 'z3', 'z1'], zDelta, zOrder)).toBe(1.1)
  })
})

describe('一次性 XY 板归约', () => {
  it('同一轴选 3 个取中间那条', () => {
    expect(reduceXYMulti(['hy0', 'hy2', 'hy1'], xyDelta, xyAxis)).toEqual({ y: -0.8 })
  })
  it('同一轴选 2 个取平均', () => {
    expect(reduceXYMulti(['vx0', 'vx1'], xyDelta, xyAxis)).toEqual({ x: -0.7 })
  })
  it('X 与 Y 分开归约', () => {
    expect(reduceXYMulti(['hy2', 'vx2'], xyDelta, xyAxis)).toEqual({ x: 0, y: -0.6 })
  })
})

describe('reduceMultiPick 入口', () => {
  it('z 轴返回 z 增量', () => {
    expect(reduceMultiPick('z', ['z4', 'z5'], {
      deltaOf: zDelta, axisOf: () => 'z', orderOf: zOrder,
    })).toEqual({ z: 0.8 })
  })
  it('xy 轴返回按轴分的增量', () => {
    expect(reduceMultiPick('xy', ['vx0', 'vx1', 'hy3'], {
      deltaOf: xyDelta, axisOf: xyAxis,
    })).toEqual({ x: -0.7, y: -0.4 })
  })
})
