/*
 * **左上角那枚悬浮「教程」入口**（2026-11-30）。
 *
 * # 为什么是悬浮的
 *
 * 作者原话：「它是悬浮左上角的，它不要去占据那些东西的位置，不要根据那个窗口大小
 * 排版到处跳动……固定在左侧，然后有一定的边距，然后上边距是按那种比例的吧」。
 * ⇒ `position: absolute`、不参与任何布局；上边距按内容区高度给一个比例（clamp 兜住
 * 极小 / 极大窗），窗口缩放时它只是缓慢上下挪一点，**不挤、不折、不省略**。
 *
 * # 可以拖
 *
 * 作者 2026-11-30：「我希望这个教程的按钮可以拖动吧？在我重新打开或者什么时候，
 * 它才恢复到默认的位置」。
 *
 *   · 按住拖到哪儿，松手就记在哪儿（像素、相对页面容器；容器变小会被夹回可见范围）；
 *   · **只有"引导从头再来"才回默认位**：设置页关掉「操作引导」再打开、或点「重看引导」
 *     —— 这两条走同一个 `resetOnboard`，位置与进度一起清；
 *   · 拖动在 3px 以内算"点"（照常打开教程），超过才算拖 —— 不然一碰就再也不会弹框了。
 *
 * # 什么时候在
 *
 * 两条同时成立：设置页「操作引导」开着，且**停在校准那几页**（Z / XY / 测试模型）。
 * 作者 2026-11-30：「到第三页的校准时候才出现」—— 机型页 / 配置页没有"打开模型"
 * 这一步，教程也没必要露头；换页时它跟着当前页出现或收起，不跨页常亮。
 *
 * # 它是引导的最后一站
 *
 * `data-tour="open-postproc-guide"`：操作引导走到第三步时指的就是它，点开教程框
 * 这趟引导就算走完。
 */

import { useEffect, useRef, useState } from 'react'
import type { PointerEvent as ReactPointerEvent } from 'react'

import Icon from '../../components/Icon'
import { useT } from '../../i18n'
import TutorialModal from '../guide/TutorialModal'
import { POSTPROC_TUTORIAL, postprocTutorialFigures } from '../guide/postprocTutorial'
/* 教程那几页图住资产台账（按 id 从 catalog 算 URL）—— 与引导图同一条路 */
import { useCatalog } from './useCatalog'
import {
  useEntryPos,
  useOnboardPref,
  writeEntryPos,
  type EntryPos,
} from '../onboard/onboardPref'
import s from './GuideEntry.module.css'

/** 位移小于它算"点"，不算"拖" */
const DRAG_SLOP = 3
/** 拖到边上留几像素（别贴死窗框） */
const EDGE = 8

/** 夹进页面容器里（容器是 `.page`：`position: relative`，正好是它的定位父级） */
function clampPos(el: HTMLElement, left: number, top: number): EntryPos {
  const host = el.offsetParent instanceof HTMLElement ? el.offsetParent : null
  const hostW = host?.clientWidth ?? window.innerWidth
  const hostH = host?.clientHeight ?? window.innerHeight
  return {
    left: Math.min(Math.max(left, EDGE), Math.max(EDGE, hostW - el.offsetWidth - EDGE)),
    top: Math.min(Math.max(top, EDGE), Math.max(EDGE, hostH - el.offsetHeight - EDGE)),
  }
}

export default function GuideEntry({ visible }: { visible: boolean }) {
  const tr = useT()
  const [enabled] = useOnboardPref()
  const [open, setOpen] = useState(false)
  /* 与首页同一条缓存：切页回来不重新拉一遍目录 */
  const catalog = useCatalog()

  /* 拖过的位置（`null` = 跟着 CSS 的默认位）。外部复位时这个值会变回 null */
  const saved = useEntryPos()
  const [pos, setPos] = useState<EntryPos | null>(saved)
  const posRef = useRef<EntryPos | null>(saved)
  const btnRef = useRef<HTMLButtonElement>(null)
  const dragRef = useRef<{ startX: number; startY: number; offX: number; offY: number } | null>(null)
  const movedRef = useRef(false)
  const [dragging, setDragging] = useState(false)

  /* 「从头再来」把位置清了 ⇒ 跟着回默认位（组件是常驻挂载的，不跟就停在原地） */
  useEffect(() => {
    posRef.current = saved
    setPos(saved)
  }, [saved])

  /* 窗口变小：原来记的像素可能落到容器外，夹回来 */
  useEffect(() => {
    const onResize = () => {
      const el = btnRef.current
      const p = posRef.current
      if (el === null || p === null) return
      const next = clampPos(el, p.left, p.top)
      if (next.left === p.left && next.top === p.top) return
      posRef.current = next
      setPos(next)
    }
    window.addEventListener('resize', onResize)
    return () => window.removeEventListener('resize', onResize)
  }, [])

  const onPointerDown = (e: ReactPointerEvent<HTMLButtonElement>) => {
    if (e.button !== 0) return
    const el = btnRef.current
    if (el === null) return
    const r = el.getBoundingClientRect()
    dragRef.current = {
      startX: e.clientX,
      startY: e.clientY,
      offX: e.clientX - r.left,
      offY: e.clientY - r.top,
    }
    movedRef.current = false
    /* 抓住指针：拖到按钮外面也继续跟手 */
    el.setPointerCapture(e.pointerId)
  }

  const onPointerMove = (e: ReactPointerEvent<HTMLButtonElement>) => {
    const d = dragRef.current
    const el = btnRef.current
    if (d === null || el === null) return
    if (!movedRef.current) {
      if (Math.hypot(e.clientX - d.startX, e.clientY - d.startY) < DRAG_SLOP) return
      movedRef.current = true
      setDragging(true)
    }
    const host = el.offsetParent instanceof HTMLElement ? el.offsetParent : null
    const hr = host?.getBoundingClientRect()
    const next = clampPos(
      el,
      e.clientX - (hr?.left ?? 0) - d.offX,
      e.clientY - (hr?.top ?? 0) - d.offY,
    )
    posRef.current = next
    setPos(next)
  }

  /** 松手 / 被打断：拖过才落盘（拖动过程中一次都不写） */
  const endDrag = (e: ReactPointerEvent<HTMLButtonElement>) => {
    if (dragRef.current === null) return
    dragRef.current = null
    btnRef.current?.releasePointerCapture(e.pointerId)
    if (!movedRef.current) return
    setDragging(false)
    const p = posRef.current
    if (p !== null) writeEntryPos(p)
  }

  if (!enabled) return null

  return (
    <>
      {/*
       * ★ **不按条件卸载**，只切 `data-on`：换页时淡出、到校准页再淡入（作者
       *   2026-11-30：「我切换页的时候，消失再出现」）—— 直接挂载/卸载是"啪"地跳变。
       *   藏起来时 `visibility: hidden`，引导层的可达性判据据此把它当"不在"。
       */}
      <button
        ref={btnRef}
        type="button"
        className={s.entry}
        data-on={visible ? 'true' : 'false'}
        data-drag={dragging ? 'true' : undefined}
        data-tour="open-postproc-guide"
        data-tip={tr('home.guideEntry.tip')}
        style={pos === null ? undefined : { left: pos.left, top: pos.top }}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={endDrag}
        onPointerCancel={endDrag}
        onClick={() => {
          /* 刚拖完的那一下不算点（否则每次拖都会顺手弹出教程） */
          if (movedRef.current) {
            movedRef.current = false
            return
          }
          setOpen(true)
        }}
      >
        <Icon name="doc" size={14} />
        {tr('home.guideEntry')}
      </button>
      <TutorialModal
        open={open}
        tutorial={POSTPROC_TUTORIAL}
        figures={postprocTutorialFigures(catalog.assets, catalog.catalogFiles, catalog.assetLqip)}
        onClose={() => setOpen(false)}
      />
    </>
  )
}
