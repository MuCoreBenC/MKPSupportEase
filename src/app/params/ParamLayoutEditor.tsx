import { useEffect, useMemo, useState } from 'react'
import { createPortal } from 'react-dom'
import { api } from '../../api'
import type {
  ParamTab,
  ParamUsageStats,
  PersonalParamLayout,
} from '../../api'
import type { ParamDef } from './useParams'
import {
  buildLayoutView,
  emptyPersonalLayout,
  exportLayoutJson,
  previewOrderByUsage,
  usageMapOf,
} from './paramLayout'
import s from './ParamLayoutEditor.module.css'

interface Props {
  baseTabs: ParamTab[]
  defs: ParamDef[]
  layout: PersonalParamLayout
  onSave: (next: PersonalParamLayout) => void
  onClose: () => void
}

interface DragState {
  kind: 'tab' | 'section' | 'item'
  id: string
  sectionId?: string
}

const WINDOWS: Array<[number, string]> = [
  [7, '近 7 天'],
  [30, '近 30 天'],
  [0, '全部'],
]

function cloneLayout(layout: PersonalParamLayout): PersonalParamLayout {
  return {
    schema: 1,
    tabOrder: [...layout.tabOrder],
    sectionOrder: Object.fromEntries(
      Object.entries(layout.sectionOrder).map(([k, v]) => [k, [...v]]),
    ),
    itemOrder: Object.fromEntries(
      Object.entries(layout.itemOrder).map(([k, v]) => [k, [...v]]),
    ),
    movedItems: { ...layout.movedItems },
  }
}

function formatDay(unix: number): string {
  if (unix <= 0) return ''
  const d = new Date(unix * 1000)
  return `${d.getMonth() + 1}-${d.getDate()} ${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`
}

export default function ParamLayoutEditor({ baseTabs, defs, layout, onSave, onClose }: Props) {
  const initial = useMemo(() => cloneLayout(layout), [layout])
  const [draft, setDraft] = useState<PersonalParamLayout>(initial)
  const [windowDays, setWindowDays] = useState(30)
  const [stats, setStats] = useState<ParamUsageStats | null>(null)
  const [activeTab, setActiveTab] = useState(() => baseTabs[0]?.id ?? '')
  const [drag, setDrag] = useState<DragState | null>(null)
  const [saving, setSaving] = useState(false)
  const [note, setNote] = useState('')

  useEffect(() => {
    let alive = true
    api.getParamUsageStats(windowDays).then(
      (next) => {
        if (alive) setStats(next)
      },
      (err) => {
        console.error(err)
        if (alive) setStats(null)
      },
    )
    return () => {
      alive = false
    }
  }, [windowDays])

  const view = useMemo(() => buildLayoutView(baseTabs, defs, draft), [baseTabs, defs, draft])
  const usage = useMemo(() => usageMapOf(stats), [stats])
  const active = view.tabs.find((t) => t.id === activeTab) ?? view.tabs[0]
  useEffect(() => {
    if (active === undefined && view.tabs.length > 0) setActiveTab(view.tabs[0].id)
  }, [active, view.tabs])

  const dirty = useMemo(() => JSON.stringify(draft) !== JSON.stringify(initial), [draft, initial])
  const windowLabel = WINDOWS.find(([d]) => d === windowDays)?.[1] ?? ''

  const setSectionOrder = (tabId: string, ids: string[]) =>
    setDraft((prev) => ({
      ...prev,
      sectionOrder: { ...prev.sectionOrder, [tabId]: ids },
    }))

  const moveSection = (tabId: string, id: string, dir: -1 | 1) => {
    if (active === undefined) return
    const ids = active.sections.map((sec) => sec.id)
    const i = ids.indexOf(id)
    const j = i + dir
    if (i < 0 || j < 0 || j >= ids.length) return
    ;[ids[i], ids[j]] = [ids[j], ids[i]]
    setSectionOrder(tabId, ids)
  }

  const moveTab = (id: string, dir: -1 | 1) => {
    const ids = view.tabs.map((t) => t.id)
    const i = ids.indexOf(id)
    const j = i + dir
    if (i < 0 || j < 0 || j >= ids.length) return
    ;[ids[i], ids[j]] = [ids[j], ids[i]]
    setDraft((prev) => ({ ...prev, tabOrder: ids }))
  }

  const moveItem = (key: string, targetSectionId: string, beforeKey?: string) => {
    const from = view.tabs.flatMap((t) => t.sections).find((sec) =>
      sec.fields.some((d) => d.key === key),
    )
    if (from === undefined) return
    const target = view.tabs.flatMap((t) => t.sections).find((sec) => sec.id === targetSectionId)
    if (target === undefined) return
    const fromKeys = from.fields.map((d) => d.key).filter((k) => k !== key)
    const targetKeys = target.fields.map((d) => d.key).filter((k) => k !== key)
    if (from.id === target.id) {
      const at = beforeKey !== undefined ? targetKeys.indexOf(beforeKey) : targetKeys.length
      targetKeys.splice(at < 0 ? targetKeys.length : at, 0, key)
      setDraft((prev) => ({
        ...prev,
        itemOrder: { ...prev.itemOrder, [target.id]: targetKeys },
      }))
      return
    }
    const at = beforeKey !== undefined ? targetKeys.indexOf(beforeKey) : targetKeys.length
    targetKeys.splice(at < 0 ? targetKeys.length : at, 0, key)
    const original = defs.find((d) => d.key === key)?.sectionId
    const moved = { ...draft.movedItems }
    if (original === target.id) delete moved[key]
    else moved[key] = target.id
    setDraft((prev) => ({
      ...prev,
      movedItems: moved,
      itemOrder: {
        ...prev.itemOrder,
        [from.id]: fromKeys,
        [target.id]: targetKeys,
      },
    }))
  }

  const moveItemStep = (key: string, sectionId: string, dir: -1 | 1) => {
    const sec = view.tabs.flatMap((t) => t.sections).find((x) => x.id === sectionId)
    if (sec === undefined) return
    const keys = sec.fields.map((d) => d.key)
    const i = keys.indexOf(key)
    const j = i + dir
    if (i < 0 || j < 0 || j >= keys.length) return
    ;[keys[i], keys[j]] = [keys[j], keys[i]]
    setDraft((prev) => ({ ...prev, itemOrder: { ...prev.itemOrder, [sectionId]: keys } }))
  }

  const onDropTab = (targetId: string) => {
    if (drag?.kind !== 'tab') return
    const ids = view.tabs.map((t) => t.id)
    const from = ids.indexOf(drag.id)
    const to = ids.indexOf(targetId)
    if (from < 0 || to < 0 || from === to) return
    const [id] = ids.splice(from, 1)
    ids.splice(to, 0, id)
    setDraft((prev) => ({ ...prev, tabOrder: ids }))
  }

  const onDropSection = (targetId: string) => {
    if (active === undefined || drag?.kind !== 'section') return
    const ids = active.sections.map((sec) => sec.id)
    const from = ids.indexOf(drag.id)
    const to = ids.indexOf(targetId)
    if (from < 0 || to < 0 || from === to) return
    const [id] = ids.splice(from, 1)
    ids.splice(to, 0, id)
    setSectionOrder(active.id, ids)
  }

  const save = () => {
    setSaving(true)
    api.savePersonalParamLayout(draft).then(
      (saved) => {
        setSaving(false)
        setNote('已保存，本机排序立即生效')
        onSave(saved)
      },
      (err) => {
        console.error(err)
        setSaving(false)
        setNote('保存失败，请稍后重试')
      },
    )
  }

  const reset = () => {
    if (!window.confirm('恢复默认排序？本机保存的个人顺序会被清除（参数值不变）。')) return
    api.resetPersonalParamLayout().then(
      () => {
        const empty = emptyPersonalLayout()
        setDraft(empty)
        setNote('已恢复默认排序')
        onSave(empty)
      },
      (err) => console.error(err),
    )
  }

  const exportJson = () => {
    const blob = new Blob([exportLayoutJson(draft)], { type: 'application/json' })
    const url = URL.createObjectURL(blob)
    const a = document.createElement('a')
    a.href = url
    a.download = 'mkpse-param-order.json'
    a.click()
    URL.revokeObjectURL(url)
  }

  const close = () => {
    if (dirty && !window.confirm('还有未保存的排序改动，确定关闭？')) return
    onClose()
  }

  const badgeText = (key: string): { text: string; title: string } => {
    const e = usage.get(key)
    if (e === undefined || e.batches <= 0) return { text: '未调整', title: '本机历史里暂无保存过的调整' }
    return {
      text: `${windowLabel} ${e.batches} 批`,
      title: `原始改值 ${e.rawChanges} 条；最近 ${formatDay(e.lastTs)}；仅本机统计，不上传`,
    }
  }

  return createPortal(
    <div className={s.layer} role="dialog" aria-modal="true" aria-label="排序与常用度">
      <div className={s.panel}>
        <header className={s.head}>
          <div>
            <h2 className={s.title}>排序与常用度</h2>
            <p className={s.sub}>只调整本机显示顺序，不修改参数值；默认顺序在软件更新后仍会合并保留。</p>
          </div>
          <button type="button" className={s.close} onClick={close} aria-label="关闭排序面板">✕</button>
        </header>

        <div className={s.toolbar}>
          <div className={s.seg} role="group" aria-label="统计时间窗口">
            {WINDOWS.map(([days, label]) => (
              <button
                key={days}
                type="button"
                className={days === windowDays ? s.segOn : s.segBtn}
                aria-pressed={days === windowDays}
                onClick={() => setWindowDays(days)}
              >
                {label}
              </button>
            ))}
          </div>
          <button
            type="button"
            className={s.actionBtn}
            onClick={() => {
              setDraft(previewOrderByUsage(view, stats))
              setNote('已按使用频率预览，确认后请点“保存为我的顺序”')
            }}
          >
            按常用频率预览排序
          </button>
          <button type="button" className={s.actionBtn} onClick={exportJson}>导出排序 JSON</button>
          <button type="button" className={s.actionBtn} onClick={reset}>恢复默认</button>
          <span className={s.grow} />
          <span className={s.note}>{note || (dirty ? '有未保存的排序改动' : '当前与已保存一致')}</span>
          <button type="button" className={s.primary} disabled={saving} onClick={save}>
            {saving ? '保存中…' : '保存为我的顺序'}
          </button>
        </div>
        <p className={s.hint}>
          使用频率来自本机修改历史按保存批次去重，仅供个人参考（做新功能试用会拉高次数）；它不会自动改全局默认。
        </p>

        <div className={s.tabBar}>
          {view.tabs.map((tab) => (
            <button
              key={tab.id}
              type="button"
              draggable
              onDragStart={() => setDrag({ kind: 'tab', id: tab.id })}
              onDragOver={(e) => e.preventDefault()}
              onDrop={() => {
                onDropTab(tab.id)
                setDrag(null)
              }}
              className={tab.id === active?.id ? s.tabOn : s.tabBtn}
              aria-pressed={tab.id === active?.id}
              onClick={() => setActiveTab(tab.id)}
            >
              {tab.label}
              <span className={s.tabCount}>{tab.count}</span>
            </button>
          ))}
        </div>

        {active !== undefined && (
          <div className={s.body}>
            <div className={s.tabRow}>
              <strong>{active.label}</strong>
              <button type="button" className={s.mini} onClick={() => moveTab(active.id, -1)}>页签上移</button>
              <button type="button" className={s.mini} onClick={() => moveTab(active.id, 1)}>页签下移</button>
              {active.id === 'internal' && (
                <span className={s.dangerTag}>开发者参数 · 不建议修改（默认已是最适合）</span>
              )}
            </div>

            {active.sections.map((sec) => (
              <section
                key={sec.id}
                className={active.id === 'internal' ? `${s.section} ${s.sectionDanger}` : s.section}
                onDragOver={(e) => {
                  if (drag?.kind === 'item' && drag.sectionId !== sec.id) e.preventDefault()
                }}
                onDrop={(e) => {
                  if (drag?.kind === 'section') {
                    e.stopPropagation()
                    onDropSection(sec.id)
                    setDrag(null)
                  } else if (drag?.kind === 'item') {
                    e.preventDefault()
                    moveItem(drag.id, sec.id)
                    setDrag(null)
                  }
                }}
              >
                <div
                  className={s.secHead}
                  draggable
                  onDragStart={() => setDrag({ kind: 'section', id: sec.id })}
                  onDragOver={(e) => {
                    if (drag?.kind === 'section') e.preventDefault()
                  }}
                  onDrop={(e) => {
                    if (drag?.kind === 'section') {
                      e.stopPropagation()
                      onDropSection(sec.id)
                      setDrag(null)
                    }
                  }}
                >
                  <span className={s.handle} title="拖动分组调整顺序">⋮⋮</span>
                  <h3 className={s.secTitle}>{sec.label}</h3>
                  <span className={s.secCount}>{sec.count} 项</span>
                  <button type="button" className={s.mini} onClick={() => moveSection(active.id, sec.id, -1)}>上移</button>
                  <button type="button" className={s.mini} onClick={() => moveSection(active.id, sec.id, 1)}>下移</button>
                </div>
                <div className={s.rows}>
                  {sec.fields.map((def, i) => {
                    const badge = badgeText(def.key)
                    const danger = active.id === 'internal'
                    return (
                      <div
                        key={def.key}
                        className={danger ? `${s.row} ${s.rowDanger}` : s.row}
                        draggable
                        onDragStart={(e) => {
                          e.stopPropagation()
                          setDrag({ kind: 'item', id: def.key, sectionId: sec.id })
                        }}
                        onDragOver={(e) => e.preventDefault()}
                        onDrop={(e) => {
                          if (drag?.kind === 'item' && drag.id !== def.key) {
                            e.preventDefault()
                            e.stopPropagation()
                            moveItem(drag.id, sec.id, def.key)
                            setDrag(null)
                          }
                        }}
                      >
                        <span className={s.handle} title="拖动参数调整顺序">⋮⋮</span>
                        <span className={s.rowLabel}>{def.label}</span>
                        <span className={s.key}>{def.key}</span>
                        <span className={s.badge} title={badge.title}>{badge.text}</span>
                        <button type="button" className={s.mini} disabled={i === 0} onClick={() => moveItemStep(def.key, sec.id, -1)} aria-label={`上移 ${def.label}`}>↑</button>
                        <button type="button" className={s.mini} disabled={i === sec.fields.length - 1} onClick={() => moveItemStep(def.key, sec.id, 1)} aria-label={`下移 ${def.label}`}>↓</button>
                        <select
                          className={s.moveSelect}
                          aria-label={`移动 ${def.label} 到分组`}
                          value={sec.id}
                          onChange={(e) => moveItem(def.key, e.target.value)}
                        >
                          {active.sections.map((opt) => (
                            <option key={opt.id} value={opt.id}>{opt.label}</option>
                          ))}
                        </select>
                      </div>
                    )
                  })}
                </div>
              </section>
            ))}
          </div>
        )}

        <footer className={s.foot}>
          <span>搜索栏可定位要调整的参数；拖动或用 ↑↓ / 移动到分组。未保存退出会提示。</span>
          <button type="button" className={s.actionBtn} onClick={close}>完成</button>
        </footer>
      </div>
    </div>,
    document.body,
  )
}
