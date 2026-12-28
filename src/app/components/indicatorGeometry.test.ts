import { describe, expect, it } from 'vitest'

import { changedEnough, indicatorBox } from './indicatorGeometry'

describe('标题栏下划线的几何', () => {
  it('按活动页签内容的左右缘算出 x / width', () => {
    expect(indicatorBox(100, 260, 332)).toEqual({ x: 160, w: 72 })
    expect(indicatorBox(0, 24, 54)).toEqual({ x: 24, w: 30 })
  })

  it('宽度不会算成负数（异常矩形）', () => {
    expect(indicatorBox(0, 24, 20).w).toBe(0)
  })
})

describe('「变了没有」的半像素判据', () => {
  it('半像素以内不写，超过才写', () => {
    expect(changedEnough(10, 10.2)).toBe(false)
    expect(changedEnough(10, 10.5)).toBe(false)
    expect(changedEnough(10, 10.6)).toBe(true)
    expect(changedEnough(10, 9.4)).toBe(true)
  })

  it('还没量过（NaN）时一律算变', () => {
    expect(changedEnough(Number.NaN, 10)).toBe(true)
    expect(changedEnough(Number.NaN, Number.NaN)).toBe(true)
  })
})
