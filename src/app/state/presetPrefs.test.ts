import { beforeEach, describe, expect, it, vi } from 'vitest'

const mock = vi.hoisted(() => ({
  getAutoUseAfterDownload: vi.fn(),
  getCopiesFollowCloud: vi.fn(),
  getAutoCopyScript: vi.fn(),
  setAutoUseAfterDownload: vi.fn(),
  setCopiesFollowCloud: vi.fn(),
  setAutoCopyScript: vi.fn(),
}))

vi.mock('../../api', () => ({
  api: mock,
  errorText: (e: unknown) => (e instanceof Error ? e.message : String(e)),
}))

async function loadMod() {
  return import('./presetPrefs')
}

function deferred<T>() {
  let resolve!: (v: T) => void
  let reject!: (e: unknown) => void
  const promise = new Promise<T>((res, rej) => {
    resolve = res
    reject = rej
  })
  return { promise, resolve, reject }
}

beforeEach(() => {
  vi.resetModules()
  mock.getAutoUseAfterDownload.mockReset().mockResolvedValue(true)
  mock.getCopiesFollowCloud.mockReset().mockResolvedValue(false)
  mock.getAutoCopyScript.mockReset().mockResolvedValue(true)
  mock.setAutoUseAfterDownload.mockReset()
  mock.setCopiesFollowCloud.mockReset()
  mock.setAutoCopyScript.mockReset()
})

describe('预设偏好消费派生', () => {
  it('只有明确 ready 且为 true 才算开；loading / error 不猜', async () => {
    const mod = await loadMod()
    expect(mod.presetPrefEnabled({ status: 'ready', value: true, detail: null })).toBe(true)
    expect(mod.presetPrefEnabled({ status: 'ready', value: false, detail: null })).toBe(false)
    expect(mod.presetPrefEnabled({ status: 'loading', value: null, detail: null })).toBe(false)
    expect(mod.presetPrefEnabled({ status: 'error', value: null, detail: 'x' })).toBe(false)
  })
})

describe('预设偏好单一状态源', () => {
  it('初值不猜：三格都是 loading / value=null，读到之后才是 ready', async () => {
    const mod = await loadMod()
    expect(mod.presetPrefsSnapshot().autoUseAfterDownload.value).toBeNull()
    expect(mod.presetPrefsSnapshot().copiesFollowCloud.status).toBe('loading')
    expect(mod.presetPrefsSnapshot().autoCopyScript.value).toBeNull()

    const listener = vi.fn()
    const unsub = mod.subscribePresetPrefs(listener)
    await mod.ensurePresetPrefsLoaded()
    const snap = mod.presetPrefsSnapshot()
    expect(snap.autoUseAfterDownload).toEqual({ status: 'ready', value: true, detail: null })
    expect(snap.copiesFollowCloud).toEqual({ status: 'ready', value: false, detail: null })
    expect(snap.autoCopyScript).toEqual({ status: 'ready', value: true, detail: null })
    expect(listener).toHaveBeenCalled()
    unsub()
  })

  it('读取失败保留 error 与原因，不冒充出厂值，也不连带别的格', async () => {
    mock.getCopiesFollowCloud.mockRejectedValue(new Error('磁盘读不到'))
    const mod = await loadMod()
    mod.subscribePresetPrefs(() => {})
    await mod.ensurePresetPrefsLoaded()
    const snap = mod.presetPrefsSnapshot()
    expect(snap.autoUseAfterDownload).toEqual({ status: 'ready', value: true, detail: null })
    expect(snap.copiesFollowCloud).toEqual({
      status: 'error',
      value: null,
      detail: '磁盘读不到',
    })
    expect(snap.autoCopyScript).toEqual({ status: 'ready', value: true, detail: null })
  })

  it('写入成功才更新快照并广播代次；未 resolve 前保持原值', async () => {
    const mod = await loadMod()
    mod.subscribePresetPrefs(() => {})
    await mod.ensurePresetPrefsLoaded()
    const revBefore = mod.presetPrefsRevisionNow()

    const d = deferred<boolean>()
    mock.setCopiesFollowCloud.mockReturnValueOnce(d.promise)
    const p = mod.setPresetPref('copiesFollowCloud', true)
    expect(mod.presetPrefsSnapshot().copiesFollowCloud).toEqual({
      status: 'ready',
      value: false,
      detail: null,
    })
    expect(mod.presetPrefsRevisionNow()).toBe(revBefore)

    d.resolve(true)
    await expect(p).resolves.toBe(true)
    expect(mod.presetPrefsSnapshot().copiesFollowCloud).toEqual({
      status: 'ready',
      value: true,
      detail: null,
    })
    expect(mod.presetPrefsRevisionNow()).toBe(revBefore + 1)
  })

  it('写入失败：快照保持原值、不改写也不广播', async () => {
    const mod = await loadMod()
    mod.subscribePresetPrefs(() => {})
    await mod.ensurePresetPrefsLoaded()
    const revBefore = mod.presetPrefsRevisionNow()
    mock.setCopiesFollowCloud.mockRejectedValueOnce(new Error('写盘失败'))

    await expect(mod.setPresetPref('copiesFollowCloud', true)).rejects.toThrow('写盘失败')
    expect(mod.presetPrefsSnapshot().copiesFollowCloud).toEqual({
      status: 'ready',
      value: false,
      detail: null,
    })
    expect(mod.presetPrefsRevisionNow()).toBe(revBefore)
  })

  it('重读先回 loading（不拿旧值冒充新结果），再换到新值', async () => {
    const mod = await loadMod()
    mod.subscribePresetPrefs(() => {})
    await mod.ensurePresetPrefsLoaded()

    mock.getCopiesFollowCloud.mockResolvedValue(true)
    const p = mod.reloadPresetPrefs()
    expect(mod.presetPrefsSnapshot().copiesFollowCloud.status).toBe('loading')
    await p
    expect(mod.presetPrefsSnapshot().copiesFollowCloud).toEqual({
      status: 'ready',
      value: true,
      detail: null,
    })
  })

  it('跨组件同步：订阅者同时收到更新；新挂载重新读取同一后端真值', async () => {
    const mod = await loadMod()
    const a = vi.fn()
    const b = vi.fn()
    mod.subscribePresetPrefs(a)
    mod.subscribePresetPrefs(b)
    await mod.ensurePresetPrefsLoaded()

    mock.setAutoUseAfterDownload.mockResolvedValueOnce(false)
    await mod.setPresetPref('autoUseAfterDownload', false)
    expect(a).toHaveBeenCalled()
    expect(b).toHaveBeenCalled()
    expect(mod.presetPrefsSnapshot().autoUseAfterDownload.value).toBe(false)

    /* 新挂载（新模块实例）的消费者从后端重读到的就是刚写进去的那一档 */
    mock.getAutoUseAfterDownload.mockResolvedValue(false)
    vi.resetModules()
    const fresh = await loadMod()
    fresh.subscribePresetPrefs(() => {})
    await fresh.ensurePresetPrefsLoaded()
    expect(fresh.presetPrefsSnapshot().autoUseAfterDownload.value).toBe(false)
  })
})
