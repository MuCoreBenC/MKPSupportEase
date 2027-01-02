import { describe, expect, it } from 'vitest'
import type {
  CompatSegmentVerdict,
  CompatVerdict,
  LocalSituation,
  PresetCompatSnapshot,
} from '../../api/contract'
import { zhCN } from '../../i18n/zh-CN'
import type { StringKey, Tr, Vars } from '../../i18n'
import {
  compatOfVerdict,
  detailModelOf,
  hasLocalCompatSituation,
  localVersionLabelOf,
  rangeText,
  requirementTextOf,
  type DetailInput,
} from './presetDetailModel'

/* 断言锁的是中文口径 → 用中文表的 tr（CJK 闸对本文件已关，这里只是取值） */
const tr: Tr = ((key: StringKey, vars?: Vars): string => {
  let s: string = zhCN[key]
  if (vars !== undefined) {
    for (const [k, v] of Object.entries(vars)) s = s.split(`{${k}}`).join(String(v))
  }
  return s
}) as Tr

describe('localVersionLabelOf', () => {
  it('开发快照没有发布版本时给快照标签，不伪造版本号', () => {
    expect(
      localVersionLabelOf(null, 'dev-rev-03c5119babaec4d', 'mkp-dev'),
    ).toEqual({ key: 'presets.table.detail.devSnapshot', params: { sha: '03c5119' } })
    expect(localVersionLabelOf(null, null, 'mkp-dev')).toBeNull()
    expect(localVersionLabelOf('0.0.20.8', 'dev-rev-03c5119babaec4d', 'mkp-dev')).toBeNull()
    expect(localVersionLabelOf(null, null, null)).toBeNull()
  })
})

function snapshot(over: Partial<PresetCompatSnapshot> = {}): PresetCompatSnapshot {
  return {
    declaredFrom: 'catalogRule',
    contractHash: 'h',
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

function seg(over: Partial<CompatSegmentVerdict> = {}): CompatSegmentVerdict {
  return { pass: true, reason: null, missing: [], ...over }
}

function verdict(over: Partial<CompatVerdict> = {}): CompatVerdict {
  return {
    version: seg(),
    schema: seg(),
    capability: seg(),
    field: seg(),
    compatible: true,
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
    compat: verdict(),
    missing: [],
    ...over,
  }
}

function input(over: Partial<DetailInput> = {}): DetailInput {
  return {
    tr,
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

describe('兼容只翻后端四段结论', () => {
  it('后端说兼容 ⇒ compatible', () => {
    const m = detailModelOf(input())
    expect(m.compat.state).toBe('compatible')
    expect(m.compat.blockedBy).toBeNull()
    expect(m.compat.missing).toEqual([])
  })

  it('版本段不通过 ⇒ incompatible，卡在 version', () => {
    const v = verdict({
      version: seg({ pass: false, reason: 'outOfRange' }),
      compatible: false,
    })
    const m = detailModelOf(input({ situation: situation({ compat: v }) }))
    expect(m.compat.state).toBe('incompatible')
    expect(m.compat.blockedBy).toBe('version')
  })

  it('结构段缺字段 ⇒ 指出缺哪个字段', () => {
    const v = verdict({
      field: seg({ pass: false, reason: 'missingField', missing: ['compatProbeD'] }),
      compatible: false,
    })
    expect(compatOfVerdict(v)).toEqual({
      state: 'incompatible',
      blockedBy: 'field',
      missing: ['compatProbeD'],
    })
  })

  it('缺能力 / schema 不支持各指各的段', () => {
    expect(
      compatOfVerdict(
        verdict({
          capability: seg({ pass: false, reason: 'missingCapability', missing: ['glue'] }),
          compatible: false,
        }),
      ).blockedBy,
    ).toBe('capability')
    expect(
      compatOfVerdict(
        verdict({
          schema: seg({ pass: false, reason: 'unsupportedSchema', missing: ['3'] }),
          compatible: false,
        }),
      ).blockedBy,
    ).toBe('schema')
  })

  it('判不了（compatible=null）或旧后端没给 ⇒ unknown，不显示兼容', () => {
    expect(compatOfVerdict(verdict({ compatible: null })).state).toBe('unknown')
    expect(compatOfVerdict(null).state).toBe('unknown')
    expect(compatOfVerdict(undefined).state).toBe('unknown')
  })

  it('升级后换一份 verdict ⇒ 只改兼容结论，快照与下载记录不动', () => {
    const snapshot0 = snapshot()
    const before = detailModelOf(input({ situation: situation({ compat: verdict() }) }))
    const after = detailModelOf(
      input({
        situation: situation({
          compatibility: snapshot0,
          compat: verdict({
            capability: seg({ pass: false, reason: 'missingCapability', missing: ['glue'] }),
            compatible: false,
          }),
        }),
      }),
    )
    expect(before.compat.state).toBe('compatible')
    expect(after.compat.state).toBe('incompatible')
    expect(after.local.clientVersion).toBe(before.local.clientVersion)
    expect(after.diagnostics.recordId).toBe(before.diagnostics.recordId)
  })

  it('区间显示成闭区间；预览上界保留完整版本', () => {
    expect(rangeText(tr, snapshot())).toBe('0.0.6 ～ 0.0.21')
    expect(rangeText(tr, snapshot({ maxClientExclusive: null }))).toBe('0.0.6 起')
    expect(rangeText(tr, snapshot({ maxClientExclusive: '0.0.20-preview.9' }))).toBe(
      '0.0.6 ～ 0.0.20-preview.9',
    )
    expect(rangeText(tr, null)).toBeNull()
  })

  it('兼容性要求完整显示 prerelease 版本', () => {
    expect(
      requirementTextOf({
        minClient: '0.0.20-preview.7',
        maxClientExclusive: '0.0.20-preview.9',
        targets: [],
      }),
    ).toBe('0.0.20-preview.7 ～ 0.0.20-preview.9')
    expect(
      requirementTextOf({
        minClient: null,
        maxClientExclusive: null,
        targets: ['0.0.20-preview.7', '0.0.20-preview.8'],
      }),
    ).toBe('0.0.20-preview.7 / 0.0.20-preview.8')
  })
})

describe('本地兼容判定展示门槛', () => {
  it('未下载的云端行没有 situation，不画三行', () => {
    expect(hasLocalCompatSituation(undefined)).toBe(false)
    expect(hasLocalCompatSituation(null)).toBe(false)
    expect(hasLocalCompatSituation({} as LocalSituation)).toBe(true)
  })
})
