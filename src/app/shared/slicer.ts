/*
 * 切片软件偏好的**唯一状态机与唯一派生**。
 *
 * # 事实
 *
 * 只有一格：默认用哪个切片软件打开模型（`value` = 内置档 / 跟随系统 / 从磁盘指定的
 * 自定义应用 `app`）。它落 localStorage 的两个键（`STORAGE.clientSlicer` /
 * `STORAGE.clientSlicerApp`），没设过取 `presets/client-defaults.toml` 的 `[Client] Slicer`
 * （启动时经 `clientDefaults()` 递进来）。
 *
 * 设置页与首页 / 校准页的「打开模型」框读的是同一份模块级快照（`useSyncExternalStore`），
 * 不再各自持一份 React state；写入只经这里，改完同帧广播给所有消费者，并顺手把快照
 * 重新写进 localStorage。别的 chunk / 窗口发生写入时，靠同名的自定义事件与 `storage`
 * 事件从盘上重读 —— 新挂载的消费者在订阅时也会先重读一次，不吃到过期的首帧值。
 *
 * # 派生
 *
 * 「显示成哪一档、下拉列哪些项、那行小字说什么、交给壳的打开参数」都由纯函数
 * `deriveSlicerView` / `slicerArgsOf` 给出：
 * - `'custom'` 但应用记录不在（清过缓存）：显示回落 `'system'`，打开参数也回落
 *   `{ slicer: 'system' }` —— 值不在选项里时触发器显示原 id 更难懂；
 * - 切回内置档**不删**自定义应用记录（下次想切回来不用重挑）；
 * - 「其他应用…」是动作项（`SLICER_CHOOSE`），不是值；选中它走系统对话框，
 *   取消（`null`）什么都不写，挑中即存下并切到 `'custom'`；
 * - 框里选中的就是默认值 —— 没有「仅这一次」这种临时状态。
 *
 * # 系统默认应用
 *
 * 「跟随系统默认」在这台机器上指谁只由壳回答（`api.getSystemSlicerApp`）。它也是
 * 一份共享快照：所有消费者看到同一个答案，有订阅者时在窗口重新拿到焦点时重问；
 * 问不到为 `null`，界面回落该档自己的说明，不编名字。
 */

import { useMemo, useSyncExternalStore } from 'react'
import { api } from '../../api'
import type { SlicerApp } from '../../api/contract'
import { STORAGE } from '../../api/storageKeys'
import { useT, type StringKey, type Tr } from '../../i18n'
import { clientDefaults } from '../state/clientDefaults'

/** 四档，**id 是给壳的契约**（跟随系统 = 交给系统关联程序，不指定具体应用） */
export type SlicerId = 'system' | 'bambu' | 'orca' | 'custom'

/** 内置三档的词（走字典 —— 应用名进表：换语言不该让下拉认出另一个应用） */
export const SLICER_CHOICES: { id: SlicerId; label: StringKey; hint: StringKey }[] = [
  { id: 'system', label: 'slicer.choices.system.label', hint: 'slicer.choices.system.hint' },
  { id: 'bambu', label: 'slicer.choices.bambu.label', hint: 'slicer.choices.bambu.hint' },
  { id: 'orca', label: 'slicer.choices.orca.label', hint: 'slicer.choices.orca.hint' },
]

/** 「跟随系统默认」那一档（问不到应用名时回落的就是它自己的 hint） */
const SYSTEM_CHOICE = SLICER_CHOICES[0]

/**
 * 下拉里那条**动作项**（不是真的档位）：选中它 = 去磁盘挑一个（走
 * `api.pickSlicerApp`）。与任何 `SlicerId` 都不同名，调用点一眼认出"这是动作、不是值"。
 */
export const SLICER_CHOOSE = '__choose'

export interface SlicerState {
  /** 默认打开模型用哪一档 */
  value: SlicerId
  /** 从磁盘指定的那个应用（切回内置档不删；选 `custom` 时它必须非空） */
  app: SlicerApp | null
}

export interface SlicerView {
  /** 下拉触发器应当显示的档（`custom` 无记录时回落 `system`） */
  shown: SlicerId
  /** 显示为 `custom` 时的应用记录，否则 `null` */
  customApp: SlicerApp | null
  /** 下拉选项：内置三档 +（有记录时）自定义一条 + 末条动作项「其他应用…」 */
  options: { value: string; label: string; note: string }[]
  /** 「跟随系统默认」在这台机器上指谁的说明（问不到回落该档 hint） */
  systemLine: string
  /** 递给壳的打开参数（`api.openModel` 的 opts） */
  args: { slicer: SlicerId; slicerApp?: string }
}

function isSlicerId(v: unknown): v is SlicerId {
  return v === 'system' || v === 'bambu' || v === 'orca' || v === 'custom'
}

function isSlicerApp(v: unknown): v is SlicerApp | null {
  if (v === null) return true
  if (typeof v !== 'object') return false
  const o = v as { name?: unknown; path?: unknown }
  return typeof o.name === 'string' && typeof o.path === 'string'
}

function sameApp(a: SlicerApp | null, b: SlicerApp | null): boolean {
  if (a === null || b === null) return a === b
  return a.name === b.name && a.path === b.path
}

/* ---------------------------------------------------------------------------
 * 偏好 store（localStorage + 同帧广播）
 * ------------------------------------------------------------------------- */

const KEY_VALUE = STORAGE.clientSlicer
const KEY_APP = STORAGE.clientSlicerApp
const EVT_VALUE = `mkp:synced-sticky:${KEY_VALUE}`
const EVT_APP = `mkp:synced-sticky:${KEY_APP}`

let state: SlicerState | null = null
const listeners = new Set<() => void>()
let boundWindow: Window | null = null

function readStored(): SlicerState | null {
  if (typeof localStorage === 'undefined') return null
  try {
    const rawValue = localStorage.getItem(KEY_VALUE)
    const rawApp = localStorage.getItem(KEY_APP)
    let value: SlicerId = clientDefaults().slicer
    if (rawValue !== null) {
      try {
        const parsed = JSON.parse(rawValue) as unknown
        if (isSlicerId(parsed)) value = parsed
      } catch {
        /* 坏值按出厂档 —— 判据仍是 client-defaults.toml */
      }
    }
    let app: SlicerApp | null = null
    if (rawApp !== null) {
      try {
        const parsed = JSON.parse(rawApp) as unknown
        if (isSlicerApp(parsed)) app = parsed
      } catch {
        /* 坏值当没有记录 */
      }
    }
    return { value, app }
  } catch {
    /* 存储不可用（隐私模式 / 配额满）：不改内存里这一格 */
    return null
  }
}

function getSnapshot(): SlicerState {
  if (state === null) {
    state = readStored() ?? { value: clientDefaults().slicer, app: null }
  }
  return state
}

function notify(): void {
  for (const listener of listeners) listener()
}

function refreshFromStorage(): void {
  const next = readStored()
  if (next === null) return
  const cur = state
  if (cur !== null && cur.value === next.value && sameApp(cur.app, next.app)) return
  state = next
  notify()
}

function onStorageSignal(): void {
  refreshFromStorage()
}

function onStorageEvent(e: StorageEvent): void {
  if (e.key !== null && e.key !== KEY_VALUE && e.key !== KEY_APP) return
  refreshFromStorage()
}

function bindWindow(): void {
  if (boundWindow !== null || typeof window === 'undefined') return
  boundWindow = window
  window.addEventListener(EVT_VALUE, onStorageSignal)
  window.addEventListener(EVT_APP, onStorageSignal)
  window.addEventListener('storage', onStorageEvent)
}

function unbindWindow(): void {
  const win = boundWindow
  if (win === null) return
  boundWindow = null
  win.removeEventListener(EVT_VALUE, onStorageSignal)
  win.removeEventListener(EVT_APP, onStorageSignal)
  win.removeEventListener('storage', onStorageEvent)
}

function signal(): void {
  if (typeof window === 'undefined') return
  for (const [name, detail] of [
    [EVT_VALUE, getSnapshot().value],
    [EVT_APP, getSnapshot().app],
  ] as const) {
    const evt =
      typeof CustomEvent === 'function'
        ? new CustomEvent(name, { detail })
        : new Event(name)
    window.dispatchEvent(evt)
  }
}

function commit(next: SlicerState): void {
  state = next
  let persisted = true
  try {
    localStorage.setItem(KEY_VALUE, JSON.stringify(next.value))
    localStorage.setItem(KEY_APP, JSON.stringify(next.app))
  } catch {
    /* 无痕模式 / 配额满：内存里仍生效，跨 chunk 同步这一趟就没有了 */
    persisted = false
  }
  notify()
  if (persisted) signal()
}

/** 订阅切片偏好变更（组件走 `useSlicerState`，这个直接出口供集成与单测使用） */
export function subscribeSlicerPrefs(listener: () => void): () => void {
  listeners.add(listener)
  bindWindow()
  /* 新挂载的消费者先对一次盘：别组件写过、这一份还没收到事件时不吃过期首帧 */
  refreshFromStorage()
  return () => {
    listeners.delete(listener)
    if (listeners.size === 0) unbindWindow()
  }
}

/** 当前落盘那一份（不订阅）。供打开动作在点击当下取最新值 */
export function currentSlicerState(): SlicerState {
  return getSnapshot()
}

/** 写内置档 / 跟随系统。切回内置档不删自定义应用记录 */
export function setSlicerValue(value: SlicerId): void {
  const cur = getSnapshot()
  if (cur.value === value) return
  commit({ value, app: cur.app })
}

/** 写自定义应用并切到 `custom`（挑中那一刻一次提交） */
export function setSlicerCustomApp(app: SlicerApp): void {
  const cur = getSnapshot()
  if (cur.value === 'custom' && sameApp(cur.app, app)) return
  commit({ value: 'custom', app })
}

/**
 * 下拉选中的统一动作：值项直接写；「其他应用…」走系统对话框，挑中即存并切到
 * `custom`，取消（`null`）什么都不写。返回是否产生了一次写入。
 */
export async function selectSlicer(raw: string): Promise<boolean> {
  if (raw !== SLICER_CHOOSE) {
    if (!isSlicerId(raw)) throw new Error(`unknown slicer option: ${raw}`)
    setSlicerValue(raw)
    return true
  }
  const picked = await api.pickSlicerApp()
  if (picked === null) return false
  setSlicerCustomApp(picked)
  return true
}

/** 订阅整份偏好 */
export function useSlicerState(): SlicerState {
  return useSyncExternalStore(subscribeSlicerPrefs, getSnapshot, getSnapshot)
}

/* ---------------------------------------------------------------------------
 * 系统默认应用（共享快照，按订阅者数挂 / 摘 focus 监听）
 * ------------------------------------------------------------------------- */

let systemApp: SlicerApp | null = null
let systemSubscribers = 0
let systemFocusWindow: Window | null = null
let systemInflight: Promise<void> | null = null
const systemListeners = new Set<() => void>()

function notifySystem(): void {
  for (const listener of systemListeners) listener()
}

function refreshSystemApp(): Promise<void> {
  if (systemInflight !== null) return systemInflight
  systemInflight = Promise.resolve()
    .then(() => api.getSystemSlicerApp())
    .then(
      (found) => {
        if (!sameApp(found, systemApp)) {
          systemApp = found
          notifySystem()
        }
      },
      () => {
        /* 问不出来不是错：界面回落该档自己的说明，不编名字 */
      },
    )
    .finally(() => {
      systemInflight = null
    })
  return systemInflight
}

/** 问一次系统关联应用（共享快照的唯一刷新入口；失败保持已有值） */
export function refreshSystemSlicerApp(): Promise<void> {
  return refreshSystemApp()
}

/** 系统关联应用当前共享快照（问不到为 `null`） */
export function currentSystemSlicerApp(): SlicerApp | null {
  return systemApp
}

function onSystemFocus(): void {
  void refreshSystemApp()
}

function subscribeSystem(listener: () => void): () => void {
  systemListeners.add(listener)
  if (systemSubscribers === 0 && typeof window !== 'undefined') {
    systemFocusWindow = window
    window.addEventListener('focus', onSystemFocus)
  }
  systemSubscribers += 1
  /* 每次新挂载都问一次：那个框每次打开都是新答案，系统关联可能刚在别处改过 */
  void refreshSystemApp()
  return () => {
    systemListeners.delete(listener)
    systemSubscribers -= 1
    if (systemSubscribers === 0 && systemFocusWindow !== null) {
      systemFocusWindow.removeEventListener('focus', onSystemFocus)
      systemFocusWindow = null
    }
  }
}

/**
 * 「跟随系统默认」到底交给谁 —— 问壳（`api.getSystemSlicerApp`，系统真值）。
 * 问不出来 / 还没答上来一律 `null`：调用方按"不知道"渲染（回落原来那句话术，不编）。
 */
export function useSystemSlicerApp(): SlicerApp | null {
  return useSyncExternalStore(subscribeSystem, currentSystemSlicerApp, currentSystemSlicerApp)
}

/* ---------------------------------------------------------------------------
 * 纯派生
 * ------------------------------------------------------------------------- */

/** 显示档：`custom` 但应用记录不在（清过缓存）就按跟随系统显示 */
export function resolveSlicerShown(value: SlicerId, app: SlicerApp | null): SlicerId {
  return value === 'custom' && app === null ? 'system' : value
}

/** 内置三档 +（有自定义记录时）自定义一条（不含末条动作项） */
export function slicerOptionsOf(
  tr: Tr,
  app: SlicerApp | null,
  systemApp: SlicerApp | null,
): { value: string; label: string; note: string }[] {
  const base = SLICER_CHOICES.map((c) => ({
    value: c.id,
    label: tr(c.label),
    note: c.id === 'system' ? systemSlicerLine(tr, systemApp) : tr(c.hint),
  }))
  if (app === null) return base
  return [...base, { value: 'custom', label: app.name, note: tr('slicer.customNote') }]
}

/**
 * 「跟随系统默认」**在这台机器上**是什么意思。三处说同一句：下拉那条 note、
 * 设置页下面那行小字、「打开模型」框里那行。
 * 问不到应用名（`null`）就回落那一档自己的说明，不编一个名字顶上。
 */
export function systemSlicerLine(tr: Tr, systemApp: SlicerApp | null): string {
  return systemApp === null
    ? tr(SYSTEM_CHOICE.hint)
    : tr('slicer.systemLine', { name: systemApp.name })
}

/** 设置页与「打开模型」框共用的完整下拉选项：内置 + 自定义 + 动作项「其他应用…」 */
export function slicerFieldOptions(
  tr: Tr,
  app: SlicerApp | null,
  systemApp: SlicerApp | null,
): { value: string; label: string; note: string }[] {
  return [
    ...slicerOptionsOf(tr, app, systemApp),
    {
      value: SLICER_CHOOSE,
      label: tr('settings.slicer.other'),
      note: tr('settings.slicer.otherNote'),
    },
  ]
}

/**
 * 递给壳的那份「用哪个打开」（`api.openModel` 的 opts）。
 * 定的是 `'custom'` 时把**路径**一起带上（壳读不到 webview 的 localStorage）；
 * 记录不在（清过缓存）就回落跟随系统 —— 不递一个壳解析不了的值。
 */
export function slicerArgsOf(
  value: SlicerId,
  app: SlicerApp | null,
): { slicer: SlicerId; slicerApp?: string } {
  const shown = resolveSlicerShown(value, app)
  if (shown !== 'custom') return { slicer: shown }
  /* shown === 'custom' 蕴含 app !== null（见 resolveSlicerShown） */
  return app === null ? { slicer: 'system' } : { slicer: 'custom', slicerApp: app.path }
}

/** 打开模型当下取递壳参数（点击时读 store 最新值，不吃组件闭包里的旧值） */
export function currentSlicerArgs(): { slicer: SlicerId; slicerApp?: string } {
  const s = currentSlicerState()
  return slicerArgsOf(s.value, s.app)
}

/** 唯一派生入口：同样的状态 + 系统关联 + 词表必得同样的视图 */
export function deriveSlicerView(input: {
  value: SlicerId
  app: SlicerApp | null
  systemApp: SlicerApp | null
  tr: Tr
}): SlicerView {
  const { value, app, systemApp, tr } = input
  const shown = resolveSlicerShown(value, app)
  return {
    shown,
    customApp: shown === 'custom' ? app : null,
    options: slicerFieldOptions(tr, app, systemApp),
    systemLine: systemSlicerLine(tr, systemApp),
    args: slicerArgsOf(value, app),
  }
}

/** 设置页与「打开模型」框共用的派生视图（状态 + 系统关联 + 当前语言） */
export function useSlicerView(): SlicerView {
  const state = useSlicerState()
  const systemApp = useSystemSlicerApp()
  const tr = useT()
  return useMemo(
    () => deriveSlicerView({ value: state.value, app: state.app, systemApp, tr }),
    [state, systemApp, tr],
  )
}
