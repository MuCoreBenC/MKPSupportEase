import { useEffect, useMemo, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { FocusScope } from '@radix-ui/react-focus-scope'
import { applyBackgroundInert } from '../../components/a11y/focusBoundary'
import { api, errorText } from '../../api'
import type {
  ParamTab,
  ParamUsageStats,
  PersonalParamLayout,
} from '../../api'
import type { ParamDef } from './useParams'
import type { TowerSlot } from './ParamCard'
import {
  PERSONAL_LAYOUT_SCHEMA,
  buildLayoutView,
  emptyPersonalLayout,
  exportLayoutJson,
  previewOrderByUsage,
  usageMapOf,
} from './paramLayout'
import ParamMoveMenu from './ParamMoveMenu'
import s from './ParamLayoutEditor.module.css'

interface Props {
  baseTabs: ParamTab[]
  defs: ParamDef[]
  layout: PersonalParamLayout
  tower?: TowerSlot
  onSave: (next: PersonalParamLayout) => void
  onClose: () => void
}

const WINDOWS: Array<[number, string]> = [
  [7, '近 7 天'],
  [30, '近 30 天'],
  [0, '全部'],
]

function cloneLayout(layout: PersonalParamLayout): PersonalParamLayout {
  return {
    schema: PERSONAL_LAYOUT_SCHEMA,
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

export default function ParamLayoutEditor({
  baseTabs,
  defs,
  layout,
  tower,
  onSave,
  onClose,
}: Props) {
  const initial = useMemo(() => cloneLayout(layout), [layout])
  const [draft, setDraft] = useState<PersonalParamLayout>(initial)
  const [windowDays, setWindowDays] = useState(30)
  const [stats, setStats] = useState<ParamUsageStats | null>(null)
  const [activeTab, setActiveTab] = useState(() => baseTabs[0]?.id ?? '')
  const [saving, setSaving] = useState(false)
  const [note, setNote] = useState('')
  /** 导出落点（「更改位置」记住上次挑的目录；默认桌面，问不到就空着让选择器自己开） */
  const [exportDir, setExportDir] = useState('')
  /** 刚导出的那份排序 JSON（有值才摆「打开位置」） */
  const [exportedPath, setExportedPath] = useState<string | null>(null)
  const layerRef = useRef<HTMLDivElement>(null)
  const returnTo = useRef<HTMLElement | null>(null)
  const closeRef = useRef<() => void>(() => {})

  /* 排序面板虽是自建 portal，也是模态：Esc 关、焦点锁在框内、打开聚焦、关闭还焦、背景 inert */
  useEffect(() => {
    const active = document.activeElement
    returnTo.current = active instanceof HTMLElement ? active : null
    layerRef.current?.focus()
    applyBackgroundInert(layerRef.current)
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault()
        e.stopPropagation()
        closeRef.current()
      }
    }
    document.addEventListener('keydown', onKey)
    return () => {
      document.removeEventListener('keydown', onKey)
      applyBackgroundInert(null)
      const back = returnTo.current
      returnTo.current = null
      if (back !== null && document.body.contains(back)) back.focus()
    }
  }, [])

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

  /* 导出框的默认落点：桌面（与日志导出同一个算法），问不到就空着 */
  useEffect(() => {
    let alive = true
    api.defaultLogDir().then(
      (dir) => {
        if (alive) setExportDir((prev) => (prev === '' ? dir : prev))
      },
      () => {},
    )
    return () => {
      alive = false
    }
  }, [])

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

  const moveItem = (key: string, targetSectionId: string) => {
    const from = view.tabs.flatMap((t) => t.sections).find((sec) =>
      sec.fields.some((d) => d.key === key),
    )
    if (from === undefined) return
    const target = view.tabs.flatMap((t) => t.sections).find((sec) => sec.id === targetSectionId)
    if (target === undefined) return
    const fromKeys = from.fields.map((d) => d.key).filter((k) => k !== key)
    const targetKeys = target.fields.map((d) => d.key).filter((k) => k !== key)
    if (from.id === target.id) return
    targetKeys.push(key)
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

  /**
   * 导出排序 JSON：先挑目录（取消 = 什么都不做），再把当前草稿写进那份落点。
   * 文件名带时刻（Rust 侧定），不覆盖已有文件；成功后给「打开位置」。
   */
  const exportJson = () => {
    void api.pickExportDir(exportDir).then((dir) => {
      if (dir === null) return
      setExportDir(dir)
      /* 换了位置就是"再导一份"这件事重新开始 */
      setExportedPath(null)
      void api.exportPersonalLayout(dir, exportLayoutJson(draft)).then(
        (path) => {
          setExportedPath(path)
          setNote('已导出到所选位置')
        },
        (err) => {
          console.error(err)
          setNote(errorText(err))
        },
      )
    })
  }

  /** 导入排序 JSON：读回、校验、存成本机覆盖；有未保存改动先问一句 */
  const importJson = () => {
    if (dirty && !window.confirm('导入会覆盖当前未保存的排序改动，确定继续？')) return
    void api.pickLayoutJson().then((path) => {
      if (path === null) return
      void api.importPersonalLayout(path).then(
        (saved) => {
          setDraft(cloneLayout(saved))
          setExportedPath(null)
          setNote('已导入，本机排序立即生效')
          onSave(saved)
        },
        (err) => {
          console.error(err)
          setNote(errorText(err))
        },
      )
    })
  }

  const openExported = () => {
    if (exportedPath === null) return
    void api.revealPersonalLayoutExport(exportedPath).catch((err) => {
      console.error(err)
      setNote(errorText(err))
    })
  }

  const close = () => {
    if (dirty && !window.confirm('还有未保存的排序改动，确定关闭？')) return
    onClose()
  }
  closeRef.current = close

  const badgeText = (key: string): { text: string; title: string } => {
    const e = usage.get(key)
    if (e === undefined || e.batches <= 0) return { text: '未调整', title: '本机历史里暂无保存过的调整' }
    return {
      text: `${windowLabel} ${e.batches} 批`,
      title: `原始改值 ${e.rawChanges} 条；最近 ${formatDay(e.lastTs)}；仅本机统计，不上传`,
    }
  }

  const tabIndex = active === undefined ? -1 : view.tabs.findIndex((t) => t.id === active.id)

  return createPortal(
    <FocusScope
      ref={layerRef}
      className={s.layer}
      role="dialog"
      aria-modal="true"
      aria-label="排序"
      tabIndex={-1}
      trapped
      loop
      onMountAutoFocus={(e) => e.preventDefault()}
      onUnmountAutoFocus={(e) => e.preventDefault()}
    >
      <div className={s.panel}>
        <header className={s.head}>
          <div>
            <h2 className={s.title}>排序</h2>
            <p className={s.sub}>调整本机显示顺序，不修改参数值；未保存退出会提示。</p>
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
          {exportedPath !== null && (
            <button type="button" className={s.actionBtn} onClick={openExported}>打开位置</button>
          )}
          <button type="button" className={s.actionBtn} onClick={importJson}>导入排序 JSON</button>
          <button type="button" className={s.actionBtn} onClick={reset}>恢复默认</button>
          <span className={s.grow} />
          <span className={s.note}>{note || (dirty ? '有未保存的排序改动' : '当前与已保存一致')}</span>
          <button type="button" className={s.primary} disabled={saving} onClick={save}>
            {saving ? '保存中…' : '保存为我的顺序'}
          </button>
        </div>
        <p className={s.hint}>
          使用频率来自本机修改历史按保存批次去重，仅供个人参考；它不会自动改全局默认。
        </p>

        <div className={s.tabBar}>
          {view.tabs.map((tab) => (
            <button
              key={tab.id}
              type="button"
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
              <span className={s.tabArrows}>
                <button
                  type="button"
                  className={s.ghostBtn}
                  disabled={tabIndex <= 0}
                  title="页签上移"
                  aria-label="页签上移"
                  onClick={() => moveTab(active.id, -1)}
                >
                  ↑
                </button>
                <button
                  type="button"
                  className={s.ghostBtn}
                  disabled={tabIndex < 0 || tabIndex >= view.tabs.length - 1}
                  title="页签下移"
                  aria-label="页签下移"
                  onClick={() => moveTab(active.id, 1)}
                >
                  ↓
                </button>
              </span>
              {active.id === 'internal' && (
                <span className={s.dangerTag}>开发者参数 · 不建议修改（默认已是最适合）</span>
              )}
            </div>

            {active.sections.map((sec, secIndex) => {
              const isTower = sec.id === 'tower_position' && tower !== undefined
              const towerX = isTower ? sec.fields.find((d) => d.key === tower.xKey) : undefined
              const towerY = isTower ? sec.fields.find((d) => d.key === tower.yKey) : undefined
              const danger = active.id === 'internal'
              return (
                <section
                  key={sec.id}
                  className={danger ? `${s.section} ${s.sectionDanger}` : s.section}
                >
                  <div className={s.secHead}>
                    <h3 className={s.secTitle}>{sec.label}</h3>
                    <span className={s.secCount}>{sec.count} 项</span>
                    <span className={s.secArrows}>
                      <button
                        type="button"
                        className={s.ghostBtn}
                        disabled={secIndex === 0}
                        title="分组上移"
                        aria-label={`分组上移 ${sec.label}`}
                        onClick={() => moveSection(active.id, sec.id, -1)}
                      >
                        ↑
                      </button>
                      <button
                        type="button"
                        className={s.ghostBtn}
                        disabled={secIndex === active.sections.length - 1}
                        title="分组下移"
                        aria-label={`分组下移 ${sec.label}`}
                        onClick={() => moveSection(active.id, sec.id, 1)}
                      >
                        ↓
                      </button>
                    </span>
                  </div>

                  {tower !== undefined && towerX !== undefined && towerY !== undefined && (
                    <div className={s.towerPreview}>
                      {tower.render(
                        towerX,
                        towerY,
                        <div className={s.towerPreviewSide}>
                          <strong>擦料塔画布</strong>
                          <span>只读预览 · 排序不改塔位置</span>
                        </div>,
                      )}
                    </div>
                  )}

                  <div className={s.rows}>
                    {sec.fields.map((def, i) => {
                      const badge = badgeText(def.key)
                      return (
                        <div key={def.key} className={danger ? `${s.row} ${s.rowDanger}` : s.row}>
                          <span className={s.rowLabel} title={def.key}>{def.label}</span>
                          <span className={s.key} title={def.key}>{def.key}</span>
                          <span className={s.badge} title={badge.title}>{badge.text}</span>
                          <span className={s.rowArrows}>
                            <button
                              type="button"
                              className={s.ghostBtn}
                              disabled={i === 0}
                              title="上移"
                              aria-label={`上移 ${def.label}`}
                              onClick={() => moveItemStep(def.key, sec.id, -1)}
                            >
                              ↑
                            </button>
                            <button
                              type="button"
                              className={s.ghostBtn}
                              disabled={i === sec.fields.length - 1}
                              title="下移"
                              aria-label={`下移 ${def.label}`}
                              onClick={() => moveItemStep(def.key, sec.id, 1)}
                            >
                              ↓
                            </button>
                          </span>
                          <ParamMoveMenu
                            rowLabel={def.label}
                            current={sec.id}
                            options={active.sections.map((x) => ({ id: x.id, label: x.label }))}
                            onMove={(target) => moveItem(def.key, target)}
                          />
                        </div>
                      )
                    })}
                  </div>
                </section>
              )
            })}
          </div>
        )}

        <footer className={s.foot}>
          <span>用 ↑↓ 或「移动到分组」调整顺序；未保存退出会提示。</span>
          <button type="button" className={s.actionBtn} onClick={close}>完成</button>
        </footer>
      </div>
    </FocusScope>,
    document.body,
  )
}
