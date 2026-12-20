/*
 * 「编辑这页文案」：标注台选图卡片上的就地编辑入口。
 *
 * 只改中文底稿（页说明 + 对应步骤正文）；四语译文在「图片教程」页维护。
 * 保存走 `wb_tutorials_write`（整份替换写进源文件），成功后 `tutorialsBus.bump()`。
 */

import { useEffect, useState } from 'react'

import { isAppError, wb, type Tutorial } from '../api'
import { toasts } from '../c14/toast'
import ModalC14 from '../c14/ModalC14'
import { tutorialsBus } from '../tutorialsBus'
import c from '../c14.module.css'
import s from './TutorialCopyModal.module.css'

export interface CopyTarget {
  tutorial: Tutorial
  pageIndex: number
}

export default function TutorialCopyModal({
  open,
  target,
  tutorials,
  onSaved,
  onClose,
}: {
  open: boolean
  target: CopyTarget | null
  /** 当前整份教程（保存时整份回写） */
  tutorials: Tutorial[]
  onSaved: (next: Tutorial[]) => void
  onClose: () => void
}) {
  const [caption, setCaption] = useState('')
  const [stepText, setStepText] = useState('')
  const [saving, setSaving] = useState(false)
  const [err, setErr] = useState<string | null>(null)

  const page = target === null ? null : target.tutorial.pages[target.pageIndex] ?? null
  const stepNo = page?.step ?? null
  const step =
    target === null || stepNo === null
      ? null
      : target.tutorial.steps[stepNo - 1] ?? null

  useEffect(() => {
    if (!open || page === null) return
    setCaption(page.caption)
    setStepText(step?.text ?? '')
    setErr(null)
  }, [open, page, step])

  if (target === null || page === null) return null

  const save = (): void => {
    if (caption.trim() === '') {
      setErr('页说明不能为空')
      return
    }
    if (step !== null && stepText.trim() === '') {
      setErr('对应步骤正文不能为空')
      return
    }
    const nextTutorial: Tutorial = {
      ...target.tutorial,
      pages: target.tutorial.pages.map((p, i) =>
        i === target.pageIndex ? { ...p, caption: caption.trim() } : p,
      ),
      steps:
        step === null
          ? target.tutorial.steps
          : target.tutorial.steps.map((st, i) =>
              i === stepNo! - 1 ? { ...st, text: stepText.trim() } : st,
            ),
    }
    const next = tutorials.map((t) => (t.id === target.tutorial.id ? nextTutorial : t))
    setSaving(true)
    setErr(null)
    void wb
      .tutorialsWrite(next)
      .then((v) => {
        tutorialsBus.bump()
        onSaved(v.tutorials)
        toasts.push(`已写进仓库：${v.path}`)
        onClose()
      })
      .catch((e: unknown) => {
        const msg = isAppError(e) ? e.message : String(e)
        setErr(msg)
        toasts.push(`写不进仓库：${msg}`)
      })
      .finally(() => setSaving(false))
  }

  return (
    <ModalC14
      open={open}
      title="编辑这页文案"
      subtitle={`${target.tutorial.name} · 第 ${target.pageIndex + 1} 页`}
      onClose={onClose}
      footer={
        <>
          <button type="button" className={`${c.btn} ${c.btnSm}`} onClick={onClose} disabled={saving}>
            取消
          </button>
          <button
            type="button"
            className={`${c.btn} ${c.btnSm} ${c.btnPrimary}`}
            onClick={save}
            disabled={saving}
          >
            {saving ? '写入中…' : '保存'}
          </button>
        </>
      }
    >
      <div className={s.form}>
        <label className={s.field}>
          <span className={s.label}>页说明（中文）</span>
          <textarea
            className={s.ta}
            value={caption}
            rows={2}
            onChange={(e) => setCaption(e.currentTarget.value)}
            placeholder="这一页图在说什么"
          />
        </label>
        {stepNo === null ? (
          <p className={s.hint}>这页没有绑定步骤；到「图片教程」页可以把它挂到某一步上。</p>
        ) : (
          <label className={s.field}>
            <span className={s.label}>
              对应步骤 {stepNo} 正文（中文）
              {step?.note !== undefined && step.note !== '' ? ` · 小字：${step.note}` : ''}
            </span>
            <input
              className={s.inp}
              value={stepText}
              onChange={(e) => setStepText(e.currentTarget.value)}
            />
          </label>
        )}
        <p className={s.note}>
          这里只改中文底稿；英 / 日 / 繁體三册在「图片教程」页按语言填。
        </p>
        {err !== null && (
          <p className={s.err} role="alert">
            {err}
          </p>
        )}
      </div>
    </ModalC14>
  )
}
