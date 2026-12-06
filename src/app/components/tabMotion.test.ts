import { describe, expect, it } from 'vitest'

import { nextIconMode, TAB_ICON_SLACK } from './tabMotion'

/*
 * 判据只看一件事：拖窗口边时，档位只在真正该切的地方切一次，不在阈值上来回闪。
 */

describe('页签文字 / 图标档的回滞判据', () => {
  it('文字档：放不下就切图标（1px 容差）', () => {
    expect(nextIconMode(300, 280, false)).toBe(true)
    expect(nextIconMode(282, 280, false)).toBe(true)
    expect(nextIconMode(281, 280, false)).toBe(false)
    expect(nextIconMode(280, 280, false)).toBe(false)
    expect(nextIconMode(120, 400, false)).toBe(false)
  })

  it('图标档：要多出回滞余量才切回文字', () => {
    const avail = 280
    const canGoText = avail - TAB_ICON_SLACK
    expect(nextIconMode(canGoText, avail, true)).toBe(false)
    expect(nextIconMode(canGoText + 1, avail, true)).toBe(true)
    expect(nextIconMode(300, avail, true)).toBe(true)
  })

  it('阈值附近拖来拖去不会来回抖', () => {
    const avail = 280
    /* 从文字档往窄拖：过了 281 才切 */
    expect(nextIconMode(281, avail, false)).toBe(false)
    expect(nextIconMode(282, avail, false)).toBe(true)
    /* 已经切到图标：同样的 282 不会再切回来（要退到 256 才回文字） */
    expect(nextIconMode(282, avail, true)).toBe(true)
    expect(nextIconMode(270, avail, true)).toBe(true)
    expect(nextIconMode(256, avail, true)).toBe(false)
    /* 切回文字后，同样的 256 仍是文字；要到 282 才再切 */
    expect(nextIconMode(256, avail, false)).toBe(false)
    expect(nextIconMode(281, avail, false)).toBe(false)
    expect(nextIconMode(282, avail, false)).toBe(true)
  })

  it('量不出来时保持现状（不拿 0 / NaN 改档）', () => {
    expect(nextIconMode(Number.NaN, 300, false)).toBe(false)
    expect(nextIconMode(300, Number.NaN, true)).toBe(true)
    expect(nextIconMode(300, 0, true)).toBe(true)
    expect(nextIconMode(300, -1, false)).toBe(false)
  })
})
