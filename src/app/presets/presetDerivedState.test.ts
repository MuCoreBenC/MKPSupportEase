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
      }),
      false,
    )
    expect(facts.action).toBe('none')
    expect(facts.needsUpdate).toBe(false)
    expect(facts.status.text).toBe('presets.tree.cloudLocal.stale')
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
