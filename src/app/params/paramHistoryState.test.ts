import { describe, expect, it } from 'vitest'
import {
  historyIdentityOf,
  historyKeyOf,
  historyWritePayload,
  normalizeHistoryBook,
  normalizedEntryState,
  promoteDanglingDrafts,
} from './paramHistoryState'

describe('参数修改历史稳定身份', () => {
  it('本地优先 identityId；contentId 变化不影响历史 key', () => {
    const a = historyIdentityOf({
      origin: 'local',
      path: 'presets-local/A.toml',
      fileName: 'A.toml',
      identityId: 'pid_a',
      contentId: 'mkp/A/old/sha',
    })
    const b = historyIdentityOf({
      origin: 'local',
      path: 'presets-local/A.toml',
      fileName: 'A.toml',
      identityId: 'pid_a',
      contentId: 'mkp/A/new/sha',
    })
    expect(a).toBe('pid_a')
    expect(b).toBe('pid_a')
    expect(historyKeyOf('local', a)).toBe(historyKeyOf('local', b))
  })

  it('旧数据缺 identityId 时回退 contentId / 路径；云端线用文件名', () => {
    expect(
      historyIdentityOf({
        origin: 'local',
        path: 'presets-local/A.toml',
        contentId: 'legacy-content',
      }),
    ).toBe('legacy-content')
    expect(
      historyIdentityOf({ origin: 'local', path: 'presets-local/A.toml', fileName: 'A.toml' }),
    ).toBe('presets-local/A.toml')
    expect(
      historyIdentityOf({
        origin: 'preset',
        fileName: 'A1.toml',
        path: 'presets-local/A.toml',
        identityId: 'pid_ignored',
      }),
    ).toBe('A1.toml')
  })
})

describe('历史账本读回规范化', () => {
  const item = {
    key: 'toolhead.offset_x',
    from: '100',
    to: '50',
    label: '长度',
    tab: '',
    section: '',
    unit: 'mm',
  }

  it('状态按 batch 派生，saved/batch null 的矛盾行归为 draft，undone 保留', () => {
    expect(normalizedEntryState({ state: 'saved', batch: 2 })).toBe('saved')
    expect(normalizedEntryState({ state: 'saved', batch: null })).toBe('draft')
    expect(normalizedEntryState({ state: 'undone', batch: 1 })).toBe('undone')

    const norm = normalizeHistoryBook({
      batches: 1,
      entries: [
        { id: 1, no: 1, action: 'a', state: 'saved' as const, batch: 2, fromSync: true, items: [item] },
        { id: 2, no: 2, action: 'b', state: 'saved' as const, batch: null, fromSync: false, items: [] },
        { id: 3, no: 3, action: 'c', state: 'undone' as const, batch: 1, items: [] },
      ],
      prevSaved: { toolhead: 'old' },
    })
    expect(norm.changed).toBe(true)
    expect(norm.batches).toBe(2)
    expect(norm.entries.map((e) => e.state)).toEqual(['saved', 'draft', 'undone'])
    expect(norm.entries[0].fromSync).toBe(true)
    expect(norm.prevSaved).toEqual({ toolhead: 'old' })
  })

  it('水位取书内值与条目最大 batch 的较大者；没有矛盾时不改状态', () => {
    const norm = normalizeHistoryBook({
      batches: 3,
      entries: [
        { id: 1, no: 1, action: 'a', state: 'saved' as const, batch: 2, items: [] },
      ],
    })
    expect(norm.batches).toBe(3)
    expect(norm.changed).toBe(false)
    expect(norm.entries[0].state).toBe('saved')
  })
})

describe('悬空未保存校正', () => {
  const entry = (
    id: number,
    over: Partial<{
      state: 'draft' | 'saved' | 'undone'
      batch: number | null
      tsUnix: number
      fromSync: boolean
      items: unknown[]
    }> = {},
  ) => ({
    id,
    no: id,
    action: `a${id}`,
    state: 'draft' as const,
    batch: null,
    tsUnix: 100 + id,
    fromSync: true,
    items: [{ key: `k${id}` }],
    ...over,
  })

  it('草稿干净时把旧竞态遗留的 draft 升级为下一已保存批次，保留时间与更新徽标', () => {
    const input = [entry(1), entry(2, { fromSync: false })]
    const out = promoteDanglingDrafts(input, 0)
    expect(out.changed).toBe(true)
    expect(out.batches).toBe(1)
    expect(out.entries.map((e) => e.state)).toEqual(['saved', 'saved'])
    expect(out.entries.map((e) => e.batch)).toEqual([1, 1])
    expect(out.entries[0].fromSync).toBe(true)
    expect(out.entries[1].fromSync).toBe(false)
    expect(out.entries[0].tsUnix).toBe(101)
    expect(out.entries[0].items).toEqual([{ key: 'k1' }])
    /* 不改原数组 */
    expect(input[0].state).toBe('draft')
  })

  it('已有保存批次时接在下一批；没有悬空 draft 时原样返回', () => {
    const out = promoteDanglingDrafts([entry(1)], 4)
    expect(out.batches).toBe(5)
    expect(out.entries[0].batch).toBe(5)

    const saved = [entry(1, { state: 'saved', batch: 2 })]
    const same = promoteDanglingDrafts(saved, 2)
    expect(same.changed).toBe(false)
    expect(same.batches).toBe(2)
    expect(same.entries).toBe(saved)
  })
})

describe('落盘快照构造', () => {
  it('固定 batches / prevSaved / 条目状态，旧条目补当前时刻', () => {
    const payload = historyWritePayload({
      batches: 2,
      prevSaved: { k: 'old' },
      nowSec: 1234,
      log: [
        {
          id: 1,
          no: 1,
          action: 'change',
          state: 'saved',
          batch: 2,
          fromSync: true,
          items: [{ key: 'k', from: 'a', to: 'b' }],
        },
        {
          id: 2,
          no: 2,
          action: 'change2',
          state: 'draft',
          batch: null,
          tsUnix: 999,
          items: [],
        },
      ],
    })
    expect(payload.batches).toBe(2)
    expect(payload.prevSaved).toEqual({ k: 'old' })
    expect(payload.entries[0]).toMatchObject({
      id: 1,
      state: 'saved',
      batch: 2,
      tsUnix: 1234,
      fromSync: true,
    })
    expect(payload.entries[1]).toMatchObject({
      id: 2,
      state: 'draft',
      batch: null,
      tsUnix: 999,
      fromSync: false,
    })
    expect(payload.entries[0].items).toEqual([{ key: 'k', from: 'a', to: 'b' }])
  })
})
