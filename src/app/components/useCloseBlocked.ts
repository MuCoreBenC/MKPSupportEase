/*
 * 窗口关闭键的禁用判据（2026-12-29）：有可见模态框或放大预览时，右上角 × 不许关整窗。
 *
 * 标题栏本身在模态期间保持可点可拖（见 `focusBoundary.ts` 的 chrome 保护）——
 * 于是用户可能一边开着教程 / 放大图，一边顺手点到窗口的 ×。
 * 那两层的 × 离得很近，误点就直接把整个软件关掉、草稿全丢。
 * 这里把「关窗该不该拦」收成唯一一份布尔判据，两路都订阅既有状态源，
 * 不新增全局状态，也不靠各调用点自己传 props。
 */

import { useSyncExternalStore } from 'react'

import {
  getModalSessionVersion,
  hasVisibleModal,
  subscribeModalSession,
} from '../../components/modal/modalSession'
import { hasVisibleZoom, subscribe } from '../../components/zoom/zoomPreview'

export function useCloseBlocked(): boolean {
  /* 订阅版本号：modalSession 的 active 等可变字段变化时据此重算 hasVisibleModal */
  useSyncExternalStore(subscribeModalSession, getModalSessionVersion, getModalSessionVersion)
  const zoomOpen = useSyncExternalStore(subscribe, hasVisibleZoom, hasVisibleZoom)
  return hasVisibleModal() || zoomOpen
}
