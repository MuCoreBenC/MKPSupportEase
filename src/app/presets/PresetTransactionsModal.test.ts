import { describe, expect, it } from 'vitest'
import type {
  PresetFileHistoryEntry,
  PresetUpdateBinding,
  PresetUpdateItem,
  PresetUpdateDetail,
} from '../../api/contract'
import {
  clientTextOf,
  entryFileSizeOf,
  entrySummaryOf,
  fileSizeTextOf,
  formatUpdateValue,
  groupByLocalDay,
  historyKindOf,
  historyStampOf,
  localDayKey,
  localTimeOf,
  parseSourceRef,
  shaTextOf,
  sourcePartsOfTransaction,
  sourceTransitionOfTransaction,
  summaryModelOf,
  updateDetailGroups,
  versionTextOf,
  visibleHistoryEntries,
} from './presetTransactionsModel'

const tr = ((k: string, vars?: Record<string, string | number>) => {
  if (vars === undefined) return k
  return `${k}:${Object.values(vars).join(',')}`
}) as never

const atLocal = (y: number, mo: number, d: number, hh: number, mi: number): number =>
  Math.floor(new Date(y, mo - 1, d, hh, mi).getTime() / 1000)

describe('下载/更新记录行格式化', () => {
  it('客户端版本 + 构建类型；旧记录缺字段显示未知', () => {
    expect(
      clientTextOf(
        { id: 'tx1', kind: 'update', at: 1, clientVersion: '0.0.20-preview.6', clientBuildKind: 'dev' },
        tr,
      ),
    ).toBe('0.0.20-preview.6 · settings.update.buildDev')
    expect(clientTextOf({ id: 'tx0', kind: 'download', at: 1 }, tr)).toBe(
      'presets.transactions.unknown',
    )
  })

  it('版本变化显示 before → after；都缺则未知', () => {
    expect(
      versionTextOf(
        { id: 'tx2', kind: 'update', at: 2, beforeReleaseVersion: '0.0.20.6', afterReleaseVersion: '0.0.20.7' },
        tr,
      ),
    ).toBe('0.0.20.6 → 0.0.20.7')
    expect(versionTextOf({ id: 'tx0', kind: 'download', at: 1 }, tr)).toBe(
      'presets.transactions.unknown',
    )
  })

  it('SHA 优先文件事务后摘要，再退回云端原文摘要', () => {
    expect(
      shaTextOf({ id: 't', kind: 'update', at: 1, afterSha256: 'aaa', sourceSha256: 'bbb' }, tr),
    ).toBe('aaa')
    expect(shaTextOf({ id: 't', kind: 'update', at: 1, sourceSha256: 'bbb' }, tr)).toBe('bbb')
    expect(shaTextOf({ id: 't', kind: 'download', at: 1 }, tr)).toBe(
      'presets.transactions.unknown',
    )
  })
})

const entry = (over: Partial<PresetFileHistoryEntry>): PresetFileHistoryEntry => ({
  entryType: 'event',
  id: 'ev1',
  kind: 'copy',
  at: 1,
  ...over,
})

describe('文件记录按日分组与事件类型', () => {
  it('按本地自然日分组，日期与组内都最新在前', () => {
    const d1 = atLocal(2026, 12, 20, 9, 0)
    const d2 = atLocal(2026, 12, 21, 8, 5)
    const d2late = atLocal(2026, 12, 21, 18, 30)
    const groups = groupByLocalDay([
      entry({ id: 'a', at: d1 }),
      entry({ id: 'b', at: d2 }),
      entry({ id: 'c', at: d2late }),
    ])
    expect(groups.map((g) => g.day)).toEqual([
      localDayKey(d2late),
      localDayKey(d1),
    ])
    expect(groups[0].entries.map((e) => e.id)).toEqual(['c', 'b'])
    expect(groups[1].entries.map((e) => e.id)).toEqual(['a'])
    expect(localDayKey(d2late)).toBe('2026-12-21')
    expect(localTimeOf(d2)).toBe('08:05')
  })

  it('旧账里的独立来源切换记录不进入文件记录列表', () => {
    const sw = entry({
      entryType: 'transaction',
      id: 'tx-sw',
      kind: 'switch_source',
      transaction: {
        id: 'tx-sw',
        kind: 'switch_source',
        at: 2,
        sourceRef: 'gitee#o/r@main',
        fetchSource: 'github#o/r@main',
      },
    })
    const up = entry({
      entryType: 'transaction',
      id: 'tx-up',
      kind: 'update',
      transaction: { id: 'tx-up', kind: 'update', at: 1, fetchSource: 'github#o/r@main' },
    })
    expect(visibleHistoryEntries([sw, up]).map((e) => e.id)).toEqual(['tx-up'])
    expect(groupByLocalDay(visibleHistoryEntries([sw, up]))).toHaveLength(1)
  })

  it('更新事务的前后来源不同才算来源切换，且只在更新详情里展示', () => {
    const move = entry({
      entryType: 'transaction',
      id: 'tx-move',
      kind: 'update',
      transaction: {
        id: 'tx-move',
        kind: 'update',
        at: 10,
        originSource: 'github#o/r@main',
        fetchSource: 'gitee#o/r@main',
        track: { catalogId: 'support-ease', repo: 'o/r', gitRef: 'main' },
      },
    })
    expect(sourceTransitionOfTransaction(move.transaction!)).toEqual({
      from: 'github#o/r@main',
      to: 'gitee#o/r@main',
    })
    expect(sourcePartsOfTransaction(move.transaction!)).toMatchObject({
      platform: 'gitee',
      repo: 'o/r',
      gitRef: 'main',
    })
    const same = entry({
      entryType: 'transaction',
      id: 'tx-same',
      kind: 'update',
      transaction: {
        id: 'tx-same',
        kind: 'update',
        at: 11,
        originSource: 'gitee#o/r@main',
        fetchSource: 'gitee#o/r@main',
      },
    })
    expect(sourceTransitionOfTransaction(same.transaction!)).toBeNull()
    const download = entry({
      entryType: 'transaction',
      id: 'tx-dl',
      kind: 'download',
      transaction: {
        id: 'tx-dl',
        kind: 'download',
        at: 12,
        originSource: 'github#o/r@main',
        fetchSource: 'gitee#o/r@main',
      },
    })
    expect(sourceTransitionOfTransaction(download.transaction!)).toBeNull()
  })

  it('绑定事件区分暂停、恢复、独立与母本删除自动独立', () => {
    const binding = (from: PresetUpdateBinding, to: PresetUpdateBinding, reason?: string) =>
      entry({
        kind: 'binding',
        event: { id: 'e', kind: 'binding', at: 1, binding: { from, to, reason } },
      })
    expect(historyKindOf(binding('following', 'paused'))).toBe('pause')
    expect(historyKindOf(binding('paused', 'following'))).toBe('resume')
    expect(historyKindOf(binding('following', 'detached'))).toBe('detach')
    expect(historyKindOf(binding('following', 'detached', 'mother_removed'))).toBe('auto_detach')
  })

  it('复制与重绑事件各自识别', () => {
    const copy = entry({
      kind: 'copy',
      event: {
        id: 'ev',
        kind: 'copy',
        at: 1,
        copy: { sourceFileName: 'A1_MINI-fast.toml', sourceIdentityId: 'pid_1' },
      },
    })
    expect(historyKindOf(copy)).toBe('copy')
    expect(entrySummaryOf(copy, tr)).toBe(
      'presets.transactions.summary.copyFrom:A1_MINI-fast.toml',
    )
    const rebind = entry({
      kind: 'rebind',
      event: {
        id: 'ev2',
        kind: 'rebind',
        at: 1,
        rebind: {
          fromBinding: 'detached',
          toBinding: 'following',
          toUpstream: { assetKey: 'A1_MINI/FAST' },
        },
      },
    })
    expect(historyKindOf(rebind)).toBe('rebind')
    expect(entrySummaryOf(rebind, tr)).toBe('presets.transactions.summary.rebindTo:A1_MINI/FAST')
  })
})

describe('来源摘要与文件大小', () => {
  it('云端下载原版：不显示来源预设，改用云端下载原版/云端资产说明', () => {
    const model = summaryModelOf({
      originKind: 'download',
      provenanceKind: 'download',
      updateBinding: 'following',
      upstream: { assetKey: 'A1_MINI/FAST261111', track: 't' },
      track: { catalogId: 'support-ease', repo: 'mu/mkpsupportease', gitRef: 'feat/x' },
      sourceRef: 'gitee#mu/mkpsupportease@feat/x',
      platform: 'gitee',
      repo: 'mu/mkpsupportease',
      gitRef: 'feat/x',
      fileSize: 2048,
    })
    expect(model.sourceKind).toBe('cloud')
    expect(model.sourceModeKey).toBe('presets.transactions.summary.sourceCloud')
    expect(model.cloneName).toBeNull()
    expect(model.upstreamAsset).toBeNull()
    expect(model.cloudAsset).toBe('A1_MINI/FAST261111')
    expect(model.platform).toBe('gitee')
    expect(model.fileSize).toBe(2048)
    expect(fileSizeTextOf(model.fileSize)).toBe('2.0 KB')
  })

  it('复制件显示来源预设与上游资产；导入件只说明导入', () => {
    const copy = summaryModelOf({
      originKind: 'copy',
      basedOn: {
        motherIdentityId: 'pid_mother',
        motherPath: 'presets-local/A1_MINI-fast261111.toml',
        upstreamAssetKey: 'A1_MINI/FAST261111',
      },
      cloneSource: {
        identityId: 'pid_mother',
        fileName: 'A1_MINI-fast261111.toml',
        path: 'presets-local/A1_MINI-fast261111.toml',
        locatable: true,
      },
      upstream: { assetKey: 'A1_MINI/FAST261111' },
      fileSize: 512,
    })
    expect(copy.sourceKind).toBe('copy')
    expect(copy.sourceModeKey).toBeNull()
    expect(copy.cloneName).toBe('A1_MINI-fast261111.toml')
    expect(copy.upstreamAsset).toBe('A1_MINI/FAST261111')
    expect(copy.cloudAsset).toBeNull()
    expect(fileSizeTextOf(copy.fileSize)).toBe('512 B')

    const imp = summaryModelOf({ originKind: 'import', fileSize: null })
    expect(imp.sourceKind).toBe('import')
    expect(imp.sourceModeKey).toBe('presets.transactions.summary.sourceImport')
    expect(imp.cloneName).toBeNull()
    expect(imp.upstreamAsset).toBeNull()
    expect(imp.cloudAsset).toBeNull()
  })

  it('旧数据无法判断来源时不强造来源预设/上游，字段为空由界面省略', () => {
    const model = summaryModelOf({})
    expect(model.sourceKind).toBe('unknown')
    expect(model.sourceModeKey).toBeNull()
    expect(model.cloneName).toBeNull()
    expect(model.cloudAsset).toBeNull()
    expect(model.upstreamAsset).toBeNull()
    expect(model.platform).toBeNull()
    expect(model.repo).toBeNull()
    expect(model.gitRef).toBeNull()
  })

  it('文件大小优先记录自身快照，旧记录回退当前文件大小；时间显示完整日期', () => {
    const update = entry({
      entryType: 'transaction',
      kind: 'update',
      transaction: { id: 'tx', kind: 'update', at: 1, afterSize: 1024 },
    })
    expect(entryFileSizeOf(update, 4096)).toBe(1024)
    const old = entry({
      entryType: 'transaction',
      kind: 'update',
      transaction: { id: 'tx-old', kind: 'update', at: 1 },
    })
    expect(entryFileSizeOf(old, 4096)).toBe(4096)
    const copy = entry({ kind: 'copy', event: { id: 'ev', kind: 'copy', at: 1, fileSize: 777 } })
    expect(entryFileSizeOf(copy, 4096)).toBe(777)
    const at = atLocal(2026, 12, 21, 15, 32)
    expect(historyStampOf(at)).toBe('2026-12-21 15:32')
  })
})

describe('来源与更新明细展示', () => {
  it('拆分 平台#仓库@ref；拆不开保留原文', () => {
    expect(parseSourceRef('gitee#mucorebenc/mkpsupportease@feat/x')).toEqual({
      platform: 'gitee',
      repo: 'mucorebenc/mkpsupportease',
      gitRef: 'feat/x',
      raw: 'gitee#mucorebenc/mkpsupportease@feat/x',
    })
    expect(parseSourceRef('custom#127.0.0.1:8787@-')).toEqual({
      platform: 'custom',
      repo: '127.0.0.1:8787',
      gitRef: '-',
      raw: 'custom#127.0.0.1:8787@-',
    })
    expect(parseSourceRef('nostructure')).toEqual({
      platform: null,
      repo: null,
      gitRef: null,
      raw: 'nostructure',
    })
  })

  const item = (over: Partial<PresetUpdateItem>): PresetUpdateItem => ({
    key: 'toolhead.offset.x',
    label: '墨水长度',
    labelEn: 'Ink length',
    labelJa: '',
    labelTw: '',
    unit: 'mm',
    control: 'number',
    step: 0.01,
    choices: [],
    local: '100',
    cloudOld: '100',
    cloudNew: '50',
    conflict: false,
    decision: 'adopt',
    finalValue: '50',
    ...over,
  })

  it('更新明细按共享口径分组：没冲突 / 有冲突 / 机器专属', () => {
    const detail: PresetUpdateDetail = {
      items: [
        item({ key: 'a', conflict: false }),
        item({ key: 'b', conflict: true }),
        item({ key: 'toolhead.speed_limit', conflict: false }),
      ],
      selectedCount: 2,
      heldCount: 0,
      unsettledCount: 0,
      totalPending: 3,
      remaining: 0,
    }
    expect(updateDetailGroups(detail).map((g) => g.key)).toEqual([
      'clean',
      'conflict',
      'machine',
    ])
  })

  it('更新值按快照控件/单位格式化，缺定义回退原文', () => {
    expect(formatUpdateValue(item({}), '50', tr, 'zh-CN')).toBe('50.00 mm')
    expect(formatUpdateValue(item({}), '50.00', tr, 'en')).toBe('50.00 mm')
    expect(
      formatUpdateValue(
        item({ unit: null, control: 'switch', choices: [] }),
        'true',
        tr,
        'zh-CN',
      ),
    ).toBe('params.value.on')
    expect(
      formatUpdateValue(
        item({
          unit: null,
          control: 'choice',
          choices: [{ value: 'fast', label: '快', labelEn: 'Fast', labelJa: '', labelTw: '' }],
        }),
        'fast',
        tr,
        'en',
      ),
    ).toBe('Fast')
    expect(formatUpdateValue(item({ unit: null, control: 'text' }), 'raw', tr, 'zh-CN')).toBe(
      'raw',
    )
  })
})
