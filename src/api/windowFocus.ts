/**
 * 「窗口真从别处切回来」的订阅（客户端与工作台共用）。
 *
 * 拖动窗口时 Windows / WebView2 会给内容区发一串 DOM `focus` 抖动，但原生窗口
 * 并没有失焦再获焦。以前各处直接挂 `window.addEventListener('focus')` 重读盘 /
 * 跑检查，于是「拖一下窗口就刷新一下」（工作台尤其明显：每次都跑 `wb_preflight`）。
 *
 * 后端 `ipc::WindowFocusGate` 只在 `WindowEvent::Focused` 认定「先真失焦、再重新获焦」
 * 时才发 `WINDOW_FOCUS_EVENT`，这里订阅它；浏览器（mock / 预览）没有原生窗口，
 * 退回 DOM `focus` 保留原有行为。
 */
/** 与后端 `src-tauri/src/ipc/mod.rs` 的 `WINDOW_FOCUS_EVENT` 同一串 */
export const WINDOW_FOCUS_EVENT = 'window://focus-gained'

const inTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window

/**
 * 订阅「窗口从别处切回来」，返回同步的取消订阅函数，可直接塞进 `useEffect` cleanup。
 */
export function onWindowFocusGained(onFocus: () => void): () => void {
  if (!inTauri) {
    window.addEventListener('focus', onFocus)
    return () => window.removeEventListener('focus', onFocus)
  }
  let alive = true
  let off: (() => void) | undefined
  void import('@tauri-apps/api/event')
    .then(({ listen }) => listen(WINDOW_FOCUS_EVENT, () => onFocus()))
    .then((fn) => {
      if (alive) off = fn
      else fn()
    })
    .catch(() => undefined)
  return () => {
    alive = false
    off?.()
  }
}
