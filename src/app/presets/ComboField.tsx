/*
 * 组合框（可输入 + 可选）。
 *
 * 原本只长在 `PresetTable` 的「改归属」带里（机型 / 预设类型）；预设页「关联云端预设」
 * 对话框也用同一件，所以拆出来 —— 也是 react-refresh 要求的「一个文件只出一个组件」。
 * 候选浮层走 `FieldPopover`（替代原生 select 与黑色原生 datalist 弹层）。
 */

import { useRef, useState } from 'react'

import { FieldPopover } from '../../components/field'
import { useT } from '../../i18n'
/* 下拉箭头走共享那一颗（`ui.selectCaret`），与报告页 / 参数卡 / 历史抽屉同一副形状 */
import Chevron from '../shell/icons'
import ui from '../ui/ui.module.css'
import s from './ComboField.module.css'

/** 一条候选：`value` = 选中后填入（写进文件头的值） */
export interface ComboOption {
  value: string
  /** 主行 */
  title: string
  /** 主行右侧小字 */
  right?: string
  /** 第二行描述 */
  sub?: string
}

export default function ComboField(props: {
  value: string
  onValue: (next: string) => void
  options: ComboOption[]
  placeholder?: string
  /** 读屏用：输入框的说明（对话框里必给，表单带里可省） */
  ariaLabel?: string
  /** 打开就聚焦输入框（对话框里用） */
  autoFocus?: boolean
  /** 回车确认（对话框里用来直接提交） */
  onEnter?: () => void
}) {
  const wrapRef = useRef<HTMLSpanElement>(null)
  const [open, setOpen] = useState(false)
  const tr = useT()
  const cur = props.value.trim()
  const pick = (v: string) => {
    props.onValue(v)
    setOpen(false)
  }
  return (
    <span className={s.comboHold} ref={wrapRef}>
      <input
        className={s.comboInput}
        value={props.value}
        placeholder={props.placeholder}
        aria-label={props.ariaLabel}
        autoFocus={props.autoFocus}
        onFocus={() => setOpen(true)}
        onChange={(e) => {
          props.onValue(e.target.value)
          /* 自己填值时收起候选：浮层会压住下面的按钮，自定义值就存不了 */
          setOpen(false)
        }}
        onKeyDown={(e) => {
          if (e.key === 'Enter') {
            setOpen(false)
            props.onEnter?.()
          }
        }}
      />
      {/* 展开候选的小箭头：在锚点（wrap）内部，点击不会被浮层当成外部点击关掉 */}
      <button
        type="button"
        className={s.comboCaret}
        tabIndex={-1}
        aria-label={tr('presets.table.combo.expandAria')}
        onClick={() => {
          setOpen((v) => !v)
          wrapRef.current?.querySelector('input')?.focus()
        }}
      >
        <Chevron name="chevronDown" size={12} className={ui.selectCaret} data-on={open} />
      </button>
      {open && (
        <FieldPopover anchor={wrapRef.current} matchWidth onClose={() => setOpen(false)}>
          <div className={s.comboMenu}>
            {props.options.length === 0 && (
              <p className={s.comboEmpty}>{tr('presets.table.combo.empty')}</p>
            )}
            {props.options.map((o) => (
              <button
                key={o.value}
                type="button"
                className={s.comboItem}
                data-on={o.value === cur}
                onClick={() => pick(o.value)}
              >
                <span className={s.comboCheck} aria-hidden>
                  <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
                    <path
                      d="M2.5 6.2l2.4 2.4 4.6-5"
                      stroke="currentColor"
                      strokeWidth="1.5"
                      strokeLinecap="round"
                      strokeLinejoin="round"
                    />
                  </svg>
                </span>
                <span className={s.comboText}>
                  <span className={s.comboTitle}>{o.title}</span>
                  {o.sub !== undefined && <span className={s.comboSub}>{o.sub}</span>}
                </span>
                {o.right !== undefined && <span className={s.comboRight}>{o.right}</span>}
              </button>
            ))}
          </div>
        </FieldPopover>
      )}
    </span>
  )
}
