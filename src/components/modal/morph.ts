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
  /** 卡片底色层：和 box 分开，收起末段能单独化掉，不留下胶囊壳 */
  cardBg: HTMLElement | null
  scrimBg: HTMLElement | null
  cap: HTMLElement | null
  /** 起点（视口坐标）：展开 = 胶囊，收起 = 卡片自然位置 */
  from: MorphRect
  /** 终点（视口坐标）：展开 = 卡片自然位置，收起 = 胶囊 */
  to: MorphRect
  dir: MorphDir
  /** 由调用方在结束时更新业务状态；收起时这个函数必须先被调 */
  onDone: () => void
  /** 幕的最低不透明度：底下已有页面框时给 1，避免交接瞬间出现「旧幕已隐、新幕未起」的空窗 */
  scrimFloor?: number
  /** 幕色：底下已有页面框时沿用 --scrim，浓度与页面框幕一致，交接不跳 */
  scrimColor?: string
  /** 诊断开关；验收前保持 true */
  debug?: boolean
}

export interface MorphHandle {
  cancel: () => void
  /** resize 重排前要确认过场已经落位，不能跟 rAF 抢同一帧 */
  isActive: () => boolean
}

/** 同一个 frame 上只跑一段过场：新一段起手先 cancel 旧段（双跑 / 快速连点） */
const activeMorphs = new WeakMap<HTMLElement, MorphHandle>()

/** resize 重排前问一声：这段 frame 上还有没有正在跑的 morph */
export function isMorphActive(frame: HTMLElement | null): boolean {
  return frame !== null && (activeMorphs.get(frame)?.isActive() ?? false)
}

/**
 * 诊断开关：`?morphDebug=1` 才打日志。
 * 之前默认开着，rAF 里还读 offsetWidth —— 每几帧强制同步布局一次，DK/WKWebView 上
 * 直接表现成「像掉帧」。默认关掉，要诊断时用 URL 参数打开。
 */
export const MORPH_DEBUG =
  typeof location !== 'undefined' && new URLSearchParams(location.search).has('morphDebug')

/*
 * 自动采集：只在 `?capture=1` 时向本地切片台打 marker。
 * 不进业务状态、不 await、不抛错；小工具没开时就当没这回事。
 */
const CAPTURE_ENABLED =
  typeof location !== 'undefined' && new URLSearchParams(location.search).has('capture')

/**
 * 渲染性能探针：`?perf=1` 才启用。
 * 只记录 rAF 间隔、首帧延迟、apply() 耗时和 Long Task，不改变动画行为。
 */
const PERF_ENABLED =
  typeof location !== 'undefined' && new URLSearchParams(location.search).has('perf')

export interface MorphPerfReport {
  label: string
  sampleCount: number
  firstFrameDelay: number
  medianDelta: number
  p95Delta: number
  maxDelta: number
  over1_5x: number
  over2x: number
  applyP95: number
  applyMax: number
  longTasks: number
  longTaskMs: number
  deltas: number[]
  applyCosts: number[]
}

interface MorphPerfState {
  active: boolean
  label: string
  startedAt: number
  clickAt: number
  previous: number
  firstFrame: number | null
  deltas: number[]
  applyCosts: number[]
  longTasks: number
  longTaskMs: number
  observer: PerformanceObserver | null
}

let perf: MorphPerfState | null = null
let perfLast: MorphPerfReport | null = null
let perfClickAt = 0

function percentile(values: number[], p: number): number {
  if (values.length === 0) return 0
  const sorted = [...values].sort((a, b) => a - b)
  return sorted[Math.max(0, Math.min(sorted.length - 1, Math.ceil(p * sorted.length) - 1))] ?? 0
}

function maxValue(values: number[]): number {
  return values.length === 0 ? 0 : Math.max(...values)
}

function stopPerfObserver(target: MorphPerfState): void {
  target.observer?.disconnect()
  target.observer = null
}

function startPerfProbe(label: string, clickAt = 0): void {
  if (!PERF_ENABLED || typeof window === 'undefined') return
  if (perf?.active) stopPerfProbe()
  const startedAt = performance.now()
  perf = {
    active: true,
    label,
    startedAt,
    clickAt: clickAt > 0 ? clickAt : startedAt,
    previous: 0,
    firstFrame: null,
    deltas: [],
    applyCosts: [],
    longTasks: 0,
    longTaskMs: 0,
    observer: null,
  }
  if ('PerformanceObserver' in window) {
    try {
      const observer = new PerformanceObserver(list => {
        for (const entry of list.getEntries()) {
          if (perf === null || !perf.active) continue
          perf.longTasks += 1
          perf.longTaskMs += entry.duration
        }
      })
      observer.observe({ entryTypes: ['longtask'] })
      perf.observer = observer
    } catch {
      /* 不支持 longtask 就只记 rAF */
    }
  }
}

function recordPerfFrame(target: MorphPerfState, now: number, applyCost = 0): void {
  if (!target.active) return
  if (target.firstFrame === null) target.firstFrame = now
  if (target.previous > 0) target.deltas.push(now - target.previous)
  target.previous = now
  target.applyCosts.push(applyCost)
}

function stopPerfProbe(target: MorphPerfState | null = perf): MorphPerfReport | null {
  if (target === null || !target.active) return perfLast
  target.active = false
  stopPerfObserver(target)
  const deltas = target.deltas
  const baseline = percentile(deltas, 0.5)
  const report: MorphPerfReport = {
    label: target.label,
    sampleCount: deltas.length,
    firstFrameDelay: Math.max(0, (target.firstFrame ?? target.startedAt) - target.clickAt),
    medianDelta: baseline,
    p95Delta: percentile(deltas, 0.95),
    maxDelta: maxValue(deltas),
    over1_5x: deltas.filter(x => x > baseline * 1.5).length,
    over2x: deltas.filter(x => x > baseline * 2).length,
    applyP95: percentile(target.applyCosts, 0.95),
    applyMax: maxValue(target.applyCosts),
    longTasks: target.longTasks,
    longTaskMs: target.longTaskMs,
    deltas,
    applyCosts: target.applyCosts,
  }
  perfLast = report
  console.table({
    label: report.label,
    sampleCount: report.sampleCount,
    firstFrameDelay: report.firstFrameDelay,
    medianDelta: report.medianDelta,
    p95Delta: report.p95Delta,
    maxDelta: report.maxDelta,
    over1_5x: report.over1_5x,
    over2x: report.over2x,
    applyP95: report.applyP95,
    applyMax: report.applyMax,
    longTasks: report.longTasks,
    longTaskMs: report.longTaskMs,
  })
  return report
}

declare global {
  interface Window {
    __morphPerf?: {
      start: (durationMs?: number, label?: string) => void
      stop: () => MorphPerfReport | null
      last: () => MorphPerfReport | null
    }
  }
}

if (typeof window !== 'undefined') {
  if (!PERF_ENABLED) {
    window.__morphPerf = {
      start: () => console.warn('[perf] 未启用：URL 加 ?perf=1'),
      stop: () => null,
      last: () => null,
    }
  } else {
    window.__morphPerf = {
      start: (durationMs = 5000, label = 'idle') => {
        startPerfProbe(label)
        const probe = perf
        const started = performance.now()
        const tick = (now: number) => {
          if (probe === null || !probe.active) return
          recordPerfFrame(probe, now, 0)
          if (now - started < durationMs) requestAnimationFrame(tick)
          else stopPerfProbe(probe)
        }
        requestAnimationFrame(tick)
        window.setTimeout(() => stopPerfProbe(probe), durationMs + 300)
      },
      stop: stopPerfProbe,
      last: () => perfLast,
    }
  }
}

export type CaptureEvent =
  | 'expand.click' | 'expand.start' | 'expand.end'
  | 'collapse.click' | 'collapse.start' | 'collapse.end'

function highResWall(): number {
  const ms = Date.now()
  const us = Math.floor((performance.now() % 1) * 1000)
  return ms / 1000 + us / 1_000_000
}

let lastCaptureEvent = ''
let lastCaptureWall = 0

export function captureMark(event: CaptureEvent): void {
  if (PERF_ENABLED && event.endsWith('.click')) perfClickAt = performance.now()
  if (!CAPTURE_ENABLED) return
  const now = highResWall()
  /* 一次点击只记 click；紧跟的 start（含 StrictMode 双跑）丢掉，避免日志叠两层 */
  const action = event.split('.')[0]
  const duplicate = event === lastCaptureEvent && now - lastCaptureWall < 0.2
  const startAfterClick =
    event.endsWith('.start') && lastCaptureEvent === `${action}.click` && now - lastCaptureWall < 1
  if (duplicate || startAfterClick) return
  lastCaptureEvent = event
  lastCaptureWall = now

  const params = new URLSearchParams(location.search)
  const port = params.get('capturePort') || '8765'
  /* 调试覆盖层（?perf=1）的标签：只给开发者看，不进界面文案 */
  const label = params.get('label') || 'live code · current impl'
  void fetch(`http://127.0.0.1:${port}/api/marker`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ event, label, clientWall: now, perf: performance.now() }),
  }).catch(() => {})
}

export function smoothstep(a: number, b: number, x: number): number {
  const t = Math.max(0, Math.min(1, (x - a) / (b - a)))
  return t * t * (3 - 2 * t)
}

const DEFAULT_RADIUS_PX = 14

/** 圆角唯一出处是 CSS token；SSR / 老 WebView 读不到时退回 14px */
function readModalRadiusPx(): number {
  if (typeof document === 'undefined') return DEFAULT_RADIUS_PX
  const raw = getComputedStyle(document.documentElement).getPropertyValue('--modal-radius').trim()
  const value = Number.parseFloat(raw)
  return Number.isFinite(value) ? value : DEFAULT_RADIUS_PX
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

/*
 * 展开定稿：和 HTML 试验台同一条 CURVE_HIT。
 * 四轴同步从胶囊走到卡片，整块撞一下再回来；比四根独立弹簧的回弹更软、更整。
 */
const OPEN_CURVE = bezier(0.2, 1.35, 0.35, 1)

export const OPEN_MS = 380

/* 试验台收起总时长：x/y 那两根慢弹簧要 500ms 多才落定，340ms 会把它硬切掉 */
export const CLOSE_MS = 540

/**
 * 过场时长：调参台把值写在 `<html>` 的 inline style 上，这里只认那一份覆写，
 * 没写就用定稿常量（产品运行时不走这段代码路径的额外开销）。
 */
function morphMs(dir: MorphDir): number {
  const name = dir === 'open' ? '--pp-morph-open-ms' : '--pp-morph-close-ms'
  const fallback = dir === 'open' ? OPEN_MS : CLOSE_MS
  if (typeof document === 'undefined') return fallback
  const raw = document.documentElement.style.getPropertyValue(name).trim()
  const n = Number.parseFloat(raw)
  return Number.isFinite(n) && n > 0 ? n : fallback
}

/** 试验台定稿的收起弹簧：h 先压扁、w 后收、x/y 最后落位，ζ=0.76 给一丁点过冲 */
const CLOSE_K = { x: 196, y: 196, w: 300, h: 820 } as const
const CLOSE_ZETA = 0.76

/** 与试验台相同的半隐式积分；sampleMorph 是纯函数，所以每次从起点重算到当前时刻 */
function springAt(
  from: number,
  to: number,
  k: number,
  zeta: number,
  elapsedMs: number,
  push = 0,
): number {
  if (elapsedMs <= 0) return from
  let x = from
  /* 试验台 pushOff：起手速度按行程和刚度顶上去，第一帧就在动 */
  let v = push > 0 ? (to - from) * Math.sqrt(k) * push : 0
  const c = 2 * zeta * Math.sqrt(k)
  const steps = Math.max(2, Math.ceil((elapsedMs / 1000) * 240))
  const dt = elapsedMs / 1000 / steps
  for (let i = 0; i < steps; i++) {
    const a = -k * (x - to) - c * v
    v += a * dt
    x += v * dt
  }
  /* 试验台的收尾吸附：差不到 0.8px、速度慢下来就直接落位，去掉那段肉眼可见的磨叽 */
  if (Math.abs(x - to) < 0.8 && Math.abs(v) < 100) return to
  return x
}

export interface MorphSample {
  rect: MorphRect
  radius: number
  /** 卡片内容透明度：收起末段退干净，不让 480 宽的字被裁成一团 */
  cardP: number
  /** 胶囊替身透明度：收起最后 22% 浮出来 */
  capP: number
  /** 背景遮罩透明度 */
  scrimP: number
  /** 卡片底色：收起时和卡片内容一起退，末段只剩胶囊字（不留下一个空胶囊壳） */
  bgP: number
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
  radiusCap = DEFAULT_RADIUS_PX,
): MorphSample {
  const t = Math.max(0, Math.min(1, raw))
  const duration = morphMs(dir)
  const elapsed = t * duration

  let rect: MorphRect
  if (dir === 'close') {
    /* 收起走四根独立弹簧 —— 和试验台同一套积分、同一套刚度/阻尼 */
    rect = {
      x: springAt(from.x, to.x, CLOSE_K.x, CLOSE_ZETA, elapsed),
      y: springAt(from.y, to.y, CLOSE_K.y, CLOSE_ZETA, elapsed),
      w: Math.max(1, springAt(from.w, to.w, CLOSE_K.w, CLOSE_ZETA, elapsed)),
      h: Math.max(1, springAt(from.h, to.h, CLOSE_K.h, CLOSE_ZETA, elapsed)),
    }
  } else {
    /*
     * 展开走试验台同款 CURVE_HIT：四轴同步，从胶囊位置一路到卡片位置。
     * 过冲是一整块同步回弹，不是 h/w 两根弹簧各自撞一下，所以没那么生硬。
     */
    const e = OPEN_CURVE(t)
    const lerp = (a: number, b: number) => a + (b - a) * e
    rect = {
      x: lerp(from.x, to.x),
      y: lerp(from.y, to.y),
      /*
       * 宽高必须夹在最终内容尺寸以内：
       * CURVE_HIT 的 4% 过冲如果落在外壳上，外壳会比固定内容大一圈，
       * 那一圈只有 cardBg，看起来就是「下面又多一层 / 残影」。
       * 过冲只留给 x/y 的位置，保留撞一下的感觉，但不再制造空壳边。
       */
      w: Math.max(1, Math.min(lerp(from.w, to.w), to.w)),
      h: Math.max(1, Math.min(lerp(from.h, to.h), to.h)),
    }
  }
  const radius = Math.max(1, Math.min(radiusCap, rect.w / 2, rect.h / 2))

  /* 高度是进度的尺：展开 24→425 递增，收起 425→24 递减 */
  const denom = Math.max(1, Math.abs(to.h - from.h))
  const progress = Math.max(0, Math.min(1, (rect.h - Math.min(from.h, to.h)) / denom))

  return {
    rect,
    radius,
    cardP: smoothstep(0.14, 0.26, progress),
    capP: 1 - smoothstep(0, 0.12, progress),
    /*
     * 遮罩跟高度进度走，和 HTML 试验台同一条曲线：
     * 展开时随着外壳长大渐入；收起时随着外壳压扁渐出。
     * 之前收起走时间曲线 58%~92%，几何早收完了遮罩还满着，看起来很闷。
     */
    scrimP: smoothstep(0.05, 0.55, progress),
    /* 底色跟着卡片内容退；HTML 里 p<0.03 就全没了 —— 末段只剩一行字 */
    bgP: Math.max(0, Math.min(1, (progress - 0.03) * 22)),
    shadow: Math.pow(progress, 1.3),
  }
}

const px = (v: number) => `${v.toFixed(2)}px`

/** 阴影色跟主题 token 同源：浅色蓝黑、深色中性黑；只在起手读一次，不在 rAF 里读 DOM。 */
interface MorphShadow {
  rgb: string
  a1: number
  a2: number
}

function readShadowPalette(): MorphShadow {
  const dark =
    typeof document !== 'undefined' &&
    document.documentElement.dataset.theme === 'dark'
  return dark ? { rgb: '0,0,0', a1: 0.55, a2: 0.35 } : { rgb: '16,24,32', a1: 0.26, a2: 0.14 }
}

/**
 * 和 tokens.css 的 --modal-shadow 同一形状：
 * 0 24px 64px / 0 4px 16px，只把偏移、模糊和 alpha 按过场进度缩放。
 * 满档 = var(--modal-shadow)，所以落位切回 .box 时不会跳一下。
 */
function shadowCss(palette: MorphShadow, progress: number): string {
  const k = Math.max(0, Math.min(1, progress))
  const { rgb, a1, a2 } = palette
  return (
    `0 ${(24 * k).toFixed(1)}px ${(64 * k).toFixed(1)}px rgba(${rgb},${(a1 * k).toFixed(3)}),` +
    ` 0 ${(4 * k).toFixed(1)}px ${(16 * k).toFixed(1)}px rgba(${rgb},${(a2 * k).toFixed(3)})`
  )
}

function apply(sample: MorphSample, o: MorphOptions, shadow: MorphShadow): void {
  const { frame, box, cardBg, scrimBg, cap } = o
  const r = sample.rect

  frame.style.left = px(r.x)
  frame.style.top = px(r.y)
  frame.style.width = px(r.w)
  frame.style.height = px(r.h)
  frame.style.borderRadius = px(sample.radius)
  frame.style.boxShadow = shadowCss(shadow, sample.shadow)

  /* 内容固定自然尺寸、贴外壳左上：只被外壳裁切，不重排、不缩放 */
  box.style.opacity = sample.cardP.toFixed(3)
  /* 试验台同一记文字弹入：只位移 9px，不缩放字 */
  box.style.transform = `translateY(${((1 - sample.cardP) * 9).toFixed(2)}px)`
  /* 底色单独一层：和卡片字一起退干净，末段只剩胶囊字 */
  if (cardBg !== null) cardBg.style.opacity = sample.bgP.toFixed(3)
  /*
   * 胶囊替身：整层不缩放。末段那点「挤压感」是外壳宽度过冲时由 flex 布局自然把图标挤窄，
   * 回到终态又恢复。替身和真胶囊共用 16px 图标，交棒时尺寸不跳。
   */
  if (cap !== null) cap.style.opacity = sample.capP.toFixed(3)
  /*
   * 遮罩和 HTML 试验台同一口径：中性黑 rgba(0,0,0,.42)，透明度直接用 scrimP。
   * 背景色在 runMorph 起手时设一次，这里只写 opacity，避免每帧重复写同一个颜色。
   */
  if (scrimBg !== null) {
    scrimBg.style.opacity = Math.max(sample.scrimP, o.scrimFloor ?? 0).toFixed(3)
  }
}

/**
 * 起一段 morph。返回 cancel —— 卸载或下一趟开场时可调。
 *
 * `frame` / `box` 的自然几何由 Modal 在 layout 阶段先摆好；这里只读 `o.from/o.to`。
 * 收起结束时：先写终态（胶囊）→ 调 onDone → 下一帧再清 inline style，
 * 这样卸载前那一帧永远是胶囊，不会闪出完整框。
 */
export function runMorph(o: MorphOptions): MorphHandle {
  const { frame, box, cardBg, scrimBg, cap, from, to, dir, onDone } = o
  const debug = o.debug ?? MORPH_DEBUG

  activeMorphs.get(frame)?.cancel()
  captureMark(dir === 'open' ? 'expand.start' : 'collapse.start')
  startPerfProbe(dir, perfClickAt)
  const morphPerf = perf
  perfClickAt = 0

  /* morph 专用遮罩色：和 HTML 试验台一致的中性黑 .42，不跟着主题 token 漂；
     底下已有页面框时由调用方给 --scrim + 满档，让两屏幕浓度一致、交接不闪 */
  if (scrimBg !== null) scrimBg.style.background = o.scrimColor ?? 'rgba(0,0,0,0.42)'

  const shadow = readShadowPalette()
  const radiusCap = readModalRadiusPx()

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
      radius: Math.max(1, Math.min(radiusCap, to.w / 2, to.h / 2)),
      cardP: dir === 'open' ? 1 : 0,
      capP: dir === 'open' ? 0 : 1,
      scrimP: dir === 'open' ? 1 : 0,
      bgP: dir === 'open' ? 1 : 0,
      shadow: dir === 'open' ? 1 : 0,
    }
    apply(end, o, shadow)
    frame.style.boxShadow = dir === 'open' ? 'var(--modal-shadow)' : 'none'
    box.style.transform = ''
    /* 影只由外壳画；真框自己的影在 morph 期间一直是 none，别等结束又冒出来 */
    box.style.boxShadow = 'none'
  }

  const finish = () => {
    if (settled || canceled) return
    settled = true
    stop()
    writeTerminal()
    captureMark(dir === 'open' ? 'expand.end' : 'collapse.end')

    if (dir === 'close') {
      /* ★ 顺序：先交棒，再清理；卸载前那一帧保持胶囊态 */
      onDone()
      requestAnimationFrame(() => {
        box.style.opacity = ''
        box.style.transform = ''
        if (cardBg !== null) cardBg.style.opacity = ''
        if (cap !== null) cap.style.opacity = ''
        if (scrimBg !== null) {
          scrimBg.style.opacity = '0'
          scrimBg.style.background = ''
        }
      })
      return
    }

    onDone()
    /*
     * 展开结束后归位：动画期间用 frame + cardBg 画壳和底色，
     * 落位后把 box 恢复成普通 .box 自己画底色和影子，避免两层层叠。
     * frame 仍保留最终几何与 visible，遮罩保持 HTML 同款满档中性黑。
     */
    requestAnimationFrame(() => {
      if (canceled) return
      frame.style.overflow = 'visible'
      frame.dataset.morphPhase = 'settled'
      frame.style.boxShadow = 'none'
      box.style.position = ''
      box.style.left = ''
      box.style.top = ''
      box.style.margin = ''
      box.style.maxWidth = ''
      box.style.maxHeight = ''
      box.style.width = ''
      box.style.height = ''
      box.style.pointerEvents = ''
      box.style.opacity = ''
      box.style.transform = ''
      box.style.background = ''
      box.style.borderRadius = ''
      box.style.boxShadow = ''
      if (cardBg !== null) cardBg.style.opacity = '0'
      if (cap !== null) cap.style.opacity = '0'
      if (scrimBg !== null) scrimBg.style.opacity = '1'
    })
  }

  /* 起点先写死：rAF 第一次回调可能在下一帧才到，不能让框先闪一下自然位置 */
  apply(sampleMorph(dir, 0, from, to, radiusCap), o, shadow)
  box.style.position = 'absolute'
  box.style.left = '0'
  box.style.top = '0'
  box.style.margin = '0'
  box.style.maxWidth = 'none'
  box.style.maxHeight = 'none'
  box.style.width = px(Math.max(from.w, to.w))
  box.style.height = px(Math.max(from.h, to.h))
  box.style.pointerEvents = 'auto'
  /*
   * 只留外壳一层：真框自己的影、底色、圆角全抹掉，由 frame + cardBg 统一画。
   * 不这么做的话，小胶囊态能看到真框的 14px 内圆角嵌在外壳的圆角里 —— 就是「两层」。
   */
  box.style.boxShadow = 'none'
  box.style.background = 'transparent'
  box.style.borderRadius = '0'

  frame.style.position = 'fixed'
  frame.style.left = '0'
  frame.style.top = '0'
  frame.dataset.morphPhase = 'flying'
  frame.style.overflow = 'hidden'
  frame.style.margin = '0'
  frame.style.padding = '0'
  frame.style.background = 'transparent'
  frame.style.pointerEvents = 'none'

  guard = window.setTimeout(() => {
    if (debug) console.debug('[morph] guard fired', dir)
    finish()
  }, morphMs(dir) + 120)

  const started = performance.now()
  const duration = morphMs(dir)
  const step = (now: number) => {
    if (settled || canceled) return
    const raw = Math.min(1, (now - started) / duration)
    const sample = sampleMorph(dir, raw, from, to, radiusCap)
    const applyStart = PERF_ENABLED ? performance.now() : 0
    apply(sample, o, shadow)
    if (PERF_ENABLED && morphPerf !== null) recordPerfFrame(morphPerf, now, performance.now() - applyStart)

    /* 诊断也只读纯函数结果，绝不读 offsetWidth —— 那会强制同步布局 */
    if (debug && Math.round(raw * 20) % 4 === 0) {
      const r = sample.rect
      console.debug(
        '[morph] frame', dir,
        't=', raw.toFixed(2),
        'frame=', r.x.toFixed(0), r.y.toFixed(0), r.w.toFixed(0), r.h.toFixed(0),
        'scrim=', sample.scrimP.toFixed(3),
        'card=', sample.cardP.toFixed(3),
        'cap=', sample.capP.toFixed(3),
      )
    }

    if (raw < 1) raf = requestAnimationFrame(step)
    else finish()
  }
  if (PERF_ENABLED) window.setTimeout(() => stopPerfProbe(morphPerf), duration + 250)
  raf = requestAnimationFrame(step)

  const handle: MorphHandle = {
    cancel: () => {
      canceled = true
      stop()
      stopPerfProbe()
      if (activeMorphs.get(frame) === handle) activeMorphs.delete(frame)
    },
    isActive: () => !settled && !canceled,
  }
  activeMorphs.set(frame, handle)
  return handle
}
