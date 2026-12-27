/*
 * 页面级全局键盘仲裁（2026-12-27）。
 *
 * 背景：本项目六个页签常驻挂载（App.tsx 的 `PageSlot` 用 `data-hidden` 切显示），
 * 首页 `SlideDeck` 又在 `window` 上挂了方向键 / 数字键 / Home / End。于是哪怕人在
 * 「预设」页、哪怕后处理问句框正等着选精度，方向键照样会翻背后首页的向导页
 *（用户报的「上下左右箭头在首页还会触发到后面翻页」）。
 *
 * 统一口径：页面级全局键盘只在三条同时成立时才处理 ——
 *   1. 这一页在前台（ownerActive，或显式 enabled）；
 *   2. 此刻没有可见模态框（任何可见模态都独占键盘）；
 *   3. 事件没被更内层的控件消费（`defaultPrevented === false`），且来源不在
 *      隐藏 / inert 分支里。
 *
 * 控件级键盘（精度卡片的方向键、菜单的 roving focus 等）照旧走各自组件，只要
 * 它们 `preventDefault()`，就天然不会被这里或背后的页面再消费一次。
 */
import { useContext, useEffect, useRef } from 'react'
import { ModalOwnerContext, hasVisibleModal } from '../modal/modalSession'

/** 仲裁判据的纯函数形式（便于单测；与 `allowed` 同源） */
export function shouldHandlePageKey(args: {
  enabled: boolean
  visibleModal: boolean
  defaultPrevented: boolean
  fromHiddenLayer: boolean
}): boolean {
  return (
    args.enabled &&
    !args.visibleModal &&
    !args.defaultPrevented &&
    !args.fromHiddenLayer
  )
}

function allowed(e: KeyboardEvent, enabled: boolean): boolean {
  const target = e.target
  return shouldHandlePageKey({
    enabled,
    visibleModal: hasVisibleModal(),
    defaultPrevented: e.defaultPrevented,
    fromHiddenLayer:
      target instanceof Element &&
      target.closest('[data-hidden], [inert], [aria-hidden="true"]') !== null,
  })
}

/** 页面级 window 键盘监听：只在前台页、无可见模态、事件未被消费时触发 */
export function usePageKeydown(
  handler: (e: KeyboardEvent) => void,
  enabled?: boolean,
): void {
  const { active: ownerActive } = useContext(ModalOwnerContext)
  const on = enabled ?? ownerActive
  const handlerRef = useRef(handler)
  handlerRef.current = handler
  useEffect(() => {
    if (!on) return
    const onKey = (e: KeyboardEvent) => {
      if (!allowed(e, on)) return
      handlerRef.current(e)
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [on])
}
