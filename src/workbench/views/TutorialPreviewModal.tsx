/*
 * **图片教程的客户端效果预览**（2026-12-31）。
 *
 * 把工作台当前编辑中的草稿（未保存也算）+ 当前语言页签，按客户端 `TutorialModal` 的
 * 最终展示方式摆出来：左图右文（开头一句 → 编号步骤 → 结尾补充），底部翻页 + 「知道了」。
 * 图从资产清单的 guide 资产取 `url`，找不到的页按客户端规则跳过；一页图都没有就只显示文字。
 *
 * 样式不直接 import 客户端组件：那边依赖 AppState / i18n 上下文与客户端全局 token。
 * 这里用工作台 C14 token 复刻同样字号与布局（标题 15/600、正文 12、辅助 11）。
 */
import { useEffect, useState } from 'react'

import { assetUrl } from '../api'
import type { AssetView, Tutorial } from '../api'
import ImageZoom from '../components/ImageZoom'
import ModalC14 from '../c14/ModalC14'
import s from './TutorialPreviewModal.module.css'

type Lang = 'zh' | 'tw' | 'ja' | 'en'
const SUFFIX: Record<Lang, string> = { zh: '', tw: 'Tw', ja: 'Ja', en: 'En' }

/** 取某一语言的字段：非中文留空回落中文（与客户端 `pickLang` 同一口径） */
function textOf(obj: object | undefined, base: string, lang: Lang): string {
  if (obj === undefined) return ''
  const rec = obj as Record<string, unknown>
  const tr = lang === 'zh' ? undefined : rec[base + SUFFIX[lang]]
  const chosen = typeof tr === 'string' && tr.trim() !== '' ? tr : rec[base]
  return typeof chosen === 'string' ? chosen : ''
}

interface Props {
  open: boolean
  tutorial: Tutorial | null
  lang: Lang
  assetsById: ReadonlyMap<string, AssetView>
  onClose: () => void
}

export default function TutorialPreviewModal({
  open,
  tutorial,
  lang,
  assetsById,
  onClose,
}: Props) {
  const [page, setPage] = useState(0)
  const [zoom, setZoom] = useState(false)

  useEffect(() => {
    if (!open) setZoom(false)
    setPage(0)
  }, [open, tutorial?.id])

  if (tutorial === null) return null

  const title = textOf(tutorial, 'title', lang) || tutorial.name || tutorial.id
  const lead = textOf(tutorial, 'lead', lang)
  const note = textOf(tutorial, 'note', lang)
  const steps = tutorial.steps.map((st) => ({
    text: textOf(st, 'text', lang),
    note: textOf(st, 'note', lang),
  }))
  /* 客户端取不到图的页会被跳过（见 `tutorialFigures`），这里同一条 */
  const figures = tutorial.pages.flatMap((pg) => {
    const asset = assetsById.get(pg.asset)
    if (asset === undefined) return []
    return [{ asset, caption: textOf(pg, 'caption', lang) }]
  })
  const last = Math.max(0, figures.length - 1)
  const at = Math.min(page, last)
  const current = figures[at] ?? null
  const currentUrl = current === null ? '' : assetUrl(current.asset.url)

  return (
    <ModalC14
      open={open}
      size="lg"
      title={title}
      subtitle="客户端教程框预览（当前草稿 + 当前语言）"
      onClose={onClose}
      footer={
        <>
          {figures.length > 1 ? (
            <span className={s.footBar}>
              <span className={s.pager}>
                <button
                  type="button"
                  className={s.arrow}
                  aria-label="上一页"
                  disabled={at === 0}
                  onClick={() => setPage(at - 1)}
                >
                  <svg viewBox="0 0 12 12" width="12" height="12" fill="none" aria-hidden="true">
                    <path
                      d="M7.6 2.6 4.4 6l3.2 3.4"
                      stroke="currentColor"
                      strokeWidth="1.4"
                      strokeLinecap="round"
                      strokeLinejoin="round"
                    />
                  </svg>
                </button>
                <span className={s.pageText}>
                  第 {at + 1} 页，共 {figures.length} 页
                </span>
                <button
                  type="button"
                  className={s.arrow}
                  aria-label="下一页"
                  disabled={at === last}
                  onClick={() => setPage(at + 1)}
                >
                  <svg viewBox="0 0 12 12" width="12" height="12" fill="none" aria-hidden="true">
                    <path
                      d="M4.4 2.6 7.6 6l-3.2 3.4"
                      stroke="currentColor"
                      strokeWidth="1.4"
                      strokeLinecap="round"
                      strokeLinejoin="round"
                    />
                  </svg>
                </button>
              </span>
            </span>
          ) : (
            <span className={s.footBar} />
          )}
          <button type="button" className={s.btnPrimary} onClick={onClose}>
            知道了
          </button>
        </>
      }
    >
      <div className={s.split}>
        {current !== null && (
          <button
            type="button"
            className={s.figBtn}
            title="点开看大图"
            onClick={() => setZoom(true)}
          >
            <img
              className={s.shot}
              src={currentUrl}
              alt={current.caption}
              draggable={false}
            />
          </button>
        )}
        <div className={s.side}>
          {lead !== '' && <p className={s.status}>{lead}</p>}
          {steps.length > 0 && (
            <ol className={s.steps}>
              {steps.map((st, i) => (
                <li key={`${i}-${st.text}`} className={s.step}>
                  <span className={s.stepText}>{st.text}</span>
                  {st.note !== '' && <em className={s.stepNote}>{st.note}</em>}
                </li>
              ))}
            </ol>
          )}
          {note !== '' && <p className={s.status}>{note}</p>}
        </div>
      </div>
      <ImageZoom
        open={zoom && current !== null}
        src={currentUrl}
        alt={current?.caption ?? title}
        onClose={() => setZoom(false)}
      />
    </ModalC14>
  )
}
