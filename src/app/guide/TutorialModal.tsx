/*
 * **教程框**（2026-11-30）：左边是截图页（可翻页、点开看大），右边是编号步骤。
 *
 * # 与 `GuideImageModal` 什么关系
 *
 * 那个是"一处引导，一张图、一两步"（改 .3mf 打开方式）。这一扇是"一段教程，可能好几页图"：
 * 图区多一颗页脚翻页钮，其余骨架（图左文右、点小图放大、缺图整块不画）**同一套**——
 * 样式直接复用 `GuideImage.module.css`，不另造一套边距与字号。
 *
 * # 缺图
 *
 * `figures` 为空 ⇒ **整块图区不画**，文字列自己占满（作者 2026-11-30：先占空）。
 * 图取不到（地址在、字节 404）同样整块不画 —— 不留灰块、不留裂图。
 */

import { useEffect, useRef, useState } from 'react'

import Modal from '../../components/modal/Modal'
import ZoomLayer from '../../components/zoom/ZoomLayer'
import { useT } from '../../i18n'
import { Btn } from '../ui/Controls'
import { GuideFigure, type GuideFigureSpec } from './GuideImage'
import type { TutorialDef } from './postprocTutorial'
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
  onClose,
}: {
  open: boolean
  tutorial: TutorialDef
  /** 一页一张；空数组 = 这一段还没有图（只显示文字） */
  figures: readonly GuideFigureSpec[]
  onClose: () => void
}) {
  const tr = useT()
  const [page, setPage] = useState(0)
  const [zoom, setZoom] = useState(false)
  const [broken, setBroken] = useState(false)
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

  /* 换页 / 换这一段 ⇒ 复位"图坏了"（上一张坏了不该把这一张也藏了） */
  useEffect(() => {
    setBroken(false)
  }, [at, open])

  const figure = figures[at] ?? null
  const usable = figure !== null && !broken ? figure : null

  useEffect(() => {
    if (broken) setZoom(false)
  }, [broken])

  return (
    <Modal
      open={open}
      title={tr(tutorial.title)}
      size="lg"
      onClose={onClose}
      overlay={
        zoom && usable !== null ? (
          <ZoomLayer
            from={fromRef.current ?? new DOMRect(0, 0, 0, 0)}
            returnTo={() => figBtnRef.current?.getBoundingClientRect() ?? null}
            onGone={() => setZoom(false)}
            label={tr('guide.zoomClose')}
          >
            <GuideFigure figure={usable} big onBroken={() => setBroken(true)} />
          </ZoomLayer>
        ) : undefined
      }
      footer={
        <>
          {/*
           * 翻页**居中**：页脚是「左占位 / 分页 / 右占位」三栏 —— 只靠
           * `margin-right:auto` 会把它顶到最左，右边再多一颗按钮就全长歪。
           */}
          {figures.length > 1 ? (
            <span className={s.footBar}>
              <span className={s.footSide} />
              <span className={s.pager}>
                <button
                  type="button"
                  className={s.arrow}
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
                  aria-label={tr('postproc.guide.next')}
                  disabled={at === last}
                  onClick={() => setPage(at + 1)}
                >
                  <Chevron dir="right" />
                </button>
              </span>
              <span className={s.footSide} />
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
      <div className={g.split}>
        {usable !== null && (
          /* 点小图 = 在这扇框里浮起来看大的（交互定式住在 `ZoomLayer`） */
          <button
            ref={figBtnRef}
            type="button"
            className={g.figBtn}
            onClick={() => {
              fromRef.current = figBtnRef.current?.getBoundingClientRect() ?? null
              setZoom(true)
            }}
            aria-label={tr('guide.zoomAria', { alt: usable.alt })}
          >
            <GuideFigure figure={usable} onBroken={() => setBroken(true)} />
          </button>
        )}
        <div className={g.side}>
          <p className={g.status}>{tr(tutorial.lead)}</p>
          <ol className={g.steps}>
            {tutorial.steps.map((step) => (
              <li key={step.text} className={g.step}>
                <span className={g.stepText}>{tr(step.text)}</span>
                {step.note !== undefined && <em className={g.stepNote}>{tr(step.note)}</em>}
              </li>
            ))}
          </ol>
          {tutorial.note !== undefined && <p className={g.status}>{tr(tutorial.note)}</p>}
        </div>
      </div>
    </Modal>
  )
}
