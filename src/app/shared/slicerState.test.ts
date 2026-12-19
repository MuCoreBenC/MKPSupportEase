import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { SlicerApp } from '../../api/contract'
import { STORAGE } from '../../api/storageKeys'
import type { Tr } from '../../i18n'

const pickSlicerApp = vi.hoisted(() => vi.fn())
const getSystemSlicerApp = vi.hoisted(() => vi.fn())

vi.mock('../../api', () => ({
  api: { pickSlicerApp, getSystemSlicerApp },
}))

const tr: Tr = ((key, vars) =>
  vars !== undefined && typeof vars.name === 'string' ? `${key}:${vars.name}` : key) as Tr

const ORCA: SlicerApp = { name: 'OrcaSlicer', path: '/Applications/OrcaSlicer.app' }
const BAMBU: SlicerApp = { name: 'Bambu Studio', path: '/Applications/BambuStudio.app' }

class FakeStorage {
  private data = new Map<string, string>()
  getItem(key: string): string | null {
    return this.data.get(key) ?? null
  }
  setItem(key: string, value: string): void {
    this.data.set(key, value)
  }
  removeItem(key: string): void {
    this.data.delete(key)
  }
  clear(): void {
    this.data.clear()
  }
}

class FakeWindow {
  private listeners = new Map<string, Set<(e: unknown) => void>>()
  addEventListener(type: string, fn: (e: unknown) => void): void {
    const set = this.listeners.get(type) ?? new Set()
    set.add(fn)
    this.listeners.set(type, set)
  }
  removeEventListener(type: string, fn: (e: unknown) => void): void {
    this.listeners.get(type)?.delete(fn)
  }
  dispatchEvent(evt: { type: string } & Record<string, unknown>): boolean {
    for (const fn of this.listeners.get(evt.type) ?? []) fn(evt)
    return true
  }
}

let storage: FakeStorage
let win: FakeWindow

async function loadSlicer() {
  return import('./slicer')
}

beforeEach(() => {
  vi.resetModules()
  storage = new FakeStorage()
  win = new FakeWindow()
  vi.stubGlobal('localStorage', storage)
  vi.stubGlobal('window', win)
  pickSlicerApp.mockReset().mockResolvedValue(null)
  getSystemSlicerApp.mockReset().mockResolvedValue(ORCA)
})

describe('切片器视图派生（唯一派生入口）', () => {
  it('跟随系统：显示 system、说明带系统关联应用名、参数交 system', async () => {
    const { deriveSlicerView } = await loadSlicer()
    const view = deriveSlicerView({ value: 'system', app: null, systemApp: ORCA, tr })
    expect(view.shown).toBe('system')
    expect(view.customApp).toBeNull()
    expect(view.systemLine).toBe('slicer.systemLine:OrcaSlicer')
    expect(view.args).toEqual({ slicer: 'system' })
    expect(view.options.map((o) => o.value)).toEqual(['system', 'bambu', 'orca', '__choose'])
  })

  it('内置档：显示所选那一档，不是第一项', async () => {
    const { deriveSlicerView } = await loadSlicer()
    const view = deriveSlicerView({ value: 'bambu', app: null, systemApp: ORCA, tr })
    expect(view.shown).toBe('bambu')
    expect(view.customApp).toBeNull()
    expect(view.args).toEqual({ slicer: 'bambu' })
    expect(view.options.map((o) => o.value)).toEqual(['system', 'bambu', 'orca', '__choose'])
  })

  it('自定义有记录：多出 custom 项并带上路径；切回内置档也保留那条记录', async () => {
    const { deriveSlicerView } = await loadSlicer()
    const custom = deriveSlicerView({ value: 'custom', app: BAMBU, systemApp: ORCA, tr })
    expect(custom.shown).toBe('custom')
    expect(custom.customApp).toEqual(BAMBU)
    expect(custom.args).toEqual({ slicer: 'custom', slicerApp: BAMBU.path })
    expect(custom.options.find((o) => o.value === 'custom')).toMatchObject({
      label: BAMBU.name,
      note: 'slicer.customNote',
    })

    const builtin = deriveSlicerView({ value: 'orca', app: BAMBU, systemApp: ORCA, tr })
    expect(builtin.shown).toBe('orca')
    expect(builtin.customApp).toBeNull()
    expect(builtin.args).toEqual({ slicer: 'orca' })
    expect(builtin.options.map((o) => o.value)).toEqual([
      'system',
      'bambu',
      'orca',
      'custom',
      '__choose',
    ])
  })

  it('custom 但应用记录缺失：显示与参数都回落跟随系统', async () => {
    const { deriveSlicerView, slicerArgsOf } = await loadSlicer()
    const view = deriveSlicerView({ value: 'custom', app: null, systemApp: ORCA, tr })
    expect(view.shown).toBe('system')
    expect(view.customApp).toBeNull()
    expect(view.args).toEqual({ slicer: 'system' })
    expect(slicerArgsOf('custom', null)).toEqual({ slicer: 'system' })
  })

  it('问不到系统关联应用：说明回落该档 hint，不编名字', async () => {
    const { deriveSlicerView } = await loadSlicer()
    const view = deriveSlicerView({ value: 'system', app: null, systemApp: null, tr })
    expect(view.systemLine).toBe('slicer.choices.system.hint')
  })
})

describe('切片器偏好 store', () => {
  it('设置写入后已订阅消费者立刻收到，且新挂载的消费者从盘上读到同一值', async () => {
    const first = await loadSlicer()
    expect(first.currentSlicerState()).toEqual({ value: 'system', app: null })

    const listener = vi.fn()
    const unsub = first.subscribeSlicerPrefs(listener)

    first.setSlicerValue('bambu')
    expect(listener).toHaveBeenCalled()
    expect(first.currentSlicerState()).toEqual({ value: 'bambu', app: null })
    expect(storage.getItem(STORAGE.clientSlicer)).toBe('"bambu"')
    unsub()

    /* 下一个消费者（另一页 / 新挂载的弹窗 / 新 chunk）冷读盘上的同一份 */
    vi.resetModules()
    const fresh = await loadSlicer()
    expect(fresh.currentSlicerState()).toEqual({ value: 'bambu', app: null })
    expect(fresh.currentSlicerArgs()).toEqual({ slicer: 'bambu' })
  })

  it('冷启动从 localStorage 读回内置档与自定义记录', async () => {
    storage.setItem(STORAGE.clientSlicer, JSON.stringify('custom'))
    storage.setItem(STORAGE.clientSlicerApp, JSON.stringify(BAMBU))
    const s = await loadSlicer()
    expect(s.currentSlicerState()).toEqual({ value: 'custom', app: BAMBU })
    expect(s.currentSlicerArgs()).toEqual({ slicer: 'custom', slicerApp: BAMBU.path })
  })

  it('盘上坏值回落出厂档，不炸', async () => {
    storage.setItem(STORAGE.clientSlicer, '{bad')
    storage.setItem(STORAGE.clientSlicerApp, JSON.stringify(123))
    const s = await loadSlicer()
    expect(s.currentSlicerState()).toEqual({ value: 'system', app: null })
  })

  it('别处改盘（自定义事件）后已订阅消费者重读并更新', async () => {
    const s = await loadSlicer()
    const listener = vi.fn()
    const unsub = s.subscribeSlicerPrefs(listener)
    storage.setItem(STORAGE.clientSlicer, JSON.stringify('orca'))
    win.dispatchEvent({ type: `mkp:synced-sticky:${STORAGE.clientSlicer}` })
    expect(listener).toHaveBeenCalled()
    expect(s.currentSlicerState().value).toBe('orca')
    unsub()
  })

  it('切回内置档不删自定义应用记录', async () => {
    storage.setItem(STORAGE.clientSlicer, JSON.stringify('custom'))
    storage.setItem(STORAGE.clientSlicerApp, JSON.stringify(BAMBU))
    const s = await loadSlicer()
    s.setSlicerValue('bambu')
    expect(s.currentSlicerState()).toEqual({ value: 'bambu', app: BAMBU })
    expect(storage.getItem(STORAGE.clientSlicerApp)).toBe(JSON.stringify(BAMBU))
    expect(s.currentSlicerArgs()).toEqual({ slicer: 'bambu' })
  })

  it('「其他应用…」取消不写盘；挑中则一次写入 app + custom', async () => {
    const s = await loadSlicer()
    pickSlicerApp.mockResolvedValueOnce(null)
    expect(await s.selectSlicer(s.SLICER_CHOOSE)).toBe(false)
    expect(s.currentSlicerState()).toEqual({ value: 'system', app: null })

    pickSlicerApp.mockResolvedValueOnce(BAMBU)
    expect(await s.selectSlicer(s.SLICER_CHOOSE)).toBe(true)
    expect(s.currentSlicerState()).toEqual({ value: 'custom', app: BAMBU })
    expect(storage.getItem(STORAGE.clientSlicer)).toBe('"custom"')
    expect(storage.getItem(STORAGE.clientSlicerApp)).toBe(JSON.stringify(BAMBU))

    /* 内置档直接写，不走系统对话框 */
    pickSlicerApp.mockClear()
    expect(await s.selectSlicer('orca')).toBe(true)
    expect(pickSlicerApp).not.toHaveBeenCalled()
    expect(s.currentSlicerState()).toEqual({ value: 'orca', app: BAMBU })
  })

  it('系统默认应用：问不到当不知道（null），失败不重抛', async () => {
    getSystemSlicerApp.mockRejectedValueOnce(new Error('no association'))
    const s = await loadSlicer()
    await expect(s.refreshSystemSlicerApp()).resolves.toBeUndefined()
    expect(s.currentSystemSlicerApp()).toBeNull()
  })

  it('系统默认应用：问到了写入共享快照', async () => {
    getSystemSlicerApp.mockResolvedValueOnce(ORCA)
    const s = await loadSlicer()
    await s.refreshSystemSlicerApp()
    expect(s.currentSystemSlicerApp()).toEqual(ORCA)
  })
})
