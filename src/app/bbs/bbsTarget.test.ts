import { describe, expect, it } from 'vitest'

import { MODEL_ALL, resolveBbsTarget, type BbsTargetPick } from './bbsSource'

describe('BBS 机型档位派生', () => {
  it('没选过且预设带 target ⇒ 跟预设走', () => {
    expect(resolveBbsTarget(null, 'k1', 'A1|0.4')).toBe('A1|0.4')
  })

  it('没选过且预设没有 target ⇒ 全部', () => {
    expect(resolveBbsTarget(null, 'k1', undefined)).toBe(MODEL_ALL)
  })

  it('用户在当前预设下选过 ⇒ 用用户的选择', () => {
    const pick: BbsTargetPick = { key: 'k1', target: 'H2D|0.4' }
    expect(resolveBbsTarget(pick, 'k1', 'A1|0.4')).toBe('H2D|0.4')
  })

  it('换了预设 ⇒ 旧预设下的选择不再生效，自动跟新预设的 target', () => {
    const pick: BbsTargetPick = { key: 'k1', target: 'H2D|0.4' }
    expect(resolveBbsTarget(pick, 'k2', 'A1|0.4')).toBe('A1|0.4')
  })
})
