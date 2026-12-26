import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { UiEvent } from '../../api/contract'
import { newOpId, packOpData, startOp } from './op'
import { flush, setUiPage } from './track'

const captured: UiEvent[] = []

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(async (_cmd: string, args: { events: UiEvent[] }) => {
    captured.push(...args.events)
  }),
}))

beforeEach(() => {
  captured.length = 0
  setUiPage('presets')
  /* 假 Tauri 环境：队列逻辑照常跑，定时器不自动触发，由用例显式 flush() */
  ;(globalThis as { window?: unknown }).window = {
    __TAURI_INTERNALS__: {},
    setTimeout: () => 1,
  }
})

afterEach(async () => {
  await flush()
})

describe('newOpId', () => {
  it('是合格式的 uuid v7，且同毫秒内按生成顺序递增', () => {
    const ids = [newOpId(), newOpId(), newOpId(), newOpId()]
    for (const id of ids) {
      expect(id).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/)
    }
    const sorted = [...ids].sort()
    expect(sorted).toEqual(ids)
  })
})

describe('startOp', () => {
  it('并行句柄互不串线：各自的事件只带自己的 opId / action / target', async () => {
    const a = startOp({ action: 'preset.update', target: 'a.toml', debugId: 'preset.detail.update' })
    const b = startOp({ action: 'preset.use', target: 'b.toml', debugId: 'preset.list.use' })

    a.stage('sync_read', { pending: 0 })
    b.stage('sync_read', { pending: 1 })
    a.skip('params_modal', 'no_pending_changes')
    a.end('ok')
    b.end('failed', 'apply_failed')

    await flush()

    expect(a.id).not.toBe(b.id)
    const aEvents = captured.filter((e) => e.opId === a.id)
    const bEvents = captured.filter((e) => e.opId === b.id)
    expect(aEvents.map((e) => e.event)).toEqual(['op.start', 'op.stage', 'op.stage', 'op.end'])
    expect(bEvents.map((e) => e.event)).toEqual(['op.start', 'op.stage', 'op.end'])
    for (const e of aEvents) {
      expect(e.action).toBe('preset.update')
      expect(e.target).toBe('a.toml')
      expect(e.debugId).toBe('preset.detail.update')
      expect(e.page).toBe('presets')
    }
    for (const e of bEvents) {
      expect(e.action).toBe('preset.use')
      expect(e.target).toBe('b.toml')
      expect(e.debugId).toBe('preset.list.use')
    }
    const aSkip = aEvents.find((e) => e.stage === 'params_modal')
    expect(aSkip?.result).toBe('skipped')
    expect(aSkip?.reason).toBe('no_pending_changes')
    expect(aEvents.at(-1)?.result).toBe('ok')
    expect(bEvents.at(-1)?.result).toBe('failed')
    expect(bEvents.at(-1)?.reason).toBe('apply_failed')
  })

  it('同一阶段只记一次；end 只记第一次', async () => {
    const op = startOp({ action: 'preset.use', target: 'x.toml' })
    op.stage('s')
    op.stage('s', { count: 2 })
    op.skip('s', 'late')
    op.end('ok')
    op.end('failed', 'late')

    await flush()

    const events = captured.filter((e) => e.opId === op.id)
    expect(events.map((e) => e.event)).toEqual(['op.start', 'op.stage', 'op.end'])
    expect(events.filter((e) => e.stage === 's')).toHaveLength(1)
    expect(events.at(-1)?.result).toBe('ok')
  })
})

describe('packOpData', () => {
  it('只留白名单字段', () => {
    const packed = packOpData({
      sha: 'abc',
      pending: 2,
      fileName: 'A1.toml',
      secretParam: 'value=1',
    })
    expect(packed).toBeDefined()
    const parsed = JSON.parse(packed ?? '{}') as Record<string, unknown>
    expect(parsed).toEqual({ sha: 'abc', pending: 2, fileName: 'A1.toml' })
  })

  it('超过 512 字截断并加省略号', () => {
    const packed = packOpData({ sha: 'x'.repeat(2000) }) ?? ''
    expect(packed.length).toBeLessThanOrEqual(513)
    expect(packed.endsWith('…')).toBe(true)
  })
})
