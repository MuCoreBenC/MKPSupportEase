/*
 * **自己拖出去的文件不算「拖进来导入」**（报告页「切片文件」那一组用）。
 *
 * 报告页可以把归档文件拖进 BBS，而整个 App 外层还挂着一个「拖任何文件到窗口就导入」
 * 的接收器（`FileImport`）。从自己的窗口把文件拖出去再松手在自家窗口上时，系统会把
 * 拖放事件送回同一个 webview —— 不拦的话会弹出「导入：有几份失败」。
 *
 * 这里只记两件事：
 *   1. 当前是不是正在从报告页往外拖（`active`）；
 *   2. 刚刚拖出去的是哪几个路径（`recent`，留一小段时间，认晚到的 drop 事件 ——
 *      Windows 上拖拽循环结束和事件真正送到 JS 不一定同一拍）。
 *
 * 导入接收器看到正在拖 / 路径命中近期拖出的那份时直接忽略，不弹遮罩、不进导入。
 */

/**
 * 拖出去之后这段时间内，同路径的 drop 事件都认作「自己拖回来的」。
 *
 * 给得比较宽：macOS 上原生拖拽一发起调用就返回（会话由 AppKit 异步接管），
 * 拖多久才松手前端算不到 —— 路径本身又是归档里的 gcode（本来也不能导入），
 * 宁可多认一会儿，别让「落回自家窗口」弹一次导入失败。
 */
const RECENT_MS = 60_000

interface OwnDragState {
  active: number
  recent: Map<string, number>
}

const state: OwnDragState = {
  active: 0,
  recent: new Map(),
}

/**
 * 路径归一：Windows 大小写不敏感、分隔符可能一正一反 —— 只在比较用，不改原路径。
 */
function normalize(path: string): string {
  return path.replace(/\\/g, '/').toLowerCase()
}

function prune(now: number): void {
  for (const [path, until] of state.recent) {
    if (until <= now) state.recent.delete(path)
  }
}

/** 开始从报告页拖出这一份（调用原生拖拽之前记下）。 */
export function beginOwnReportDrag(path: string): void {
  state.active += 1
  state.recent.set(normalize(path), Date.now() + RECENT_MS)
}

/** 这趟拖拽结束（不管落到哪儿 / 有没有取消）：路径再留一小会儿认晚到的 drop。 */
export function endOwnReportDrag(path: string): void {
  state.active = Math.max(0, state.active - 1)
  state.recent.set(normalize(path), Date.now() + RECENT_MS)
  prune(Date.now())
}

/** 现在是不是正有一趟从报告页往外拖的拖拽。 */
export function isOwnReportDragActive(): boolean {
  return state.active > 0
}

/** 这个路径是不是刚刚从报告页拖出去的那一份。 */
export function isRecentlyDraggedReportPath(path: string): boolean {
  const now = Date.now()
  prune(now)
  return state.recent.has(normalize(path))
}
