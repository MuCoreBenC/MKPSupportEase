/*
 * 版本描述格：默认一行省略显示，点击原地展开成可拉长的多行输入框，失焦保存并收起。
 */
import { useEffect, useRef, useState } from 'react'
import s from '../c14.module.css'

export default function DescriptionField({
  value,
  label,
  onSave,
}: {
  value: string
  label: string
  onSave: (next: string) => void
}) {
  const [open, setOpen] = useState(false)
  const [draft, setDraft] = useState(value)
  const ref = useRef<HTMLTextAreaElement>(null)

  useEffect(() => {
    if (!open) setDraft(value)
  }, [open, value])

  useEffect(() => {
    if (!open) return
    const el = ref.current
    if (!el) return
    el.focus()
    el.setSelectionRange(el.value.length, el.value.length)
  }, [open])

  const commit = () => {
    setOpen(false)
    const next = draft.trim()
    if (next !== value) onSave(next)
  }

  if (open) {
    return (
      <textarea
        ref={ref}
        className={s.descArea}
        aria-label={label}
        rows={3}
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === 'Escape') {
            setDraft(value)
            setOpen(false)
          }
        }}
      />
    )
  }

  return (
    <button
      type="button"
      className={s.descLine}
      data-tip={value || undefined}
      aria-label={`${label}：点击展开编辑`}
      onClick={() => setOpen(true)}
    >
      <span className={s.descLineText}>
        {value ? value : <span className={s.descLineEmpty}>点击填写描述…</span>}
      </span>
      <span className={s.descLineHint}>{value ? '展开' : '填写'}</span>
    </button>
  )
}
