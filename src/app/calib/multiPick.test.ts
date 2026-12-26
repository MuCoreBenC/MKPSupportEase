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
const Z_NEG: [string, number, number][] = [
  ['n0', -0.1, 12], ['n1', -0.2, 13], ['n2', -0.3, 14], ['n3', -0.4, 15],
]
const zNegDelta = (id: string) => Z_NEG.find(([k]) => k === id)?.[1]
const zNegOrder = (id: string) => Z_NEG.find(([k]) => k === id)?.[2] ?? 0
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
  it('取最左侧两个的平均（+0.8 与 +0.7 → +0.75）', () => {
    expect(reduceZMulti(['z4', 'z5', 'z6'], zDelta, zOrder)).toBe(0.75)
  })
  it('选 -0.1/-0.2/-0.3/-0.4 → 最左两个平均 -0.15', () => {
    expect(reduceZMulti(['n0', 'n1', 'n2', 'n3'], zNegDelta, zNegOrder)).toBe(-0.15)
  })
  it('只选一个就取它自己', () => {
    expect(reduceZMulti(['z4'], zDelta, zOrder)).toBe(0.8)
  })
  it('乱序输入仍按从左上往右下取最左两个', () => {
    expect(reduceZMulti(['z8', 'z3', 'z1'], zDelta, zOrder)).toBe(1.0)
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
  it('z 轴返回 z 增量（最左两个平均）', () => {
    expect(reduceMultiPick('z', ['z4', 'z5'], {
      deltaOf: zDelta, axisOf: () => 'z', orderOf: zOrder,
    })).toEqual({ z: 0.75 })
  })
  it('xy 轴返回按轴分的增量', () => {
    expect(reduceMultiPick('xy', ['vx0', 'vx1', 'hy3'], {
      deltaOf: xyDelta, axisOf: xyAxis,
    })).toEqual({ x: -0.7, y: -0.4 })
  })
})
