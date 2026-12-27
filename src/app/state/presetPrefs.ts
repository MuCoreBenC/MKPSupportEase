/*
 * 设置页「预设」三格偏好的**唯一状态源**：
 *   ① 「下载之后自动设为使用中」（出厂 = 开）
 *   ② 「复制出来的也跟着云端更新」（出厂 = 关）
 *   ③ 「使用之后自动复制后处理脚本」（出厂 = 开）
 *
 * 真值在后端（`presets/client-defaults.toml` 的 `[Client]` 段解出的最终值），
 * 前端只持有这一份共享快照：设置页那三行开关、预设页的动作与行状态、参数页的重读
 * 都读它，不再各开一份 state、也不在前端猜初值。
 *
 * - 还没读到：`status: 'loading'`、`value: null`（不冒充开/关）；
 * - 读失败：`status: 'error'`、`value: null` + 原始技术细节（不伪装成出厂值）；
 * - 写成功：才把回传的解析值写进快照并广播「预设偏好变了」（预设页 / 参数页据此重读
 *   本地文件与身份账本）；写失败抛给调用方，快照保持原样。
 */
import { useSyncExternalStore } from 'react'

import { api, errorText } from '../../api'

export type PresetPrefKey = 'autoUseAfterDownload' | 'copiesFollowCloud' | 'autoCopyScript'

export type PresetPrefState =
  | { status: 'loading'; value: null; detail: null }
  | { status: 'ready'; value: boolean; detail: null }
  | { status: 'error'; value: null; detail: string }

export type PresetPrefsSnapshot = Record<PresetPrefKey, PresetPrefState>

const KEYS: readonly PresetPrefKey[] = [
  'autoUseAfterDownload',
  'copiesFollowCloud',
  'autoCopyScript',
]

const READS: Record<PresetPrefKey, () => Promise<boolean>> = {
  autoUseAfterDownload: () => api.getAutoUseAfterDownload(),
  copiesFollowCloud: () => api.getCopiesFollowCloud(),
  autoCopyScript: () => api.getAutoCopyScript(),
}

const WRITES: Record<PresetPrefKey, (next: boolean) => Promise<boolean>> = {
  autoUseAfterDownload: (next) => api.setAutoUseAfterDownload(next),
  copiesFollowCloud: (next) => api.setCopiesFollowCloud(next),
  autoCopyScript: (next) => api.setAutoCopyScript(next),
}

const LOADING: PresetPrefState = { status: 'loading', value: null, detail: null }

function emptySnapshot(): PresetPrefsSnapshot {
  return {
    autoUseAfterDownload: LOADING,
    copiesFollowCloud: LOADING,
    autoCopyScript: LOADING,
  }
}

let snapshot: PresetPrefsSnapshot = emptySnapshot()
let loadedOnce = false
let generation = 0
let inflight: Promise<void> | null = null
const listeners = new Set<() => void>()

function notify(): void {
  for (const listener of listeners) listener()
}

function setKey(key: PresetPrefKey, state: PresetPrefState): void {
  snapshot = { ...snapshot, [key]: state }
  notify()
}

function loadPresetPrefs(): Promise<void> {
  if (inflight !== null) return inflight
  const mine = ++generation
  inflight = Promise.all(
    KEYS.map(async (key) => {
      try {
        const value = await READS[key]()
        if (mine !== generation) return
        setKey(key, { status: 'ready', value, detail: null })
      } catch (e) {
        if (mine !== generation) return
        setKey(key, { status: 'error', value: null, detail: errorText(e) })
      }
    }),
  )
    .then(() => undefined)
    .finally(() => {
      if (mine === generation) {
        loadedOnce = true
        inflight = null
      }
    })
  return inflight
}

/** 订阅共享快照；首个订阅者出现时触发一次读取（不猜初值） */
export function subscribePresetPrefs(listener: () => void): () => void {
  listeners.add(listener)
  if (!loadedOnce && inflight === null) void loadPresetPrefs()
  return () => {
    listeners.delete(listener)
  }
}

/** 当前共享快照（不订阅；非 React 的动作读取用） */
export function presetPrefsSnapshot(): PresetPrefsSnapshot {
  return snapshot
}

/** 保证至少读过一次（在途则等它；供跨模块动作在需要时取同一份结果） */
export async function ensurePresetPrefsLoaded(): Promise<PresetPrefsSnapshot> {
  if (inflight !== null) await inflight
  else if (!loadedOnce) await loadPresetPrefs()
  return snapshot
}

/** 整份重读（恢复默认清回"没选过"之后）—— 先把三格置回 loading，不保留旧值冒充新结果 */
export function reloadPresetPrefs(): Promise<void> {
  generation += 1
  inflight = null
  snapshot = emptySnapshot()
  notify()
  loadedOnce = false
  return loadPresetPrefs()
}

/* ---------- 变更代次：预设页 / 参数页据此重读本地文件与身份账本 ---------- */

let revision = 0
const revisionListeners = new Set<() => void>()

/**
 * **预设页那一格偏好改过了**（写成功之后调）。
 * 与 `deliveryMutated` 分开：这一格只改"账本怎么算"，重读本地文件 + 身份账本
 * （都是扫盘、不发网络），不必把目录那一路也重读一遍。
 */
export function presetPrefsMutated(): void {
  revision += 1
  for (const listener of revisionListeners) listener()
}

/** 预设偏好代次当前值（单测 / 同步读） */
export function presetPrefsRevisionNow(): number {
  return revision
}

/** 预设页偏好代次。放进 effect 依赖里：变了就把"本地文件 + 身份账本"重新读一遍 */
export function usePresetPrefsRevision(): number {
  return useSyncExternalStore(
    (listener) => {
      revisionListeners.add(listener)
      return () => {
        revisionListeners.delete(listener)
      }
    },
    () => revision,
  )
}

/* ---------- 写 ---------- */

/**
 * 写一格偏好：**写成功才更新快照**（用后端回传的解析值），随后广播代次；
 * 写失败直接抛出，快照保持原样，由调用方显示错误。
 */
export async function setPresetPref(key: PresetPrefKey, next: boolean): Promise<boolean> {
  const got = await WRITES[key](next)
  setKey(key, { status: 'ready', value: got, detail: null })
  presetPrefsMutated()
  return got
}

/* ---------- 读（React） ---------- */

function getSnapshot(): PresetPrefsSnapshot {
  return snapshot
}

/** 三格偏好的共享派生快照 */
export function usePresetPrefs(): PresetPrefsSnapshot {
  return useSyncExternalStore(subscribePresetPrefs, getSnapshot, getSnapshot)
}

/** 订阅一格偏好 */
export function usePresetPref(key: PresetPrefKey): PresetPrefState {
  return usePresetPrefs()[key]
}

/**
 * 消费侧的保守派生：只有明确读到「开」才算开；loading / error / 关都按 false 处理。
 * 这只影响本次动作 / 展示，不改写偏好本身；错误状态仍留在 `PresetPrefState` 里。
 */
export function presetPrefEnabled(pref: PresetPrefState): boolean {
  return pref.status === 'ready' && pref.value
}
