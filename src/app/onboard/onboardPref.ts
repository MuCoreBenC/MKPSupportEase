/*
 * 「操作引导」那**一个开关**与**每趟走到哪儿了**（2026-11-30）。
 *
 * # 开关
 *
 * `STORAGE.clientOnboard`，与「保存参数后的重新切片提示」是**两个键**（两件事）：
 * 一个管保存后回切片器重切那一屏，一个管这套悬浮提示与左上角教程入口。
 * 没设过取 `presets/client-defaults.toml` 的 `[Client] OnboardShow`（前端不另写默认值）。
 *
 * ★ **关掉再打开 = 从头再走一遍**（作者定的语义：「他再打开了……又可以再消失」）——
 *   所以 `set(true)` 在上一刻是关着的时候顺手清进度。只在设置页那一处调这个 setter。
 *
 * # 进度
 *
 * 一个键装全部趟次（`{ [tourId]: { step, done } }`）：一次读、一次写、一处广播。
 * 页面是常驻挂载的，不广播就会出现"提示这头已经走完、那头还在第一步"。
 * 读坏 / 越界一律当"还没开始"（`engine.ts` 的 `normalizeProgress`）——
 * 一个坏值不该把引导永久关掉。
 */

import { useCallback, useSyncExternalStore } from 'react'

import { STORAGE } from '../../api/storageKeys'
import { useSyncedStickyState } from '../../hooks/useSyncedStickyState'
import { clientDefaults } from '../state/clientDefaults'
import type { TourMap } from './engine'
import type { TourProgress } from './types'

function isBool(v: unknown): v is boolean {
  return typeof v === 'boolean'
}

/* ---------- 开关 ---------- */

/**
 * 开关的**可订阅**版本（设置页那一格、教程入口、提示层都读它）：
 * 写的时候 `useSyncedStickyState` 广播一声，三处同帧变。
 */
export function useOnboardPref(): [boolean, (v: boolean) => void] {
  const [on, setOn] = useSyncedStickyState<boolean>(
    STORAGE.clientOnboard,
    clientDefaults().onboardShow,
    isBool,
  )
  /* 关 → 开：清进度 + 悬浮入口回默认位，让这一趟从头再走一遍（见文件头） */
  const set = useCallback(
    (v: boolean) => {
      if (v && !on) resetOnboard()
      setOn(v)
    },
    [on, setOn],
  )
  return [on, set]
}

/* ---------- 进度（一个键装全部趟次） ---------- */

const EVT = 'mkp:onboard:tours'

let cache: TourMap | null = null

function oneProgress(v: unknown): TourProgress | null {
  if (typeof v !== 'object' || v === null) return null
  const o = v as { step?: unknown; done?: unknown }
  const step = typeof o.step === 'number' && Number.isFinite(o.step) ? Math.trunc(o.step) : 0
  return { step, done: o.done === true }
}

function parse(raw: string | null): TourMap {
  if (raw === null) return {}
  try {
    const v = JSON.parse(raw) as unknown
    if (typeof v !== 'object' || v === null || Array.isArray(v)) return {}
    const out: TourMap = {}
    for (const [id, p] of Object.entries(v as Record<string, unknown>)) {
      const one = oneProgress(p)
      if (one !== null) out[id] = one
    }
    return out
  } catch {
    /* 读坏按"还没开始"—— 上面那条口径 */
    return {}
  }
}

function snapshot(): TourMap {
  if (cache === null) {
    try {
      cache = parse(localStorage.getItem(STORAGE.clientOnboardTours))
    } catch {
      cache = {}
    }
  }
  return cache
}

function commit(next: TourMap): void {
  cache = next
  try {
    localStorage.setItem(STORAGE.clientOnboardTours, JSON.stringify(next))
  } catch {
    /* 无痕模式：存不了就算了，这一趟仍在内存里走完 */
  }
  window.dispatchEvent(new Event(EVT))
}

function subscribe(fn: () => void): () => void {
  const onStorage = (e: StorageEvent) => {
    if (e.key !== STORAGE.clientOnboardTours) return
    cache = null
    fn()
  }
  window.addEventListener(EVT, fn)
  window.addEventListener('storage', onStorage)
  return () => {
    window.removeEventListener(EVT, fn)
    window.removeEventListener('storage', onStorage)
  }
}

/** 全部趟次的进度（`TourLayer` 读它；写入走下面两个函数） */
export function useTourMap(): TourMap {
  return useSyncExternalStore(subscribe, snapshot, snapshot)
}

/** 把某一趟写到第几步（**整表写回**；调用方负责先读出当前表） */
export function setTourProgress(id: string, p: TourProgress): void {
  commit({ ...snapshot(), [id]: p })
}

/* ---------- 悬浮入口拖到哪儿了 ---------- */

export interface EntryPos {
  /** 相对页面容器左上角的像素 */
  left: number
  top: number
}

function isPos(v: unknown): v is EntryPos {
  if (typeof v !== 'object' || v === null) return false
  const o = v as { left?: unknown; top?: unknown }
  return (
    typeof o.left === 'number' &&
    Number.isFinite(o.left) &&
    typeof o.top === 'number' &&
    Number.isFinite(o.top)
  )
}

const POS_EVT = 'mkp:onboard:pos'
/** 缓存：`undefined` = 还没读过盘 */
let posCache: EntryPos | null | undefined

/** 拖过的位置；没拖过 / 读坏 = `null`（走 CSS 的默认位） */
export function readEntryPos(): EntryPos | null {
  try {
    const raw = localStorage.getItem(STORAGE.clientOnboardPos)
    if (raw === null) return null
    const v = JSON.parse(raw) as unknown
    return isPos(v) ? v : null
  } catch {
    return null
  }
}

function posSnapshot(): EntryPos | null {
  if (posCache === undefined) posCache = readEntryPos()
  return posCache
}

function posSubscribe(fn: () => void): () => void {
  window.addEventListener(POS_EVT, fn)
  return () => window.removeEventListener(POS_EVT, fn)
}

/** 记下拖完的位置（松手时写一次，拖动过程中不写盘） */
export function writeEntryPos(p: EntryPos): void {
  posCache = p
  try {
    localStorage.setItem(STORAGE.clientOnboardPos, JSON.stringify(p))
  } catch {
    /* 无痕模式：存不了就这一趟算数 */
  }
  window.dispatchEvent(new Event(POS_EVT))
}

function clearEntryPos(): void {
  posCache = null
  try {
    localStorage.removeItem(STORAGE.clientOnboardPos)
  } catch {
    /* 同上 */
  }
  window.dispatchEvent(new Event(POS_EVT))
}

/**
 * 拖过的位置（可订阅）：`null` = 还没拖过，走 CSS 的默认位。
 *
 * ★ 为什么要有订阅：**"从头再来"要把它也复位**（关掉再打开 / 重看引导），
 *   而入口组件常驻挂载 —— 不广播的话，位置会停在原地直到重开窗口。
 */
export function useEntryPos(): EntryPos | null {
  return useSyncExternalStore(posSubscribe, posSnapshot, posSnapshot)
}

/**
 * 引导的**"从头再来"**：进度清空 + 悬浮入口的位置回默认。
 *
 * 两个入口共用这一处：设置页的「重看引导」、以及开关关掉再打开。
 * 位置一起复位是同一个语义（作者 2026-11-30：「重新打开……才恢复到默认的位置」）。
 */
export function resetOnboard(): void {
  commit({})
  clearEntryPos()
}
