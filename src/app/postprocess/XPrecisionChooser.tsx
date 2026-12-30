/*
 * X 校准精度选择页（位于「说明」页正文）：2×2 可选卡片，标准 WAI-ARIA radiogroup。
 *
 * 键盘契约（与 `docs/CALIBRATION-MODEL-SOP.md` §6 一致）：
 *   · 方向键**线性顺序**推进（Right / Down 下一个、含从第一行末尾跨到第二行开头，
 *     Left / Up 上一个，到首尾停住不环绕），并同时选中、移动焦点；
 *   · Home / End 跳首尾，Space 选中，Enter 确认；
 *   · Tab 不拦：roving tabindex 让选项组只占一个 Tab 位，Tab 直接去页脚「终止 / 确认」；
 *   · 所有已消费的键都 `stopPropagation()`，绝不穿透到背后的页面（首页翻页）。
 */
import { useEffect, useRef } from 'react'
import type { KeyboardEvent } from 'react'
import type { PostProcessQuestion } from '../../api/contract'
import { useT } from '../../i18n'
import { linearNextIndex } from './choiceNav'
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
    const id = choices[wrapped]?.id
    if (id === undefined) return
    onSelect(id)
    focusChoice(id)
  }

  const onKeyDown = (e: KeyboardEvent<HTMLButtonElement>, index: number, id: string) => {
    if (disabled) return
    const next = linearNextIndex(choices.length, index, e.key)
    if (next !== null) {
      e.preventDefault()
      e.stopPropagation()
      pick(next)
      return
    }
    switch (e.key) {
      case 'Home':
        e.preventDefault()
        e.stopPropagation()
        pick(0)
        break
      case 'End':
        e.preventDefault()
        e.stopPropagation()
        pick(choices.length - 1)
        break
      case ' ':
        e.preventDefault()
        e.stopPropagation()
        onSelect(id)
        break
      case 'Enter':
        e.preventDefault()
        e.stopPropagation()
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
        aria-label={tr('postproc.v6ZCalib.groupLabel')}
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
                <svg viewBox="0 0 16 16" width="16" height="16" focusable="false">
                  <circle cx="8" cy="8" r="6" fill="none" stroke="currentColor" strokeWidth="1.5" />
                  <circle
                    cx="8"
                    cy="8"
                    r="3.2"
                    fill="currentColor"
                    className={selected ? s.markDotOn : s.markDot}
                  />
                </svg>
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
        {tr('postproc.v6ZCalib.hint')}
      </p>
    </div>
  )
}
