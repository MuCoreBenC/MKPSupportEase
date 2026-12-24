/*
 * 刷新在走时转起来的那一圈（预设页胶囊 / 打开模型框圆钮共用）。
 *
 * ★ 动效走 **WAAPI**（`element.animate()`），不走 CSS animation —— WKWebView 上
 *   CSS 动画不播，全站都这么绕（同 `PresetTable` 的 `BusySpin`、`postprocess/HANDOVER.md` §4）。
 * ★ 先 `cancel()` 上一轮：同一个元素上叠两轮，停下时可能停在半路。
 * ★ `prefers-reduced-motion` 时干脆不转 —— 不转的双箭头照样读得出"这是刷新"。
 * ★ **只转里面那一层**（图标自己），按钮的圆在这一圈之外，不跟着甩。
 */
import { useEffect, useRef } from 'react'
import Glyph from '../../components/Icon'

export default function RefreshSpin({ busy, className }: { busy: boolean; className?: string }) {
  const ref = useRef<HTMLSpanElement | null>(null)
  useEffect(() => {
    const el = ref.current
    if (el === null || !busy) return
    if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) return
    el.getAnimations().forEach((a) => a.cancel())
    const anim = el.animate([{ transform: 'rotate(0deg)' }, { transform: 'rotate(360deg)' }], {
      duration: 900,
      iterations: Infinity,
      easing: 'linear',
    })
    return () => anim.cancel()
  }, [busy])
  return (
    <span ref={ref} className={className} aria-hidden>
      <Glyph name="refresh" size={14} />
    </span>
  )
}
