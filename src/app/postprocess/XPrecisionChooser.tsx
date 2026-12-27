/*
 * X 校准精度选择页（位于「说明」页正文）：用 radiogroup 卡片列出四个精度，
 * 支持键盘：方向键切换选项并移动焦点、Home/End、Space 选中、Enter 确认；
 * Tab 离开选项组去页脚的「终止 / 确认」按钮。选中项自动聚焦一次，方便单键盘操作。
 */
import { useEffect, useRef } from 'react'
import type { KeyboardEvent } from 'react'
import type { PostProcessQuestion } from '../../api/contract'
import { useT } from '../../i18n'
import s from './XPrecisionChooser.module.css'

export default function XPrecisionChooser({
  question,
  selectedId,
  disabled = false,
  onSelect,
  onConfirm,
}: {
  question: PostProcessQuestion
  selectedId: string | null
  disabled?: boolean
  onSelect: (id: string) => void
  onConfirm: (id: string) => void
}) {
  const tr = useT()
  const choices = question.choices ?? []
  const refs = useRef<Record<string, HTMLButtonElement | null>>({})
  const hintId = `x-precision-hint-${question.deadlineUnixMs}`
  const questionKey = `${question.questionKind}|${question.deadlineUnixMs}`

  /* 新问题出现 / 选中项变化：把键盘焦点放到选中项（首次进入必须先看到选中的精度） */
  useEffect(() => {
    const id = selectedId ?? choices[0]?.id
    if (!id) return
    const raf = requestAnimationFrame(() => {
      refs.current[id]?.focus({ preventScroll: true })
    })
    return () => cancelAnimationFrame(raf)
    // choices 在同一个问题内不变；这里只跟问题与当前选中项走，避免对象引用抖动抢焦点
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [questionKey, selectedId])

  const focusChoice = (id: string) => {
    requestAnimationFrame(() => refs.current[id]?.focus({ preventScroll: true }))
  }
  const pick = (index: number) => {
    if (disabled || choices.length === 0) return
    const wrapped = ((index % choices.length) + choices.length) % choices.length
    const id = choices[wrapped].id
    onSelect(id)
    focusChoice(id)
  }

  const onKeyDown = (e: KeyboardEvent<HTMLButtonElement>, index: number, id: string) => {
    if (disabled) return
    switch (e.key) {
      case 'ArrowDown':
      case 'ArrowRight':
        e.preventDefault()
        pick(index + 1)
        break
      case 'ArrowUp':
      case 'ArrowLeft':
        e.preventDefault()
        pick(index - 1)
        break
      case 'Home':
        e.preventDefault()
        pick(0)
        break
      case 'End':
        e.preventDefault()
        pick(choices.length - 1)
        break
      case ' ':
        e.preventDefault()
        onSelect(id)
        break
      case 'Enter':
        e.preventDefault()
        onConfirm(selectedId ?? id)
        break
      default:
        break
    }
  }

  return (
    <div className={s.wrap}>
      <div
        className={s.grid}
        role="radiogroup"
        aria-label={tr('postproc.xPrecision.groupLabel')}
        aria-describedby={hintId}
      >
        {choices.map((c, idx) => {
          const selected = c.id === selectedId
          return (
            <button
              key={c.id}
              ref={(el) => {
                refs.current[c.id] = el
              }}
              type="button"
              role="radio"
              aria-checked={selected}
              aria-label={c.hint ? `${c.label} — ${c.hint}` : c.label}
              tabIndex={selected ? 0 : -1}
              disabled={disabled}
              className={`${s.option} ${selected ? s.optionOn : ''}`}
              onClick={() => {
                if (disabled) return
                onSelect(c.id)
              }}
              onKeyDown={(e) => onKeyDown(e, idx, c.id)}
            >
              <span className={`${s.mark} ${selected ? s.markOn : ''}`} aria-hidden="true">
                {selected ? '●' : '○'}
              </span>
              <span className={s.text}>
                <span className={s.label}>{c.label}</span>
                {c.hint && <span className={s.hintLine}>{c.hint}</span>}
              </span>
            </button>
          )
        })}
      </div>
      <p id={hintId} className={s.hint}>
        {tr('postproc.xPrecision.hint')}
      </p>
    </div>
  )
}
