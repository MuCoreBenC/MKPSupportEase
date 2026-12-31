/*
 * 「设置一组」轻量弹窗（2026-12-31）：
 * 多选待使用图片 / 正式资产之后，按选择顺序放进已有分组或新建一个分组。
 */
import { useEffect, useState } from 'react'

import type { GroupView } from '../api'
import ModalC14 from '../c14/ModalC14'
import SelectField from '../c14/field/SelectField'
import s from './AssetGroupAssignModal.module.css'

interface Props {
  open: boolean
  /** 已选几张（只用来在副标题里说清） */
  count: number
  groups: readonly GroupView[]
  onClose: () => void
  /** 返回 true = 成功（调用方已处理刷新与关框）；false = 留在框里看报错 */
  onSubmit: (groupId: string | null, groupName: string) => Promise<boolean>
}

export default function AssetGroupAssignModal({ open, count, groups, onClose, onSubmit }: Props) {
  const [mode, setMode] = useState<'new' | 'existing'>('new')
  const [groupId, setGroupId] = useState('')
  const [name, setName] = useState('')
  const [busy, setBusy] = useState(false)
  const [err, setErr] = useState<string | null>(null)

  useEffect(() => {
    if (!open) return
    setMode('new')
    setGroupId('')
    setName('')
    setErr(null)
    setBusy(false)
  }, [open])

  const submit = () => {
    if (busy) return
    const targetName = name.trim()
    if (mode === 'existing' && groupId === '') {
      setErr('先选一个已有分组，或切到「新建分组」。')
      return
    }
    if (mode === 'new' && targetName === '') {
      setErr('给新分组起个名字。')
      return
    }
    setErr(null)
    setBusy(true)
    void onSubmit(mode === 'existing' ? groupId : null, mode === 'new' ? targetName : '')
      .then((ok) => {
        if (!ok) setErr('没设成，看页面上方提示。')
      })
      .finally(() => setBusy(false))
  }

  return (
    <ModalC14
      open={open}
      size="sm"
      title="设置一组"
      subtitle={`已选 ${count} 项`}
      onClose={onClose}
      footer={
        <>
          <button type="button" className={s.btn} onClick={onClose} disabled={busy}>
            取消
          </button>
          <button type="button" className={s.btnPrimary} onClick={submit} disabled={busy}>
            {busy ? '处理中…' : '确定'}
          </button>
        </>
      }
    >
      <div className={s.wrap}>
        <label className={s.radioRow}>
          <input
            type="radio"
            name="group-assign-mode"
            checked={mode === 'new'}
            onChange={() => setMode('new')}
          />
          <span>新建分组</span>
        </label>
        <input
          className={s.input}
          type="text"
          placeholder="新分组名字，例如：视觉粗校准"
          value={name}
          disabled={busy || mode !== 'new'}
          onChange={(e) => setName(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter' && mode === 'new') submit()
          }}
        />
        <label className={s.radioRow}>
          <input
            type="radio"
            name="group-assign-mode"
            checked={mode === 'existing'}
            onChange={() => setMode('existing')}
            disabled={groups.length === 0}
          />
          <span>放进已有分组</span>
        </label>
        <SelectField
          label="选择分组"
          value={groupId}
          disabled={busy || mode !== 'existing' || groups.length === 0}
          options={[
            {
              value: '',
              label: groups.length === 0 ? '还没有分组' : '选一个分组…',
            },
            ...groups.map((g) => ({
              value: g.id,
              label: `${g.name.trim() !== '' ? g.name : g.id}（${g.members.length} 张）`,
            })),
          ]}
          onChange={(v) => setGroupId(v)}
        />
        {mode === 'new' && (
          <p className={s.hint}>待使用图片会登记成引导图并归进这个新组；正式资产直接进组。</p>
        )}
        {err !== null && (
          <p className={s.err} role="alert">
            {err}
          </p>
        )}
      </div>
    </ModalC14>
  )
}
