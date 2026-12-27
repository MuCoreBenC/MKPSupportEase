import { describe, expect, it } from 'vitest'
import { linearNextIndex } from './choiceNav'

describe('精度选项的线性方向键导航', () => {
  /* 布局：0 0.2mm | 1 0.5mm
            2 1.0mm | 3 2.0mm */
  it('Right / Down 线性推进，自然从第一行末尾跨到第二行开头', () => {
    expect(linearNextIndex(4, 0, 'ArrowRight')).toBe(1)
    expect(linearNextIndex(4, 1, 'ArrowRight')).toBe(2)
    expect(linearNextIndex(4, 2, 'ArrowRight')).toBe(3)
    expect(linearNextIndex(4, 0, 'ArrowDown')).toBe(1)
    expect(linearNextIndex(4, 1, 'ArrowDown')).toBe(2)
  })

  it('Left / Up 线性回退', () => {
    expect(linearNextIndex(4, 3, 'ArrowLeft')).toBe(2)
    expect(linearNextIndex(4, 2, 'ArrowLeft')).toBe(1)
    expect(linearNextIndex(4, 1, 'ArrowUp')).toBe(0)
  })

  it('到首尾停住不环绕，不「打转」', () => {
    expect(linearNextIndex(4, 3, 'ArrowRight')).toBeNull()
    expect(linearNextIndex(4, 0, 'ArrowLeft')).toBeNull()
    expect(linearNextIndex(4, 3, 'ArrowDown')).toBeNull()
    expect(linearNextIndex(4, 0, 'ArrowUp')).toBeNull()
  })

  it('非方向键、越界下标与空列表返回 null', () => {
    expect(linearNextIndex(4, 0, 'Tab')).toBeNull()
    expect(linearNextIndex(4, 0, 'Enter')).toBeNull()
    expect(linearNextIndex(4, 0, ' ')).toBeNull()
    expect(linearNextIndex(0, 0, 'ArrowRight')).toBeNull()
    expect(linearNextIndex(4, -1, 'ArrowRight')).toBeNull()
    expect(linearNextIndex(4, 9, 'ArrowRight')).toBeNull()
  })
})
