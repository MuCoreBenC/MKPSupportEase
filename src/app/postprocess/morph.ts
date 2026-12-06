/*
 * 后处理胶囊 ↔ 结果框 的几何 morph。
 *
 * 起因：作者看到胶囊点开是「凭空弹一扇框」，要的是从那枚胶囊长出来、收回去。
 * 试验台在 `.scratch/island-morph.html` 里逐帧定过，这里是同一组曲线和时序的落地。
 *
 * 三条硬约束：
 *   1. **rAF 逐帧写 transform，不走 WAAPI keyframes / clip-path**：这台机器的 WKWebView
 *      上 CSS animation 不播（见 `HANDOVER.md` §4），`clip-path: inset(... round ...)` 更是
 *      完全不画（关键帧和 rAF 静态值都试过，真机截图里内容始终完整）。几何变化只能靠
 *      translate + scale —— 代价是内容会跟着缩放，但拉伸与回弹是真看得见的。
 *   2. **只画几何**：胶囊那枚按钮点开的瞬间就消失，rect 必须在点下去的那一刻记下来
 *      （`rememberChip`），等模态框挂载了再来量就晚了。
 *   3. **失败就直落**：量不到 rect / 元素不在了，直接执行回调用户照旧看到框 —— 动画
 *      永远不许挡住「打开」这件事。
 */

interface Rect {
  x: number
  y: number
  w: number
  h: number
}

let chipRect: Rect | null = null

/** 点胶囊那一瞬间记下它的视口矩形。之后它会被卸载，rect 只能提前留着。 */
export function rememberChip(el: HTMLElement | null): void {
  if (el === null) return
  const r = el.getBoundingClientRect()
  chipRect = { x: r.left, y: r.top, w: r.width, h: r.height }
}

/**
 * 胶囊 rect 有没有得量：点过胶囊就用当时的真值；自动弹出的那一趟没有胶囊，
 * 就用标题栏里那枚常驻测量锚（`data-testid="postprocess-anchor"`）当终点。
 */
export function hasChipRect(): boolean {
  return chipRect !== null || document.querySelector('[data-testid="postprocess-anchor"]') !== null
}

/** 这一趟结束（或下一趟开场）后清掉，免得旧胶囊位置被拿去用 */
export function forgetChip(): void {
  chipRect = null
}

/** 自动弹出那一趟没有胶囊可量：用标题栏里的常驻锚点当「胶囊该在的位置」 */
function anchorRect(): Rect | null {
  const el = document.querySelector<HTMLElement>('[data-testid="postprocess-anchor"]')
  if (el === null) return null
  const r = el.getBoundingClientRect()
  return { x: r.left, y: r.top, w: r.width, h: r.height }
}

/** 三次贝塞尔（与 CSS cubic-bezier 同一条），逐帧取值用 */
function bezier(x1: number, y1: number, x2: number, y2: number): (x: number) => number {
  const cx = 3 * x1
  const bx = 3 * (x2 - x1) - cx
  const ax = 1 - cx - bx
  const cy = 3 * y1
  const by = 3 * (y2 - y1) - cy
  const ay = 1 - cy - by
  const sx = (t: number) => ((ax * t + bx) * t + cx) * t
  const sy = (t: number) => ((ay * t + by) * t + cy) * t
  const dx = (t: number) => (3 * ax * t + 2 * bx) * t + cx
  return (x: number) => {
    let t = x
    for (let i = 0; i < 6; i++) {
      const d = dx(t)
      if (Math.abs(d) < 1e-5) break
      t = Math.min(1, Math.max(0, t - (sx(t) - x) / d))
    }
    return sy(t)
  }
}

/*
 * 展开：expo-out 主体 + back-out 撞击（y1 > 1 ⇒ 整块冲过头 3% 再回来）。
 * 收起：expo-out，一条干净回胶囊的路。
 */
const OPEN_CURVE = bezier(0.2, 1.35, 0.35, 1)
const CLOSE_CURVE = bezier(0.16, 1, 0.3, 1)
const OPEN_MS = 380
const CLOSE_MS = 340

/**
 * 把框（box）从胶囊几何 morph 到自然几何，或反向。
 * `box` 是已经排版好的真实框：这里只动 transform / clip-path，不动 width/height，
 * 所以内容不会重排（那正是试验台里 33ms 首帧卡顿的来源）。
 *
 * `done` 在动画结束**或动画不可用时**都会被调用，调用方只管收尾。
 */
export function morphBox(box: HTMLElement | null, dir: 'open' | 'close', done: () => void): void {
  const from = chipRect ?? anchorRect()
  if (box === null || from === null) {
    forgetChip()
    done()
    return
  }

  const to = box.getBoundingClientRect()
  if (to.width <= 0 || to.height <= 0) {
    forgetChip()
    done()
    return
  }

  const a = dir === 'open' ? from : to
  const b = dir === 'open' ? to : from
  const curve = dir === 'open' ? OPEN_CURVE : CLOSE_CURVE
  const duration = dir === 'open' ? OPEN_MS : CLOSE_MS

  /*
   * ★ 真机能力缺口：这台机器的 WKWebView 对 `clip-path: inset(... round ...)` 完全不画
   *   （WAAPI 关键帧试过、rAF 每帧写静态声明也试过 —— 真机截图里内容始终完整，
   *   只有 transform 在动）。所以改用 translate + scale：内容会跟着一起缩放，
   *   但「从胶囊被拉成卡片、撞过头再弹回」这件事是真看得见的。
   *   等哪天 WKWebView 支持 clip-path 了，把这一节换回裁切即可（试验台里是那版）。
   */
  box.style.transformOrigin = '0 0'
  let settled = false
  const finish = () => {
    if (settled) return
    settled = true
    box.style.transform = ''
    box.style.transformOrigin = ''
    /* 收起那一趟还要用这枚胶囊的旧位置当终点，展开结束不能清 */
    if (dir === 'close') forgetChip()
    done()
  }

  /* 安全阀：动画被系统打断（失焦 / 页面切走）也必须把回调交出去 */
  const guard = window.setTimeout(finish, duration + 120)

  const started = performance.now()
  const step = (now: number) => {
    if (settled) return
    const raw = Math.min(1, (now - started) / duration)
    const e = curve(raw)
    const w = a.w + (b.w - a.w) * e
    const h = a.h + (b.h - a.h) * e
    const x = a.x + (b.x - a.x) * e - to.left
    const y = a.y + (b.y - a.y) * e - to.top
    const sx = (w / to.width).toFixed(5)
    const sy = (h / to.height).toFixed(5)

    box.style.transform =
      `translate(${x.toFixed(2)}px, ${y.toFixed(2)}px) scale(${sx}, ${sy})`

    if (raw < 1) requestAnimationFrame(step)
    else {
      window.clearTimeout(guard)
      finish()
    }
  }
  requestAnimationFrame(step)
}
