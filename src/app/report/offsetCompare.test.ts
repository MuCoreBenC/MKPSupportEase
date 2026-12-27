import { describe, expect, it } from 'vitest'
import { offsetChanged } from './offsetCompare'

describe('偏移对比', () => {
  it('变了才算（含小数噪声）', () => {
    expect(offsetChanged(4.5, 4.1)).toBe(true)
    expect(offsetChanged(4.1, 4.5)).toBe(true)
    expect(offsetChanged(4.1, 4.1)).toBe(false)
    expect(offsetChanged(0, 0)).toBe(false)
    expect(offsetChanged(4.1000000001, 4.1)).toBe(false)
  })

  it('缺值 / 非数不算变化（没有上一次或字段缺失）', () => {
    expect(offsetChanged(undefined, 4.1)).toBe(false)
    expect(offsetChanged(4.5, undefined)).toBe(false)
    expect(offsetChanged(Number.NaN, 4.1)).toBe(false)
    expect(offsetChanged(Infinity, 4.1)).toBe(false)
  })
})
