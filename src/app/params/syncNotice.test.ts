import { describe, expect, it } from 'vitest'

import { syncBannerAllowed, syncDismissKey } from './syncNotice'

describe('syncDismissKey —— 忽略键按预设身份隔离', () => {
  it('不同预设同一云端版 ⇒ 两条不同的键', () => {
    const a = syncDismissKey({ identityId: 'pid_a' }, '0.0.20.8')
    const b = syncDismissKey({ identityId: 'pid_b' }, '0.0.20.8')
    expect(a).not.toBe(b)
  })

  it('同一预设同一云端版 ⇒ 同一条键', () => {
    expect(syncDismissKey({ identityId: 'pid_a' }, '0.0.20.8')).toBe(
      syncDismissKey({ identityId: 'pid_a' }, '0.0.20.8'),
    )
  })

  it('同一预设云端换版 ⇒ 键变化，忽略自动失效', () => {
    expect(syncDismissKey({ identityId: 'pid_a' }, '0.0.20.8')).not.toBe(
      syncDismissKey({ identityId: 'pid_a' }, '0.0.20.9'),
    )
  })

  it('缺身份时按 contentId，再缺按 path 兜底', () => {
    expect(syncDismissKey({ contentId: 'sha_a', path: 'a.toml' }, 'r')).toBe(
      syncDismissKey({ contentId: 'sha_a', path: 'b.toml' }, 'r'),
    )
    expect(syncDismissKey({ path: 'a.toml' }, 'r')).not.toBe(
      syncDismissKey({ path: 'b.toml' }, 'r'),
    )
  })
})

describe('syncBannerAllowed —— 暂停 / 独立不显示横幅', () => {
  it('未带绑定信息或 following ⇒ 显示', () => {
    expect(syncBannerAllowed({})).toBe(true)
    expect(syncBannerAllowed({ updateBinding: 'following' })).toBe(true)
  })

  it('paused / detached / 已脱离来源 ⇒ 不显示', () => {
    expect(syncBannerAllowed({ updateBinding: 'paused' })).toBe(false)
    expect(syncBannerAllowed({ updateBinding: 'detached' })).toBe(false)
    expect(syncBannerAllowed({ originDetached: true })).toBe(false)
  })
})
