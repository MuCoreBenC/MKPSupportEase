import { describe, expect, it } from 'vitest'

import { TIERS, tierLabel, tierOf, tierRank, tierTag } from './guideTier'

describe('引导图分档', () => {
  it('深浅各归各档，带平台后缀也认', () => {
    expect(tierOf('dark')).toBe('dark')
    expect(tierOf('light')).toBe('light')
    expect(tierOf('dark-win')).toBe('dark')
    expect(tierOf('light-mac')).toBe('light')
    expect(tierOf('Light-Mac')).toBe('light')
  })

  it('中文写法与空角色', () => {
    expect(tierOf('深色')).toBe('dark')
    expect(tierOf('浅色')).toBe('light')
    expect(tierOf('')).toBe('other')
    expect(tierOf('macos')).toBe('other')
  })

  it('深浅不会混成一条序：排序是 深 → 浅 → 其他', () => {
    const roles = ['light-mac', 'dark-win', 'macos', 'light-win', 'dark-mac']
    const sorted = [...roles].sort((a, b) => tierRank(a) - tierRank(b))
    expect(sorted.slice(0, 2).every((r) => tierOf(r) === 'dark')).toBe(true)
    expect(sorted.slice(2, 4).every((r) => tierOf(r) === 'light')).toBe(true)
    expect(tierOf(sorted[4])).toBe('other')
    expect(TIERS.map(tierLabel)).toEqual(['深色', '浅色', '其他'])
  })

  it('角标只写深 / 浅', () => {
    expect(tierTag('dark-mac')).toBe('深')
    expect(tierTag('light')).toBe('浅')
    expect(tierTag('')).toBe('')
  })
})
