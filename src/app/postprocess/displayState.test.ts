import { describe, expect, it } from 'vitest'

import {
  chipVisible,
  displayReducer,
  initialDisplayState,
  isParked,
  screenHidden,
  type PostProcessDisplayState,
} from './displayState'

const apply = (state: PostProcessDisplayState, ...actions: Parameters<typeof displayReducer>[1][]) =>
  actions.reduce(displayReducer, state)

describe('后处理显示状态机', () => {
  it('收起起手只让 morph 替身出现，落位后真胶囊接管', () => {
    const collapsing = displayReducer(initialDisplayState, { type: 'collapse', target: 'background' })
    expect(screenHidden(collapsing, false)).toBe(false)
    expect(chipVisible(collapsing, false)).toBe(false)

    const background = displayReducer(collapsing, { type: 'settle' })
    expect(background.phase).toBe('background')
    expect(screenHidden(background, false)).toBe(true)
    expect(chipVisible(background, false)).toBe(true)
  })

  it('收起动画期间结果到达：胶囊不消失，落位后带 60 秒', () => {
    const s = apply(
      initialDisplayState,
      { type: 'collapse', target: 'background' },
      { type: 'finish', now: 1000, silent: false },
    )
    expect(s.quietUntil).toBe(61_000)
    /* 这段时间只画 morph 替身，真胶囊还没接管 */
    expect(chipVisible(s, false)).toBe(false)

    const settled = displayReducer(s, { type: 'settle' })
    expect(settled.phase).toBe('background')
    expect(chipVisible(settled, false)).toBe(true)
  })

  it('结果态展开再收起：停驻意图保留，胶囊不消失', () => {
    const parked = apply(
      initialDisplayState,
      { type: 'finish', now: 1000, silent: false },
      { type: 'collapse', target: 'parked' },
      { type: 'settle' },
    )
    expect(parked.phase).toBe('parked')
    expect(isParked(parked)).toBe(true)

    const reopened = displayReducer(parked, { type: 'reopen' })
    expect(reopened.phase).toBe('foreground')
    expect(chipVisible(reopened, false)).toBe(false)
    expect(isParked(reopened)).toBe(true)

    const collapsedAgain = apply(
      reopened,
      { type: 'collapse', target: 'parked' },
      { type: 'settle' },
    )
    expect(collapsedAgain.phase).toBe('parked')
    expect(chipVisible(collapsedAgain, false)).toBe(true)
  })

  it('失败结论把收起/停驻的框拉回前台，用户主动关闭除外', () => {
    const parked = apply(
      initialDisplayState,
      { type: 'finish', now: 1000, silent: false },
      { type: 'collapse', target: 'parked' },
      { type: 'settle' },
    )
    const failed = displayReducer(parked, {
      type: 'finish',
      now: 2000,
      silent: false,
      failure: true,
    })
    expect(failed.phase).toBe('foreground')
    expect(screenHidden(failed, false)).toBe(false)

    const background = apply(
      initialDisplayState,
      { type: 'collapse', target: 'background' },
      { type: 'settle' },
    )
    const failedBg = displayReducer(background, {
      type: 'finish',
      now: 2000,
      silent: false,
      failure: true,
    })
    expect(failedBg.phase).toBe('foreground')

    const closed = apply(
      initialDisplayState,
      { type: 'collapse', target: 'closed' },
      { type: 'settle' },
      { type: 'finish', now: 2000, silent: false, failure: true },
    )
    expect(closed.phase).toBe('closed')
  })

  it('真关闭后不再显示胶囊；问句期间胶囊让位', () => {
    const closing = displayReducer(initialDisplayState, { type: 'collapse', target: 'closed' })
    expect(chipVisible(closing, false)).toBe(false)

    const closed = apply(
      initialDisplayState,
      { type: 'collapse', target: 'closed' },
      { type: 'finish', now: 1000, silent: false },
      { type: 'settle' },
    )
    expect(closed.phase).toBe('closed')
    expect(chipVisible(closed, false)).toBe(false)

    const running = apply(initialDisplayState, { type: 'collapse', target: 'background' })
    expect(chipVisible(running, true)).toBe(false)
    expect(screenHidden(running, true)).toBe(false)
  })
})
