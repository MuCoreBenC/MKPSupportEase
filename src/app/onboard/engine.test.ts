/*
 * 引导状态机与摆位的判据（纯函数）。
 *
 * 渲染层（`TourLayer`）不在这里 —— 它靠真机看；这里钉住的是"走一步 / 走完 / 关掉再开"
 * 与"提示摆在目标的哪一边、会不会出视口"这两件事。
 */
import { describe, expect, it } from 'vitest'

import {
  EMPTY_PROGRESS,
  advance,
  finish,
  isRunning,
  normalizeProgress,
  progressIn,
  stepAt,
  withProgress,
} from './engine'
import { TIP_GAP, clampToView, parseRadius, placeTip, ringRadius } from './placement'
import { TOURS } from './tours'

const VIEW = { width: 1080, height: 628 }
const TIP = { width: 232, height: 64 }

describe('normalizeProgress', () => {
  it('没存过 / 读坏 = 还没开始', () => {
    expect(normalizeProgress(undefined, 3)).toEqual(EMPTY_PROGRESS)
    expect(normalizeProgress('nope', 3)).toEqual(EMPTY_PROGRESS)
    expect(normalizeProgress({ step: 'two' }, 3)).toEqual(EMPTY_PROGRESS)
  })

  it('越界回到第一步（坏值不该把引导永久关掉）', () => {
    expect(normalizeProgress({ step: 9, done: false }, 3)).toEqual(EMPTY_PROGRESS)
    expect(normalizeProgress({ step: -1, done: false }, 3)).toEqual(EMPTY_PROGRESS)
  })

  it('合法的步骤原样保留', () => {
    expect(normalizeProgress({ step: 2, done: false }, 3)).toEqual({ step: 2, done: false })
  })
})

describe('advance / finish', () => {
  it('一步一步推到走完', () => {
    expect(advance(EMPTY_PROGRESS, 3)).toEqual({ step: 1, done: false })
    expect(advance({ step: 1, done: false }, 3)).toEqual({ step: 2, done: false })
    expect(advance({ step: 2, done: false }, 3)).toEqual({ step: 0, done: true })
  })

  it('跳过 = 走完', () => {
    expect(finish()).toEqual({ step: 0, done: true })
  })

  it('走完之后没有再"当前这一步"', () => {
    const tour = TOURS[0]!
    expect(stepAt(tour, { step: 0, done: true })).toBeNull()
  })
})

describe('isRunning', () => {
  it('开关开着且没走完才算在跑', () => {
    expect(isRunning(EMPTY_PROGRESS, true)).toBe(true)
    expect(isRunning(EMPTY_PROGRESS, false)).toBe(false)
    expect(isRunning(finish(), true)).toBe(false)
  })
})

describe('进度表', () => {
  it('一趟写回不动别趟', () => {
    const map = withProgress({ a: { step: 1, done: false } }, 'b', { step: 0, done: true })
    expect(map.a).toEqual({ step: 1, done: false })
    expect(map.b).toEqual({ step: 0, done: true })
    expect(progressIn(map, 'a', 3)).toEqual({ step: 1, done: false })
  })

  it('表里没有 / 越界 = 还没开始', () => {
    expect(progressIn({}, 'calib-model', 3)).toEqual(EMPTY_PROGRESS)
    expect(progressIn({ 'calib-model': { step: 7, done: false } }, 'calib-model', 3)).toEqual(
      EMPTY_PROGRESS,
    )
  })
})

describe('placeTip', () => {
  it('右边放得下就贴右边', () => {
    const at = placeTip({ left: 100, top: 100, width: 80, height: 24 }, TIP, VIEW)
    expect(at.side).toBe('right')
    expect(at.left).toBe(100 + 80 + TIP_GAP)
    expect(at.top).toBe(100 + 12 - 32)
  })

  it('右边放不下翻到左边', () => {
    const at = placeTip({ left: 900, top: 100, width: 80, height: 24 }, TIP, VIEW)
    expect(at.side).toBe('left')
    expect(at.left).toBe(900 - TIP_GAP - TIP.width)
  })

  it('左右都挤就往下摆', () => {
    const at = placeTip({ left: 40, top: 100, width: 1000, height: 24 }, TIP, VIEW)
    expect(at.side).toBe('bottom')
  })

  it('夹回视口：贴着屏幕下沿也不出界', () => {
    const at = clampToView(
      placeTip({ left: 400, top: 600, width: 100, height: 20 }, TIP, VIEW),
      TIP,
      VIEW,
    )
    expect(at.top).toBeGreaterThanOrEqual(8)
    expect(at.top + TIP.height).toBeLessThanOrEqual(VIEW.height - 8)
  })
})

describe('ringRadius（描边跟随控件自身形状）', () => {
  it('圆角矩形按自身圆角 + 外扩：下拉框 r-sm 8px → 12px', () => {
    expect(parseRadius('8px')).toBe(8)
    expect(ringRadius(parseRadius('8px'), 32)).toBe(12)
    expect(ringRadius(parseRadius('12px'), 40)).toBe(16)
  })

  it('胶囊按钮（999px / 50%）按半高 + 外扩成全圆', () => {
    expect(ringRadius(parseRadius('999px'), 34)).toBe(21)
    expect(ringRadius(parseRadius('50%'), 36)).toBe(22)
  })

  it('读不到 / 无圆角不崩，只留外扩', () => {
    expect(parseRadius('')).toBe(0)
    expect(parseRadius('0px')).toBe(0)
    expect(ringRadius(0, 34)).toBe(4)
  })
})
