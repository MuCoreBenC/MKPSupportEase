import { describe, expect, it } from 'vitest'
import { changeKind, changeKindLabel, fmtNum, rectLabel, shortSha, strokeCoords, walkLabel, walkValue } from './applyDiff'

describe('applyDiff 展示逻辑', () => {
  it('坐标格式：整数补一位小数，非整数去尾零', () => {
    expect(fmtNum(10)).toBe('10.0')
    expect(fmtNum(12.9)).toBe('12.9')
    expect(fmtNum(12.93456)).toBe('12.935')
    expect(strokeCoords({ x1: 10, y1: 12.9, x2: 19, y2: 12.9 })).toBe('(10.0, 12.9) → (19.0, 12.9)')
  })

  it('差异种类：缺前新增 / 缺后删除 / 都有是修改', () => {
    expect(changeKind({ index: 0, after: { x1: 0, y1: 0, x2: 1, y2: 0 } })).toBe('add')
    expect(changeKind({ index: 0, before: { x1: 0, y1: 0, x2: 1, y2: 0 } })).toBe('del')
    expect(
      changeKind({
        index: 0,
        before: { x1: 0, y1: 0, x2: 1, y2: 0 },
        after: { x1: 0, y1: 1, x2: 1, y2: 1 },
      }),
    ).toBe('edit')
    expect(changeKindLabel('add')).toBe('新增')
    expect(changeKindLabel('del')).toBe('删除')
    expect(changeKindLabel('edit')).toBe('修改')
  })

  it('走法字段名与布尔值文案', () => {
    expect(walkLabel('plungeRightAngle')).toBe('直角落笔')
    expect(walkLabel('unknownKey')).toBe('unknownKey')
    expect(walkValue('true')).toBe('开')
    expect(walkValue('false')).toBe('关')
    expect(walkValue('3.5')).toBe('3.5')
  })

  it('矩形涂胶字段名', () => {
    expect(rectLabel('rectW')).toContain('矩形宽')
    expect(rectLabel('centerY')).toContain('中心 Y')
    expect(rectLabel('offsetStep')).toContain('偏移步距')
    expect(rectLabel('reserveRight')).toContain('预留')
    expect(rectLabel('fillStep')).toContain('填充步距')
    expect(rectLabel('unknownKey')).toBe('unknownKey')
  })

  it('短哈希：空显示破折号，超长截断带省略号', () => {
    expect(shortSha(null)).toBe('—')
    expect(shortSha('abcdef')).toBe('abcdef')
    expect(shortSha('abcdef0123456789', 6)).toBe('abcdef…')
  })
})
