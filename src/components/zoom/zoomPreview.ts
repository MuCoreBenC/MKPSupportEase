/*
 * 全站放大预览的**状态机 store 与事务**（2026-11-25 立、2026-12-29 升级）。
 *
 * 放大层一律 portal 到 `document.body`，而页面切走只是 `PageSlot` 给一层 `hidden`
 * （组件仍挂着）—— 不统一收的话，报告页点开的板子图会跟着切到设置页，停在屏幕上。
 * 后来又添了「后处理那一屏盖住从它内部点开的放大层」这条反复出现的事故：
 * 档位不能靠各调用点写死，得看这张图是从哪个窗口触发出来的。
 *
 * 现在两件事都收在这一个 store 里，判据全在纯函数 `zoomTier.ts`：
 *   · 来源由 `Modal` 经 `InsideModalContext` 提供（`useLayerOrigin`），
 *     档位由 `resolveZoomTier` 结合 `modalSession` 的可见记录算出；
 *   · `OPEN / OPENED / CLOSE / GONE / PAGE_CHANGE / SESSION_CHANGED` 全走
 *     `zoomTransition`；模态会话一变就重算档位 / 收起失效层。
 *
 * 对外保留 `closeAllZoomPreviews()` 与 `useCloseOnPageChange()` 两个原契约，
 * 外壳切页仍只调前者一处。
 */
import { useCallback, useContext, useEffect, useMemo, useRef, useSyncExternalStore } from 'react'

import { InsideModalContext } from '../modal/modalHeadSlot'
import { getModalRecords, subscribeModalSession } from '../modal/modalSession'
import {
  initialZoomState,
  resolveZoomTier,
  sessionTierOf,
  zoomTransition,
  type ZoomEvent,
  type ZoomOrigin,
  type ZoomState,
  type ZoomTier,
} from './zoomTier'

/* ---------- 状态机 store ---------- */

let state: ZoomState = initialZoomState
const listeners = new Set<() => void>()
/** 每个会话的立即收起动作（ZoomLayer 注册；`closeAllZoomPreviews` 切页时调） */
const closers = new Map<symbol, (immediate: boolean) => void>()
/** 兼容旧 `useCloseOnPageChange` 的登记（新 ZoomLayer 不再走这一条） */
const legacyOpen = new Set<() => void>()

function emit(): void {
  for (const listener of listeners) listener()
}

export function subscribe(listener: () => void): () => void {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

function getState(): ZoomState {
  return state
}

/** 此刻有没有还开着的放大预览（窗口关闭键据此禁用，避免误关整窗） */
export function hasVisibleZoom(): boolean {
  return state.sessions.length > 0
}

function dispatch(event: ZoomEvent): void {
  const { state: next, close } = zoomTransition(state, event)
  state = next
  emit()
  /* 副作用在状态落地后执行，避免收起回调里再 dispatch 时看到旧状态 */
  for (const effect of close) closers.get(effect.id)?.(effect.immediate)
}

/* 模态会话变化时重算档位 / 收起失效层；只在第一次有放大层会话时挂一次 */
let watchingModalSession = false
function ensureModalWatch(): void {
  if (watchingModalSession) return
  watchingModalSession = true
  subscribeModalSession(() => {
    if (state.sessions.length === 0) return
    dispatch({ type: 'SESSION_CHANGED', records: getModalRecords() })
  })
}

/** 外壳切页时调用：把所有还开着的放大预览收掉（立即卸，不播倒放）。 */
export function closeAllZoomPreviews(): void {
  dispatch({ type: 'PAGE_CHANGE' })
  for (const close of [...legacyOpen]) close()
}

/**
 * 让一层放大预览跟着页面走（旧契约，保留给不接入 `useZoomLayerSession` 的调用方）。
 * 切页时它应当**立即**收，不走 200ms 倒放。
 */
export function useCloseOnPageChange(close: () => void): void {
  const closeRef = useRef(close)
  closeRef.current = close
  useEffect(() => {
    const fn = () => closeRef.current()
    legacyOpen.add(fn)
    return () => {
      legacyOpen.delete(fn)
    }
  }, [])
}

/* ---------- 来源上下文与会话 hook ---------- */

/** 当前放大层是从哪个窗口触发出来的：不在任何 Modal 里 ⇒ 页面来源 */
export function useLayerOrigin(): ZoomOrigin {
  const layer = useContext(InsideModalContext)
  return useMemo<ZoomOrigin>(
    () =>
      layer === null
        ? { kind: 'page' }
        : {
          kind: 'modal',
          layerId: layer.layerId,
          priority: layer.priority,
          nested: layer.nested,
        },
    [layer],
  )
}

export interface ZoomLayerSession {
  /** 这一层的档位，交给 `data-tier` 渲染 */
  tier: ZoomTier
  /** 进场动画落地 ⇒ 阶段转 `open` */
  markOpened: () => void
  /** 用户请求收起（Esc / × / 空白 / closeSignal）⇒ 阶段转 `closing` */
  requestClose: () => void
}

/**
 * 让一层 `ZoomLayer` 接入全局状态机：
 * 挂载时按来源登记 `OPEN`，卸载时 `GONE`；切页 / 宿主消失由 store 调 `closeImmediately`。
 *
 * `closeImmediately` 用 ref 接住最新闭包，登记只装一次；首次渲染的档位先按当前
 * 模态会话现算一遍（OPEN effect 在挂载后才跑），避免第一帧闪到别的层级。
 */
export function useZoomLayerSession(closeImmediately: () => void): ZoomLayerSession {
  const origin = useLayerOrigin()
  const idRef = useRef<symbol | null>(null)
  if (idRef.current === null) idRef.current = Symbol('zoom-layer')
  const id = idRef.current

  const closeRef = useRef(closeImmediately)
  closeRef.current = closeImmediately

  const tier =
    useSyncExternalStore(subscribe, () => sessionTierOf(getState(), id)) ??
    resolveZoomTier(origin, getModalRecords())

  useEffect(() => {
    ensureModalWatch()
    closers.set(id, () => closeRef.current())
    dispatch({ type: 'OPEN', id, origin, records: getModalRecords() })
    return () => {
      closers.delete(id)
      dispatch({ type: 'GONE', id })
    }
    /* origin 由 Modal 的 context 决定，一层放大预览生命周期内不变 */
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id])

  const markOpened = useCallback(() => dispatch({ type: 'OPENED', id }), [id])
  const requestClose = useCallback(() => dispatch({ type: 'CLOSE', id }), [id])
  return { tier, markOpened, requestClose }
}
