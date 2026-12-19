/*
 * 垂直投影对照：支撑面层正上方第一材料层是模型 / 支撑 / 空。
 *
 * 合成 fixture 与内核 `contact_region` 的多层支撑夹具同构：
 * 三层 Support interface 同坐标叠放（z=0.4 / 0.6 / 0.8），顶下 z=1.0 模型只盖 x5..10。
 */

import { describe, expect, it } from 'vitest'

import { parsePrint } from './parse'
import { aboveMaterialAt, classifySupportLayer, describeProjection } from './projection'

const STACK = [
  'G1 Z0.4',
  'G1 X0 Y0',
  '; FEATURE: Support interface',
  'G1 X10 Y0 E0.1',
  'G1 Z0.6',
  'G1 X0 Y0',
  '; FEATURE: Support interface',
  'G1 X10 Y0 E0.1',
  'G1 Z0.8',
  'G1 X0 Y0',
  '; FEATURE: Support interface',
  'G1 X10 Y0 E0.1',
  'G1 Z1.0',
  'G1 X0 Y0',
  '; FEATURE: Outer wall',
  'G1 X5 Y0',
  'G1 X10 Y0 E0.1',
].join('\n')

const GAP = [
  'G1 Z0.4',
  'G1 X0 Y0',
  '; FEATURE: Support interface',
  'G1 X10 Y0 E0.1',
  'G1 Z0.6',
  'G1 X0 Y0',
  '; FEATURE: Outer wall',
  'G1 X5 Y0',
  'G1 X10 Y0 E0.1',
].join('\n')

const ONLY_SUPPORT = [
  'G1 Z0.4',
  'G1 X0 Y0',
  '; FEATURE: Support interface',
  'G1 X10 Y0 E0.1',
].join('\n')

describe('aboveMaterialAt', () => {
  it('向上找第一个有材料的层，同层模型优先', () => {
    const print = parsePrint(STACK)
    expect(print.layers).toEqual([0.4, 0.6, 0.8, 1.0])
    const v = aboveMaterialAt(print, 0, 5, 0)
    expect(v).toEqual({ layerIndex: 1, kind: 'support' })
    /* z=0.8 之上是 z=1.0 模型（x5..10 有，x1 没有） */
    expect(aboveMaterialAt(print, 2, 6, 0)).toEqual({ layerIndex: 3, kind: 'model' })
    expect(aboveMaterialAt(print, 2, 1, 0)).toBeNull()
  })

  it('空层会跳过，找到上面的模型', () => {
    const print = parsePrint(GAP)
    expect(aboveMaterialAt(print, 0, 6, 0)).toEqual({ layerIndex: 1, kind: 'model' })
    expect(aboveMaterialAt(print, 0, 1, 0)).toBeNull()
  })
})

describe('classifySupportLayer', () => {
  it('多层支撑面：下层整层判为支撑叠支撑，最顶层才判为模型接触', () => {
    const print = parsePrint(STACK)
    const bottom = classifySupportLayer(print, 0)
    expect(bottom).not.toBeNull()
    if (bottom === null) return
    expect(bottom.verdict).toBe('support')
    expect(bottom.lengths.model).toBe(0)
    expect(bottom.lengths.support).toBeGreaterThan(9)
    expect(describeProjection(bottom)).toContain('支撑（支撑叠支撑）')

    const middle = classifySupportLayer(print, 1)
    expect(middle?.verdict).toBe('support')

    const top = classifySupportLayer(print, 2)
    expect(top).not.toBeNull()
    if (top === null) return
    /* 最顶支撑面 x5..10 上方是模型（接触），x0..4.5 上方无材料 */
    expect(top.verdict).toBe('model')
    expect(top.lengths.model).toBeGreaterThan(4)
    expect(top.lengths.model + top.lengths.none).toBeGreaterThan(9.5)
    expect(top.aboveLayers).toEqual([3])
    expect(describeProjection(top)).toContain('模型')
  })

  it('单层支撑面正上方隔空层就是模型 ⇒ 判为模型接触', () => {
    const print = parsePrint(GAP)
    const res = classifySupportLayer(print, 0)
    expect(res).not.toBeNull()
    if (res === null) return
    expect(res.verdict).toBe('model')
    expect(res.lengths.model).toBeGreaterThan(4)
  })

  it('上方没有材料 ⇒ none；这一层没有支撑路径 ⇒ null', () => {
    const print = parsePrint(ONLY_SUPPORT)
    const res = classifySupportLayer(print, 0)
    expect(res?.verdict).toBe('none')
    expect(res?.lengths.none).toBeGreaterThan(9)
    expect(describeProjection(res!)).toContain('无材料')
    /* 模型层（z=1.0）没有支撑面路径 */
    const stack = parsePrint(STACK)
    expect(classifySupportLayer(stack, 3)).toBeNull()
  })
})
