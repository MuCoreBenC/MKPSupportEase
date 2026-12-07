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
  /** 诊断开关；验收前保持 true */
  debug?: boolean
}

export interface MorphHandle {
  cancel: () => void
}

/** 同一个 frame 上只跑一段过场：新一段起手先 cancel 旧段（双跑 / 快速连点） */
const activeMorphs = new WeakMap<HTMLElement, MorphHandle>()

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

export type CaptureEvent =
  | 'expand.click' | 'expand.start' | 'expand.end'
  | 'collapse.click' | 'collapse.start' | 'collapse.end'

export function captureMark(event: CaptureEvent): void {
  if (!CAPTURE_ENABLED) return
  const params = new URLSearchParams(location.search)
  const port = params.get('capturePort') || '8765'
  const label = params.get('label') || '真代码 · 当前实现'
  void fetch(`http://127.0.0.1:${port}/api/marker`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ event, label, clientWall: Date.now() / 1000, perf: performance.now() }),
  }).catch(() => {})
}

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

/*
 * 展开定稿：前段要爽快（50ms 已过半、150ms 接近到位），末段还保留约 3% 过冲。
 * 上一版 (0.2,1.35,0.35,1) 在 50/100ms 只到 0.31/0.55 —— 中段拖长了，看着像卡。
 */
const OPEN_CURVE = bezier(0.08, 1.3, 0.22, 1)

export const OPEN_MS = 380
/* 试验台收起总时长：x/y 那两根慢弹簧要 500ms 多才落定，340ms 会把它硬切掉 */
export const CLOSE_MS = 540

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
): number {
  if (elapsedMs <= 0) return from
  let x = from
  let v = 0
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
): MorphSample {
  const t = Math.max(0, Math.min(1, raw))
  const duration = dir === 'open' ? OPEN_MS : CLOSE_MS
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
     * 展开必须四轴同步：同一条 back-out 曲线让整块一起冲过头再回来，
     * 读起来才是「整块撞了一下」。按轴分开会让撞击散成两截，反而突兀。
     */
    const e = OPEN_CURVE(t)
    const lerp = (a: number, b: number) => a + (b - a) * e
    rect = {
      x: lerp(from.x, to.x),
      y: lerp(from.y, to.y),
      w: Math.max(1, lerp(from.w, to.w)),
      h: Math.max(1, lerp(from.h, to.h)),
    }
  }
  const radius = Math.max(1, Math.min(14, rect.w / 2, rect.h / 2))

  /* 高度是进度的尺：展开 24→425 递增，收起 425→24 递减 */
  const denom = Math.max(1, Math.abs(to.h - from.h))
  const progress = Math.max(0, Math.min(1, (rect.h - Math.min(from.h, to.h)) / denom))

  return {
    rect,
    radius,
    cardP: smoothstep(0.14, 0.26, progress),
    capP: 1 - smoothstep(0, 0.12, progress),
    /*
     * 遮罩不要跟高度走：收起的高度弹簧很快，按 progress 算会在前 1/5 就归零，
     * 背景「唰」地亮起来 —— 那就是那一闪。改成按时间晚淡出：
     * 展开 5%~55% 进来，收起 58%~92% 才走，和你看 HTML 的感觉一致。
     */
    scrimP:
      dir === 'open'
        ? smoothstep(0.05, 0.55, t)
        : 1 - smoothstep(0.58, 0.92, t),
    /* 底色跟着卡片内容退；HTML 里 p<0.03 就全没了 —— 末段只剩一行字 */
    bgP: Math.max(0, Math.min(1, (progress - 0.03) * 22)),
    shadow: Math.pow(progress, 1.3),
  }
}

const px = (v: number) => `${v.toFixed(2)}px`

function apply(sample: MorphSample, o: MorphOptions): void {
  const { frame, box, cardBg, scrimBg, cap } = o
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
  /* 试验台同一记文字弹入：只位移 9px，不缩放字 */
  box.style.transform = `translateY(${((1 - sample.cardP) * 9).toFixed(2)}px)`
  /* 底色单独一层：和卡片字一起退干净，末段只剩胶囊字 */
  if (cardBg !== null) cardBg.style.opacity = sample.bgP.toFixed(3)
  /*
   * 胶囊替身：整层不缩放。末段那点「挤压感」是外壳宽度过冲到 66px（小于自然 71px）时
   * 由 flex 布局自然把图标挤窄，回到 71px 又恢复 —— 和试验台逐帧量到的一模一样。
   */
  if (cap !== null) cap.style.opacity = sample.capP.toFixed(3)
  /*
   * 展开的满档遮罩压到 0.7：深色 --scrim 是 0.6，×0.7 ≈ 0.42，正好是试验台的
   * rgba(0,0,0,.42)。收起不动，仍用满档 —— 用户已认可，冻结。
   */
  if (scrimBg !== null) {
    const factor = o.dir === 'open' ? 0.7 : 1
    scrimBg.style.opacity = (sample.scrimP * factor).toFixed(3)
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
      bgP: dir === 'open' ? 1 : 0,
      shadow: dir === 'open' ? 1 : 0,
    }
    apply(end, o)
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
  frame.style.zIndex = '100000'
  frame.style.overflow = 'hidden'
  frame.style.margin = '0'
  frame.style.padding = '0'
  frame.style.background = 'transparent'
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
    const sample = sampleMorph(dir, raw, from, to)
    apply(sample, o)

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
