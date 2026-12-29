/*
 * 放大层层级与生命周期的**纯函数状态机**（2026-12-29）。
 *
 * 反复踩到的坑：后处理那一屏（`.layer` = `--z-postprocess: 97`）把从它内部点开的
 * 放大层压在下面 —— 原来各调用点传 `elevated={insideModal}`，只把放大层抬到
 * `--z-zoom-elevated: 95`，低于 97。各点各判、数字又几经调整，于是同类事故反复出现。
 *
 * 这里把「谁触发的」与「该浮到哪一层」收成唯一一份判据：
 *   · 来源（`ZoomOrigin`）由 `Modal` 经 `InsideModalContext` 提供 —— 不靠调用点写死；
 *   · 档位（`ZoomTier`）由 `resolveZoomTier(origin, modalRecords)` 结合当前可见模态会话
 *     算出来，含「后处理内部放大层要压过后处理」这条例外；
 *   · 生命周期（`zoomTransition`）是一台纯 reducer：打开 / 进场 / 收起 / 卸掉 /
 *     切页 / 模态会话变化，全部走同一条事务，返回要通知哪些放大层立即收起的副作用。
 *
 * 纯函数、无 DOM、无 React —— 单测把「来源 × 后处理是否活跃」矩阵与所有事务路径锁住。
 */
import { MODAL_PRIORITY_POSTPROCESS, type ModalRecord } from '../modal/modalSession'

/** 放大层的三档层级（对应 `--z-zoom-page` / `--z-zoom-elevated` / `--z-zoom-postprocess`） */
export type ZoomTier = 'page' | 'elevated' | 'postprocess'

/** 这张放大图是从哪个窗口触发出来的 */
export type ZoomOrigin =
  | { kind: 'page' }
  | { kind: 'modal'; layerId: symbol; priority: number; nested: boolean }

/** 一层放大预览的生命周期阶段 */
export type ZoomPhase = 'opening' | 'open' | 'closing'

export interface ZoomSession {
  id: symbol
  origin: ZoomOrigin
  tier: ZoomTier
  phase: ZoomPhase
}

export interface ZoomState {
  sessions: ZoomSession[]
}

export const initialZoomState: ZoomState = { sessions: [] }

/** 需要 ZoomLayer 执行收起的会话（`immediate=true` = 直接卸、不播 200ms 倒放） */
export interface ZoomCloseEffect {
  id: symbol
  immediate: boolean
}

export interface ZoomTransition {
  state: ZoomState
  close: ZoomCloseEffect[]
}

export type ZoomEvent =
  | { type: 'OPEN'; id: symbol; origin: ZoomOrigin; records: readonly ModalRecord[] }
  | { type: 'OPENED'; id: symbol }
  | { type: 'CLOSE'; id: symbol }
  | { type: 'GONE'; id: symbol }
  | { type: 'PAGE_CHANGE' }
  | { type: 'SESSION_CHANGED'; records: readonly ModalRecord[] }

/** 此刻有没有可见的后处理（或更高）模态框 —— 与 `modalSession` 的可见性口径同源 */
export function hasVisiblePostProcess(records: readonly ModalRecord[]): boolean {
  return records.some((r) => r.active && r.priority >= MODAL_PRIORITY_POSTPROCESS)
}

/**
 * 按触发来源与当下可见模态会话，算出这一层放大预览该在哪个档位。
 *
 * - 来源属于后处理那一屏（含从它内部再打开的嵌套教程）⇒ `postprocess`（99），
 *   这是「后处理是内容区最高层」的唯一例外：它自己打开的图要盖过自己；
 * - 来源在普通模态框里，且后处理没活跃 ⇒ `elevated`（95），盖过那扇框、低于通知；
 * - 其余（页面里点开的图，或后处理活跃时的低来源放大层）⇒ `page`（91），
 *   低于后处理那一屏 97，不许反过来压住进度询问框。
 */
export function resolveZoomTier(
  origin: ZoomOrigin,
  records: readonly ModalRecord[] = [],
): ZoomTier {
  if (
    origin.kind === 'modal' &&
    (origin.priority >= MODAL_PRIORITY_POSTPROCESS || origin.nested)
  ) {
    return 'postprocess'
  }
  if (origin.kind === 'modal' && !hasVisiblePostProcess(records)) {
    return 'elevated'
  }
  return 'page'
}

/** 来源 Modal 是否还活着且在前台（页面来源恒真） */
function originAlive(origin: ZoomOrigin, records: readonly ModalRecord[]): boolean {
  if (origin.kind === 'page') return true
  return records.some((r) => r.id === origin.layerId && r.active)
}

/**
 * 唯一的状态转移。纯函数：给定当前状态与一个事件，返回下一状态与要执行的收起动作。
 *
 * - `OPEN`：同一 id 幂等；新层上位时把还开着的层立即收掉（同时只许一张遮罩在屏上）；
 * - `OPENED`：进场动画落地，阶段转 `open`；
 * - `CLOSE`：用户请求收起（Esc / × / 点空白 / closeSignal），只标记 `closing`，
 *   由 ZoomLayer 自己播 200ms 倒放，`GONE` 才真正注销；
 * - `GONE`：倒放结束 / 立即卸层后的注销，幂等；
 * - `PAGE_CHANGE`：切页 → 所有层立即卸（旧页面已经不在了，倒放只会留在新页上播）；
 * - `SESSION_CHANGED`：模态会话变了 → 宿主消失的、或后处理突然活跃而本层不是
 *   `postprocess` 档的，立即收起；其余按新会话重算档位（只改 `data-tier`，不打断动画）。
 */
export function zoomTransition(state: ZoomState, event: ZoomEvent): ZoomTransition {
  switch (event.type) {
    case 'OPEN': {
      if (state.sessions.some((s) => s.id === event.id)) {
        return { state, close: [] }
      }
      const tier = resolveZoomTier(event.origin, event.records)
      const close = state.sessions.map((s) => ({ id: s.id, immediate: true }))
      return {
        state: {
          sessions: [
            { id: event.id, origin: event.origin, tier, phase: 'opening' },
          ],
        },
        close,
      }
    }
    case 'OPENED': {
      let changed = false
      const sessions = state.sessions.map((s) => {
        if (s.id !== event.id || s.phase !== 'opening') return s
        changed = true
        return { ...s, phase: 'open' as const }
      })
      return { state: changed ? { sessions } : state, close: [] }
    }
    case 'CLOSE': {
      let changed = false
      const sessions = state.sessions.map((s) => {
        if (s.id !== event.id || s.phase === 'closing') return s
        changed = true
        return { ...s, phase: 'closing' as const }
      })
      return { state: changed ? { sessions } : state, close: [] }
    }
    case 'GONE': {
      const sessions = state.sessions.filter((s) => s.id !== event.id)
      return { state: sessions.length === state.sessions.length ? state : { sessions }, close: [] }
    }
    case 'PAGE_CHANGE': {
      if (state.sessions.length === 0) return { state, close: [] }
      return {
        state: { sessions: [] },
        close: state.sessions.map((s) => ({ id: s.id, immediate: true })),
      }
    }
    case 'SESSION_CHANGED': {
      const postProcessActive = hasVisiblePostProcess(event.records)
      const sessions: ZoomSession[] = []
      const close: ZoomCloseEffect[] = []
      for (const s of state.sessions) {
        if (!originAlive(s.origin, event.records) || (postProcessActive && s.tier !== 'postprocess')) {
          close.push({ id: s.id, immediate: true })
          continue
        }
        const tier = resolveZoomTier(s.origin, event.records)
        sessions.push(tier === s.tier ? s : { ...s, tier })
      }
      return { state: { sessions }, close }
    }
  }
}

/** 从状态里取某一层的档位；没有这一层 ⇒ `null`（`useSyncExternalStore` 的快照） */
export function sessionTierOf(state: ZoomState, id: symbol): ZoomTier | null {
  return state.sessions.find((s) => s.id === id)?.tier ?? null
}
