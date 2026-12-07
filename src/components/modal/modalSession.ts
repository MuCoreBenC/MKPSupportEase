/*
 * 模态框会话状态（2026-12-08）。
 *
 * 两个老问题都出在"每扇框各管各的"：
 *   · 页面框各画一层 scrim，后处理框（layer 92）收起时它的 scrim 还盖着页面框；
 *   · PageSlot / 工作台 pageSlot 常驻不卸载，切页后页面自己的框还挂在屏幕上。
 *
 * 这里只做一件事：把"谁开着、归哪一页、谁有权画遮罩"收成一份状态。
 * 组件不直接读全局数组 —— React 用 `useSyncExternalStore` 订阅版本号，
 * 任一框开合 / 释放遮罩后，所有 `Modal` 同帧重算自己的 `ownsScrim`。
 */
import { createContext, useEffect, useRef, useSyncExternalStore } from 'react'

/** null = 全局框（后处理、导入结果、工作台关窗确认），切页不动 */
export const ModalOwnerContext = createContext<string | null>(null)

/** 与层级表对应：数字越大，越有资格独自画遮罩 */
export const MODAL_PRIORITY_PAGE = 0
export const MODAL_PRIORITY_POSTPROCESS = 92

export interface ModalRecord {
  id: symbol
  owner: string | null
  close: () => void
  scrimActive: boolean
  priority: number
}

let records: ModalRecord[] = []
let version = 0
const listeners = new Set<() => void>()

function emit(): void {
  version += 1
  for (const listener of listeners) listener()
}

export function subscribeModalSession(listener: () => void): () => void {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

export function getModalSessionVersion(): number {
  return version
}

/** 切页时页面框该不该收：全局框（owner=null）永远留着 */
export function shouldCloseOnTabLeave(owner: string | null, nextTab: string): boolean {
  return owner !== null && owner !== nextTab
}

/** 遮罩只归一份：同级取最后开的，高优先级永远压过页面框 */
export function topScrimRecord(list: readonly ModalRecord[] = records): ModalRecord | null {
  let top: ModalRecord | null = null
  for (const record of list) {
    if (!record.scrimActive) continue
    if (top === null || record.priority >= top.priority) top = record
  }
  return top
}

/** 外壳切页调用：只关 owner 已变的页面框，不动全局框 */
export function closePageModals(nextTab: string): void {
  for (const record of [...records]) {
    if (shouldCloseOnTabLeave(record.owner, nextTab)) record.close()
  }
}

/** 还有没有页面框开着；后处理单独收起时靠它决定是否保留自己的渐出 */
export function hasPageModalOpen(): boolean {
  return records.some((record) => record.owner !== null)
}

export interface ModalSessionOptions {
  open: boolean
  owner: string | null
  close: () => void
  scrimActive?: boolean
  priority?: number
}

/**
 * `Modal` 用它登记 / 注销，并拿到"这一刻我是否拥有遮罩"。
 * 收起起手把 `scrimActive` 传 false，遮罩立刻让给下面的页面框，不等 morph 播完。
 */
export function useModalSession({
  open,
  owner,
  close,
  scrimActive = true,
  priority = MODAL_PRIORITY_PAGE,
}: ModalSessionOptions): boolean {
  const idRef = useRef<symbol | null>(null)
  if (idRef.current === null) idRef.current = Symbol('modal')
  const id = idRef.current

  const closeRef = useRef(close)
  closeRef.current = close

  useSyncExternalStore(subscribeModalSession, getModalSessionVersion, getModalSessionVersion)

  useEffect(() => {
    if (!open) return
    const record: ModalRecord = {
      id,
      owner,
      close: () => closeRef.current(),
      scrimActive,
      priority,
    }
    records.push(record)
    emit()
    return () => {
      records = records.filter((item) => item.id !== id)
      emit()
    }
  }, [id, open, owner, scrimActive, priority])

  return open && scrimActive && topScrimRecord()?.id === id
}
