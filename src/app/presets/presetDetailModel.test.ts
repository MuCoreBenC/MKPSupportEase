import { describe, expect, it } from 'vitest'
import type { LocalSituation, PresetCompatSnapshot } from '../../api/contract'
import {
  compatOf,
  compareClientVersions,
  detailModelOf,
  rangeText,
  type DetailInput,
} from './presetDetailModel'

function snapshot(over: Partial<PresetCompatSnapshot> = {}): PresetCompatSnapshot {
  return {
    schemaVersion: 3,
    requiredCapabilities: [],
    minClient: '0.0.6',
    maxClientExclusive: '0.0.22',
    targetClientVersions: [],
    requiredFields: [],
    signature: 'sig',
    ...over,
  }
}

function situation(over: Partial<LocalSituation> = {}): LocalSituation {
  return {
    presetVersion: '0.0.20.8',
    clientVersion: '0.0.20-preview.6',
    clientBuildKind: 'dev',
    downloadedUnix: 1765700000,
    firstDownloadedUnix: 1765600000,
    contentModified: false,
    recordId: 'rec-1',
    compatibility: snapshot(),
    missing: [],
    ...over,
  }
}

function input(over: Partial<DetailInput> = {}): DetailInput {
  return {
    fileName: 'A1_MINI-compat-delbc.toml',
    badge: '有新版本',
    situation: situation(),
    currentReleaseVersion: '0.0.20.9',
    downloadableVersion: '0.0.20.8',
    cloudChannel: 'development',
    cloudPublishedAt: '2026-12-14T14:32:00Z',
    clientVersion: '0.0.21',
    pageClientRange: '0.0.6 ～ 0.0.20',
    updateState: '有新版本',
    sourceRef: 'gitee#o/r@feat/x',
    catalogId: 'support-ease',
    revision: 'abc123',
    sha8: 'deadbeef',
    ...over,
  }
}

describe('本地与云端同一套详情', () => {
  it('三段同时给出，各说一件事', () => {
    const m = detailModelOf(input())
    expect(m.header.presetVersion).toBe('0.0.20.8')
    expect(m.local.currentVersion).toBe('0.0.20.8')
    expect(m.local.clientVersion).toBe('0.0.20-preview.6')
    expect(m.local.clientBuildKind).toBe('dev')
    expect(m.cloud.latestVersion).toBe('0.0.20.9')
    expect(m.cloud.downloadableVersion).toBe('0.0.20.8')
    expect(m.local.fileState).toBe('unmodified')
  })

  it('客户端升级不改「下载客户端」，也不改本地版本', () => {
    /* 同一个 situation，当前客户端从 0.0.20-preview.6 升到 0.0.21 */
    const before = detailModelOf(input({ clientVersion: '0.0.20-preview.6' }))
    const after = detailModelOf(input({ clientVersion: '0.0.21' }))
    expect(after.local.clientVersion).toBe(before.local.clientVersion)
    expect(after.local.currentVersion).toBe(before.local.currentVersion)
    expect(after.compat.clientVersion).toBe('0.0.21')
  })

  it('有新版本与「当前版本兼容」可以同时成立', () => {
    const m = detailModelOf(input())
    expect(m.cloud.updateState).toBe('有新版本')
    expect(m.compat.state).toBe('compatible')
  })

  it('正文改过只说文件状态，不动下载记录', () => {
    const m = detailModelOf(input({ situation: situation({ contentModified: true }) }))
    expect(m.local.fileState).toBe('modified')
    expect(m.local.clientVersion).toBe('0.0.20-preview.6')
    expect(m.local.currentVersion).toBe('0.0.20.8')
  })

  it('记录缺失时列清单，不编下载客户端', () => {
    const m = detailModelOf(input({ situation: undefined }))
    expect(m.local.clientVersion).toBeNull()
    expect(m.local.clientBuildKind).toBeNull()
    expect(m.local.fileState).toBe('unknown')
    expect(m.missing).toContain('clientVersion')
    expect(m.missing).toContain('downloadRecord')
    expect(m.compat.state).toBe('unknown')
  })
})

describe('兼容只看本份快照', () => {
  it('超出本份的适用区间 ⇒ 需更新客户端', () => {
    const m = detailModelOf(
      input({
        situation: situation({ compatibility: snapshot({ maxClientExclusive: '0.0.21' }) }),
        clientVersion: '0.0.21',
      }),
    )
    expect(m.compat.state).toBe('needsClient')
    expect(m.compat.blockedBy).toBe('clientRange')
  })

  it('精确名单不含当前客户端 ⇒ 需更新客户端', () => {
    expect(
      compatOf(snapshot({ targetClientVersions: ['0.0.22'] }), '0.0.21').state,
    ).toBe('needsClient')
  })

  it('没有快照就不判兼容', () => {
    expect(compatOf(null, '0.0.21').state).toBe('unknown')
  })

  it('区间显示成闭区间', () => {
    expect(rangeText(snapshot())).toBe('0.0.6 ～ 0.0.21')
    expect(rangeText(snapshot({ maxClientExclusive: null }))).toBe('0.0.6 起')
    expect(rangeText(null)).toBeNull()
  })
})

describe('客户端版本比较矩阵', () => {
  it('主段递增', () => {
    expect(compareClientVersions('0.0.21', '0.0.20')).toBe(1)
  })
  it('预发布小于同号正式', () => {
    expect(compareClientVersions('0.0.20-preview.8', '0.0.20')).toBe(-1)
    expect(compareClientVersions('0.0.20', '0.0.20-preview.8')).toBe(1)
  })
  it('预发布之间按号', () => {
    expect(compareClientVersions('0.0.20-preview.9', '0.0.20-preview.6')).toBe(1)
  })
  it('新增客户端版本段不影响旧区间判断', () => {
    expect(compareClientVersions('0.0.21.1', '0.0.21')).toBeNull()
  })
})
