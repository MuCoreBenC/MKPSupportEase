/*
 * **教程框**（2026-11-30）：左边是截图页（可翻页、点开看大），右边是编号步骤。
 *
 * # 数据从哪来
 *
 * 文案与图片页来自 catalog 的 `tutorials`（源 `presets/tutorials.toml`，四语言分别维护）。
 * 调用方负责按 id 取教程、按当前语言摊成 `TutorialViewDef`，再把有序页面换成 `figures`。
 *
 * # 缺图
 *
 * `figures` 为空 ⇒ **整块图区不画**，文字列自己占满。
 * 图取不到（地址在、字节 404）同样整块不画 —— 不留灰块、不留裂图。
 */

import { useEffect, useRef, useState } from 'react'

import Modal from '../../components/modal/Modal'
import AutoHeight from '../../components/motion/AutoHeight'
import { MODAL_PRIORITY_NESTED } from '../../components/modal/modalSession'
import ZoomLayer from '../../components/zoom/ZoomLayer'
import { useT } from '../../i18n'
import { Btn } from '../ui/Controls'
import { GuideFigure, type GuideFigureSpec } from './GuideImage'
import { prefetchGuideImages } from './guideImageStore'
import type { TutorialViewDef } from './tutorials'
import g from './GuideImage.module.css'
import s from './TutorialModal.module.css'

/**
 * 翻页箭头**画出来**，不用字体的 `‹` / `›`。
 *
 * 字形的侧边距与基线让它在圆里永远差半格（左箭头偏左、两个都偏下）；
 * 与 `PageToggle` 那颗 i 同一条：圈里的记号一律 SVG。
 */
function Chevron({ dir }: { dir: 'left' | 'right' }) {
  return (
    <svg viewBox="0 0 12 12" width="12" height="12" fill="none" aria-hidden="true">
      <path
        d={dir === 'left' ? 'M7.6 2.6 4.4 6l3.2 3.4' : 'M4.4 2.6 7.6 6l-3.2 3.4'}
        stroke="currentColor"
        strokeWidth="1.4"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  )
}

export default function TutorialModal({
  open,
  tutorial,
  figures,
  host,
  nested = false,
  onClose,
}: {
  open: boolean
  tutorial: TutorialViewDef
  /** 一页一张；空数组 = 这一段还没有图（只显示文字） */
  figures: readonly GuideFigureSpec[]
  /** 遮罩宿主；嵌在别的模态框里时交给外层 DOM，避免缩成内层小框 */
  host?: HTMLElement | null
  /**
   * 从后处理框内部再打开时置 true：这一层属于后处理内部，才需要压过后处理；
   * 页面上直接打开的教程默认是普通模态框（低于后处理那一屏）。
   */
  nested?: boolean
  onClose: () => void
}) {
  const tr = useT()
  const [page, setPage] = useState(0)
  const [zoom, setZoom] = useState(false)
  const fromRef = useRef<DOMRect | null>(null)
  const figBtnRef = useRef<HTMLButtonElement>(null)

  /* 页数变了 / 重新打开都要从头开始（上一轮停在第 2 页、这轮只有 1 页） */
  const last = Math.max(0, figures.length - 1)
  const at = Math.min(page, last)
  useEffect(() => {
    if (!open) {
      setPage(0)
      setZoom(false)
    }
  }, [open])

  /*
   * 一打开就把**这一段的每一页**取回来：翻到下一页时图已经在内存里，
   * 不必每翻一页先看一次等待位。取过的只是查表（`prefetchGuideImages` 自己认），
   * 所以这个 effect 跟着渲染重跑一趟也没有代价。
   */
  useEffect(() => {
    if (open) prefetchGuideImages(figures.flatMap((f) => [f.light, f.dark]))
  }, [open, figures])

  const usable = figures[at] ?? null

  return (
    <Modal
      open={open}
      title={tutorial.title}
      size="lg"
      host={host}
      modalPriority={nested ? MODAL_PRIORITY_NESTED : 0}
      nested={nested}
      onClose={onClose}
      overlay={
        zoom && usable !== null ? (
          <ZoomLayer
            from={fromRef.current ?? new DOMRect(0, 0, 0, 0)}
            returnTo={() => figBtnRef.current?.getBoundingClientRect() ?? null}
            onGone={() => setZoom(false)}
            label={tr('guide.zoomClose')}
            itemCount={figures.length}
            index={at}
            onStep={(delta) => setPage(at + delta)}
            navPrevLabel={tr('zoom.prevImage')}
            navNextLabel={tr('zoom.nextImage')}
          >
            <GuideFigure figure={usable} big />
          </ZoomLayer>
        ) : undefined
      }
      footer={
        <>
          {/*
           * 翻页**靠左**（作者 2026-12-05）：页脚是右对齐的一行，`.footBar` 吃掉左边余量，
           * 分页摆它的开头；「知道了」仍在最右。
           */}
          {figures.length > 1 ? (
            <span className={s.footBar}>
              <span className={s.pager}>
                <button
                  type="button"
                  className={s.arrow}
                  data-dir="left"
                  aria-label={tr('postproc.guide.prev')}
                  disabled={at === 0}
                  onClick={() => setPage(at - 1)}
                >
                  <Chevron dir="left" />
                </button>
                <span className={s.page}>
                  {tr('postproc.guide.pageAria', { n: at + 1, m: figures.length })}
                </span>
                <button
                  type="button"
                  className={s.arrow}
                  data-dir="right"
                  aria-label={tr('postproc.guide.next')}
                  disabled={at === last}
                  onClick={() => setPage(at + 1)}
                >
                  <Chevron dir="right" />
                </button>
              </span>
            </span>
          ) : (
            <span className={s.footLead} />
          )}
          <Btn variant="primary" onClick={onClose}>
            {tr('guide.ok')}
          </Btn>
        </>
      }
    >
      {/* 翻页换图 / 换步骤条数：交给 AutoHeight 平滑换高 */}
      <AutoHeight open>
      <div className={g.split}>
        {usable !== null && (
          /* 放大按钮由 `GuideFigure` 只在真有图时挂上：没图（等待位 / 重试）点不动，
             重试那下也不会冒泡把空块放大（交互定式住在 `ZoomLayer`）。 */
          <GuideFigure
            figure={usable}
            onRequestZoom={() => {
              fromRef.current = figBtnRef.current?.getBoundingClientRect() ?? null
              setZoom(true)
            }}
            zoomBtnRef={figBtnRef}
          />
        )}
        <div className={g.side}>
          <p className={g.status}>{tutorial.lead}</p>
          <ol className={g.steps}>
            {tutorial.steps.map((step, i) => (
              <li key={`${i}-${step.text}`} className={g.step}>
                <span className={g.stepText}>{step.text}</span>
                {step.note !== undefined && <em className={g.stepNote}>{step.note}</em>}
              </li>
            ))}
          </ol>
          {tutorial.note !== undefined && <p className={g.status}>{tutorial.note}</p>}
        </div>
      </div>
      </AutoHeight>
    </Modal>
  )
}
