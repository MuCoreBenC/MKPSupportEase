import { describe, expect, it } from 'vitest'
import { canOpenComparePicker } from './comparePicker'

describe('参数对比来源选择器可打开条件', () => {
  it('有可选候选时可以打开', () => {
    expect(canOpenComparePicker(0, 2, 0)).toBe(true)
  })

  it('没有可选候选但有删除记录时仍可以打开', () => {
    expect(canOpenComparePicker(2, 0, 1)).toBe(true)
  })

  it('既没有候选也没有删除记录时禁用', () => {
    expect(canOpenComparePicker(2, 0, 0)).toBe(false)
  })

  it('已满三列时禁用（即使还有删除记录）', () => {
    expect(canOpenComparePicker(3, 1, 1)).toBe(false)
  })
})
