import { describe, expect, it } from 'vitest'
import type {
  PresetFileHistoryEntry,
  PresetUpdateBinding,
  PresetUpdateItem,
  PresetUpdateDetail,
} from '../../api/contract'
import {
  clientTextOf,
  entrySummaryOf,
  formatUpdateValue,
  groupByLocalDay,
  historyKindOf,
  localDayKey,
  localTimeOf,
  parseSourceRef,
  shaTextOf,
  updateDetailGroups,
  versionTextOf,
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

  it('来源切换识别为 switch_source，不再落成下载', () => {
    const e = entry({
      entryType: 'transaction',
      id: 'tx-sw',
      kind: 'switch_source',
      transaction: { id: 'tx-sw', kind: 'switch_source', at: 1, sourceRef: 'gitee#o/r@main', fetchSource: 'github#o/r@main' },
    })
    expect(historyKindOf(e)).toBe('switch_source')
    expect(entrySummaryOf(e, tr)).toBe('gitee#o/r@main → github#o/r@main')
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
