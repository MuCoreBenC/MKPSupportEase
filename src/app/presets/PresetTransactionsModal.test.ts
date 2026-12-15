import { describe, expect, it } from 'vitest'
import { clientTextOf, shaTextOf, versionTextOf } from './presetTransactionsModel'

const tr = ((k: string) => k) as never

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
