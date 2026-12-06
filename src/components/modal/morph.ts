/*
 * 模态框 ↔ 标题栏胶囊 的几何过场控制器。
 *
 * 这一层是**通用件**（住在 components/modal），不认识后处理业务；后处理那边只负责
 * 记下胶囊矩形、把胶囊替身作为 ReactNode 传进来，以及在 done 里改自己的状态。
 *
 * 受托管的 DOM 只有四块，且都是 React 渲染好的：
 *   frame    —— 变形外壳（fixed，overflow:hidden，整过场只改它的 left/top/width/height）
 *   box      —— 真实对话框（固定自然尺寸贴在外壳左上，内容不重排、不缩放）
 *   scrimBg  —— 独立的背景遮罩（只淡它，不淡承载框的 scrim）
 *   cap      —— 胶囊字替身（只改 opacity，单行、不缩放）
 *
 * 硬性约定：
 *   1. 只写 style，不创建 / 搬运 DOM 节点 —— React 树必须始终是它以为的样子。
 *   2. rAF 里不 setState；只在结束回调里把控制权交还业务。
 *   3. 收起必须先交棒（done → 业务卸载 / park）再清理，否则浏览器会抢在卸载前画一帧完整框。
 *   4. 量不到 rect / 节点不在了 → 直接 done，动画永远不许挡住开关。
 */

export interface MorphRect {
  x: number
  y: number
  w: number
  h: number
}

export type MorphDir = 'open' | 'close'

export interface MorphOptions {
  frame: HTMLElement
  box: HTMLElement
  scrimBg: HTMLElement | null
  cap: HTMLElement | null
  /** 起点（视口坐标）：展开 = 胶囊，收起 = 卡片自然位置 */
  from: MorphRect
  /** 终点（视口坐标）：展开 = 卡片自然位置，收起 = 胶囊 */
  to: MorphRect
  dir: MorphDir
  /** 由调用方在结束时更新业务状态；收起时这个函数必须先被调 */
  onDone: () => void
  /** 诊断开关；验收前保持 true */
  debug?: boolean
}

export interface MorphHandle {
  cancel: () => void
}

/** 同一个 frame 上只跑一段过场：新一段起手先 cancel 旧段（双跑 / 快速连点） */
const activeMorphs = new WeakMap<HTMLElement, MorphHandle>()

/** 验收前先留着；验收后改成 `?morphDebug=1` 一类显式开关 */
export const MORPH_DEBUG = true

export function smoothstep(a: number, b: number, x: number): number {
  const t = Math.max(0, Math.min(1, (x - a) / (b - a)))
  return t * t * (3 - 2 * t)
}

/** 三次贝塞尔（与 CSS cubic-bezier 同一条），逐帧取值用；y 越过 1 就是回弹过冲 */
export function bezier(x1: number, y1: number, x2: number, y2: number): (x: number) => number {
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
      t = Math.max(0, Math.min(1, t - (sx(t) - x) / d))
    }
    return sy(t)
  }
}

const OPEN_CURVE = bezier(0.2, 1.35, 0.35, 1)
const CLOSE_CURVE = bezier(0.2, 1.22, 0.35, 1)

export const OPEN_MS = 380
export const CLOSE_MS = 340

/** 收起按轴分时：高度先压扁、宽度后收、位置最后落位（试验台弹簧的 ωn 之比） */
export const CLOSE_AXIS_RATIO = { w: 0.56, h: 0.34, xy: 0.72 } as const

export interface MorphSample {
  rect: MorphRect
  radius: number
  /** 卡片内容透明度：收起末段退干净，不让 480 宽的字被裁成一团 */
  cardP: number
  /** 胶囊替身透明度：收起最后 22% 浮出来 */
  capP: number
  /** 背景遮罩透明度 */
  scrimP: number
  shadow: number
}

/**
 * 纯函数：给一个 0~1 的时间进度，算出这一帧的全部几何与透明度。
 * 单测只测这个函数，不依赖 DOM。
 */
export function sampleMorph(
  dir: MorphDir,
  raw: number,
  from: MorphRect,
  to: MorphRect,
): MorphSample {
  const t = Math.max(0, Math.min(1, raw))
  const duration = dir === 'open' ? OPEN_MS : CLOSE_MS
  const curve = dir === 'open' ? OPEN_CURVE : CLOSE_CURVE
  const at = (ms: number) => curve(Math.min(1, (t * duration) / ms))

  const eW = dir === 'close' ? at(duration * CLOSE_AXIS_RATIO.w) : at(duration)
  const eH = dir === 'close' ? at(duration * CLOSE_AXIS_RATIO.h) : at(duration)
  const eXY = dir === 'close' ? at(duration * CLOSE_AXIS_RATIO.xy) : at(duration)

  const lerp = (a: number, b: number, e: number) => a + (b - a) * e
  const rect: MorphRect = {
    x: lerp(from.x, to.x, eXY),
    y: lerp(from.y, to.y, eXY),
    w: Math.max(1, lerp(from.w, to.w, eW)),
    h: Math.max(1, lerp(from.h, to.h, eH)),
  }
  const radius = Math.max(1, Math.min(14, rect.w / 2, rect.h / 2))

  /* 高度是进度的尺：展开 24→425 递增，收起 425→24 递减 */
  const denom = Math.max(1, Math.abs(to.h - from.h))
  const progress = Math.max(0, Math.min(1, (rect.h - Math.min(from.h, to.h)) / denom))

  return {
    rect,
    radius,
    cardP: smoothstep(0.14, 0.26, progress),
    capP: 1 - smoothstep(0, 0.22, progress),
    scrimP: smoothstep(0.05, 0.55, progress),
    shadow: Math.pow(progress, 1.3),
  }
}

const px = (v: number) => `${v.toFixed(2)}px`

function apply(sample: MorphSample, o: MorphOptions): void {
  const { frame, box, scrimBg, cap } = o
  const r = sample.rect

  frame.style.left = px(r.x)
  frame.style.top = px(r.y)
  frame.style.width = px(r.w)
  frame.style.height = px(r.h)
  frame.style.borderRadius = px(sample.radius)
  frame.style.boxShadow =
    `0 ${(4 + sample.shadow * 44).toFixed(1)}px ` +
    `${(10 + sample.shadow * 110).toFixed(1)}px rgba(0,0,0,${(0.55 * sample.shadow).toFixed(3)})`

  /* 内容固定自然尺寸、贴外壳左上：只被外壳裁切，不重排、不缩放 */
  box.style.opacity = sample.cardP.toFixed(3)
  if (cap !== null) cap.style.opacity = sample.capP.toFixed(3)
  if (scrimBg !== null) scrimBg.style.opacity = sample.scrimP.toFixed(3)
}

/**
 * 起一段 morph。返回 cancel —— 卸载或下一趟开场时可调。
 *
 * `frame` / `box` 的自然几何由 Modal 在 layout 阶段先摆好；这里只读 `o.from/o.to`。
 * 收起结束时：先写终态（胶囊）→ 调 onDone → 下一帧再清 inline style，
 * 这样卸载前那一帧永远是胶囊，不会闪出完整框。
 */
export function runMorph(o: MorphOptions): MorphHandle {
  const { frame, box, scrimBg, cap, from, to, dir, onDone } = o
  const debug = o.debug ?? MORPH_DEBUG

  activeMorphs.get(frame)?.cancel()

  let raf = 0
  let guard = 0
  let settled = false
  let canceled = false

  const stop = () => {
    if (raf !== 0) cancelAnimationFrame(raf)
    if (guard !== 0) window.clearTimeout(guard)
    raf = 0
    guard = 0
  }

  const writeTerminal = () => {
    const end: MorphSample = {
      rect: to,
      radius: Math.max(1, Math.min(14, to.w / 2, to.h / 2)),
      cardP: dir === 'open' ? 1 : 0,
      capP: dir === 'open' ? 0 : 1,
      scrimP: dir === 'open' ? 1 : 0,
      shadow: dir === 'open' ? 1 : 0,
    }
    apply(end, o)
    frame.style.boxShadow = dir === 'open' ? 'var(--modal-shadow)' : 'none'
    box.style.transform = ''
  }

  const finish = () => {
    if (settled || canceled) return
    settled = true
    stop()
    writeTerminal()

    if (dir === 'close') {
      /* ★ 顺序：先交棒，再清理；卸载前那一帧保持胶囊态 */
      onDone()
      requestAnimationFrame(() => {
        box.style.opacity = ''
        box.style.transform = ''
        if (cap !== null) cap.style.opacity = ''
        if (scrimBg !== null) scrimBg.style.opacity = '0'
      })
      return
    }

    onDone()
  }

  /* 起点先写死：rAF 第一次回调可能在下一帧才到，不能让框先闪一下自然位置 */
  apply(sampleMorph(dir, 0, from, to), o)
  box.style.position = 'absolute'
  box.style.left = '0'
  box.style.top = '0'
  box.style.margin = '0'
  box.style.maxWidth = 'none'
  box.style.maxHeight = 'none'
  box.style.width = px(Math.max(from.w, to.w))
  box.style.height = px(Math.max(from.h, to.h))
  box.style.pointerEvents = 'auto'

  frame.style.position = 'fixed'
  frame.style.left = '0'
  frame.style.top = '0'
  frame.style.zIndex = '100000'
  frame.style.overflow = 'hidden'
  frame.style.margin = '0'
  frame.style.padding = '0'
  frame.style.background = 'var(--surface-solid)'
  frame.style.pointerEvents = 'none'

  guard = window.setTimeout(() => {
    if (debug) console.debug('[morph] guard fired', dir)
    finish()
  }, (dir === 'open' ? OPEN_MS : CLOSE_MS) + 120)

  const started = performance.now()
  const duration = dir === 'open' ? OPEN_MS : CLOSE_MS
  const step = (now: number) => {
    if (settled || canceled) return
    const raw = Math.min(1, (now - started) / duration)
    apply(sampleMorph(dir, raw, from, to), o)

    if (debug && Math.round(raw * 20) % 4 === 0) {
      const r = sampleMorph(dir, raw, from, to).rect
      console.debug(
        '[morph] frame', dir,
        't=', raw.toFixed(2),
        'frame=', r.x.toFixed(0), r.y.toFixed(0), r.w.toFixed(0), r.h.toFixed(0),
        'box=', box.offsetWidth, box.offsetHeight,
        'off=', box.offsetLeft, box.offsetTop,
      )
    }

    if (raw < 1) raf = requestAnimationFrame(step)
    else finish()
  }
  raf = requestAnimationFrame(step)

  const handle: MorphHandle = {
    cancel: () => {
      canceled = true
      stop()
      if (activeMorphs.get(frame) === handle) activeMorphs.delete(frame)
    },
  }
  activeMorphs.set(frame, handle)
  return handle
}
