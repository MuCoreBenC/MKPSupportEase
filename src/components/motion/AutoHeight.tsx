/*
 * 高度过渡：模态框里内容增减 / 两页切换时，让框身平滑变高变矮，不瞬跳。
 *
 * 外层 `.clip` 是一个可收成 0 高度的容器：
 *   · `open` 翻转 → 高度在 0 ↔ 内容实际高度之间过渡；
 *   · `open` 不变、但内容自己变高变矮（loading → 列表、切页）→ ResizeObserver 量到
 *     新旧差，也从旧高度过渡到新高度。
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
  const ownRef = useRef<HTMLDivElement>(null)
  const [height, setHeight] = useState<number | 'auto'>(() => (open ? 'auto' : 0))
  const firstRender = useRef(true)
  const prevOpen = useRef(open)
  const animating = useRef(false)

  useLayoutEffect(() => {
    const inner = ownRef.current
    if (inner === null) return
    /* 收起态的内容不可聚焦 / 点不中（inert 在元素属性上，跟着 open 写） */
    ;(inner as HTMLElement & { inert?: boolean }).inert = !open

    if (firstRender.current) {
      firstRender.current = false
      prevOpen.current = open
      setHeight(open ? 'auto' : 0)
      return
    }
    if (open === prevOpen.current) return
    prevOpen.current = open
    animating.current = true

    if (open) {
      /* 打开：0 → 内容实际高度；过渡结束回 auto */
      setHeight(inner.offsetHeight)
    } else {
      /* 收起：先把当前高度钉成像素值，否则 `auto → 0` 没有过渡起点 */
      const cur = inner.offsetHeight
      setHeight(cur)
      requestAnimationFrame(() => {
        requestAnimationFrame(() => setHeight(0))
      })
    }
  }, [open])

  /* open 不变、内容自己变高变矮：也从旧高度过渡到新高度 */
  useEffect(() => {
    const inner = ownRef.current
    if (inner === null || typeof ResizeObserver === 'undefined') return
    let last = inner.offsetHeight
    const observer = new ResizeObserver(() => {
      const next = inner.offsetHeight
      const prev = last
      last = next
      if (next === prev || !open || animating.current) return
      animating.current = true
      /* 先钉旧值，再在下一帧给新值 —— 两帧同栈会被 React 合成一次渲染 */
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
      className={className === undefined ? s.clip : `${s.clip} ${className}`}
      data-open={open ? 'true' : 'false'}
      style={{ height }}
      onTransitionEnd={onTransitionEnd}
    >
      <div
        ref={(el) => {
          ;(ownRef as { current: HTMLDivElement | null }).current = el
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
