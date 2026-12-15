import { describe, expect, it } from 'vitest'
import { compareReleaseVersions, formatVersionRange } from './versionRangeText'

describe('compareReleaseVersions', () => {
  it('四段预设发布按数字比先后', () => {
    expect(compareReleaseVersions('0.0.20.8', '0.0.20.6')).toBeGreaterThan(0)
    expect(compareReleaseVersions('0.0.20.6', '0.0.20.8')).toBeLessThan(0)
    expect(compareReleaseVersions('0.0.20.8', '0.0.20.8')).toBe(0)
  })
})

describe('formatVersionRange', () => {
  it('当前 development catalog 的 0.0.6/0.0.21 显示为 0.0.6 ～ 0.0.20', () => {
    expect(formatVersionRange({ min: '0.0.6', maxExclusive: '0.0.21' })).toBe('0.0.6 ～ 0.0.20')
  })

  it('把闭区间写成人话', () => {
    expect(formatVersionRange({ min: '0.0.19', maxExclusive: '0.0.21' })).toBe('0.0.19 ～ 0.0.20')
  })

  it('只有下限时用 ≥', () => {
    expect(formatVersionRange({ min: '0.0.20', maxExclusive: null })).toBe('≥ 0.0.20')
  })

  it('相邻版本收敛成单版本号', () => {
    expect(formatVersionRange({ min: '0.0.19', maxExclusive: '0.0.20' })).toBe('0.0.19')
  })

  it('预览边界保留完整 SemVer', () => {
    expect(formatVersionRange({ min: '0.0.19', maxExclusive: '0.0.20-preview.2' })).toBe(
      '0.0.19 ～ 0.0.20-preview.2',
    )
    expect(formatVersionRange({ min: '0.0.6', maxExclusive: '0.0.20-preview.9' })).toBe(
      '0.0.6 ～ 0.0.20-preview.9',
    )
  })

  it('字符串排序会错的地方按 SemVer 处理', () => {
    expect(formatVersionRange({ min: '0.0.9', maxExclusive: '0.0.11' })).toBe('0.0.9 ～ 0.0.10')
  })

  it('坏范围照实写原始区间', () => {
    expect(formatVersionRange({ min: 'x', maxExclusive: '0.0.21' })).toBe('x ≤ v < 0.0.21')
  })
})
