/*
 * 高度过渡：模态框里内容增减 / 两页切换时，让框身平滑变高变矮，不瞬跳。
 *
 * 外层 `.clip` 是一个可收成 0 高度的容器：
 *   · `open` 翻转 → 高度在 0 ↔ 内容实际高度之间过渡；
 *   · `open` 不变、但内容自己变高变矮（loading → 列表、切页）→ 在提交那一帧
 *     先用上一次的高度把容器钉住（layout effect 同步，抢在绘制之前），下一帧再
 *     过渡到新高度 —— 只从旧高走到新高，不会先跳成新高度再弹回旧高度。
 *   · ResizeObserver 兜住不经过 React 重渲染的高度变化（图片 / 字体 / 动画）。
 * 每次过渡结束回到 `auto`，之后内容再变不会被旧像素锁住。
 * 内层 `.inner` 负责淡入；收起时整段 `inert`，Tab 与点击都进不去。
 *
 * 为什么测量高度：CSS 不能对 `height: auto` 做过渡。量出来的像素值只用来当"起终点"。
 */
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type Ref,
  type TransitionEvent,
} from 'react'
import s from './AutoHeight.module.css'

interface Props {
  open: boolean
  children: ReactNode
  className?: string
  /** 给外层做 FLIP 的调用方量位置用（指向内容层，不是可收起的 clip） */
  innerRef?: Ref<HTMLDivElement>
}

export default function AutoHeight({ open, children, className, innerRef }: Props) {
  const clipRef = useRef<HTMLDivElement>(null)
  const innerRefOwn = useRef<HTMLDivElement>(null)
  const [height, setHeight] = useState<number | 'auto'>(() => (open ? 'auto' : 0))
  const firstRender = useRef(true)
  const prevOpen = useRef(open)
  const animating = useRef(false)
  /** 上一次已经落定的内容高度：内容变高变矮时拿它当过渡起点 */
  const lastHeight = useRef(0)

  /*
   * 每次提交都看一眼内容高度：变了就**在绘制之前**把容器钉回旧高度，再在下一帧
   * 过渡到新高度。放在 layout effect 是为了同步刷新（抢在浏览器绘制之前）；
   * 交给 ResizeObserver 事后补会让第一帧先落到新高度（先变矮再变高）。
   */
  useLayoutEffect(() => {
    const inner = innerRefOwn.current
    if (inner === null) return
    ;(inner as HTMLElement & { inert?: boolean }).inert = !open

    const next = inner.offsetHeight
    if (firstRender.current) {
      firstRender.current = false
      prevOpen.current = open
      lastHeight.current = next
      setHeight(open ? 'auto' : 0)
      return
    }
    if (open !== prevOpen.current) {
      const prev = lastHeight.current
      prevOpen.current = open
      animating.current = true
      lastHeight.current = next
      if (open) {
        setHeight(next)
      } else {
        /*
         * 收起时 children 已经换成收起态，此刻量 DOM 只能拿到收起后的小高度；
         * 起点必须用上一次记下的展开高度，否则 `小高度 → 0` 看不出过渡。
         */
        setHeight(prev)
        requestAnimationFrame(() => {
          requestAnimationFrame(() => setHeight(0))
        })
      }
      return
    }
    if (!open) return
    if (next !== lastHeight.current) {
      const prev = lastHeight.current
      lastHeight.current = next
      animating.current = true
      setHeight(prev)
      /* 两帧：先让旧高度真的落成一帧，再给新高度，CSS 过渡才有起点 */
      requestAnimationFrame(() => {
        requestAnimationFrame(() => setHeight(next))
      })
    }
  }, [open, children])

  /* 不经过 React 重渲染的高度变化（图片 / 字体 / 动画）：同样从旧高过渡到新高 */
  useEffect(() => {
    const inner = innerRefOwn.current
    if (inner === null || typeof ResizeObserver === 'undefined') return
    const observer = new ResizeObserver(() => {
      const next = inner.offsetHeight
      const prev = lastHeight.current
      if (next === prev || !open || animating.current) return
      lastHeight.current = next
      animating.current = true
      setHeight(prev)
      requestAnimationFrame(() => {
        requestAnimationFrame(() => setHeight(next))
      })
    })
    observer.observe(inner)
    return () => observer.disconnect()
  }, [open])

  const onTransitionEnd = (e: TransitionEvent<HTMLDivElement>) => {
    if (e.target !== e.currentTarget || e.propertyName !== 'height') return
    animating.current = false
    if (open) setHeight('auto')
  }

  return (
    <div
      ref={clipRef}
      className={className === undefined ? s.clip : `${s.clip} ${className}`}
      data-open={open ? 'true' : 'false'}
      style={{ height }}
      onTransitionEnd={onTransitionEnd}
    >
      <div
        ref={(el) => {
          ;(innerRefOwn as { current: HTMLDivElement | null }).current = el
          if (typeof innerRef === 'function') innerRef(el)
          else if (innerRef !== undefined) {
            ;(innerRef as { current: HTMLDivElement | null }).current = el
          }
        }}
        className={s.inner}
      >
        {children}
      </div>
    </div>
  )
}
