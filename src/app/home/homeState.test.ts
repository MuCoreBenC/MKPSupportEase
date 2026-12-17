import { describe, expect, it } from 'vitest'

import { deriveHomeView, type HomeFacts } from './homeState'

const MKP = 'A1-fast.toml'
const BBS = 'SupportEASE A1 0.4 0.20.json'

function facts(over: Partial<HomeFacts> = {}): HomeFacts {
  return {
    files: [
      { kind: 'mkp_preset', fileName: MKP },
      { kind: 'bbs_config', fileName: BBS },
    ],
    problems: [],
    presetFileName: MKP,
    downloaded: new Set([MKP]),
    stale: new Set<string>(),
    localTwin: false,
    comboApplied: false,
    selectedCustom: false,
    hasPicked: false,
    inUseStatus: false,
    applying: false,
    failedNames: new Set<string>(),
    ...over,
  }
}

describe('首页状态机', () => {
  it('缺配套 ⇒ 下载并使用，待下清单只列缺的那份', () => {
    const v = deriveHomeView(facts())
    expect(v.action).toEqual({ key: 'home.action.downloadUse', disabled: false, mode: 'current' })
    expect(v.todo).toEqual([BBS])
    expect(v.companions).toEqual([{ fileName: BBS, state: 'missing' }])
  })

  it('失败只标那一行，按钮仍是下载并使用，那份仍在待下清单里', () => {
    const v = deriveHomeView(facts({ failedNames: new Set([BBS]) }))
    expect(v.action.key).toBe('home.action.downloadUse')
    expect(v.companions[0].state).toBe('failed')
    expect(v.todo).toContain(BBS)
  })

  it('MKP 失败 ⇒ 失败且禁用，不许「使用」', () => {
    const v = deriveHomeView(facts({ failedNames: new Set([MKP]) }))
    expect(v.action).toEqual({ key: 'home.action.failed', disabled: true, mode: 'none' })
    expect(v.presetFileState).toBe('failed')
  })

  it('漂 ⇒ 更新并使用', () => {
    const v = deriveHomeView(
      facts({ downloaded: new Set([MKP, BBS]), stale: new Set([BBS]) }),
    )
    expect(v.action.key).toBe('home.action.updateUse')
    expect(v.todo).toEqual([BBS])
  })

  it('全齐且有本机副本 ⇒ 使用，动作是 copy', () => {
    const v = deriveHomeView(facts({ downloaded: new Set([MKP, BBS]), localTwin: true }))
    expect(v.action).toEqual({ key: 'home.action.use', disabled: false, mode: 'copy' })
    expect(v.todo).toEqual([])
  })

  it('全齐但没本机副本 ⇒ 使用，动作是 current', () => {
    const v = deriveHomeView(facts({ downloaded: new Set([MKP, BBS]) }))
    expect(v.action.mode).toBe('current')
  })

  it('正在使用中 ⇒ 定格禁用，缺口不翻盘', () => {
    const v = deriveHomeView(facts({ comboApplied: true }))
    expect(v.action).toEqual({ key: 'home.action.inUse', disabled: true, mode: 'none' })
  })

  it('选中另一份副本 ⇒ 使用那份，不认套餐缺口', () => {
    const v = deriveHomeView(facts({ selectedCustom: true, hasPicked: true }))
    expect(v.action).toEqual({ key: 'home.action.use', disabled: false, mode: 'picked' })
  })

  it('判不了 / 套餐不完整 ⇒ 禁用，不滑进「使用」', () => {
    expect(deriveHomeView(facts({ downloaded: null })).action).toEqual({
      key: 'home.action.loading',
      disabled: true,
      mode: 'none',
    })
    expect(deriveHomeView(facts({ problems: ['没有配套餐'] })).action.key).toBe(
      'home.action.planMissing',
    )
  })
})
