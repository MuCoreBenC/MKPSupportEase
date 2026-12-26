/*
 * 点一下把图放大看（2026-10-16，作者：「资产库的话，大部分图片的话，我希望都可以
 * 点击把它放大之类的」）。
 *
 * # 为什么单独一个小件
 *
 * 资产库那一格 200×120 的缩略图看不出细节（引导图 / 机型图 / 图标都是**当图用的**，
 * 改身份 / 删除之前必须看得清）。放大**不该新开一个窗** —— 就在当前页浮一层，
 * 与图片引导那个"点开浮起来看大的"同一个意思（客户端 `GuideImage` 的 `ZoomView`）。
 *
 * # 缩放怎么做的（2026-10-16 第二版：作者说第一版"触摸板不好用、滚轮迟钝还会闪"）
 *
 * 第一版的三个病，逐条对着治：
 *
 * 1. **闪** —— CSS 里挂了 `transition: transform`，而滚轮每来一条就改一次 transform
 *    ⇒ 每条都从头播一遍 120ms 动画，看着就是抖 / 闪。**滚轮期间不准有 transition**：
 *    改由 rAF 每帧写一次内联 transform（CSS 的 transition 撤掉）。
 * 2. **迟钝** —— 步长太小（`0.02 * 6 = 0.12/条`）且每条都 `setState` 重渲染一次 React。
 *    ⇒ 步长按"跟手"调大，且**事件只记账、rAF 才真正 setState**（一帧最多一次重渲染）。
 * 3. **触摸板捏合不好用** —— 捏合在浏览器里到的是 `wheel + ctrlKey`，`deltaY` 往往很小、
 *    甚至只有零点几。⇒ `ctrlKey` 那一档用**指数步长**（`k *= exp(-deltaY * 0.01)`），
 *    小 delta 也能连续放大，手感接近原生捏合。
 *
 * ★ 以**指针为不动点**：缩放时把图平移，让指针底下那一点不动（看图找细节的手感）。
 * ★ 每次打开都复位成默认大小（与客户端"下次点开又是默认大小"同一条）。
 */
import { useCallback, useEffect, useRef, useState } from 'react'
import type { CSSProperties, PointerEvent as ReactPointerEvent, ReactNode } from 'react'

import { modalStack } from './modal/shortcutGate'
import s from './ImageZoom.module.css'

/**
 * 画布内的百分比 → 视口坐标。
 *
 * 拿到的是**变换之后**的那块屏幕矩形，所以调用方不用复刻 `k` 与偏移：
 * 直接传 `left / geo.width` 这样的比值就行，缩放、平移自动跟着走。
 */
export type ScreenMapper = (fx: number, fy: number) => {
  left: number
  top: number
  /** 当前缩放倍数：悬浮读数的字号按它**缓慢变大**，不然放到 600% 就显得很小 */
  k: number
}

interface Props {
  /** 打不打开 */
  open: boolean
  /** 图地址（`/assets/<path>`，调用方已 `encodeURI`） */
  src: string
  /** 无障碍那句（一般给资产显示名） */
  alt: string
  /** 关闭 */
  onClose: () => void
  /**
   * 图底下衬一块什么（2026-12-02）。缺省 `none` = 现在的样子（只有遮罩）。
   *
   * 给"加投影"的放大用：阴影是烧进像素的，白底 / 深底 / 无底三种观感不一样，
   * 得在放大的时候也能换着看。
   */
  plate?: 'none' | 'light' | 'dark' | 'grid'
  /**
   * 就地切衬底（可选）。给了就在角落多一颗按钮 ——
   * 放大看阴影有没有被画布裁掉，得能一键换成棋盘格。
   */
  onPlate?: () => void
  /** 那颗按钮上写什么（当前衬底） */
  plateText?: string

  /**
   * **跟着图一起缩放**的一层：调参台的框线与手柄要在这里 ——
   * 线画在图里，放大之后照样贴在内容框上。
   */
  overlay?: ReactNode
  /**
   * **不跟着缩放**的一层（2026-12-04）：读数放这儿。
   *
   * 挂在缩放层里的字会先按 1/k 排版再被放大，"又小又糊"；搬到这里之后
   * 字号就是屏幕上的字号，放到 672% 也是 12px、边缘清晰、点开能直接输数字。
   */
  screenOverlay?: (map: ScreenMapper) => ReactNode
}

const MIN = 0.5
const MAX = 8

export default function ImageZoom({
  open,
  src,
  alt,
  onClose,
  plate = 'none',
  overlay,
  screenOverlay,
  onPlate,
  plateText,
}: Props) {
  const [k, setK] = useState(1)
  /* 平移（以指针为不动点缩放时产生）；只写内联 transform，不进 React 状态之外的地方 */
  const [off, setOff] = useState({ x: 0, y: 0 })
  /* 按住拖动（2026-12-03 作者：「这个图片我点击了，它放大拖动不了」） */
  const [dragging, setDragging] = useState(false)
  const drag = useRef<{ px: number; py: number; ox: number; oy: number } | null>(null)
  const boxRef = useRef<HTMLDivElement>(null)
  /** 变换挂在**包着图的那一层**上（不是 img 自己）：参考线要跟图一起缩 */
  const frameRef = useRef<HTMLSpanElement>(null)
  /** 未落地的目标值（事件只改它；rAF 每帧把它 apply 一次） */
  const pending = useRef<{ k: number; x: number; y: number } | null>(null)
  const raf = useRef(0)
  /** 图那块在视口里的矩形（已含缩放/平移）—— 悬浮读数靠它定位 */
  /**
   * **画布之外**的背景：跟图的衬底是两件事，但**默认跟它同档** ——
   * 小窗口只有一层底色，放大后要是另一种白，人立刻看出"和刚才不一样"。
   * 想单独调，右上角那颗「背景」随你切。
   */
  const [page, setPage] = useState<'white' | 'light' | 'dark' | 'grid'>(() =>
    plate === 'light' ? 'white' : plate === 'grid' ? 'grid' : 'dark',
  )
  /**
   * 画布边界那圈 1px 线。**默认不画**（作者：「很多图片点开放大还是有边框，默认帮我关掉」）——
   * 机型图那种本来就带白底的照片，圈一道线看着像被裁过。要看就点右上角「边框」。
   */
  const [ring, setRing] = useState(false)
  useEffect(() => {
    setPage(plate === 'light' ? 'white' : plate === 'grid' ? 'grid' : 'dark')
  }, [plate])
  const [screen, setScreen] = useState<{
    left: number
    top: number
    width: number
    height: number
  } | null>(null)

  /** 量一次屏幕矩形；没变就不 setState（每帧都调，避免无谓重渲） */
  const measureBox = useCallback(() => {
    const frame = frameRef.current
    if (frame === null) return
    const r = frame.getBoundingClientRect()
    if (r.width <= 0 || r.height <= 0) return
    setScreen((cur) =>
      cur !== null &&
      Math.abs(cur.left - r.left) < 0.5 &&
      Math.abs(cur.top - r.top) < 0.5 &&
      Math.abs(cur.width - r.width) < 0.5 &&
      Math.abs(cur.height - r.height) < 0.5
        ? cur
        : { left: r.left, top: r.top, width: r.width, height: r.height },
    )
  }, [])

  const apply = useCallback(() => {
    raf.current = 0
    const p = pending.current
    if (p === null) return
    const frame = frameRef.current
    if (frame !== null) {
      /* 直接写内联 transform —— 逐帧、走合成器，中间不经过 React */
      frame.style.transform = `translate(${p.x}px, ${p.y}px) scale(${p.k})`
    }
    /* 读数是按"这块的屏幕矩形"摆的，所以每帧量一次 */
    measureBox()
    /* React 那一份只在"这一帧"同步一次（给百分比读数与复位用） */
    setK(p.k)
    setOff({ x: p.x, y: p.y })
  }, [measureBox])

  const schedule = useCallback(() => {
    if (raf.current === 0) raf.current = requestAnimationFrame(apply)
  }, [apply])

  useEffect(() => () => cancelAnimationFrame(raf.current), [])

  /* 每次打开复位（含内联 transform —— 上一轮的直接写要抹掉） */
  useEffect(() => {
    if (!open) return
    pending.current = { k: 1, x: 0, y: 0 }
    setK(1)
    setOff({ x: 0, y: 0 })
    const frame = frameRef.current
    if (frame !== null) frame.style.transform = 'translate(0px, 0px) scale(1)'
    measureBox()
  }, [open, measureBox])

  /* 窗口变了、图刚加载出来，都要重新量一次 */
  useEffect(() => {
    if (!open) return
    const onResize = () => measureBox()
    window.addEventListener('resize', onResize)
    return () => window.removeEventListener('resize', onResize)
  }, [open, measureBox])

  /* 滚轮 / 触控板捏合 —— 挂在**整层**上（不是只挂图那一块：指针在遮罩上滚动也该缩放） */
  useEffect(() => {
    if (!open) return
    const box = boxRef.current
    if (box === null) return
    const onWheel = (e: WheelEvent) => {
      /* 指针在输入框里时不缩放（滚轮该用来调数字，不是把大图推走） */
      const t = e.target
      if (t instanceof HTMLElement && t.closest('input, textarea') !== null) return
      e.preventDefault()
      const cur = pending.current ?? { k, x: off.x, y: off.y }
      /*
       * 指数步长：`ctrlKey`（触控板捏合）一档更"跟手"，普通滚轮一档更细。
       * 用 exp 而不是 (1 + 常数) —— 小 delta 也连续、大 delta 不突变。
       * ★ 步长比第一版大得多：作者说"滚轮迟钝"，第一版 100 一次几乎不动。
       */
      const gain = e.ctrlKey ? 0.012 : 0.0028
      const next = Math.min(MAX, Math.max(MIN, cur.k * Math.exp(-e.deltaY * gain)))
      /*
       * 以**指针为不动点**：指针在图上的相对位置在缩放前后不变。
       * 设缩放前偏移 o、指针相对容器中心 p、缩放比 r = next/cur.k：
       *   不动点要求 o' = p - r * (p - o)
       */
      const rect = box.getBoundingClientRect()
      const px = e.clientX - (rect.left + rect.width / 2)
      const py = e.clientY - (rect.top + rect.height / 2)
      const r = next / cur.k
      pending.current = {
        k: next,
        x: px - r * (px - cur.x),
        y: py - r * (py - cur.y),
      }
      schedule()
    }
    box.addEventListener('wheel', onWheel, { passive: false })
    return () => box.removeEventListener('wheel', onWheel)
  }, [open, k, off.x, off.y, schedule])

  /*
   * Esc **只关最上面那层**。
   *
   * 放大层是叠在模态框上面的（压缩台、加投影里点图），两处都听 `keydown` ⇒
   * 一次 Esc 会把放大层和底下的模态框一起关掉（作者：「按 ESC 直接把我整个模态框关了」）。
   * 所以它跟模态框登记在**同一本层账**上（`modalStack`）：谁后开谁是顶，
   * 底下的那层看见自己不是顶就不动手。
   */
  const layer = useRef(0)
  useEffect(() => {
    if (!open) return
    const token = modalStack.push()
    layer.current = token
    return () => {
      modalStack.pop(token)
      layer.current = 0
    }
  }, [open])

  useEffect(() => {
    if (!open) return
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return
      if (!modalStack.isTop(layer.current)) return
      onClose()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [open, onClose])

  /*
   * 按住拖动：指针按下那一刻记下"当前偏移 + 指针位置"，之后每次 move 算**绝对位移**。
   * 不用增量累加 —— rAF 丢帧时增量会漂。走的是和滚轮同一条 rAF 通道，
   * 所以拖的时候不会每帧都过一遍 React。
   */
  const onPointerDown = (e: ReactPointerEvent<HTMLImageElement>) => {
    /*
     * 左键、中键、**右键**都能拖：右键拖的时候系统菜单会被 `onContextMenu` 挡掉，
     * 中键顺手也能推（`preventDefault` 顺手挡掉自动滚动）。
     */
    if (e.button !== 0 && e.button !== 1 && e.button !== 2) return
    e.preventDefault()
    e.stopPropagation()
    e.currentTarget.setPointerCapture(e.pointerId)
    const cur = pending.current ?? { k, x: off.x, y: off.y }
    drag.current = { px: e.clientX, py: e.clientY, ox: cur.x, oy: cur.y }
    setDragging(true)
  }

  const onPointerMove = (e: ReactPointerEvent<HTMLImageElement>) => {
    const d = drag.current
    if (d === null) return
    const cur = pending.current ?? { k, x: off.x, y: off.y }
    pending.current = {
      k: cur.k,
      x: d.ox + (e.clientX - d.px),
      y: d.oy + (e.clientY - d.py),
    }
    schedule()
  }

  const endDrag = (e: ReactPointerEvent<HTMLImageElement>) => {
    if (drag.current === null) return
    drag.current = null
    setDragging(false)
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId)
    }
  }

  if (!open) return null

  return (
    <div
      className={s.scrim}
      /*
       * **两层底色**（作者：「不只是图片的成品的背景，还需要一个额外的你的」）：
       * 这一层是画布**之外**的页面底色，跟图自己的衬底（白/深/格）区分开 ——
       * 于是画布边界永远看得见，阴影有没有贴到边上一眼就分得出来。
       */
      data-page={page}
      role="dialog"
      aria-label={alt}
      ref={boxRef}
      /*
       * 只有点**遮罩本身**才关：判 `target === currentTarget`。
       * 早先直接写 `onClick={onClose}`，结果是点图、点手柄、拖完松手那一下的
       * click 冒泡上来就把整层关掉了 —— 手柄根本拖不动（作者：「点击图片就退出放大预览」）。
       */
      /* 点遮罩**不关**：看图时手一滑就没了，跟工作台的模态框一个口径 —— 只认右上角那颗「关闭」与 Esc */
      onClick={(e) => e.stopPropagation()}
      /*
       * 右键菜单一律不出（2026-12-04，作者：「这个地方去掉系统右键」）：
       * 在放大层里右键是**拖动**，弹一串"在新窗口打开图片 / 存储图片"只会碍事。
       */
      onContextMenu={(e) => e.preventDefault()}
    >
      <div className={s.wrap} onDoubleClick={() => {
        pending.current = { k: 1, x: 0, y: 0 }
        schedule()
      }}>
        <span
          className={s.frame}
          ref={frameRef}
          /* 参考线的手柄要按这一层的实际屏幕尺寸把指针换算回源图像素 */
          data-zoom-frame="yes"
          /*
           * `--guide-fix` 是给参考线用的**反向缩放**（字号/线宽/命中区都乘它）：
           * 图放到 800% 时它们不该跟着变成 80px。
           * 参考线自己的位置仍在缩放后的坐标系里，所以线还是贴着内容框。
           */
          style={
            {
              transform: `translate(${off.x}px, ${off.y}px) scale(${k})`,
              '--guide-fix': `${Math.round((1 / Math.pow(k, 0.65)) * 1000) / 1000}`,
            } as CSSProperties
          }
        >
          <img
            data-ring={ring ? 'yes' : 'no'}
            className={`${s.img} ${
              plate === 'none'
                ? ''
                : plate === 'grid'
                  ? s.plateGrid
                  : plate === 'light'
                    ? s.plateLight
                    : s.plateDark
            }`}
            src={src}
            alt={alt}
            draggable={false}
            data-drag={dragging ? 'yes' : 'no'}
            onPointerDown={onPointerDown}
            onPointerMove={onPointerMove}
            onPointerUp={endDrag}
            onPointerCancel={endDrag}
            onClick={(e) => e.stopPropagation()}
            onLoad={measureBox}
          />
          {overlay}
        </span>
      </div>
      {screenOverlay !== undefined && screen !== null && (
        <div className={s.screenLayer}>
          {screenOverlay((fx, fy) => ({
            left: screen.left + fx * screen.width,
            top: screen.top + fy * screen.height,
            k,
          }))}
        </div>
      )}

      <div className={s.topBar}>
        <button
          type="button"
          className={s.topBtn}
          data-on={ring ? 'yes' : 'no'}
          onClick={() => setRing((v) => !v)}
          title="显示或隐藏画布边界那圈线"
        >
          边框
        </button>
        <button
          type="button"
          className={s.topBtn}
          onClick={() =>
            setPage(
              page === 'white'
                ? 'light'
                : page === 'light'
                  ? 'dark'
                  : page === 'dark'
                    ? 'grid'
                    : 'white',
            )
          }
          title="切画布之外的背景：白色 / 浅色 / 深色 / 棋盘格"
        >
          {page === 'white'
            ? '白色'
            : page === 'light'
              ? '浅色'
              : page === 'dark'
                ? '深色'
                : '棋盘格'}
        </button>
        {onPlate !== undefined && (
          <button
            type="button"
            className={s.topBtn}
            onClick={onPlate}
            title="切图片自身的衬底：白底 / 深底 / 棋盘格"
          >
            {plateText ?? '衬底'}
          </button>
        )}
        <button type="button" className={s.topBtn} onClick={onClose} title="关闭（Esc）">
          关闭
        </button>
      </div>
      <span className={s.hint}>
        滚轮 / 双指缩放 · 左右键都能拖 · 双击复位 · {Math.round(k * 100)}%
      </span>
    </div>
  )
}
