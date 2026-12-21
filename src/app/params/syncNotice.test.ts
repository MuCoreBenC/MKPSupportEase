import { describe, expect, it } from 'vitest'

import {
  syncBannerAllowed,
  syncDismissKey,
  syncDirtyCount,
  syncMoreRow,
  syncUndecidedCount,
} from './syncNotice'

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

describe('syncDirtyCount —— 待保存数把 settle 表态算进去', () => {
  it.each([
    { decided: 0, settle: false, want: 0 },
    { decided: 0, settle: true, want: 1 },
    { decided: 2, settle: false, want: 2 },
    { decided: 2, settle: true, want: 3 },
  ])('decided=$decided settle=$settle ⇒ $want', ({ decided, settle, want }) => {
    expect(syncDirtyCount(decided, settle)).toBe(want)
  })
})

describe('syncUndecidedCount —— settle 不占待处理名额', () => {
  it.each([
    { pending: 3, decided: 0, want: 3 },
    { pending: 3, decided: 2, want: 1 },
    { pending: 0, decided: 0, want: 0 },
    { pending: 1, decided: 2, want: 0 },
  ])('pending=$pending decided=$decided ⇒ $want', ({ pending, decided, want }) => {
    expect(syncUndecidedCount(pending, decided)).toBe(want)
  })
})

describe('syncMoreRow —— 「更多」底行入口', () => {
  const base = {
    dismissed: false,
    pendingCount: 0,
    syncNeedsFetch: false,
    syncHandled: 0,
    versionAdvanced: false,
    cloudReady: false,
  }

  it.each([
    {
      name: '0 项、云端版本前进且正文在手 ⇒ 待应用入口',
      input: { ...base, versionAdvanced: true, cloudReady: true },
      want: 'review-unsettled',
    },
    {
      name: '0 项、已点应用本版但未保存 ⇒ 仍保留待应用入口',
      input: { ...base, versionAdvanced: true, cloudReady: true, syncHandled: 0 },
      want: 'review-unsettled',
    },
    {
      name: '0 项、已处理完（水位已推进）⇒ 查看入口',
      input: { ...base, syncHandled: 2 },
      want: 'review',
    },
    {
      name: '0 项、云端版本仍前进且有已处理条目 ⇒ 待应用优先',
      input: { ...base, versionAdvanced: true, cloudReady: true, syncHandled: 2 },
      want: 'review-unsettled',
    },
    {
      name: '有待选且横幅被忽略 ⇒ 恢复入口',
      input: { ...base, dismissed: true, pendingCount: 2 },
      want: 'restore',
    },
    {
      name: '0 项且正文未取回、横幅被忽略 ⇒ 恢复入口',
      input: { ...base, dismissed: true, syncNeedsFetch: true },
      want: 'restore',
    },
    {
      name: '0 项、未取回正文、横幅未忽略 ⇒ 不显示（顶部横幅在）',
      input: { ...base, versionAdvanced: true, syncNeedsFetch: true },
      want: null,
    },
    {
      name: '0 项、无云端更新 ⇒ 不显示',
      input: { ...base },
      want: null,
    },
    {
      name: '0 项、有待选但未忽略 ⇒ 不显示（顶部横幅在）',
      input: { ...base, pendingCount: 1 },
      want: null,
    },
  ])('$name', ({ input, want }) => {
    expect(syncMoreRow(input)).toBe(want)
  })
})
