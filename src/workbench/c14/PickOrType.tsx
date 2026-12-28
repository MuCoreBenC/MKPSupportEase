/*
 * 下拉 + 自定义（C14 原样移植）。
 *
 * 品牌、图标这类格子的性质是「大概率是已经用过的那几个，但必须允许新的」。
 * 纯下拉会挡住新品牌，纯输入框就得靠人想。所以：`SelectField` 列已有值，
 * 末项固定是「自定义…」，选中它就把这一格换成输入框。
 * **不改共用件** —— `SelectField` 本身不支持自由输入，这里是组合出来的。
 */

import { useState } from 'react'
import { TextField } from '../components/field'
import SelectField from './field/SelectField'
import s from '../c14.module.css'

/** 用一个不可能撞车的值当「自定义…」的标记 */
const CUSTOM = '\u0000custom'

/** 选项：纯字符串 = value 与 label 相同；给对象则分开（品牌的 value 是 id、label 是显示名） */
type Option = string | { value: string; label: string; note?: string }

interface Props {
  label: string
  options: Option[]
  value: string
  /** 值为空时下拉上显示什么（如「未填」） */
  emptyLabel?: string
  /**
   * 允不允许「自定义…」（默认允许）。**品牌那一格关掉它**：品牌已经是一等条目了，
   * 手打一个 id 只会打出一个没有定义的悬空引用 —— 新增品牌走品牌卡上的「新增品牌」
   */
  allowCustom?: boolean
  onChange: (next: string) => void
}

export default function PickOrType({
  label,
  options,
  value,
  emptyLabel,
  allowCustom = true,
  onChange,
}: Props) {
  /* 当前值不在清单里（刚手打进去的），那就直接停在输入模式，别让人以为它被改掉了 */
  const [typing, setTyping] = useState(false)
  const rich = options.map((o) => (typeof o === 'string' ? { value: o, label: o } : o))

  if (typing) {
    return (
      <span className={s.addRow}>
        <TextField
          value={value}
          label={label}
          onChange={(next) => {
            onChange(next)
            setTyping(false)
          }}
        />
        <button type="button" className={`${s.btn} ${s.btnSm}`} onClick={() => setTyping(false)}>
          回到选择
        </button>
      </span>
    )
  }

  return (
    <SelectField
      label={label}
      value={value}
      options={[
        /* 空值那一条：调用方自己在 options 里给了（比如「通用」）就不再补一遍 */
        ...(value || rich.some((o) => o.value === '')
          ? []
          : [{ value: '', label: emptyLabel ?? '未填' }]),
        ...rich.map((o) => ({ value: o.value, label: o.label, note: o.note })),
        ...(allowCustom ? [{ value: CUSTOM, label: '自定义…', note: '新建一项' }] : []),
      ]}
      onChange={(next) => {
        if (next === CUSTOM) {
          setTyping(true)
          return
        }
        onChange(next)
      }}
    />
  )
}
