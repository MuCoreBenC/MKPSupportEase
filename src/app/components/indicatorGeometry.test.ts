import { describe, expect, it } from 'vitest'

import { changedEnough, contentEdges, indicatorBox } from './indicatorGeometry'

describe('标题栏下划线的几何', () => {
  it('按活动页签内容的左右缘算出 x / width', () => {
    expect(indicatorBox(100, 260, 332)).toEqual({ x: 160, w: 72 })
    expect(indicatorBox(0, 24, 54)).toEqual({ x: 24, w: 30 })
  })

  it('宽度不会算成负数（异常矩形）', () => {
    expect(indicatorBox(0, 24, 20).w).toBe(0)
  })
})

describe('可见内容左右缘', () => {
  it('文字档：图标槽宽 0，取标签的左右缘（不与 0 宽占位盒的 left 混用）', () => {
    expect(contentEdges(
      { left: 551, right: 551, width: 0 },
      { left: 553, right: 579, width: 26 },
    )).toEqual({ left: 553, right: 579 })
  })

  it('图标档：标签宽 0，取图标的左右缘', () => {
    expect(contentEdges(
      { left: 553, right: 568, width: 15 },
      { left: 568, right: 568, width: 0 },
    )).toEqual({ left: 553, right: 568 })
  })

  it('切档过渡：两者都有宽度，取并集', () => {
    expect(contentEdges(
      { left: 553, right: 568, width: 15 },
      { left: 568, right: 594, width: 26 },
    )).toEqual({ left: 553, right: 594 })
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
