/*
 * 「排序」编辑器（参数页）：接在统一 `Modal` 上 —— 模态框事务、切页隐藏、Esc、
 * 焦点归还全由共用件管（此前是自建 portal，成了"切页不消失"的例外）。
 * 只消费内核事实与本机统计；文案全走 i18n。
 */

import { useEffect, useMemo, useState } from 'react'
import { Modal } from '../../components/modal'
import { msg, useT, useText, type StringKey, type Text } from '../../i18n'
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
  /** 遮罩宿主（标题栏以下整块），与这一页其它模态框同一个落点 */
  host: HTMLElement | null
  onSave: (next: PersonalParamLayout) => void
  onClose: () => void
}

const WINDOWS: Array<[number, StringKey]> = [
  [7, 'params.layout.window7'],
  [30, 'params.layout.window30'],
  [0, 'params.layout.windowAll'],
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
  host,
  onSave,
  onClose,
}: Props) {
  const tr = useT()
  const say = useText()
  const initial = useMemo(() => cloneLayout(layout), [layout])
  const [draft, setDraft] = useState<PersonalParamLayout>(initial)
  const [windowDays, setWindowDays] = useState(30)
  const [stats, setStats] = useState<ParamUsageStats | null>(null)
  const [activeTab, setActiveTab] = useState(() => baseTabs[0]?.id ?? '')
  const [saving, setSaving] = useState(false)
  /** 一句状态：存键（`msg`）不存翻好的句子，切语言跟着翻；后端原话以 `string` 存 */
  const [note, setNote] = useState<Text | null>(null)
  /** 导出落点（「更改位置」记住上次挑的目录；默认桌面，问不到就空着让选择器自己开） */
  const [exportDir, setExportDir] = useState('')
  /** 刚导出的那份排序 JSON（有值才摆「打开位置」） */
  const [exportedPath, setExportedPath] = useState<string | null>(null)
  /** 二次确认（共用 Modal sm）：恢复默认 / 导入覆盖 / 带脏改动关闭，答了才动手 */
  const [confirm, setConfirm] = useState<'reset' | 'import' | 'close' | null>(null)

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
  const windowLabel = tr(
    WINDOWS.find(([d]) => d === windowDays)?.[1] ?? 'params.layout.windowAll',
  )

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
        setNote(msg('params.layout.savedNote'))
        onSave(saved)
      },
      (err) => {
        console.error(err)
        setSaving(false)
        setNote(errorText(err))
      },
    )
  }

  const reset = () => setConfirm('reset')

  const doReset = () => {
    api.resetPersonalParamLayout().then(
      () => {
        const empty = emptyPersonalLayout()
        setDraft(empty)
        setNote(msg('params.layout.resetNote'))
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
          setNote(msg('params.layout.exportedNote'))
        },
        (err) => {
          console.error(err)
          setNote(errorText(err))
        },
      )
    })
  }

  /** 导入排序 JSON：读回、校验、存成本机覆盖；有未保存改动先经确认框 */
  const importJson = () => (dirty ? setConfirm('import') : startImport())

  const startImport = () => {
    void api.pickLayoutJson().then((path) => {
      if (path === null) return
      void api.importPersonalLayout(path).then(
        (saved) => {
          setDraft(cloneLayout(saved))
          setExportedPath(null)
          setNote(msg('params.layout.importedNote'))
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

  const close = () => (dirty ? setConfirm('close') : onClose())

  const confirmBody =
    confirm === 'reset'
      ? tr('params.layout.resetConfirm')
      : confirm === 'import'
        ? tr('params.layout.importConfirm')
        : confirm === 'close'
          ? tr('params.layout.closeConfirm')
          : ''

  const onConfirmOk = () => {
    const kind = confirm
    setConfirm(null)
    if (kind === 'reset') doReset()
    else if (kind === 'import') startImport()
    else if (kind === 'close') onClose()
  }

  const badgeText = (key: string): { text: string; title: string } => {
    const e = usage.get(key)
    if (e === undefined || e.batches <= 0) {
      return {
        text: tr('params.layout.badgeNone'),
        title: tr('params.layout.badgeNoneTip'),
      }
    }
    return {
      text: tr('params.layout.badgeBatches', { window: windowLabel, n: e.batches }),
      title: tr('params.layout.badgeTip', {
        raw: e.rawChanges,
        day: formatDay(e.lastTs),
      }),
    }
  }

  const tabIndex = active === undefined ? -1 : view.tabs.findIndex((t) => t.id === active.id)

  return (
    <>
    <Modal
      open
      host={host}
      size="xl"
      bodyFill
      title={tr('params.layout.title')}
      subtitle={tr('params.layout.sub')}
      closeTitle={tr('params.layout.closeAria')}
      onClose={close}
      footer={
        <>
          <span className={s.footHint}>{tr('params.layout.footHint')}</span>
          <button type="button" className={s.actionBtn} onClick={close}>
            {tr('params.layout.done')}
          </button>
        </>
      }
    >
      <div className={s.toolbar}>
        <div className={s.seg} role="group" aria-label={tr('params.layout.windowGroup')}>
          {WINDOWS.map(([days, key]) => (
            <button
              key={days}
              type="button"
              className={days === windowDays ? s.segOn : s.segBtn}
              aria-pressed={days === windowDays}
              onClick={() => setWindowDays(days)}
            >
              {tr(key)}
            </button>
          ))}
        </div>
        <button
          type="button"
          className={s.actionBtn}
          onClick={() => {
            setDraft(previewOrderByUsage(view, stats))
            setNote(msg('params.layout.previewNote'))
          }}
        >
          {tr('params.layout.previewByUsage')}
        </button>
        <button type="button" className={s.actionBtn} onClick={exportJson}>
          {tr('params.layout.export')}
        </button>
        {exportedPath !== null && (
          <button type="button" className={s.actionBtn} onClick={openExported}>
            {tr('params.layout.openAt')}
          </button>
        )}
        <button type="button" className={s.actionBtn} onClick={importJson}>
          {tr('params.layout.import')}
        </button>
        <button type="button" className={s.actionBtn} onClick={reset}>
          {tr('params.layout.reset')}
        </button>
        <span className={s.grow} />
        <span className={s.note}>
          {note === null
            ? dirty
              ? tr('params.layout.dirtyNote')
              : tr('params.layout.inSyncNote')
            : say(note)}
        </span>
        <button type="button" className={s.primary} disabled={saving} onClick={save}>
          {saving ? tr('params.layout.saving') : tr('params.layout.save')}
        </button>
      </div>
      <p className={s.hint}>{tr('params.layout.usageHint')}</p>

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
        <div className={s.work}>
          <div className={s.tabRow}>
            <strong>{active.label}</strong>
            <span className={s.tabArrows}>
              <button
                type="button"
                className={s.ghostBtn}
                disabled={tabIndex <= 0}
                title={tr('params.layout.tabUp')}
                aria-label={tr('params.layout.tabUp')}
                onClick={() => moveTab(active.id, -1)}
              >
                ↑
              </button>
              <button
                type="button"
                className={s.ghostBtn}
                disabled={tabIndex < 0 || tabIndex >= view.tabs.length - 1}
                title={tr('params.layout.tabDown')}
                aria-label={tr('params.layout.tabDown')}
                onClick={() => moveTab(active.id, 1)}
              >
                ↓
              </button>
            </span>
            {active.id === 'internal' && (
              <span className={s.dangerTag}>{tr('params.layout.devTag')}</span>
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
                  <span className={s.secCount}>{tr('params.layout.itemsCount', { n: sec.count })}</span>
                  <span className={s.secArrows}>
                    <button
                      type="button"
                      className={s.ghostBtn}
                      disabled={secIndex === 0}
                      title={tr('params.layout.secUp')}
                      aria-label={tr('params.layout.secUpAria', { group: sec.label })}
                      onClick={() => moveSection(active.id, sec.id, -1)}
                    >
                      ↑
                    </button>
                    <button
                      type="button"
                      className={s.ghostBtn}
                      disabled={secIndex === active.sections.length - 1}
                      title={tr('params.layout.secDown')}
                      aria-label={tr('params.layout.secDownAria', { group: sec.label })}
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
                        <strong>{tr('params.layout.towerCanvas')}</strong>
                        <span>{tr('params.layout.towerNote')}</span>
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
                            title={tr('params.layout.rowUp')}
                            aria-label={tr('params.layout.rowUpAria', { row: def.label })}
                            onClick={() => moveItemStep(def.key, sec.id, -1)}
                          >
                            ↑
                          </button>
                          <button
                            type="button"
                            className={s.ghostBtn}
                            disabled={i === sec.fields.length - 1}
                            title={tr('params.layout.rowDown')}
                            aria-label={tr('params.layout.rowDownAria', { row: def.label })}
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
    </Modal>
    {/*
      * 二次确认（共用 Modal sm，同一宿主）：native confirm 的替身 —— 语言、外观、
      * 层级事务都归共用件管；Esc 只关最上面这一层（栈顶规则）。
      */}
    {confirm !== null && (
      <Modal
        open
        size="sm"
        host={host}
        title={tr('params.layout.confirmTitle')}
        onClose={() => setConfirm(null)}
        footer={
          <>
            <button type="button" className={s.actionBtn} onClick={() => setConfirm(null)}>
              {tr('params.layout.confirmCancel')}
            </button>
            <button type="button" className={s.primary} onClick={onConfirmOk}>
              {tr('params.layout.confirmOk')}
            </button>
          </>
        }
      >
        <p className={s.confirmBody}>{confirmBody}</p>
      </Modal>
    )}
    </>
  )
}
