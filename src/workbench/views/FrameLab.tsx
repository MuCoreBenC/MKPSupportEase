/*
 * **加投影调参台**（2026-12-02，2026-12-03 改成实时）。
 *
 * > 「我希望我这个圈起来的地方加一个按钮啊，就是那种调试或者测试吧。这样的话，我可以
 * >   左边导入一张图片，右边导入一张图片，资产库的，我还可以从我的文件夹里面选择……
 * >   这些阴影到时候我改好也要保存下来呀」
 *
 * # 它和「加投影」弹窗的分工
 *
 * - 弹窗：对台账里那一条图动手（产出新文件、改台账）。
 * - 这里：**不碰任何资产**，纯粹拿两张图试参数。左边一张、右边一张（资产库或本地文件），
 *   同一套参数渲两次，并排看差在哪。
 *
 * # 为什么不点按钮了（2026-12-03 作者：「人家菲格玛改一个参数立马就有有效果」）
 *
 * 参数一变就渲，**不等按钮**。但"每变一次就发一次 IPC"在拖动滑块时会积压：
 * 一次渲染几十毫秒，手一拖就是十几条。所以这条链做成**最新优先的队列** ——
 * 渲染中来的新参数只覆盖 `queue`，当前这一帧渲完再取最后那一份，中间的帧直接扔掉。
 * 于是拖得再快也只渲最后一帧，不会排队、不会闪（早先那次"一直在闪"是 effect
 * 依赖写成了内联函数导致死循环，不是渲染本身的问题）。
 *
 * 预览长边压到 [`LAB_MAX_DIM`]：这块槽在界面上只有三四百 px，720 已经够 Retina。
 *
 * # 参数要能存
 *
 * 右栏顶部是 `FramePresetPanel`：形状 / 阴影 / 组合三份清单，各自命名、勾选、删除。
 * 加投影弹窗读的是同一份（见 `framePresets`），存完两边立刻同步。
 * 这是工作台的**本地偏好**，不进 `presets/`、不进交付，也不需要台账。
 */
import { useCallback, useEffect, useRef, useState } from 'react'
import type {
  CSSProperties,
  KeyboardEvent as ReactKeyboardEvent,
  PointerEvent as ReactPointerEvent,
} from 'react'
import { listen } from '@tauri-apps/api/event'

import { assetUrl, FRAME_PROGRESS_EVENT, isAppError, wb } from '../api'
import type { AssetView, FrameLayout, FrameMeasure, FrameParams, FrameProgress } from '../api'
import type { FrameShadow, FrameShape } from '../framePresets'
import ImageZoom from '../components/ImageZoom'
import type { ScreenMapper } from '../components/ImageZoom'
import ModalC14 from '../c14/ModalC14'
import FrameParamsPanel from './FrameParamsPanel'
import FramePresetPanel from './FramePresetPanel'
import { frameProgressText } from './frameStage'
import s from './FrameLab.module.css'

/** 实时预览的最长边（松手/弹窗那边是 1400，这里只求跟手） */
const LAB_MAX_DIM = 720

/** 能被拖 / 能输数值的那几处：四条边 + 圆角 */
type EdgeKind = 'left' | 'right' | 'top' | 'bottom' | 'corner'

/**
 * 点开看大图时重新渲的那一版的长边上限。
 *
 * 预览那张压到 720 是为了跟手，**放大看细节不能拿它**（作者：「点击了放大之后怎么这么糊」）。
 * 放大时按原图尺寸再渲一张：`FramePreview` 只在超过这个数时才缩，4096 已经盖住绝大多数截图。
 */
const HI_MAX_DIM = 4096

interface Props {
  open: boolean
  /** 从资产库挑（打开它的那一条预选在左槽） */
  assets: readonly AssetView[]
  initial: FrameParams
  onClose: () => void
  /** 「用这套参数」：把参数送回加投影弹窗 */
  onUse: (p: FrameParams) => void
  onError: (text: string) => void
}

/** 一个槽：图从哪来、多大、渲染结果是什么 */
interface Slot {
  /** 资产 id（`asset` 档） */
  assetId: string
  /** 本地文件名（`file` 档，只为显示） */
  fileName: string
  /** 本地文件的 base64（`file` 档，送后端用） */
  data: string
  /** 可直接塞给 `<img>` 的地址（本地文件是 dataURL；资产档不用它） */
  url: string
  /** 原图像素（`<img>` onLoad 填；信息区报"多少 px、比例多少"用） */
  w: number
  h: number
}

const EMPTY: Slot = { assetId: '', fileName: '', data: '', url: '', w: 0, h: 0 }

/** 批量表的一行：图名 + 量出来的结果（量不出来时 `m` 为 `null`） */
interface BatchRow {
  id: string
  name: string
  /** 原图的 data URL：既是缩略图，也是点开放大时要看的那张 */
  url: string
  m: FrameMeasure | null
}

/** `File` → `data:` URL（量留白走的是"任意字节"那条命令） */
function readAsDataUrl(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(String(reader.result ?? ''))
    reader.onerror = () => reject(new Error(`读不了这个文件：${file.name}`))
    reader.readAsDataURL(file)
  })
}

/** 一份测量 → JSON 里那一段（左右两侧与批量共用同一套字段） */
function measureBlock(m: FrameMeasure, r4: (v: number) => number) {
  return {
    basis: m.basis,
    radiusPx: r4(m.radiusPx),
    radiusRatio: r4(m.radiusRatio),
    smooth: r4(m.smooth),
    cornerDev: r4(m.cornerDev),
    width: m.width,
    height: m.height,
    ratio: m.height > 0 ? r4(m.width / m.height) : 0,
    content: { width: m.width - m.left - m.right, height: m.height - m.top - m.bottom },
    insetPx: { left: m.left, top: m.top, right: m.right, bottom: m.bottom },
    inset: {
      left: m.width > 0 ? r4(m.left / m.width) : 0,
      top: m.height > 0 ? r4(m.top / m.height) : 0,
      right: m.width > 0 ? r4(m.right / m.width) : 0,
      bottom: m.height > 0 ? r4(m.bottom / m.height) : 0,
    },
  }
}

/** `920×600 · 1.533` */
function sizeText(w: number, h: number): string {
  if (w <= 0 || h <= 0) return '—'
  return `${w}×${h} · ${(w / h).toFixed(3)}`
}

/**
 * 把"量出来的四边"摆成参考线要的那份几何。
 *
 * 左图没有渲染几何（`layout` 只描述右图），但参考线画的是同一件事：画布多大、
 * 内容框在哪、四边各留多少。测量结果够用，不必为此再跑一遍渲染。
 */
function measuredLayout(m: FrameMeasure): FrameLayout {
  const cw = m.width - m.left - m.right
  return {
    width: m.width,
    height: m.height,
    srcWidth: m.width,
    srcHeight: m.height,
    contentWidth: cw,
    contentHeight: m.height - m.top - m.bottom,
    left: m.left,
    top: m.top,
    right: m.right,
    bottom: m.bottom,
    scale: m.width > 0 ? cw / m.width : 0,
    /* 左图是原图，圆角是"量出来"的那个，不经渲染 */
    radius: m.radiusPx,
    smooth: m.smooth,
  }
}

/**
 * 内容框的轮廓 —— **超椭圆**圆角，不是直角，也不是圆弧。
 *
 * 参数里的 `smooth` 让圆角从圆弧（n=2）一路到苹果那种连续曲率（n=6），
 * 参考线必须照着那条真曲线画，否则"量出来 24px"和图上的角对不上。
 * 每个角取 8 段折线，1px 的线看不出折。
 *
 * 拆成两份：**四条直边**走虚线，**四个角**走实线 —— 角上本来就没多长，
 * 再切成一段段虚线就看不出那是个圆角了（作者：「圆角的地方用实线吧」）。
 */
function contentPath(geo: FrameLayout): { edges: string; corners: string } {
  const l = geo.left
  const t = geo.top
  const w = geo.contentWidth
  const h = geo.contentHeight
  const r = Math.max(0, Math.min(geo.radius, w / 2, h / 2))
  if (!(r > 0.5)) return { edges: `M${l},${t}h${w}v${h}h${-w}Z`, corners: '' }
  const n = 2 + 4 * Math.min(1, Math.max(0, geo.smooth))
  /** 一段四分之一超椭圆；每段自带 `M`，四个角互不相连 */
  const arc = (cx: number, cy: number, sx: number, sy: number, from: number, to: number) => {
    let out = ''
    for (let i = 0; i <= 8; i += 1) {
      const a = from + ((to - from) * i) / 8
      const u = r * Math.pow(Math.max(0, Math.cos(a)), 2 / n)
      const v = r * Math.pow(Math.max(0, Math.sin(a)), 2 / n)
      out += `${i === 0 ? 'M' : 'L'}${(cx + sx * u).toFixed(2)},${(cy + sy * v).toFixed(2)}`
    }
    return out
  }
  const half = Math.PI / 2
  const edges =
    `M${l + r},${t}L${l + w - r},${t}` +
    `M${l + w},${t + r}L${l + w},${t + h - r}` +
    `M${l + w - r},${t + h}L${l + r},${t + h}` +
    `M${l},${t + h - r}L${l},${t + r}`
  const corners =
    arc(l + w - r, t + r, 1, -1, half, 0) +
    arc(l + w - r, t + h - r, 1, 1, 0, half) +
    arc(l + r, t + h - r, -1, 1, half, 0) +
    arc(l + r, t + r, -1, -1, 0, half)
  return { edges, corners }
}

export default function FrameLab({ open, assets, initial, onClose, onUse, onError }: Props) {
  const [params, setParams] = useState<FrameParams>(initial)
  const [a, setA] = useState<Slot>(EMPTY)
  const [b, setB] = useState<Slot>(EMPTY)
  const [outB, setOutB] = useState<string | null>(null)
  /** 后端回来的几何（按原图算的四个留白与内容尺寸） */
  const [layout, setLayout] = useState<FrameLayout | null>(null)
  const [busy, setBusy] = useState(false)
  /** 渲染超过 180ms 才显进度条 —— 拖动时一帧几十毫秒，条一闪一闪比没有更烦 */
  const [slow, setSlow] = useState(false)
  /** 后端推来的进度；`null` = 还没收到第一条 */
  const [prog, setProg] = useState<FrameProgress | null>(null)
  /** 哪个槽的选图面板开着（`null` = 都关着） */
  const [picking, setPicking] = useState<'a' | 'b' | null>(null)
  /** 点开放大的那张（`null` = 关着） */
  const [zoomSrc, setZoomSrc] = useState<string | null>(null)
  /**
   * 放大的是哪一槽（参考线与读数要跟着进放大层）。
   *
   * 只记"哪边"，几何在渲染时现取：量留白是异步的，快照会让放大层停在"还没量出来"。
   */
  const [zoomSide, setZoomSide] = useState<'a' | 'b' | null>(null)
  /**
   * 预览上的参考线：垫棋盘格 + 描出画布与内容区的边 + 四边留白的像素。
   *
   * 作者：「我这都改成了 0，为什么它的上面还是有白色的……给我一个开关，除了这个图片，
   * 还应该显示一个额外背景，内容在画布上的位置」。那块"白色"其实是预览槽的底色从图外透出来
   * （图按比例居中，上下剩下的地方就是槽的底），成品图里没有这圈东西。要让人一眼认出
   * "图到哪里为止"，只能把边界画出来。
   */
  const [guides, setGuides] = useState(true)
  /** 九宫格 + 中心十字（只管看，不进成品图） */
  const [grid, setGrid] = useState(false)
  /** 衬底：白 / 深 / 棋盘（槽与放大层同一套） */
  const [plate, setPlate] = useState<'light' | 'dark' | 'grid'>('grid')
  /**
   * 拖动开关：开了才能在放大层里拖参考线（槽里太小，不做）。
   * 默认**开** —— 关着的时候手柄不存在，人会以为"没有这个功能"。
   */
  const [dragMode, setDragMode] = useState(true)
  /** 正在拖（只管光标） */
  const [dragging, setDragging] = useState(false)
  /** 一次拖动：记下按下时的映射与几何，之后全按**位移**算，不受画布变大影响 */
  const dragRef = useRef<{
    kind: EdgeKind
    k: number
    x: number
    y: number
    geo: FrameLayout
    /** 圆角手柄在哪个角：往里拖的方向不同，位移要翻符号 */
    sx: number
    sy: number
  } | null>(null)
  /** 参考线上那个数正在被当输入框改（`null` = 没在改） */
  const [editing, setEditing] = useState<{ kind: EdgeKind; value: string } | null>(null)
  /** 导出之后按钮旁边那句话（`null` = 没在显示） */
  const [exported, setExported] = useState<string | null>(null)
  const exportTimer = useRef(0)
  /**
   * **左图自己量出来的留白**：选完图就悄悄量一次，供左槽的参考线与「量留白」用。
   *
   * 左图是原图、没有渲染几何（`layout` 只说右图），但"这张图自己上下左右各留了多少"
   * 恰恰是作者要对着看的东西 —— 它本来带的边距，就是别人那套观感的证据。
   */
  const [measureA, setMeasureA] = useState<FrameMeasure | null>(null)
  /** 批量量留白的那张表：一次选一堆图，逐张量完摊开 */
  const [batch, setBatch] = useState<BatchRow[]>([])
  const [batching, setBatching] = useState(false)
  /** 批量导出之后就地给一句反馈（顶栏那颗按钮可能已经滚出视野） */
  const [batchNote, setBatchNote] = useState<string | null>(null)
  /** 从批量表里点开的那张：几何直接用它自己量出来的那份 */
  const [peek, setPeek] = useState<{ src: string; geo: FrameLayout } | null>(null)
  /** 放大看用的那张原尺寸渲染；`null` = 还没渲 */
  const [hiSrc, setHiSrc] = useState<string | null>(null)
  const hiSeq = useRef(0)

  const errRef = useRef(onError)
  errRef.current = onError

  /* 队列：最新参数覆盖旧的，渲染中不重入（见文件头） */
  const bRef = useRef(b)
  bRef.current = b
  const queue = useRef<{ slot: Slot; params: FrameParams } | null>(null)
  const running = useRef(false)
  const seq = useRef(0)
  /** 上一次真正发出渲染的时间（节流用） */
  const lastRun = useRef(0)
  /* 定时器/回调里要读"最新那一份"，不能读闭包里那个 */
  const paramsRef = useRef(params)
  paramsRef.current = params
  const measureRef = useRef<FrameMeasure | null>(null)
  const zoomGeoRef = useRef<FrameLayout | null>(null)
  /** 键盘连发的定时器（长按加速） */
  const keyTimer = useRef(0)
  const keyRamp = useRef(0)
  const keyHeld = useRef<{
    kind: EdgeKind
    dirX: number
    dirY: number
    fine: boolean
    n: number
    sx: number
    sy: number
  } | null>(null)

  /* 参数历史：撤销 / 重做 */
  const history = useRef<{ stack: FrameParams[]; at: number }>({ stack: [initial], at: 0 })
  /** 上一次压栈的时间：300ms 内的连续改动合并成一条（拖滑块、连按方向键） */
  const lastPush = useRef(0)
  /** 只是为了让「撤销/重做」按钮的禁用态跟着栈动（栈本身在 ref 里） */
  const [, bumpHist] = useState(0)
  /** 点读数时延后开输入框的定时器（留出双击归零的时间） */
  const editTimer = useRef(0)

  const pump = useCallback(async () => {
    if (running.current) return
    running.current = true
    setBusy(true)
    try {
      while (queue.current !== null) {
        const job = queue.current
        queue.current = null
        const my = ++seq.current
        try {
          const out =
            job.slot.assetId !== ''
              ? await wb.framePreview(job.slot.assetId, job.params, LAB_MAX_DIM)
              : await wb.framePreviewBytes(job.slot.data, job.params, LAB_MAX_DIM)
          /* 只有"最后一次请求"的结果准落 —— 拖滑块时中间那些帧到得晚，丢掉 */
          if (my === seq.current) {
            setOutB(`data:image/webp;base64,${out.image}`)
            setLayout(out.layout)
          }
        } catch (e) {
          if (my === seq.current) errRef.current(isAppError(e) ? e.message : String(e))
        }
      }
    } finally {
      running.current = false
      setBusy(false)
      setProg(null)
    }
  }, [])

  const request = useCallback(
    (slot: Slot, p: FrameParams) => {
      if (slot.assetId === '' && slot.data === '') return
      queue.current = { slot, params: p }
      void pump()
    },
    [pump],
  )

  /**
   * 记一条参数历史。
   *
   * `immediate` 用于"一次就落定"的动作（松手、回车、套用预设）；
   * 默认带 300ms 合并 —— 面板上连续敲数字不该一个字符一条。
   */
  const markHistory = useCallback((p: FrameParams, immediate = false) => {
    const h = history.current
    if (JSON.stringify(h.stack[h.at]) === JSON.stringify(p)) return
    const now = Date.now()
    /* 一口气里的连续改动只留最后一条：覆盖栈顶，而不是再压一条 */
    const merge = !immediate && now - lastPush.current < 300 && h.at === h.stack.length - 1
    if (merge) {
      h.stack[h.at] = p
    } else {
      h.stack = [...h.stack.slice(0, h.at + 1), p].slice(-60)
      h.at = h.stack.length - 1
    }
    lastPush.current = now
    console.debug('[lab] history+', h.at, '/', h.stack.length - 1)
    bumpHist((n) => n + 1)
  }, [])

  const undo = useCallback(() => {
    const h = history.current
    console.debug('[lab] undo', h.at, '→', h.at - 1, 'of', h.stack.length - 1)
    if (h.at <= 0) return
    h.at -= 1
    setParams(h.stack[h.at])
    bumpHist((n) => n + 1)
  }, [])

  const redo = useCallback(() => {
    const h = history.current
    console.debug('[lab] redo', h.at, '→', h.at + 1, 'of', h.stack.length - 1)
    if (h.at >= h.stack.length - 1) return
    h.at += 1
    setParams(h.stack[h.at])
    bumpHist((n) => n + 1)
  }, [])

  useEffect(() => {
    if (!open) return
    setParams(initial)
    setOutB(null)
    setLayout(null)
    setProg(null)
    /* 每次打开都是一条新的历史 */
    history.current = { stack: [initial], at: 0 }
  }, [open, initial])

  /* 关掉时不留下还在跑的连发定时器 */
  useEffect(
    () => () => {
      window.clearTimeout(keyTimer.current)
      window.clearInterval(keyRamp.current)
    },
    [],
  )

  /*
   * ⌘Z / ⇧⌘Z 撤参数。
   *
   * **输入框里也接管**：这些框都是"填一个数就走"，文字的撤销没有意义；
   * 早先为了不抢文字撤销放行了，结果焦点还在框里时按 ⌘Z 什么也不发生（作者：「撤销重做失效」）。
   */
  useEffect(() => {
    if (!open) return
    const onKey = (e: KeyboardEvent) => {
      if (!(e.metaKey || e.ctrlKey) || e.key.toLowerCase() !== 'z') return
      console.debug('[lab] ⌘Z 收到', e.key, { meta: e.metaKey, ctrl: e.ctrlKey, shift: e.shiftKey })
      e.preventDefault()
      if (e.shiftKey) redo()
      else undo()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [open, undo, redo])

  /*
   * 参数一变就渲 —— **节流，不是防抖**。
   *
   * 防抖（等停下 70ms 再渲）在拖动时等于"拖的时候图不动、松手才动"，正是作者嫌弃的那种。
   * 这里保证两次渲染之间至少隔 60ms：手一直拖，图就一直以 ~16fps 跟着变；
   * 队列那边只留最后一帧，所以拖得再快也不会积压。
   */
  useEffect(() => {
    if (!open) return
    const now = Date.now()
    const wait = Math.max(0, 60 - (now - lastRun.current))
    const t = setTimeout(() => {
      lastRun.current = Date.now()
      request(bRef.current, params)
    }, wait)
    return () => clearTimeout(t)
  }, [params, open, request])

  /* 只有"真的在等"才把进度条亮出来：快帧不给它闪的机会 */
  useEffect(() => {
    if (!busy) {
      setSlow(false)
      return
    }
    const t = setTimeout(() => setSlow(true), 180)
    return () => clearTimeout(t)
  }, [busy])

  /* 进度订阅：只在开着的时候听（关掉后同一个事件还会被别的弹窗听到） */
  useEffect(() => {
    if (!open) return
    let alive = true
    let off: (() => void) | undefined
    void listen<FrameProgress>(FRAME_PROGRESS_EVENT, (e) => {
      if (alive) setProg(e.payload)
    }).then((fn) => {
      if (alive) off = fn
      else fn()
    })
    return () => {
      alive = false
      off?.()
    }
  }, [open])

  const pickFile = (slot: 'a' | 'b', file: File | undefined) => {
    if (file === undefined) return
    const reader = new FileReader()
    reader.onload = () => {
      const url = String(reader.result ?? '')
      const data = url.includes(',') ? url.slice(url.indexOf(',') + 1) : ''
      const next: Slot = { ...EMPTY, fileName: file.name, data, url }
      if (slot === 'a') {
        setA(next)
      } else {
        setB(next)
        setLayout(null)
        request(next, params)
      }
      /* 原图尺寸只能从**这张图自己**读：渲染回来的是压过的预览位图，
         拿它当原图会把 2880×1610 报成 720×403 */
      const probe = new Image()
      probe.onload = () => {
        const sized: Slot = { ...next, w: probe.naturalWidth, h: probe.naturalHeight }
        const keep = (cur: Slot) => (cur.url === url ? sized : cur)
        if (slot === 'a') setA(keep)
        else setB(keep)
      }
      probe.src = url
    }
    reader.readAsDataURL(file)
  }

  /* 换了图或动了参数，上次那张"大图"就作废了 */
  useEffect(() => {
    setHiSrc(null)
  }, [b, params])

  /*
   * 左图一换就量一次：量的是"这张图自己带的边距"，供左槽参考线 + 「量留白」按钮。
   * 量不出（满幅 UI 截图那种）就回 0，不会挡着图显示。
   */
  useEffect(() => {
    const id = a.assetId
    const data = a.data
    if (id === '' && data === '') {
      setMeasureA(null)
      return
    }
    let alive = true
    void (async () => {
      try {
        const m = id !== '' ? await wb.frameMeasure(id) : await wb.frameMeasureBytes(data)
        if (alive) setMeasureA(m)
      } catch {
        /* 量不出来不影响看图：参考线退回"只有画布边框" */
        if (alive) setMeasureA(null)
      }
    })()
    return () => {
      alive = false
    }
  }, [a.assetId, a.data])

  /**
   * 点开看右槽：预览那张长边只有 [`LAB_MAX_DIM`]，放到 800% 必然糊。
   *
   * 先把预览摆上去（不让人盯着空屏等），后端按原图尺寸渲完再换掉它 ——
   * 只替换"还停在刚才那张预览上"的放大层，用户中途点了左图或关掉就别覆盖。
   */
  const zoomRendered = () => {
    if (outB === null) return
    setPeek(null)
    setZoomSide('b')
    if (hiSrc !== null) {
      setZoomSrc(hiSrc)
      return
    }
    setZoomSrc(outB)
    const my = ++hiSeq.current
    void (async () => {
      try {
        const out =
          b.assetId !== ''
            ? await wb.framePreview(b.assetId, params, HI_MAX_DIM)
            : await wb.framePreviewBytes(b.data, params, HI_MAX_DIM)
        if (my !== hiSeq.current) return
        const url = `data:image/webp;base64,${out.image}`
        setHiSrc(url)
        setZoomSrc((cur) => (cur === outB ? url : cur))
      } catch (e) {
        errRef.current(isAppError(e) ? e.message : String(e))
      }
    })()
  }

  /**
   * 一份"量出来的四边 + 圆角" → 一套参数。量留白按钮与左图上的拖动共用。
   *
   * 圆角按**内容短边**的比例搬：直接搬像素的话，换张尺寸不同的图角就变小了。
   */
  const paramsFromMeasure = (m: FrameMeasure, p: FrameParams): FrameParams => {
    const clamp = (v: number) => Math.min(0.45, Math.max(0, v))
    const shortSrc = Math.min(m.width - m.left - m.right, m.height - m.top - m.bottom)
    const shortDst =
      layout !== null ? Math.min(layout.contentWidth, layout.contentHeight) : shortSrc
    /* 目标 / 源 的内容短边比：圆角与阴影都按它缩放（同一张图时 = 1） */
    const k = shortSrc > 0 ? Math.min(3, Math.max(0.2, shortDst / shortSrc)) : 1
    /*
     * 四个比例**一起解**：留白按占**画布**定义，而 `FrameMeasure.width` 量的就是
     * 那张图的整宽（= 内容 + 左右留白，它本来就是画布），所以分母直接用它：
     *
     *     inset = L / m.width
     *
     * ★ 这里跟 [`paramsFromFamily`] 的口径**不同**，别搞混：
     *   富族表收到的是**原图（内容）宽**，那边才要 `L / (W + L + R)`；
     *   测量结果收到的是**画布宽**，再加一次留白就重复计数了
     *   （曾经写成 `m.width + L + R`：112 被算成 6.6%，实际该是 7.6%）。
     */
    return {
      ...p,
      insetX: clamp(m.left / m.width),
      insetRight: clamp(m.right / m.width),
      insetTop: clamp(m.top / m.height),
      insetBottom: clamp(m.bottom / m.height),
      radius: shortSrc > 0 ? Math.round((m.radiusPx / shortSrc) * shortDst * 10) / 10 : p.radius,
      smooth: m.smooth,
      /*
       * 阴影：量到就一起套（两层浓度都接近 0 说明这张图没有阴影，别把参数清零）。
       *
       * 模糊与偏移是**绝对像素**，必须跟圆角一样按内容尺寸缩放 ——
       * 否则从 1478×1224 的图量出来的一套，套到 920×600 上就是
       * "阴影比留白还大"，渲出来在画布边上被切一刀（作者截图里那条硬边）。
       */
      ...(m.shadow.alpha + m.shadow.alphaAmbient > 0.02
        ? {
            blur: Math.round(m.shadow.blur * k),
            offsetY: Math.round(m.shadow.offsetY * k),
            alpha: Math.round(m.shadow.alpha * 1000) / 1000,
            blurAmbient: Math.round(m.shadow.blurAmbient * k),
            offsetAmbientY: Math.round(m.shadow.offsetAmbientY * k),
            alphaAmbient: Math.round(m.shadow.alphaAmbient * 1000) / 1000,
          }
        : {}),
    }
  }

  /**
   * **量留白**：量**左图**（原图）四边各留了多少，把这套比例套进参数（阴影不推，自己看）。
   *
   * 量的是左边那张，因为它是"别人的样子"—— 右边是我们自己的渲染结果。
   * 量出来的是**占画布的比例**，所以换一张别的尺寸的图，边距会按比例跟着走。
   * 左图自己带留白时，套到右图上是两份留白叠在一起（原图先缩一次，原来的边还在）。
   */
  const applyMeasure = () => {
    if (a.assetId === '' && a.data === '') return
    void (async () => {
      try {
        const m =
          measureA ??
          (a.assetId !== '' ? await wb.frameMeasure(a.assetId) : await wb.frameMeasureBytes(a.data))
        setMeasureA(m)
        const next = paramsFromMeasure(m, paramsRef.current)
        setParams(next)
        markHistory(next, true)
      } catch (e) {
        errRef.current(isAppError(e) ? e.message : String(e))
      }
    })()
  }

  /**
   * 预设套用的目标尺寸：右槽那张**原图**（不是画布 —— 自由画布时画布比它大）。
   * 没有渲染结果时退回选图时读到的，再退回左图量出来的。
   */
  const targetW = layout !== null ? layout.srcWidth : b.w > 0 ? b.w : (measureA?.width ?? 0)
  const targetH = layout !== null ? layout.srcHeight : b.h > 0 ? b.h : (measureA?.height ?? 0)

  /** 套一组值：整组替换、记一条历史（一次落定，不和拖动合并） */
  const applyPart = (part: Partial<FrameParams>) => {
    const next = { ...paramsRef.current, ...part }
    setParams(next)
    markHistory(next, true)
  }

  const applyShape = (shape: FrameShape) => applyPart(shape)
  const applyShadow = (shadow: FrameShadow) => applyPart(shadow)
  const applyCombo = (shape: FrameShape, shadow: FrameShadow) => applyPart({ ...shape, ...shadow })

  /** 某个槽的**原图**地址（不做任何处理，选完立刻能看） */
  const slotRaw = (slot: Slot): string | null => {
    if (slot.assetId !== '') {
      const hit = assets.find((x) => x.id === slot.assetId)
      return hit === undefined ? null : assetUrl(hit.url)
    }
    return slot.url === '' ? null : slot.url
  }

  /**
   * 把"某条边（或圆角）放在第几像素"反解成参数。**驱动与输入框共用这一条**。
   *
   * 两个槽分开处理：
   * - 左槽（原图）改的是**量出来的那个框**（纯本地，立即跟手），参数跟着同一份数走
   * - 右槽（我们的）改的只有参数，框等后端渲回来才动
   *
   * 自由画布下画布 = 内容 + 四边，留白按占画布定义，所以像素要反着解一次：
   * `left = insetX·canvasW`、`canvasW = W + left + right` ⇒ `insetX = left·(1-ir)/(W+left)`。
   * 锁定画布下左右直接占宽；上下只有比值有意义，所以反解成"上 px / 下 px"再取比例。
   */
  const applyEdge = (
    side: 'a' | 'b',
    kind: EdgeKind,
    rawPx: number,
    geo: FrameLayout,
    commit = true,
    mirror = false,
  ) => {
    const px = Math.max(0, rawPx)
    if (side === 'a') {
      const cur = measureA
      if (cur === null) return
      const next = { ...cur }
      /* 保留一位小数：Shift+方向键那 0.1px 的微调才落得进去（显示时再收成 1 位） */
      const q = (v: number) => Math.round(v * 10) / 10
      if (kind === 'left') {
        next.left = q(Math.min(px, cur.width - cur.right - 1))
        if (mirror) next.right = next.left
      } else if (kind === 'right') {
        next.right = q(Math.min(px, cur.width - cur.left - 1))
        if (mirror) next.left = next.right
      } else if (kind === 'top') {
        next.top = q(Math.min(px, cur.height - cur.bottom - 1))
        if (mirror) next.bottom = next.top
      } else if (kind === 'bottom') {
        next.bottom = q(Math.min(px, cur.height - cur.top - 1))
        if (mirror) next.top = next.bottom
      } else next.radiusPx = q(px)
      setMeasureA(next)
      /* 拖动过程中**不提交**：右图不跟着缩，松手才渲一次 */
      if (commit) {
        const p2 = paramsFromMeasure(next, paramsRef.current)
        setParams(p2)
        markHistory(p2)
      }
      return
    }

    setParams((cur) => {
      const clamp = (v: number) => Math.min(0.45, Math.max(0, v))
      if (kind === 'corner') {
        return { ...cur, radius: Math.min(px, Math.min(geo.contentWidth, geo.contentHeight) / 2) }
      }
      const W = geo.srcWidth
      const H = geo.srcHeight
      if (cur.freeCanvas) {
        if (kind === 'left') return { ...cur, insetX: clamp((px * (1 - cur.insetRight)) / (W + px)) }
        if (kind === 'right') {
          return { ...cur, insetRight: clamp((px * (1 - cur.insetX)) / (W + px)) }
        }
        if (kind === 'top') return { ...cur, insetTop: clamp((px * (1 - cur.insetBottom)) / (H + px)) }
        return { ...cur, insetBottom: clamp((px * (1 - cur.insetTop)) / (H + px)) }
      }
      /* 锁定画布：上下是"余量怎么分"，把想放的像素换算成比例 */
      if (kind === 'left') return { ...cur, insetX: clamp(px / W) }
      if (kind === 'right') return { ...cur, insetRight: clamp(px / W) }
      const scale = Math.min(1, Math.max(0.05, 1 - cur.insetX - cur.insetRight))
      const slack = H - H * scale
      const other = Math.max(0, slack - px)
      return kind === 'top'
        ? { ...cur, insetTop: px / H, insetBottom: other / H }
        : { ...cur, insetBottom: px / H, insetTop: other / H }
    })
  }

  /** 把"这条边现在在第几像素"推到参数（松手/回车时调一次） */
  const commitMeasure = () => {
    const m = measureRef.current
    if (m === null) return
    const next = paramsFromMeasure(m, paramsRef.current)
    setParams(next)
    markHistory(next, true)
  }

  /**
   * 指针拖出来的目标像素 → [`applyEdge`]。
   *
   * 按住 Ctrl 吸附：三分之一、中线、整像素（阈值按屏幕 6px 折回源图像素，缩放越大越容易吸）。
   * 按住 Alt：左右/上下镜像。
   */
  const dragBy = (
    kind: EdgeKind,
    dxPx: number,
    dyPx: number,
    geo: FrameLayout,
    mods: { alt?: boolean; ctrl?: boolean } = {},
    commit = true,
    tolPx = 0,
    sx = 1,
    sy = 1,
  ) => {
    const side = zoomSide ?? 'b'
    const from =
      kind === 'left'
        ? geo.left
        : kind === 'right'
          ? geo.right
          : kind === 'top'
            ? geo.top
            : kind === 'bottom'
              ? geo.bottom
              : geo.radius
    const delta =
      kind === 'left'
        ? dxPx
        : kind === 'right'
          ? -dxPx
          : kind === 'top'
            ? dyPx
            : kind === 'bottom'
              ? -dyPx
                : /* 圆角：四个角各自往"里面"算正方向 */
                (dxPx * sx + dyPx * sy) / 2
    let target = from + delta
    if (mods.ctrl === true && tolPx > 0 && kind !== 'corner') {
      const total = kind === 'left' || kind === 'right' ? geo.width : geo.height
      const cand = [total / 3, total / 2, (total * 2) / 3, Math.round(target)]
      for (const t of cand) {
        if (Math.abs(target - t) <= tolPx) {
          target = Math.round(t)
          break
        }
      }
    }
    applyEdge(side, kind, target, geo, commit, mods.alt === true)
  }

  /** 按住手柄：记下"屏幕像素 → 源图像素"的比例，之后只看位移 */
  const onHandleDown =
    (kind: EdgeKind, sx = 1, sy = 1) =>
    (e: ReactPointerEvent<HTMLElement>) => {
    const geo = zoomGeo
    const frame = e.currentTarget.closest('[data-zoom-frame]')
    if (geo === null || frame === null) return
    e.stopPropagation()
    e.preventDefault()
    /*
     * `preventDefault` 会顺手拦掉"按下即聚焦"，手柄就永远收不到方向键。
     * 所以这里**手动聚焦** —— 拖完手不离键，方向键立刻能微调。
     */
    e.currentTarget.focus()
    e.currentTarget.setPointerCapture(e.pointerId)
    const rect = frame.getBoundingClientRect()
    const k = rect.width / geo.width
      dragRef.current = { kind, k, x: e.clientX, y: e.clientY, geo, sx, sy }
      setDragging(true)
    }

  const onHandleMove = (e: ReactPointerEvent<HTMLElement>) => {
    const d = dragRef.current
    if (d === null) return
    e.stopPropagation()
    dragBy(
      d.kind,
      (e.clientX - d.x) / d.k,
      (e.clientY - d.y) / d.k,
      d.geo,
      { alt: e.altKey, ctrl: e.ctrlKey },
      false,
      6 / d.k,
      d.sx,
      d.sy,
    )
  }

  const onHandleUp = (e: ReactPointerEvent<HTMLElement>) => {
    if (dragRef.current === null) return
    dragRef.current = null
    stopRamp()
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId)
    }
    /* 松手才落定：右图在这一下里渲一次，拖动过程中不会缩 */
    if (dragging) commitMeasure()
    setDragging(false)
  }

  /**
   * 键盘微调：方向键 1px、Shift 0.1px；按住 350ms 后加速连发（1 → 2 → 5 → 10）。
   *
   * 不用系统 repeat：它的延迟和频率是系统定的，跟不了手；自己起定时器才能控制节奏。
   */
  const onHandleKey =
    (kind: EdgeKind, sx = 1, sy = 1) =>
    (e: ReactKeyboardEvent<HTMLElement>) => {
      const dirX = e.key === 'ArrowLeft' ? -1 : e.key === 'ArrowRight' ? 1 : 0
      const dirY = e.key === 'ArrowUp' ? -1 : e.key === 'ArrowDown' ? 1 : 0
      if (dirX === 0 && dirY === 0) return
      e.preventDefault()
      if (e.repeat) return
      const fine = e.shiftKey
      const geo = zoomGeoRef.current
      if (geo === null) return
      dragBy(kind, dirX * (fine ? 0.1 : 1), dirY * (fine ? 0.1 : 1), geo, {}, true, 0, sx, sy)
      stopRamp()
      keyHeld.current = { kind, dirX, dirY, fine, n: 0, sx, sy }
      keyTimer.current = window.setTimeout(() => {
        keyRamp.current = window.setInterval(() => {
          const h = keyHeld.current
          const g = zoomGeoRef.current
          if (h === null || g === null) return
          h.n += 1
          const step = h.fine ? 0.1 : h.n < 3 ? 1 : h.n < 8 ? 2 : h.n < 14 ? 5 : 10
          dragBy(h.kind, h.dirX * step, h.dirY * step, g, {}, true, 0, h.sx, h.sy)
        }, 80)
      }, 350)
    }

  const stopRamp = () => {
    window.clearTimeout(keyTimer.current)
    window.clearInterval(keyRamp.current)
    keyTimer.current = 0
    keyRamp.current = 0
    keyHeld.current = null
  }

  /** 参考线上那个数被点开成输入框：回车 / 失焦落定，Esc 放弃 */
  const commitEdit = (kind: EdgeKind, geo: FrameLayout) => {
    if (editing === null) return
    const n = Number(editing.value)
    setEditing(null)
    if (!Number.isFinite(n)) return
    applyEdge(zoomSide ?? 'b', kind, n, geo, true)
  }

  /*
   * 读数输入框开着时，点别处也要落定。
   *
   * 光靠 `onBlur` 不够：放大层里的图片 `pointerdown` 会 `preventDefault`
   * （为了不让浏览器起拖图手势），焦点根本不会离开输入框，blur 也就不来 ——
   * 表现就是"失焦没反应，只能回车"。这里在捕获阶段先接住。
   */
  useEffect(() => {
    if (editing === null) return
    const onDown = (ev: PointerEvent) => {
      const t = ev.target
      if (t instanceof HTMLElement && t.closest('input') !== null) return
      const geo = zoomGeoRef.current
      if (geo !== null) commitEdit(editing.kind, geo)
    }
    document.addEventListener('pointerdown', onDown, true)
    return () => document.removeEventListener('pointerdown', onDown, true)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [editing])

  /**
   * 参考线（**图里那一层**，随缩放）：内容框轮廓 + 四边留白的像素与比例。
   *
   * 只叠在预览上，**不进成品图** —— 成品图必须留着透明（客户端页面底色要透过来）。
   * 位置按后端算好的像素换算成百分比，前端不复刻一遍布局。
   *
   * 槽里（没放大）用这一版；放大层里的读数走 [`floatReadouts`]（屏幕空间）。
   */
  const guideOverlay = (geo: FrameLayout) => {
    const at = (v: number, total: number) => `${total > 0 ? (v / total) * 100 : 0}%`
    /** 留白带上那块：像素在前、比例小字跟在后 */
    const pad = (v: number, total: number) => (
      <>
        {v}
        <em className={s.guidePct}>{total > 0 ? ((v / total) * 100).toFixed(1) : '0.0'}%</em>
      </>
    )

    return (
      <>
        {guidePath(geo)}
        {/* 四边留白：数字落在留白带的中间 */}
        <span className={s.guideNum} data-at="top" style={{ top: at(geo.top / 2, geo.height) }}>
          {pad(geo.top, geo.height)}
        </span>
        <span
          className={s.guideNum}
          data-at="bottom"
          style={{ bottom: at(geo.bottom / 2, geo.height) }}
        >
          {pad(geo.bottom, geo.height)}
        </span>
        <span className={s.guideNum} data-at="left" style={{ left: at(geo.left / 2, geo.width) }}>
          {pad(geo.left, geo.width)}
        </span>
        <span
          className={s.guideNum}
          data-at="right"
          style={{ right: at(geo.right / 2, geo.width) }}
        >
          {pad(geo.right, geo.width)}
        </span>
        {geo.radius >= 0.5 && (
          <span
            className={s.guideR}
            style={{ right: at(geo.right, geo.width), top: at(geo.top, geo.height) }}
          >
            R {Math.round(geo.radius * 10) / 10}
          </span>
        )}
        {/* 两条宽高：画布那条贴在画布框下沿外侧，内容那条贴在内容框左上角内侧 */}
        <span className={s.guideSize} data-at="canvas">
          {geo.width}×{geo.height}
        </span>
        <span
          className={s.guideSize}
          data-at="content"
          style={{ left: at(geo.left, geo.width), top: at(geo.top, geo.height) }}
        >
          {geo.contentWidth}×{geo.contentHeight}
        </span>
      </>
    )
  }

  /**
   * 内容框轮廓：直边虚线 + 圆角实线（两个 `path`，图里那层与放大层共用）。
   *
   * 分开画是为了让角能看清：虚线切到十几像素长的角上，就变成几个点，
   * 认不出那是个圆角。
   */
  const guidePath = (geo: FrameLayout) => {
    const { edges, corners } = contentPath(geo)
    return (
      <svg
        className={s.guideSvg}
        viewBox={`0 0 ${geo.width} ${geo.height}`}
        preserveAspectRatio="none"
      >
        <path
          className={`${s.guidePath} ${s.guideEdge}`}
          d={edges}
          vectorEffect="non-scaling-stroke"
        />
        {corners !== '' && (
          <path
            className={`${s.guidePath} ${s.guideCorner}`}
            d={corners}
            vectorEffect="non-scaling-stroke"
          />
        )}
      </svg>
    )
  }

  /**
   * 放大层里**图里那一层**：只有轮廓、网格、四条边的手柄与圆角手柄。
   * 读数不在这儿 —— 它们在 [`floatReadouts`]。
   */
  const guideLines = (geo: FrameLayout, editable: boolean) => {
    const at = (v: number, total: number) => `${total > 0 ? (v / total) * 100 : 0}%`
    const edge = (kind: 'left' | 'right' | 'top' | 'bottom', style: CSSProperties, label: string) => (
      <span
        key={kind}
        className={s.handle}
        data-edge={kind}
        style={style}
        role="slider"
        aria-label={label}
        aria-valuenow={Math.round(
          kind === 'left'
            ? geo.left
            : kind === 'right'
              ? geo.right
              : kind === 'top'
                ? geo.top
                : geo.bottom,
        )}
        tabIndex={0}
        onPointerDown={onHandleDown(kind)}
        onPointerMove={onHandleMove}
        onPointerUp={onHandleUp}
        onPointerCancel={onHandleUp}
        onKeyDown={onHandleKey(kind)}
        onKeyUp={stopRamp}
        onBlur={stopRamp}
      />
    )
    return (
      <>
        {guidePath(geo)}
        {editable && (
          <>
            {edge(
              'left',
              {
                left: at(geo.left, geo.width),
                top: at(geo.top, geo.height),
                height: at(geo.contentHeight, geo.height),
              },
              '左留白',
            )}
            {edge(
              'right',
              {
                right: at(geo.right, geo.width),
                top: at(geo.top, geo.height),
                height: at(geo.contentHeight, geo.height),
              },
              '右留白',
            )}
            {edge(
              'top',
              {
                top: at(geo.top, geo.height),
                left: at(geo.left, geo.width),
                width: at(geo.contentWidth, geo.width),
              },
              '上留白',
            )}
            {edge(
              'bottom',
              {
                bottom: at(geo.bottom, geo.height),
                left: at(geo.left, geo.width),
                width: at(geo.contentWidth, geo.width),
              },
              '下留白',
            )}
            {/* 四个角都能拖圆角：哪个顺手拖哪个，值只有一个 */}
            {(['tl', 'tr', 'bl', 'br'] as const).map((c) => {
              const sx = c === 'tr' || c === 'br' ? -1 : 1
              const sy = c === 'bl' || c === 'br' ? -1 : 1
              return (
                <span
                  key={c}
                  className={s.handle}
                  data-edge="corner"
                  data-corner={c}
                  data-on={dragging ? 'yes' : 'no'}
                  style={{
                    /* 四个角统一用 left/top：`right`/`bottom` 再叠 `translate(-50%)` 会歪半格 */
                    left: at(c === 'tr' || c === 'br' ? geo.width - geo.right : geo.left, geo.width),
                    top: at(
                      c === 'bl' || c === 'br' ? geo.top + geo.contentHeight : geo.top,
                      geo.height,
                    ),
                  }}
                  role="slider"
                  aria-label={`圆角 ${c}`}
                  aria-valuenow={Math.round(params.radius)}
                  tabIndex={0}
                  onPointerDown={onHandleDown('corner', sx, sy)}
                  onPointerMove={onHandleMove}
                  onPointerUp={onHandleUp}
                  onPointerCancel={onHandleUp}
                  onKeyDown={onHandleKey('corner', sx, sy)}
                  onKeyUp={stopRamp}
                  onBlur={stopRamp}
                />
              )
            })}
          </>
        )}
      </>
    )
  }

  /**
   * 放大层里的**读数**：挂在屏幕空间，字号固定 12px，不随缩放变。
   *
   * `map` 由 [`ImageZoom`] 给：把"画布内的百分比"换算成视口坐标（已含缩放与平移）。
   * 可编辑的那几块（四边 + 圆角）点一下变输入框，回车/失焦落定。
   */
  const floatReadouts = (geo: FrameLayout, editable: boolean, map: ScreenMapper) => {
    const vw = window.innerWidth
    const vh = window.innerHeight
    const M = 8
    const GAPX = 4
    const GAPY = 2
    /*
     * 读数跟着缩放**缓慢**变大（k^0.35）：200% 时约 1.27 倍、600% 时约 1.87 倍。
     * 完全不变的话，放到 600% 这些 12px 的字相对整张图就显得很小（作者：
     * 「这些不都是 svg 吗？怎么放大之后变小了」）。
     */
    const cs = Math.min(1.9, Math.max(1, Math.pow(map(0, 0).k, 0.35)))
    const H = 20 * cs
    const pctOf = (v: number, total: number) => (total > 0 ? ((v / total) * 100).toFixed(1) : '0.0')
    const clamp = (v: number, lo: number, hi: number) => Math.min(Math.max(v, lo), Math.max(lo, hi))

    /* 内容框在屏幕上占的那一段（夹进视口），读数沿着这段的中线摆 */
    const topY = map(0, geo.top / geo.height).top
    const botY = map(0, (geo.top + geo.contentHeight) / geo.height).top
    const leftX = map(geo.left / geo.width, 0).left
    const rightX = map(1 - geo.right / geo.width, 0).left
    const midY = clamp((clamp(topY, M, vh - M) + clamp(botY, M, vh - M)) / 2, M, vh - M)
    const midX = clamp((clamp(leftX, M, vw - M) + clamp(rightX, M, vw - M)) / 2, M, vw - M)
    /** 读数挂在哪：边上的留白带 + 沿着这条边**可见的那一段** */
    const onEdge = (fx: number, fy: number, axis: 'x' | 'y') => {
      const p = map(fx, fy)
      return axis === 'x' ? { ax: p.left, ay: midY } : { ax: midX, ay: p.top }
    }

    interface Row {
      id: string
      kind?: EdgeKind
      text: string
      sub?: string
      blue: boolean
      ax: number
      ay: number
      /** 相对锚点怎么摆 */
      place: 'center' | 'below' | 'above'
      value: number
    }
    interface Box {
      r: Row
      x: number
      y: number
      /** 理想位置（被挪动过就拉一条虚线指回去） */
      ix: number
      iy: number
      w: number
      h: number
      editing: boolean
    }

    const rows: Row[] = [
      {
        id: 'top',
        kind: 'top',
        text: String(geo.top),
        sub: pctOf(geo.top, geo.height),
        blue: false,
        place: 'center',
        value: geo.top,
        ...onEdge(0.5, geo.top / 2 / geo.height, 'y'),
      },
      {
        id: 'bottom',
        kind: 'bottom',
        text: String(geo.bottom),
        sub: pctOf(geo.bottom, geo.height),
        blue: false,
        place: 'center',
        value: geo.bottom,
        ...onEdge(0.5, 1 - geo.bottom / 2 / geo.height, 'y'),
      },
      {
        id: 'left',
        kind: 'left',
        text: String(geo.left),
        sub: pctOf(geo.left, geo.width),
        blue: false,
        place: 'center',
        value: geo.left,
        ...onEdge(geo.left / 2 / geo.width, 0.5, 'x'),
      },
      {
        id: 'right',
        kind: 'right',
        text: String(geo.right),
        sub: pctOf(geo.right, geo.width),
        blue: false,
        place: 'center',
        value: geo.right,
        ...onEdge(1 - geo.right / 2 / geo.width, 0.5, 'x'),
      },
    ]
    if (geo.radius >= 0.5 || editable) {
      /* 圆角读数落在**上留白带**的右端：贴在内容框的角上会把正在看的圆角挡住 */
      rows.push({
        id: 'corner',
        kind: 'corner',
        text: `R ${Math.round(geo.radius * 10) / 10}`,
        blue: true,
        place: 'center',
        value: geo.radius,
        ...onEdge(1 - geo.right / 2 / geo.width, geo.top / 2 / geo.height, 'y'),
      })
    }
    rows.push({
      id: 'canvas',
      text: `${geo.width}×${geo.height}`,
      blue: true,
      place: 'below',
      value: geo.width,
      ...onEdge(0.5, 1, 'y'),
    })
    rows.push({
      id: 'content',
      text: `${geo.contentWidth}×${geo.contentHeight}`,
      blue: true,
      place: 'above',
      value: geo.contentWidth,
      ...onEdge(0.5, (geo.top + geo.contentHeight) / geo.height, 'y'),
    })

    /* 估宽只为避让：12px 字下数字约 7px、比例小字约 5.8px，差几像素不影响 */
    const boxes: Box[] = rows.map((r) => {
      const isEditing = editable && r.kind !== undefined && editing?.kind === r.kind
      const w = isEditing
        ? 86 * cs
        : Math.max(30, (16 + r.text.length * 7 + (r.sub !== undefined ? 4 + r.sub.length * 5.8 : 0)) * cs)
      const x = r.ax - w / 2
      let y = r.ay - H / 2
      if (r.place === 'below') y = r.ay + 8
      if (r.place === 'above') y = r.ay - H - 8
      const ix = Math.min(Math.max(x, M), Math.max(M, vw - M - w))
      const iy = Math.min(Math.max(y, M), Math.max(M, vh - M - H))
      return { r, x: ix, y: iy, ix, iy, w, h: H, editing: isEditing }
    })

    /* 右上角那颗「关闭」也是障碍物 */
    const close = { x: vw - 22 - 60, y: 18, w: 60, h: 30 }
    const clash = (a: { x: number; y: number; w: number; h: number }, b: typeof close) =>
      a.x < b.x + b.w + GAPX &&
      b.x < a.x + a.w + GAPX &&
      a.y < b.y + b.h + GAPY &&
      b.y < a.y + a.h + GAPY

    /* 逐个落位：原位不行就往下、往上挪一格再试 */
    const placed: Box[] = []
    for (const b of boxes) {
      for (const k of [0, 1, -1, 2, -2, 3, -3, 4, -4]) {
        const y = b.iy + k * (H + GAPY)
        if (y < M || y + H > vh - M) continue
        const cand = { ...b, y }
        if (clash(cand, close)) continue
        if (placed.some((o) => clash(cand, o))) continue
        b.y = y
        break
      }
      placed.push(b)
    }

    /* 被挪走的那几块拉一条细虚线指回锚点 */
    const leads = boxes
      /* 圆角那个数不画指引：四个角共用一个值，指哪条边都没意义 */
      .filter((b) => b.r.id !== 'corner')
      .filter((b) => Math.abs(b.y - b.iy) > 1 || Math.abs(b.x - b.ix) > 1)
      .filter(
        (b) =>
          !(b.r.ax > b.x && b.r.ax < b.x + b.w && b.r.ay > b.y && b.r.ay < b.y + b.h),
      )
      .map((b) => ({
        id: b.r.id,
        x1: b.r.ax,
        y1: b.r.ay,
        x2: Math.min(Math.max(b.r.ax, b.x), b.x + b.w),
        y2: Math.min(Math.max(b.r.ay, b.y), b.y + b.h),
      }))

    return (
      <div className={s.floatRoot} style={{ '--chip-scale': cs } as CSSProperties}>
        <svg className={s.floatLeads} aria-hidden="true">
          {leads.map((l) => (
            <line key={l.id} x1={l.x1} y1={l.y1} x2={l.x2} y2={l.y2} />
          ))}
        </svg>
        {boxes.map((b) => {
          const r = b.r
          const style: CSSProperties = { left: b.x, top: b.y }
          if (b.editing && r.kind !== undefined) {
            return (
              <input
                key={r.id}
                className={s.floatInput}
                style={{ ...style, width: b.w }}
                autoFocus
                value={editing?.value ?? ''}
                onChange={(e) => setEditing({ kind: r.kind as EdgeKind, value: e.target.value })}
                onBlur={() => commitEdit(r.kind as EdgeKind, geo)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault()
                    commitEdit(r.kind as EdgeKind, geo)
                  } else if (e.key === 'Escape') {
                    e.preventDefault()
                    setEditing(null)
                  }
                }}
              />
            )
          }
          const content =
            r.sub !== undefined ? (
              <>
                {r.text}
                <em className={s.floatPct}>{r.sub}%</em>
              </>
            ) : (
              r.text
            )
          if (!editable || r.kind === undefined) {
            return (
              <span
                key={r.id}
                className={s.floatChip}
                data-blue={r.blue ? 'yes' : 'no'}
                style={style}
              >
                {content}
              </span>
            )
          }
          return (
            <button
              key={r.id}
              type="button"
              className={s.floatChip}
              data-blue={r.blue ? 'yes' : 'no'}
              data-edit="yes"
              style={style}
              title="点一下输数字，双击归零"
              onClick={() => {
                /* 延 180ms 再开输入框：留出双击的时间，不然第二次点已经落在输入框里 */
                window.clearTimeout(editTimer.current)
                editTimer.current = window.setTimeout(() => {
                  setEditing({ kind: r.kind as EdgeKind, value: String(r.value) })
                }, 180)
              }}
              onDoubleClick={() => {
                window.clearTimeout(editTimer.current)
                applyEdge(zoomSide ?? 'a', r.kind as EdgeKind, 0, geo, true)
              }}
            >
              {content}
            </button>
          )
        })}
      </div>
    )
  }

  /**
   * 九宫格 + 中心十字：只画在**内容框**里。
   *
   * 对齐页面别的东西时用（作者要的"参考线像 Figma"里的那层网格）。
   */
  const gridOverlay = (geo: FrameLayout) => {
    const at = (v: number, total: number) => `${total > 0 ? (v / total) * 100 : 0}%`
    const l = at(geo.left, geo.width)
    const t = at(geo.top, geo.height)
    const w = at(geo.contentWidth, geo.width)
    const h = at(geo.contentHeight, geo.height)
    return (
      <span className={s.gridBox} style={{ left: l, top: t, width: w, height: h }}>
        {['33.333%', '66.667%'].map((v) => (
          <i key={`v${v}`} className={s.gridV} style={{ left: v }} />
        ))}
        {['33.333%', '66.667%'].map((v) => (
          <i key={`h${v}`} className={s.gridH} style={{ top: v }} />
        ))}
        <i className={s.gridCenterV} />
        <i className={s.gridCenterH} />
      </span>
    )
  }

  /** 一个槽：选图（缩略图网格）+ 结果。`geo` 是这一槽的渲染几何（左槽没有，只有原图） */
  const slotUi = (
    slot: Slot,
    out: string | null,
    title: string,
    raw: string | null,
    geo: FrameLayout | null,
  ) => {
    const which = title.startsWith('左图') ? 'a' : 'b'
    const picked = assets.find((x) => x.id === slot.assetId)
    const shown = raw ?? out
    return (
      <div className={s.slot}>
        <div className={s.slotHead}>
          <h4 className={s.slotTitle}>{title}</h4>
          <button
            type="button"
            className={s.pickBtn}
            data-on={picking === which ? 'yes' : 'no'}
            onClick={() => setPicking(picking === which ? null : which)}
          >
            {picked !== undefined
              ? picked.display
              : slot.fileName !== ''
                ? slot.fileName
                : '选图…'}
          </button>
        </div>

        {picking === which && (
          <div className={s.picker}>
            <div className={s.grid}>
              {assets.filter((x) => x.present && /\.(png|jpe?g|webp|gif)$/i.test(x.path)).map((x) => (
                <button
                  key={x.id}
                  type="button"
                  className={s.thumb}
                  data-on={x.id === slot.assetId ? 'yes' : 'no'}
                  title={x.display}
                  onClick={() => {
                    const next: Slot = { ...EMPTY, assetId: x.id }
                    if (which === 'a') setA(next)
                    else {
                      setB(next)
                      setLayout(null)
                      request(next, params)
                    }
                    setPicking(null)
                  }}
                >
                  <img src={assetUrl(x.url)} alt={x.display} loading="lazy" />
                  <span className={s.thumbName}>{x.display}</span>
                </button>
              ))}
            </div>
            <label className={s.fileBtn}>
              从本地文件选…
              <input
                type="file"
                accept="image/*"
                className={s.fileInput}
                onChange={(e) => {
                  pickFile(which, e.target.files?.[0])
                  setPicking(null)
                }}
              />
            </label>
          </div>
        )}

        <button
          type="button"
          className={s.canvas}
          data-guides={guides ? 'on' : 'no'}
          data-plate={plate}
          onClick={() => {
            if (shown === null) return
            /* 左槽看的是原图（全分辨率）；右槽手上只有 720 的预览，放大要另渲一张 */
            if (raw === null) {
              zoomRendered()
            } else {
              setPeek(null)
              setZoomSide('a')
              setZoomSrc(shown)
            }
          }}
          title={shown !== null ? '点开看大图（可拖动、滚轮缩放）' : undefined}
        >
          {shown !== null ? (
            <span className={s.shot}>
              <img
                src={shown}
                alt={title}
                className={s.img}
                onLoad={(e) => {
                  /* 只有左槽显示的是原图；右槽是压过最长边的预览位图（LAB_MAX_DIM），
                     拿它的 naturalWidth 回填就把"原图尺寸"报小了 */
                  if (raw === null) return
                  const el = e.currentTarget
                  const w = el.naturalWidth
                  const h = el.naturalHeight
                  if (w > 0 && h > 0 && (w !== slot.w || h !== slot.h)) {
                    setA({ ...slot, w, h })
                  }
                }}
              />
              {guides && geo !== null && guideOverlay(geo)}
              {guides && grid && geo !== null && gridOverlay(geo)}
            </span>
          ) : (
            <span className={s.hint}>
              {slot.assetId !== '' || slot.data !== ''
                ? busy
                  ? '正在渲染…'
                  : '还没出图'
                : '还没选图'}
            </span>
          )}
        </button>
        {/* 渲染中：只在这帧真的慢（>180ms）时才亮出来，拖动时不给它闪的机会 */}
        {busy && slow && which === 'b' && (
          <>
            <div className={s.progress} data-on={prog === null ? 'move' : 'set'}>
              <span
                style={prog === null ? undefined : { width: `${Math.round(prog.fraction * 100)}%` }}
              />
            </div>
            <span className={s.progressText}>{frameProgressText(prog)}</span>
          </>
        )}
      </div>
    )
  }

  const pickedA = assets.find((x) => x.id === a.assetId)

  const pickedB = assets.find((x) => x.id === b.assetId)
  const pathB = pickedB !== undefined ? pickedB.path : b.fileName
  /* 右槽的**原图**尺寸：本地文件在选图时就读到了；资产档只有后端知道
     （`layout` 的宽高就是原图尺寸，预览位图是压过的另一件事） */
  const srcW = b.w > 0 ? b.w : layout !== null ? layout.width : 0
  const srcH = b.w > 0 ? b.h : layout !== null ? layout.height : 0
  /* 放大层要画的那份几何：右槽用渲染结果，左槽用它自己量出来的四边 */
  const zoomGeo =
    peek !== null
      ? peek.geo
      : zoomSide === 'b'
        ? layout
        : zoomSide === 'a' && measureA !== null
          ? measuredLayout(measureA)
          : null
  measureRef.current = measureA
  zoomGeoRef.current = zoomGeo

  const copyPath = () => {
    if (b.assetId === '') {
      void wb.copyText(b.fileName)
      return
    }
    void (async () => {
      try {
        const abs = await wb.assetAbsPath(b.assetId)
        await wb.copyText(abs)
      } catch (e) {
        errRef.current(isAppError(e) ? e.message : String(e))
      }
    })()
  }

  /** 选进来的一批图：逐张量，量不出来也留一行（标红），不让它悄悄消失 */
  const addBatch = (files: FileList | null) => {
    if (files === null || files.length === 0) return
    void (async () => {
      setBatching(true)
      for (const file of Array.from(files)) {
        const id = `${file.name}|${file.size}|${file.lastModified}`
        try {
          const url = await readAsDataUrl(file)
          const m = await wb.frameMeasureBytes(url.slice(url.indexOf(',') + 1))
          setBatch((prev) => [...prev.filter((p) => p.id !== id), { id, name: file.name, url, m }])
        } catch (e) {
          console.debug('[lab] 批量量不出', file.name, e)
          setBatch((prev) => [
            ...prev.filter((p) => p.id !== id),
            { id, name: file.name, url: '', m: null },
          ])
        }
      }
      setBatching(false)
    })()
  }

  /** 同一组留白归一类：这是"统一算法"的原料 —— 同来源不同尺寸应当落进同一类 */
  const clusters = (() => {
    const seen = new Map<string, number>()
    for (const r of batch) {
      if (r.m === null) continue
      const key = `${r.m.left} / ${r.m.top} / ${r.m.right} / ${r.m.bottom}`
      seen.set(key, (seen.get(key) ?? 0) + 1)
    }
    return [...seen.entries()].map(([key, count]) => ({ key, count }))
  })()

  /** 批量导出：一份 JSON 里装下整张表 */
  const exportBatch = () => {
    const ok = batch.filter((r): r is BatchRow & { m: FrameMeasure } => r.m !== null)
    if (ok.length === 0) return
    void (async () => {
      try {
        const r4 = (v: number) => Math.round(v * 10000) / 10000
        const payload = {
          schema: 'mkpse.frame-measure/3',
          exportedAt: new Date().toISOString(),
          items: ok.map((r) => ({ name: r.name, ...measureBlock(r.m, r4) })),
          params,
        }
        const text = JSON.stringify(payload, null, 2)
        await wb.copyText(text)
        setBatchNote(`已复制 ${Math.max(1, Math.round(text.length / 1024))} KB · ${ok.length} 张`)
        window.clearTimeout(exportTimer.current)
        exportTimer.current = window.setTimeout(() => setBatchNote(null), 2600)
      } catch (e) {
        errRef.current(isAppError(e) ? e.message : String(e))
      }
    })()
  }

  /**
   * **导出 JSON 到剪切板**：左右两张的**路径**与尺寸、四边留白 + 当前参数。
   *
   * 这是给"多机种表"的原料：每张图的边距都同时记了**像素**和**比例**，
   * 换尺寸也成立；路径取资产的**绝对路径**，本地挑的文件只能拿到文件名
   * （浏览器不给真实路径），所以每一侧都标明 `pathKind`，不让下游猜。
   */
  const exportReport = () => {
    void (async () => {
      try {
        const r4 = (v: number) => Math.round(v * 10000) / 10000
        const side = (w: number, h: number, l: number, t: number, r: number, bt: number) => ({
          width: w,
          height: h,
          ratio: h > 0 ? r4(w / h) : 0,
          content: { width: w - l - r, height: h - t - bt },
          insetPx: { left: l, top: t, right: r, bottom: bt },
          inset: {
            left: w > 0 ? r4(l / w) : 0,
            top: h > 0 ? r4(t / h) : 0,
            right: w > 0 ? r4(r / w) : 0,
            bottom: h > 0 ? r4(bt / h) : 0,
          },
        })
        /* 资产给绝对路径；本地文件只有文件名，如实标出来 */
        const where = async (id: string, fileName: string) => {
          if (id === '') return { path: fileName, pathKind: 'file-name-only' }
          try {
            return { path: await wb.assetAbsPath(id), pathKind: 'asset' }
          } catch {
            return { path: fileName, pathKind: 'unknown' }
          }
        }
        const leftAt = await where(a.assetId, a.fileName)
        const rightAt = await where(b.assetId, b.fileName)
        const payload = {
          schema: 'mkpse.frame-measure/2',
          exportedAt: new Date().toISOString(),
          left:
            measureA === null
              ? null
              : {
                  name: pickedA?.display ?? a.fileName,
                  fileName: a.fileName,
                  ...leftAt,
                  basis: measureA.basis,
                  radiusPx: r4(measureA.radiusPx),
                  radiusRatio: r4(measureA.radiusRatio),
                  smooth: r4(measureA.smooth),
                  cornerDev: r4(measureA.cornerDev),
                  ...side(
                    measureA.width,
                    measureA.height,
                    measureA.left,
                    measureA.top,
                    measureA.right,
                    measureA.bottom,
                  ),
                },
          right:
            layout === null
              ? null
              : {
                  name: pickedB?.display ?? b.fileName,
                  fileName: b.fileName,
                  ...rightAt,
                  /* 右侧记的是**这套参数**（我们渲出来的那一份） */
                  shadow: {
                    blur: params.blur,
                    offsetY: params.offsetY,
                    alpha: r4(params.alpha),
                    blurAmbient: params.blurAmbient,
                    offsetAmbientY: params.offsetAmbientY,
                    alphaAmbient: r4(params.alphaAmbient),
                  },
                  /* 画布与原图分开记：自由画布时两者不一样大 */
                  srcWidth: layout.srcWidth,
                  srcHeight: layout.srcHeight,
                  ...side(
                    layout.width,
                    layout.height,
                    layout.left,
                    layout.top,
                    layout.right,
                    layout.bottom,
                  ),
                },
          params: Object.fromEntries(
            Object.entries(params).map(([k, v]) => [k, typeof v === 'number' ? r4(v) : v]),
          ),
        }
        const text = JSON.stringify(payload, null, 2)
        await wb.copyText(text)
        const sides = (measureA !== null ? 1 : 0) + (layout !== null ? 1 : 0)
        setExported(`已复制 ${Math.max(1, Math.round(text.length / 1024))} KB · ${sides} 张图 + 参数`)
        window.clearTimeout(exportTimer.current)
        /* 反馈留 2.6 秒：够看清，也不至于一直挂在按钮旁边 */
        exportTimer.current = window.setTimeout(() => setExported(null), 2600)
      } catch (e) {
        errRef.current(isAppError(e) ? e.message : String(e))
      }
    })()
  }

  const revealB = () => {
    if (b.assetId === '') return
    void (async () => {
      try {
        await wb.revealAsset(b.assetId)
      } catch (e) {
        errRef.current(isAppError(e) ? e.message : String(e))
      }
    })()
  }

  return (
    <ModalC14
      open={open}
      size="xl"
      title="调参台"
      subtitle="不碰任何资产：两张图、一套参数，并排看差别"
      onClose={onClose}
      footLead={
        exported !== null ? <span className={s.exportNote}>{exported}</span> : undefined
      }
      footer={
        <>
          <button type="button" className={s.btn} onClick={onClose}>
            关闭
          </button>
          <button
            type="button"
            className={s.btn}
            onClick={() => request(bRef.current, params)}
            disabled={busy}
            title="参数改动会自动重渲；这一颗只是手动再跑一次"
          >
            {busy ? '正在渲染…' : '重新渲染'}
          </button>
          <button type="button" className={s.btnPrimary} onClick={() => onUse(params)}>
            用这套参数
          </button>
        </>
      }
    >
      <div className={s.wrap}>
        <div className={s.previewCol}>
          <div className={s.guideRow}>
            <button
              type="button"
              className={s.btn}
              onClick={applyMeasure}
              disabled={a.assetId === '' && a.data === ''}
              title="量左图：留白、圆角、平滑、阴影，一起套进参数"
            >
              量一下
            </button>
            <button
              type="button"
              className={s.btn}
              onClick={exportReport}
              disabled={measureA === null && layout === null}
              title="把两侧的图片路径、尺寸与四边留白、当前参数一起复制成 JSON"
            >
              导出 JSON
            </button>
            <button
              type="button"
              className={s.btn}
              onClick={undo}
              disabled={history.current.at <= 0}
              title="撤回上一步（⌘Z）"
            >
              撤销
            </button>
            <button
              type="button"
              className={s.btn}
              onClick={redo}
              disabled={history.current.at >= history.current.stack.length - 1}
              title="再走一步（⇧⌘Z）"
            >
              重做
            </button>
            <button
              type="button"
              className={s.btn}
              onClick={() => setPlate(plate === 'grid' ? 'light' : plate === 'light' ? 'dark' : 'grid')}
              title="切衬底：棋盘格 / 白底 / 深底"
            >
              {plate === 'grid' ? '棋盘格' : plate === 'light' ? '白底' : '深底'}
            </button>
            <label className={s.guideToggle}>
              <input type="checkbox" checked={grid} onChange={(e) => setGrid(e.target.checked)} />
              网格
            </label>
            <label className={s.guideToggle} title="打开后点开左图，四条边与圆角都能拖">
              <input
                type="checkbox"
                checked={dragMode}
                onChange={(e) => setDragMode(e.target.checked)}
              />
              拖动
            </label>
            <label className={s.guideToggle}>
              <input
                type="checkbox"
                checked={guides}
                onChange={(e) => setGuides(e.target.checked)}
              />
              参考线
            </label>
          </div>
          <div className={s.previews}>
            {slotUi(
              a,
              null,
              '左图（原图，不渲染）',
              slotRaw(a),
              measureA !== null ? measuredLayout(measureA) : null,
            )}
            {slotUi(b, outB, '右图（加投影后）', null, layout)}
          </div>

          {/* 那个"下面空着的地方"：尺寸、比例、路径都能展开看（2026-12-03） */}
          <details className={s.info}>
            <summary className={s.infoSummary}>
              <span className={s.infoTitle}>尺寸与路径</span>
              <span className={s.infoBrief}>
                {srcW > 0 ? sizeText(srcW, srcH) : '—'}
                {layout !== null && ` · 内容 ${Math.round(layout.scale * 100)}%`}
              </span>
            </summary>
            <div className={s.infoBody}>
              <dl className={s.infoTable}>
                <dt>左图</dt>
                <dd>{sizeText(a.w, a.h)}</dd>
                <dt>导入原图</dt>
                <dd>{sizeText(srcW, srcH)}</dd>
                {layout !== null && (
                  <>
                    <dt>成品</dt>
                    <dd>{sizeText(layout.width, layout.height)}</dd>
                    <dt>内容区</dt>
                    <dd>{sizeText(layout.contentWidth, layout.contentHeight)}</dd>
                    <dt>留白</dt>
                    <dd>
                      左 {layout.left} · 上 {layout.top} · 右 {layout.right} · 下 {layout.bottom}
                    </dd>
                  </>
                )}
              </dl>
              {layout !== null && layout.bottom < params.offsetAmbientY + params.blurAmbient && (
                <p className={s.warn}>下留白不够，底部阴影会被裁</p>
              )}
              <p className={s.infoPath} title={pathB}>
                {pathB === ''
                  ? '还没选图'
                  : b.assetId === ''
                    ? `${pathB}（本地文件，只有文件名）`
                    : pathB}
              </p>
              <div className={s.infoBtns}>
                <button
                  type="button"
                  className={s.btn}
                  onClick={revealB}
                  disabled={b.assetId === ''}
                  title={b.assetId === '' ? '本地文件不在资产库里，没法定位' : undefined}
                >
                  在访达中显示
                </button>
                <button
                  type="button"
                  className={s.btn}
                  onClick={copyPath}
                  disabled={b.fileName === '' && b.assetId === ''}
                >
                  复制路径
                </button>
                <button
                  type="button"
                  className={s.btn}
                  onClick={() => void wb.copyText(`${srcW}×${srcH}`)}
                  disabled={srcW <= 0}
                >
                  复制尺寸
                </button>
              </div>
            </div>
          </details>

          {/*
            **批量量留白**：一次选一堆图，量完摊成一张表。
            作者：「我把我需要的图片都拖进去，然后你给我生成一个所有的」——
            一张一张量太慢，量完还得自己抄。
          */}
          <details className={s.info} open={batch.length > 0}>
            <summary className={s.infoSummary}>
              <span className={s.infoTitle}>批量量留白</span>
              <span className={s.infoBrief}>
                {batching ? '正在量…' : batch.length > 0 ? `${batch.length} 张` : '没选图'}
              </span>
            </summary>
            <div className={s.infoBody}>
              <div className={s.batchBar}>
                <label className={s.fileBtn}>
                  选多张图…
                  <input
                    type="file"
                    accept="image/*"
                    multiple
                    className={s.fileInput}
                    onChange={(e) => {
                      addBatch(e.target.files)
                      e.target.value = ''
                    }}
                  />
                </label>
                <button
                  type="button"
                  className={s.btn}
                  onClick={exportBatch}
                  disabled={batch.length === 0}
                  title="把列表里量出来的都合成一份 JSON 复制走"
                >
                  导出全部
                </button>
                <button
                  type="button"
                  className={s.btn}
                  onClick={() => setBatch([])}
                  disabled={batch.length === 0}
                >
                  清空
                </button>
                {batchNote !== null && <span className={s.batchNote}>{batchNote}</span>}
              </div>

              {/* 同一种留白归成一组：一眼看出"哪几张其实是同一套" */}
              {clusters.length > 0 && (
                <div className={s.batchGroups}>
                  {clusters.map((g) => (
                    <span key={g.key} className={s.batchGroup}>
                      {g.key}
                      <em>×{g.count}</em>
                    </span>
                  ))}
                </div>
              )}

              <ul className={s.batchList}>
                {batch.map((r) => (
                  <li key={r.id} className={s.batchRow}>
                    {/* 文件名都叫"已粘贴 …"，只能靠图认：点一下开大图，参考线跟着出来 */}
                    <button
                      type="button"
                      className={s.batchPeek}
                      onClick={() => {
                        if (r.m === null || r.url === '') return
                        setPeek({ src: r.url, geo: measuredLayout(r.m) })
                      }}
                      disabled={r.m === null || r.url === ''}
                      title="点开看这张的原图与参考线"
                    >
                      {r.url !== '' ? <img src={r.url} alt="" loading="lazy" /> : null}
                    </button>
                    <span className={s.batchName} title={r.name}>
                      {r.name}
                    </span>
                    {r.m === null ? (
                      <span className={s.batchNum} data-bad="yes">
                        量不出来
                      </span>
                    ) : (
                      <span className={s.batchNum}>
                        {r.m.width}×{r.m.height} · 左{r.m.left} 上{r.m.top} 右{r.m.right} 下
                        {r.m.bottom} · R {Math.round(r.m.radiusPx * 10) / 10}
                      </span>
                    )}
                    <button
                      type="button"
                      className={s.batchDel}
                      onClick={() => setBatch((prev) => prev.filter((p) => p.id !== r.id))}
                      title="从列表里移除这一张"
                    >
                      移除
                    </button>
                  </li>
                ))}
              </ul>
              {batch.length === 0 && (
                <p className={s.infoPath}>选一批带留白的图，量出来的同一种边距会归成一组</p>
              )}
            </div>
          </details>
        </div>

        <aside className={s.side}>
          <FramePresetPanel
            params={params}
            targetW={targetW}
            targetH={targetH}
            onApplyShape={applyShape}
            onApplyShadow={applyShadow}
            onApplyCombo={applyCombo}
            onError={(t) => errRef.current(t)}
          />
          <FrameParamsPanel
            value={params}
            onChange={(p) => {
              setParams(p)
              markHistory(p)
            }}
          />
        </aside>
      </div>

      <ImageZoom
        open={zoomSrc !== null || peek !== null}
        src={peek !== null ? peek.src : (zoomSrc ?? '')}
        alt="调参台预览"
        plate={plate}
        onPlate={() => setPlate(plate === 'grid' ? 'light' : plate === 'light' ? 'dark' : 'grid')}
        plateText={plate === 'grid' ? '棋盘格' : plate === 'light' ? '白底' : '深底'}
        overlay={
          zoomGeo !== null && (guides || dragMode) ? (
            <>
              {/* 只有左槽是标尺：右槽是结果视图，没有拖动与输入 */}
              {guideLines(zoomGeo, dragMode && zoomSide === 'a')}
              {guides && grid && gridOverlay(zoomGeo)}
            </>
          ) : undefined
        }
        screenOverlay={
          zoomGeo !== null && guides
            ? (map) => floatReadouts(zoomGeo, dragMode && zoomSide === 'a', map)
            : undefined
        }
        onClose={() => {
          setZoomSrc(null)
          setPeek(null)
        }}
      />
    </ModalC14>
  )
}
