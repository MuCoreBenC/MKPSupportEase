/*
 * **当时的参数** —— 执行记录里那份参数快照的只读「参数页」（2026-12-06）。
 *
 * 作者：「复用修改参数的模态框显示，只是不能切换编辑模式，只能看」。
 *
 * # 为什么另起一屏，不复用 `PresetParamsModal` / `PageParams`
 *
 * `PageParams` 与 `useParams` 的草稿链、IPC、保存、云端同步深度耦合：那一套编辑的
 * 是**盘上现在这一份**。这里要摆的是**当时那一盘**的字节（归档里的 `snapshot.params`），
 * 把它塞进编辑器的数据层会让主编辑器长出第二个"正在编辑谁"。
 *
 * 复用的是**展示件**：`ParamCard`（`readonly` 时控件全体降成纯文本值）、分类胶囊、
 * 搜索框、模态框 —— 所以两张屏长得一样，只是这一张一个写入口都没有。
 */

import { useEffect, useMemo, useRef, useState } from 'react'

import {
  api,
  errorText,
  type ParamMeta,
  type ReportSnapshot,
  type RuntimeCatalog,
} from '../../api'
import Modal from '../../components/modal/Modal'
import { useDensity } from '../../hooks/useDensity'
import { useLocale, useT } from '../../i18n'
import CategoryPills from '../params/CategoryPills'
import ParamCard from '../params/ParamCard'
import SearchField from '../params/SearchField'
import { DUAL_MIN_WIDTH, splitDualColumns, useWidth } from '../params/cardLayout'
import { useCatalogRevision, useSourceRevision } from '../state/deliveryState'
import Skeleton from '../shared/Skeleton'
import { Btn } from '../ui/Controls'
import { buildSnapshotModel } from './snapshotParams'
import s from './SnapshotParamsModal.module.css'

/** 只读屏上所有写入口都是空动作（ParamCard 的必需 prop） */
const noop = () => {}
/** 分类胶囊要「哪些分类有未保存改动」—— 这里一个都没有（没有编辑这回事） */
const NO_DIRTY: Set<string> = new Set()

interface Props {
  open: boolean
  /** 这一条记录自己的参数快照（`detail.snapshot`） */
  snap: ReportSnapshot
  /** 副标题：这条记录用的预设文件名（没有就不摆） */
  presetName: string | null
  /** 遮罩宿主（报告页本体，同写回预设那扇窗） */
  host?: HTMLElement | null
  onClose: () => void
}

export default function SnapshotParamsModal({
  open,
  snap,
  presetName,
  host = null,
  onClose,
}: Props) {
  const tr = useT()
  const locale = useLocale()
  const rootRef = useRef<HTMLDivElement>(null)
  const density = useDensity(rootRef)

  const [catalog, setCatalog] = useState<{
    registry: RuntimeCatalog['registry']
    metaByKey: Map<string, ParamMeta>
  } | null>(null)
  const [err, setErr] = useState<string | null>(null)
  const [categoryId, setCategoryId] = useState('')
  const [query, setQuery] = useState('')
  const [expandedKey, setExpandedKey] = useState<string | null>(null)

  /* 换源代次 ⇒ 字段定义按新目录重读（与参数页、旧快照面板同一条） */
  const sourceRevision = useSourceRevision()
  const catalogRevision = useCatalogRevision()
  useEffect(() => {
    if (!open) return
    let alive = true
    void sourceRevision
    void catalogRevision
    setErr(null)
    void Promise.all([api.getRuntimeCatalog(), api.getParamMeta()]).then(
      ([world, meta]) => {
        if (!alive) return
        setCatalog({
          registry: world.registry,
          metaByKey: new Map(meta.map((m) => [m.key, m])),
        })
      },
      (e: unknown) => {
        if (!alive) return
        setCatalog(null)
        setErr(errorText(e))
      },
    )
    return () => {
      alive = false
    }
  }, [open, sourceRevision, catalogRevision])

  /* 每次打开都从「第一个分类、无搜索」开始 —— 不留上一条记录的筛选 */
  useEffect(() => {
    if (!open) return
    setCategoryId('')
    setQuery('')
    setExpandedKey(null)
  }, [open, snap])

  const model = useMemo(
    () =>
      catalog === null
        ? null
        : buildSnapshotModel(
            catalog.registry,
            catalog.metaByKey,
            snap,
            locale,
            tr('report.snapshot.other'),
          ),
    [catalog, snap, locale, tr],
  )

  const tabs = model?.tabs ?? []
  const currentTabId = tabs.some((t) => t.id === categoryId) ? categoryId : (tabs[0]?.id ?? '')
  const searching = query.trim() !== ''
  const shown = useMemo(() => {
    if (model === null) return []
    if (searching) return model.search(query)
    return model.cardsOf(currentTabId)
  }, [model, searching, query, currentTabId])

  const [attachBody, bodyWidth] = useWidth()
  const dualColumn = bodyWidth >= DUAL_MIN_WIDTH && shown.length > 1
  const [leftCol, rightCol] = useMemo(
    () => (dualColumn ? splitDualColumns(shown) : [shown, [] as typeof shown]),
    [dualColumn, shown],
  )

  const renderCards = (cards: typeof shown) =>
    cards.map((card) => (
      <ParamCard
        key={card.id}
        title={card.title}
        subtitle={card.subtitle}
        fields={card.fields}
        mode={searching ? 'search' : 'normal'}
        query={query}
        valueOf={(key) => model?.valueOf(key) ?? ''}
        savedValueOf={(key) => model?.valueOf(key) ?? ''}
        dirtyOf={() => false}
        blockedByOf={() => null}
        condOn={(cond) => model?.condOn(cond) ?? true}
        expandedKey={expandedKey}
        onToggleExpand={(key) => setExpandedKey((prev) => (prev === key ? null : key))}
        onEdit={noop}
        onRevertToSaved={noop}
        /* 只能看：控件全体是纯文本值，分支卡头点不动，gcode 降成「N 行」 */
        readonly
      />
    ))

  return (
    <Modal
      open={open}
      title={tr('report.snapshot.modal.title')}
      subtitle={presetName ?? undefined}
      size="full"
      bodyFill
      host={host}
      onClose={onClose}
      footer={
        <div className={s.foot}>
          <Btn onClick={onClose}>{tr('common.close')}</Btn>
        </div>
      }
    >
      <div className={s.page} data-density={density} ref={rootRef}>
        <div className={s.bar}>
          {tabs.length > 0 && (
            <CategoryPills
              tabs={tabs}
              current={currentTabId}
              dirty={NO_DIRTY}
              onSelect={setCategoryId}
            />
          )}
          <div className={s.searchSlot}>
            <SearchField value={query} density={density} onChange={setQuery} />
          </div>
        </div>

        <div className={s.bodyWrap} ref={attachBody}>
          {err !== null ? (
            <p className={s.error} role="alert">
              {tr('report.snapshot.err', { err })}
            </p>
          ) : model === null ? (
            /* 读目录那一瞬：骨架，不写「正在读取」（与报告详情同一条） */
            <div className={s.loading} role="status" aria-label={tr('common.loading')}>
              <div className={s.skTitle}>
                <Skeleton width="34%" />
              </div>
              <div className={s.skRows}>
                {['60%', '74%', '48%', '66%'].map((w) => (
                  <div className={s.skRow} key={w}>
                    <Skeleton width="96px" />
                    <Skeleton width={w} />
                  </div>
                ))}
              </div>
            </div>
          ) : model.count === 0 ? (
            <p className={s.empty}>{tr('report.snapshot.none')}</p>
          ) : shown.length === 0 ? (
            <p className={s.empty}>{tr('report.snapshot.noHit', { q: query })}</p>
          ) : (
            <div className={dualColumn ? s.dual : s.scroll}>
              {dualColumn ? (
                <>
                  <div className={s.col}>{renderCards(leftCol)}</div>
                  <div className={s.col}>{renderCards(rightCol)}</div>
                </>
              ) : (
                renderCards(shown)
              )}
            </div>
          )}
        </div>
      </div>
    </Modal>
  )
}
