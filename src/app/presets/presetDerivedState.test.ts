import { describe, expect, it } from 'vitest'
import type { AssetResolution } from '../../api/contract'
import type { PresetTableRow } from './presetTree'
import {
  deriveHistoryReleaseStateOf,
  derivePresetActionOf,
  derivePresetStateOf,
} from './presetDerivedState'

const tr = ((key: string) => key) as never
const row = (extra: Record<string, unknown>): PresetTableRow =>
  ({
    rowKey: 'test',
    fileName: 'A1_MINI-compat.toml',
    kind: 'mkp_preset',
    scope: 'local',
    origin: 'local',
    live: false,
    applied: false,
    originText: '本地',
    versions: [],
    versionIds: [],
    machineId: 'A1 mini',
    versionId: 'COMPAT',
    ownMachineId: 'A1 mini',
    ownVersionId: 'COMPAT',
    localState: undefined,
    presetState: undefined,
    basedOn: 'outdated',
    ...extra,
  }) as unknown as PresetTableRow

describe('预设统一动作派生', () => {
  it('P7 被 V8 阻塞时只停操作，更新状态仍是旧版可更新', () => {
    const facts = derivePresetActionOf(
      row({
        scope: 'cloud',
        origin: 'preset',
        localState: 'stale',
        basedOn: 'outdated',
        basedOnFacts: { sourceReleaseVersion: '0.0.20.7' },
        fallbackBlockedBy: '0.0.20.8',
        downloadableVersion: '0.0.20.7',
        localSituation: {
          presetVersion: '0.0.20.6',
          clientVersion: '0.0.20-preview.6',
          clientBuildKind: 'dev',
          downloadedUnix: 1,
          firstDownloadedUnix: 1,
          contentModified: false,
          recordId: 'r1',
          compatibility: null,
          missing: [],
        },
      }),
      false,
    )
    expect(facts.action).toBe('none')
    expect(facts.needsUpdate).toBe(false)
    expect(facts.updateModel.state.kind).toBe('blocked')
    expect(facts.updateModel.action).toEqual({ kind: 'download-compatible', version: '0.0.20.7' })
    expect(facts.status.text).toBe('presets.tree.cloudLocal.blocked')
    expect(facts.status.why?.params?.blocked).toBe('0.0.20.8')
  })

  it('P8 解析不再回落后，同一份 V7 恢复更新', () => {
    const facts = derivePresetActionOf(
      row({
        scope: 'cloud',
        origin: 'preset',
        localState: 'stale',
        basedOn: 'outdated',
        basedOnFacts: { sourceReleaseVersion: '0.0.20.7' },
        fallbackBlockedBy: null,
      }),
      false,
    )
    expect(facts.action).toBe('update')
    expect(facts.needsUpdate).toBe(true)
    expect(facts.status.text).toBe('presets.tree.cloudLocal.stale')
  })

  it('切片器云端较旧时任何入口都不给更新', () => {
    const facts = derivePresetActionOf(
      row({
        kind: 'bbs_profile',
        scope: 'cloud',
        origin: 'asset',
        basedOn: 'newer',
        presetState: 'old',
        downloaded: true,
      }),
      false,
    )
    expect(facts.action).toBe('none')
    expect(facts.cloudIsOlder).toBe(true)
    expect(facts.needsUpdate).toBe(false)
  })

  it('有更新且兼容：State=available，Action=update', () => {
    const facts = derivePresetActionOf(
      row({
        scope: 'cloud',
        origin: 'preset',
        localState: 'stale',
        basedOn: 'outdated',
        currentReleaseVersion: '0.0.20.8',
        latestVersion: '0.0.20.8',
        lastCompatibleVersion: '0.0.20.8',
        latestCompat: 'Compatible',
        downloadableVersion: '0.0.20.8',
      }),
      false,
      '0.0.20-preview.8',
    )
    expect(facts.updateModel.state).toEqual({ kind: 'available', latestVersion: '0.0.20.8' })
    expect(facts.updateModel.action).toEqual({ kind: 'update', version: '0.0.20.8' })
    expect(facts.status.text).toBe('presets.tree.cloudLocal.stale')
    expect(facts.needsUpdate).toBe(true)
  })

  it('有更新但不兼容且有最后兼容版：State=blocked，提供下载兼容版本', () => {
    const facts = derivePresetActionOf(
      row({
        scope: 'cloud',
        origin: 'preset',
        localState: 'stale',
        basedOn: 'outdated',
        currentReleaseVersion: '0.0.20.8',
        latestVersion: '0.0.20.8',
        lastCompatibleVersion: '0.0.20.6',
        latestCompat: 'OutOfClientRange',
        downloadableVersion: '0.0.20.6',
        blockedMinClient: '0.0.20-preview.7',
        blockedMaxClientExclusive: '0.0.20-preview.9',
        blockedTargets: ['0.0.20-preview.7', '0.0.20-preview.8'],
        localSituation: {
          presetVersion: '0.0.20.5',
          clientVersion: '0.0.20-preview.6',
          clientBuildKind: 'dev',
          downloadedUnix: 1,
          firstDownloadedUnix: 1,
          contentModified: false,
          recordId: 'r1',
          compatibility: null,
          missing: [],
        },
      }),
      false,
      '0.0.20-preview.6',
    )
    expect(facts.updateModel.state.kind).toBe('blocked')
    if (facts.updateModel.state.kind === 'blocked') {
      expect(facts.updateModel.state.latestVersion).toBe('0.0.20.8')
      expect(facts.updateModel.state.lastCompatibleVersion).toBe('0.0.20.6')
      expect(facts.updateModel.state.reason).toBe('version-range')
      expect(facts.updateModel.state.requirement.minClient).toBe('0.0.20-preview.7')
    }
    expect(facts.updateModel.action).toEqual({ kind: 'download-compatible', version: '0.0.20.6' })
    expect(facts.status.text).toBe('presets.tree.cloudLocal.blocked')
    expect(facts.needsUpdate).toBe(false)
  })

  it('本地已是最后兼容版本：不提供更新到兼容版本入口', () => {
    const facts = derivePresetActionOf(
      row({
        scope: 'cloud',
        origin: 'preset',
        localState: 'stale',
        basedOn: 'outdated',
        currentReleaseVersion: '0.0.20.8',
        latestVersion: '0.0.20.8',
        lastCompatibleVersion: '0.0.20.6',
        latestCompat: 'OutOfClientRange',
        downloadableVersion: '0.0.20.6',
        localSituation: {
          presetVersion: '0.0.20.6',
          clientVersion: '0.0.20-preview.6',
          clientBuildKind: 'dev',
          downloadedUnix: 1,
          firstDownloadedUnix: 1,
          contentModified: false,
          recordId: 'r1',
          compatibility: null,
          missing: [],
        },
      }),
      false,
      '0.0.20-preview.6',
    )
    expect(facts.updateModel.state.kind).toBe('blocked')
    expect(facts.updateModel.action).toEqual({ kind: 'disabled', reason: 'version-range' })
    expect(facts.status.text).toBe('presets.tree.cloudLocal.blocked')
  })

  it('本地高于最后兼容版本或版本未知：不提供更新到兼容版本入口', () => {
    const base = {
      scope: 'cloud',
      origin: 'preset',
      localState: 'stale',
      basedOn: 'outdated',
      currentReleaseVersion: '0.0.20.8',
      latestVersion: '0.0.20.8',
      lastCompatibleVersion: '0.0.20.6',
      latestCompat: 'OutOfClientRange',
      downloadableVersion: '0.0.20.6',
    }
    const higher = derivePresetActionOf(
      row({
        ...base,
        localSituation: {
          presetVersion: '0.0.20.7',
          clientVersion: '0.0.20-preview.6',
          clientBuildKind: 'dev',
          downloadedUnix: 1,
          firstDownloadedUnix: 1,
          contentModified: false,
          recordId: 'r1',
          compatibility: null,
          missing: [],
        },
      }),
      false,
      '0.0.20-preview.6',
    )
    expect(higher.updateModel.action).toEqual({ kind: 'disabled', reason: 'version-range' })
    const unknown = derivePresetActionOf(row(base), false, '0.0.20-preview.6')
    expect(unknown.updateModel.action).toEqual({ kind: 'disabled', reason: 'version-range' })
  })

  it('有更新但完全不兼容：State=blocked，Action=disabled', () => {
    const facts = derivePresetActionOf(
      row({
        scope: 'cloud',
        origin: 'preset',
        localState: 'stale',
        basedOn: 'outdated',
        currentReleaseVersion: '0.0.20.8',
        latestVersion: '0.0.20.8',
        lastCompatibleVersion: null,
        downloadableVersion: null,
        latestCompat: 'UnsupportedSchema',
        blockedMinClient: '0.0.20-preview.7',
        blockedMaxClientExclusive: null,
      }),
      false,
      '0.0.20-preview.6',
    )
    expect(facts.updateModel.state.kind).toBe('blocked')
    expect(facts.updateModel.action).toEqual({ kind: 'disabled', reason: 'schema' })
  })

  it('未下载：操作是下载，不进入更新模型', () => {
    const facts = derivePresetActionOf(
      row({
        scope: 'cloud',
        origin: 'preset',
        localState: 'none',
        basedOn: undefined,
      }),
      false,
    )
    expect(facts.action).toBe('download')
    expect(facts.needsUpdate).toBe(false)
    expect(facts.updateModel.state).toEqual({ kind: 'none' })
    expect(facts.updateModel.action).toEqual({ kind: 'none' })
    expect(facts.status.text).toBe('presets.tree.cloudLocal.none')
  })

  it('没有新版：不给更新动作，模型为空', () => {
    const facts = derivePresetActionOf(
      row({
        scope: 'cloud',
        origin: 'preset',
        localState: 'has',
        basedOn: 'current',
      }),
      false,
    )
    expect(facts.action).toBe('none')
    expect(facts.needsUpdate).toBe(false)
    expect(facts.updateModel.state).toEqual({ kind: 'none' })
    expect(facts.updateModel.action).toEqual({ kind: 'none' })
    expect(facts.status.text).toBe('presets.tree.cloudLocal.has')
  })

  it('本地文件已修改但云端没有新版：仍是没有更新', () => {
    const facts = derivePresetActionOf(
      row({
        scope: 'local',
        origin: 'local',
        localState: 'has',
        basedOn: 'current',
        localSituation: {
          presetVersion: '0.0.20.8',
          clientVersion: '0.0.20-preview.8',
          clientBuildKind: 'dev',
          downloadedUnix: 1,
          firstDownloadedUnix: 1,
          contentModified: true,
          recordId: 'r1',
          compatibility: null,
          missing: [],
        },
      }),
      false,
    )
    expect(facts.action).toBe('none')
    expect(facts.needsUpdate).toBe(false)
    expect(facts.updateModel.state).toEqual({ kind: 'none' })
    expect(facts.updateModel.action).toEqual({ kind: 'none' })
    expect(facts.status.text).toBe('presets.tree.cloudLocal.has')
  })

  it('本地文件已修改且云端有不兼容新版：仍有更新，但不兼容', () => {
    const facts = derivePresetActionOf(
      row({
        scope: 'cloud',
        origin: 'preset',
        localState: 'stale',
        basedOn: 'outdated',
        currentReleaseVersion: '0.0.20.8',
        latestVersion: '0.0.20.8',
        lastCompatibleVersion: '0.0.20.6',
        latestCompat: 'OutOfClientRange',
        downloadableVersion: '0.0.20.6',
        blockedMinClient: '0.0.20-preview.7',
        blockedMaxClientExclusive: '0.0.20-preview.9',
        localSituation: {
          presetVersion: '0.0.20.5',
          clientVersion: '0.0.20-preview.6',
          clientBuildKind: 'dev',
          downloadedUnix: 1,
          firstDownloadedUnix: 1,
          contentModified: true,
          recordId: 'r1',
          compatibility: null,
          missing: [],
        },
      }),
      false,
      '0.0.20-preview.6',
    )
    expect(facts.updateModel.state.kind).toBe('blocked')
    expect(facts.updateModel.action).toEqual({ kind: 'download-compatible', version: '0.0.20.6' })
    expect(facts.status.text).toBe('presets.tree.cloudLocal.blocked')
    expect(facts.needsUpdate).toBe(false)
  })

  it('能力位与禁用原因同源，复制件自己算自己的', () => {
    const state = derivePresetStateOf(
      tr,
      row({
        origin: 'local',
        localState: 'unreadable',
        localStateDetail: '语法错',
        ownMachineId: null,
        ownVersionId: null,
      }),
      false,
    )
    expect(state.canParams).toBe(false)
    expect(state.canEdit).toBe(false)
    expect(state.paramsWhyNot).toBe('presets.tree.localUnreadableWhyDetail')
  })
})

describe('三态更新绑定派生', () => {
  const bound = (updateBinding: 'following' | 'paused' | 'detached', extra: Record<string, unknown> = {}) =>
    row({ scope: 'local', origin: 'local', basedOn: 'outdated', updateBinding, ...extra })

  it('Following 显示跟随更新，有新版时给更新动作', () => {
    const facts = derivePresetActionOf(bound('following'), false)
    expect(facts.status.text).toBe('presets.tree.cloudLocal.stale')
    expect(facts.action).toBe('update')
    expect(facts.needsUpdate).toBe(true)
    expect(facts.detached).toBe(false)
  })

  it('Paused 显示已暂停更新，不给更新动作', () => {
    const facts = derivePresetActionOf(bound('paused'), false)
    expect(facts.status.text).toBe('presets.tree.cloudLocal.paused')
    expect(facts.action).toBe('none')
    expect(facts.needsUpdate).toBe(false)
    expect(facts.detached).toBe(true)
  })

  it('Detached 显示已独立，不给更新动作', () => {
    const facts = derivePresetActionOf(bound('detached'), false)
    expect(facts.status.text).toBe('presets.tree.cloudLocal.detached')
    expect(facts.action).toBe('none')
    expect(facts.needsUpdate).toBe(false)
    expect(facts.detached).toBe(true)
  })

  it('Paused 有新版本时可发现，但仍不给自动更新动作', () => {
    const facts = derivePresetActionOf(bound('paused'), false)
    expect(facts.pausedNewVersion).toBe(true)
    expect(facts.needsUpdate).toBe(false)
  })

  it('版本一致但后端判定来源需重建时，状态与按钮都说重建而不是已是最新', () => {
    const facts = derivePresetActionOf(
      row({ scope: 'local', origin: 'local', basedOn: 'current', updateDecision: 'replaceLegacy' }),
      false,
    )
    expect(facts.status.text).toBe('presets.tree.cloudLocal.rebuild')
    expect(facts.status.action).toBe('update')
    expect(facts.needsUpdate).toBe(true)
  })

  it('版本一致且后端判定普通更新时不给多余按钮', () => {
    const facts = derivePresetActionOf(
      row({ scope: 'local', origin: 'local', basedOn: 'current', updateDecision: 'normalUpdate' }),
      false,
    )
    expect(facts.status.text).toBe('presets.tree.cloudLocal.has')
    expect(facts.needsUpdate).toBe(false)
  })

  it('后端判定 replaceLegacy/cannotLocate 时即使版本关系 unverified 也给出更新入口', () => {
    const replace = derivePresetActionOf(
      row({ scope: 'local', origin: 'local', basedOn: 'unverified', updateDecision: 'replaceLegacy' }),
      false,
    )
    expect(replace.needsUpdate).toBe(true)
    const cannot = derivePresetActionOf(
      row({ scope: 'local', origin: 'local', basedOn: 'unverified', updateDecision: 'cannotLocate' }),
      false,
    )
    expect(cannot.needsUpdate).toBe(true)
  })
})

describe('历史发布派生', () => {
  const resolution = (extra: Partial<AssetResolution>): AssetResolution => ({
    assetKind: 'mkp',
    assetKey: 'A1 mini/COMPAT',
    version: '0.0.20.7',
    tag: 'v7',
    identity: null,
    publishedAt: null,
    sha256: 'abc',
    compat: 'Compatible',
    ...extra,
  })

  it('当前解析命中的版本按解析器结论显示兼容', () => {
    const state = deriveHistoryReleaseStateOf({
      release: {
        assetKind: 'mkp',
        assetKey: 'A1 mini/COMPAT',
        tag: 'v7',
        commitSha: 'abc',
        version: '0.0.20.7',
        sha256: 'abc',
        publishedAt: '',
      },
      picked: '0.0.20.7',
      resolution: resolution({}),
      clientVersion: '0.0.20-preview.7',
      downloaded: true,
    })
    expect(state.compatible).toBe(true)
    expect(state.downloaded).toBe(true)
    expect(state.changed).toBe(true)
  })

  it('解析器标记的更高阻塞版本显示不兼容', () => {
    const state = deriveHistoryReleaseStateOf({
      release: {
        assetKind: 'mkp',
        assetKey: 'A1 mini/COMPAT',
        tag: 'v8',
        commitSha: 'def',
        version: '0.0.20.8',
        sha256: 'def',
        publishedAt: '',
      },
      picked: '0.0.20.7',
      resolution: resolution({ fallbackFromVersion: '0.0.20.8' }),
      clientVersion: '0.0.20-preview.7',
      downloaded: false,
    })
    expect(state.compatible).toBe(false)
  })
})


describe('统一状态视图驱动', () => {
  it('后端状态为 rebuild 时，即使旧 basedOn=current 也显示重建来源并给更新入口', () => {
    const facts = derivePresetActionOf(
      row({
        scope: 'local',
        origin: 'local',
        basedOn: 'current',
        derivedState: {
          status: 'replaceLegacy',
          primaryAction: 'rebuild',
          reasons: ['incompleteSource'],
          versionRelation: 'current',
          localVersion: '0.0.20.8',
          sourceVersion: '0.0.20.8',
          sourceIdentity: null,
          cloudSource: null,
          catalogRevision: 'r1',
          releaseTag: null,
          releaseVersion: '0.0.20.8',
          unverifiedReason: null,
          compatibility: 'compatible',
          metadataRepairs: [],
          legacy: true,
          cloudFile: 'A1.toml',
        },
      }),
      false,
    )
    expect(facts.status.text).toBe('presets.tree.cloudLocal.rebuild')
    expect(facts.status.action).toBe('update')
    expect(facts.needsUpdate).toBe(true)
  })

  it('后端状态为 current 时，不再因为旧 updateDecision 误显示重建来源', () => {
    const facts = derivePresetActionOf(
      row({
        scope: 'local',
        origin: 'local',
        basedOn: 'current',
        updateDecision: 'replaceLegacy',
        derivedState: {
          status: 'current',
          primaryAction: 'none',
          reasons: [],
          versionRelation: 'current',
          localVersion: '0.0.20.8',
          sourceVersion: '0.0.20.8',
          sourceIdentity: null,
          cloudSource: null,
          catalogRevision: 'r1',
          releaseTag: 'preset-v0.0.20.8',
          releaseVersion: '0.0.20.8',
          unverifiedReason: null,
          compatibility: 'compatible',
          metadataRepairs: ['sourceRecord'],
          legacy: false,
          cloudFile: 'A1.toml',
        },
      }),
      false,
    )
    expect(facts.status.text).toBe('presets.tree.cloudLocal.has')
    expect(facts.needsUpdate).toBe(false)
  })

  it('绑定状态决定列表是否跟随更新：暂停 / 独立不出现更新动作', () => {
    const base = { scope: 'local', origin: 'local', localState: 'has', basedOn: 'outdated' }
    const following = derivePresetActionOf(row({ ...base, updateBinding: 'following' }), false)
    const paused = derivePresetActionOf(row({ ...base, updateBinding: 'paused' }), false)
    const detached = derivePresetActionOf(row({ ...base, updateBinding: 'detached' }), false)
    expect(following.needsUpdate).toBe(true)
    expect(paused.needsUpdate).toBe(false)
    expect(detached.needsUpdate).toBe(false)
  })
})
