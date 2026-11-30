/*
 * 「去标注台，打开这一张」的信号（2026-11-30）。
 *
 * # 为什么不走 props
 *
 * 外壳把每页的节点**缓存住**（`App.tsx` 的 `held.current`）：切走的页元素引用不变，
 * 切回来不重渲染 —— 从资产库点「去标注台」时带着新 props 进去，常驻的标注台拿到的
 * 还是它第一次那一副 props（实测：点了没换图）。所以这一跳走总线。
 *
 * # 谁敲、谁听
 *
 * - **敲**：资产库详情卡的「去标注台」（`AssetsPage` → 外壳 `goto`）。
 * - **听**：标注台 —— 收到就把那张图换上去（见 `AnnotatePage` 的 `jump`）。
 *
 * ★ 与 `assetsBus` / `pageActions` 同一条路子：模块级 store + `useSyncExternalStore`。
 *   不要改成 Context —— 那些页**不重渲染**，Context 传不进去。
 */

/** 要打开的那张（资产 id）+ 一次性的 `nonce`（同一条连点两次也要能再落地一次） */
export interface AnnotateJump {
  id: string
  nonce: number
}

let jump: AnnotateJump | null = null
let seq = 0
const listeners = new Set<() => void>()

export const annotateBus = {
  subscribe(fn: () => void): () => void {
    listeners.add(fn)
    return () => {
      listeners.delete(fn)
    }
  },
  /** 给 `useSyncExternalStore` 的快照（没变过就是同一个对象，别每次新建） */
  get(): AnnotateJump | null {
    return jump
  },
  /** 跳过去打开这一张 */
  open(id: string): void {
    seq += 1
    jump = { id, nonce: seq }
    for (const fn of listeners) fn()
  },
}
