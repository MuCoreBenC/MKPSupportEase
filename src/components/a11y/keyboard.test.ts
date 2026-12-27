import { describe, expect, it } from 'vitest'
import { shouldHandlePageKey } from './keyboard'

describe('页面级全局键盘仲裁', () => {
  const base = {
    enabled: true,
    visibleModal: false,
    defaultPrevented: false,
    fromHiddenLayer: false,
  }

  it('前台页、无模态、未被消费时放行页面快捷键', () => {
    expect(shouldHandlePageKey(base)).toBe(true)
  })

  it('隐藏页的监听一律让位', () => {
    expect(shouldHandlePageKey({ ...base, enabled: false })).toBe(false)
  })

  it('有可见模态框时页面级快捷键一律让位（精度弹窗不触发背后首页翻页）', () => {
    expect(shouldHandlePageKey({ ...base, visibleModal: true })).toBe(false)
  })

  it('已被内层控件消费的事件不穿透', () => {
    expect(shouldHandlePageKey({ ...base, defaultPrevented: true })).toBe(false)
  })

  it('来源在 inert / 隐藏分支时不响应', () => {
    expect(shouldHandlePageKey({ ...base, fromHiddenLayer: true })).toBe(false)
  })
})
