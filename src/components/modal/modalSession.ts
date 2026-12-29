/*
 * 模态框会话状态（2026-12-08）。
 *
 * 页面框跟随自己的页签，而不是跟随屏幕事件：
 *   · 切到其他页 → 隐藏，不画遮罩、不抢 Esc、不抢焦点；
 *   · 切回来     → 原样恢复（React 树一直没卸，框里的草稿和步骤都还在）；
 *   · 全局框（后处理 / 导入结果 / 工作台关窗确认）owner=null，一直在。
 *
 * 遮罩所有权也收在这里：同一时刻只有最上面那一扇**可见**框画幕。
 * 后处理框收起时若底下有可见页面框，立刻把幕让出去。
 */
import { createContext, useEffect, useRef, useSyncExternalStore } from 'react'

export interface ModalOwnerState {
  /** null = 全局框，切页不动 */
  owner: string | null
  /** owner 页签此刻是否在前台；页面框隐藏时仍留在 React 树里 */
  active: boolean
}

export const ModalOwnerContext = createContext<ModalOwnerState>({ owner: null, active: true })

/** 与层级表对应：数字越大，越有资格独自画遮罩 */
export const MODAL_PRIORITY_PAGE = 0
/** 后处理是内容区最高层：压过页面上打开的教程 / 放大层 / 通知 */
export const MODAL_PRIORITY_POSTPROCESS = 97
/** 从后处理内部再打开的那一层（嵌套教程），压过后处理那一屏 */
export const MODAL_PRIORITY_NESTED = 98

export interface ModalRecord {
  id: symbol
  owner: string | null
  active: boolean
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

/** 当前可见 / 隐藏的全部模态记录（只读快照，数组本身不可变） */
export function getModalRecords(): readonly ModalRecord[] {
  return records
}

/** 隐藏的页面框不算"在场"：不画幕、不接 Esc、不算下面的页面框 */
export function isModalVisible(record: ModalRecord): boolean {
  return record.active
}

/** 遮罩只归一份：可见 + 有资格，同级取后开的，高优先级压过页面框 */
export function topScrimRecord(list: readonly ModalRecord[] = records): ModalRecord | null {
  let top: ModalRecord | null = null
  for (const record of list) {
    if (!isModalVisible(record) || !record.scrimActive) continue
    if (top === null || record.priority >= top.priority) top = record
  }
  return top
}

/** 当前页有没有可见的页面框；后处理单独收起时靠它决定是否保留自己的渐出 */
export function hasPageModalOpen(): boolean {
  return records.some((record) => record.owner !== null && isModalVisible(record))
}

/** 此刻有没有任何可见模态框（页面框或全局框）—— 页面级全局键盘据此让位 */
export function hasVisibleModal(): boolean {
  return records.some(isModalVisible)
}

/** 只按可变字段判断一条记录有没有变（没变就不必通知订阅者） */
export function modalFieldsEqual(
  a: Pick<ModalRecord, 'owner' | 'active' | 'scrimActive' | 'priority'>,
  b: Pick<ModalRecord, 'owner' | 'active' | 'scrimActive' | 'priority'>,
): boolean {
  return (
    a.owner === b.owner &&
    a.active === b.active &&
    a.scrimActive === b.scrimActive &&
    a.priority === b.priority
  )
}

/** 按 id 原地更新可变字段，不碰数组顺序（切页隐藏 / 回归走这一条） */
export function patchModalFields(
  list: readonly ModalRecord[],
  id: symbol,
  fields: Partial<Pick<ModalRecord, 'owner' | 'active' | 'scrimActive' | 'priority'>>,
): ModalRecord[] {
  return list.map((item) => (item.id === id ? { ...item, ...fields } : item))
}

export interface ModalSessionOptions {
  open: boolean
  owner: string | null
  active: boolean
  close: () => void
  scrimActive?: boolean
  priority?: number
  /** 外部指定的唯一身份（Modal 传给放大层来源上下文的那一个）；不传则自己生成 */
  id?: symbol
}

/**
 * `Modal` 用它登记 / 注销，并拿到"这一刻我是否拥有遮罩"。
 * 切页时 `active` 变化只改可见性、不卸载，回到原页时状态原样恢复。
 */
export function useModalSession({
  open,
  owner,
  active,
  close,
  scrimActive = true,
  priority = MODAL_PRIORITY_PAGE,
  id: externalId,
}: ModalSessionOptions): boolean {
  const idRef = useRef<symbol | null>(null)
  if (idRef.current === null) idRef.current = Symbol('modal')
  const id = externalId ?? idRef.current

  const closeRef = useRef(close)
  closeRef.current = close

  useSyncExternalStore(subscribeModalSession, getModalSessionVersion, getModalSessionVersion)

  /*
   * 注册只认开合：切页时 `active` 变 false→true 不重新入栈，同级框的打开顺序
   *（= 数组顺序）就不会被 React 子树 effect「子先父后」翻过来。
   * 可变字段交给下面那个 effect 原地更新，不参与这里的依赖。
   */
  useEffect(() => {
    if (!open) return
    const record: ModalRecord = {
      id,
      owner,
      active,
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
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id, open])

  /* 按 id 原地更新可变字段，不碰 records 顺序（切页隐藏 / 回归走这一条） */
  useEffect(() => {
    if (!open) return
    const prev = records.find((item) => item.id === id)
    if (prev === undefined) return
    const fields = { owner, active, scrimActive, priority }
    if (modalFieldsEqual(prev, fields)) return
    records = patchModalFields(records, id, fields)
    emit()
  }, [id, open, owner, active, scrimActive, priority])

  return open && active && scrimActive && topScrimRecord()?.id === id
}
