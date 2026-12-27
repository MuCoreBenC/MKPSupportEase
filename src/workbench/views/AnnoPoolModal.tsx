/*
 * **标注池**（2026-12-06 作者：「有一个池子放所有标注……一个图片可以随时换不同名字的标注」）。
 *
 * 一屏看全：每份标注的名字 / 几个框 / 谁在用 / 什么时候改的。
 * 动作只有三个 —— **选用**（当前这张图换过去）、**改名**、**删除**（只给没人用的）。
 *
 * ★ 「没人用」的判据在后端（`wb_anno_pool` 的 `orphan`）：删掉图片不会顺手删标注，
 *   留下的那些引用在台账里查不到 ⇒ 这里标成没人用，方便清理。界面不自己数。
 */
import { useMemo, useState } from 'react'

import type { AnnoPoolEntry } from '../api'
import ModalC14 from '../c14/ModalC14'
import s from '../c14.module.css'
import g from './AnnoPoolModal.module.css'

interface Props {
  open: boolean
  entries: AnnoPoolEntry[]
  /** 当前这张图用的那一份（选中的行） */
  currentId: string | null
  busy: boolean
  onClose: () => void
  onUse: (entry: AnnoPoolEntry) => void
  onRename: (entry: AnnoPoolEntry, name: string) => void
  onRemove: (entry: AnnoPoolEntry) => void
}

const timeOf = (iso: string) => (iso.trim() === '' ? '未知' : iso.slice(0, 10))

export default function AnnoPoolModal({
  open,
  entries,
  currentId,
  busy,
  onClose,
  onUse,
  onRename,
  onRemove,
}: Props) {
  /** 只看没人用的（作者要的清理入口） */
  const [orphanOnly, setOrphanOnly] = useState(false)
  /** 正在改名的那一行 */
  const [editId, setEditId] = useState<string | null>(null)
  const [draft, setDraft] = useState('')
  /** 正在确认删除的那一行 */
  const [confirmId, setConfirmId] = useState<string | null>(null)

  const rows = useMemo(
    () =>
      (orphanOnly ? entries.filter((e) => e.orphan) : entries)
        .slice()
        .sort((a, b) => Number(a.orphan) - Number(b.orphan) || a.name.localeCompare(b.name)),
    [entries, orphanOnly],
  )
  const orphans = entries.filter((e) => e.orphan).length

  return (
    <ModalC14
      open={open}
      title="标注池"
      subtitle="一份标注可以被好几张图用；改了其中一张就另存一份新的。"
      size="lg"
      onClose={onClose}
      headerExtra={
        <button
          type="button"
          className={`${s.btn} ${s.btnSm} ${orphanOnly ? s.btnOn : ''}`}
          onClick={() => setOrphanOnly((v) => !v)}
          title="只看没有图在用、可以清理的那些。"
        >
          没人用 {orphans}
        </button>
      }
      footer={
        <>
          <span className={s.grow} />
          <button type="button" className={s.btn} onClick={onClose}>
            关闭
          </button>
        </>
      }
    >
      <div className={g.wrap}>
        {rows.length === 0 && (
          <div className={s.emptyHint}>
            {orphanOnly ? '没有没人用的标注' : '池子里还没有标注'}
          </div>
        )}
        {rows.map((e) => {
          const on = e.id === currentId
          return (
            <div key={e.id} className={`${g.row} ${on ? g.rowOn : ''}`}>
              <div className={g.main}>
                {editId === e.id ? (
                  <input
                    className={s.inp}
                    autoFocus
                    value={draft}
                    onChange={(ev) => setDraft(ev.target.value)}
                    onKeyDown={(ev) => {
                      if (ev.key === 'Enter') {
                        onRename(e, draft)
                        setEditId(null)
                      }
                      if (ev.key === 'Escape') setEditId(null)
                    }}
                    onBlur={() => setEditId(null)}
                  />
                ) : (
                  <span className={g.name}>{e.name}</span>
                )}
                <span className={g.meta}>
                  {e.markCount} 个框
                  {' · '}
                  {e.assets.length === 0
                    ? `没人用${e.missing > 0 ? `（${e.missing} 张图已不在）` : ''}`
                    : `${e.assets.length} 张在用`}
                  {' · '}
                  {timeOf(e.updatedAt)}
                </span>
              </div>
              <div className={g.ops}>
                {on ? (
                  <span className={g.badge}>当前</span>
                ) : (
                  <button
                    type="button"
                    className={`${s.btn} ${s.btnSm}`}
                    disabled={busy}
                    onClick={() => onUse(e)}
                    title="把当前这张图换成这一份标注。"
                  >
                    选用
                  </button>
                )}
                <button
                  type="button"
                  className={`${s.btn} ${s.btnSm}`}
                  disabled={busy}
                  onClick={() => {
                    setEditId(e.id)
                    setDraft(e.name)
                    setConfirmId(null)
                  }}
                >
                  改名
                </button>
                {e.orphan &&
                  (confirmId === e.id ? (
                    <button
                      type="button"
                      className={`${s.btn} ${s.btnSm}`}
                      disabled={busy}
                      onClick={() => {
                        onRemove(e)
                        setConfirmId(null)
                      }}
                    >
                      确认删除
                    </button>
                  ) : (
                    <button
                      type="button"
                      className={`${s.btn} ${s.btnSm}`}
                      disabled={busy}
                      onClick={() => setConfirmId(e.id)}
                      title="删掉这一份标注（只是池子里的一条记录）。"
                    >
                      删除
                    </button>
                  ))}
              </div>
            </div>
          )
        })}
      </div>
    </ModalC14>
  )
}
