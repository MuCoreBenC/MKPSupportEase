/*
 * 「选择要更新的参数」—— 云端改过的参数**一次看完、一次决定**。
 *
 * ★ 2026-10-20 改过一次文案：原来叫「选择要跟随的更新」（作者：「选择要跟随的更新
 * 这是哪里的文案，需要修改，选择要更新的参数的意思吧」）—— "跟随"讲的是机制
 * （水位跟到哪一版），而用户点它时想的是"哪几项要改成云端的新值"。
 *
 * # 它回答什么
 *
 * 云端持续发布新默认值，但它**不许直接顶掉本地参数**。于是每一版发布之后，
 * 云端改过的那几项先是**待处理**：我这里列出来，用户勾选（采用云端新值）；
 * **不勾 = 保持原值**，同样是一次明确决定 —— 一次「应用」把这一版处理完，
 * 行上不再挂「有新版本」。值仍在文件里，想改随时自己改。
 *
 * ★ **这一屏不再写盘**（2026-10-20 作者：「应该保存的时候才算真的用，跟编辑一样」）：
 *   点「应用」只是把勾上的项写进**草稿**（一次撤销能整批退回来）；真正的落盘在
 *   「保存」那一下。点「暂不修改」则什么都不记。
 *
 * # 已处理的那几项也留在这里
 *
 * 保存之后它不再是待处理，但**不许从列表里消失** —— 重开这一屏就是来确认
 * 「上次我收的 / 否的是哪一个」的。所以末尾有一组「上次已处理」：采用 = 绿行，
 * 保持 = 灰行。**行上不再显示保持的痕迹**（作者：一直挂着徽章等于一直提醒"还有新值"），
 * 想改用新值就在这一屏点那一行的「改用新值」。云端再发新版时水位不在当前版，
 * 这一组自动清空。
 *
 * 与行上那两个动作（「用新值」/「保持原样」）是**同一件事的两条路**：
 * 一屏能全看完时走这里，只想改一行时就地在那一行上改。两条路落的是同一张草稿。
 *
 * # 三组 + 默认勾选（2026-10-20 作者定的顺序）
 *
 *   ① **没冲突**（云端改了、我没动过）—— **排最上、默认勾上**，这是"本来就该跟走"的一批；
 *   ② **有冲突**（我也改过，两边值还不一样）—— 排中间、默认不勾，必须我自己选；
 *   ③ [`NEVER_PRESET_KEYS`]（XYZ 偏移 / 涂胶速度）—— 排最下、一律不勾、**全选也跳过**：
 *      笔尖偏移是逐台机器标定出来的、涂胶速度是自己调出来的手感，云端换默认值
 *      不等于"这台也该换"。
 *
 * # 三方怎么显示
 *
 *   我改过的项   我 20.0 · 云端 18.6 → 19.0     右边：「确认后：19.0 / 20.0」
 *   没改过的项   云端 18.6 → 19.0
 *
 * 「右边那一格」是这一屏独有的东西：勾 / 不勾会**当场**改变确认后的值，
 * 不必让人自己在脑子里推一遍。
 */

import { useEffect, useMemo, useRef, useState } from 'react'
import { useT, type StringKey } from '../../i18n'
import { Modal } from '../../components/modal'
import AutoHeight from '../../components/motion/AutoHeight'
/* 底栏两颗按钮用全站那一套（胶囊圆角 + 同款 hover），不再自带一套方角皮 */
import { Btn } from '../ui/Controls'
/* 副标题的「云端」标识优先报预设版本号；拿不到版本才把 ISO 发布时刻按本机时区翻成「2026-11-10 17:19」 */
import { longStatText } from '../store/package'
/* 勾选共用件（2026-10-17「统一全站的勾和框」）：行勾 / 全选那只原生绿勾换成墨色，
   半选（`indeterminate`）也由它现设 —— 见它头注释 */
import { Check } from '../../components/check'
import Icon from '../../components/Icon'
import type { ParamDecision, ParamSyncEntry, PresetParamSync } from '../../api'
import { valueText } from './useParams'
import type { ParamDef } from './useParams'
import s from './ParamSyncModal.module.css'

/**
 * **不替用户勾的那几项**（2026-10-20）：XYZ 轴偏移 + 涂胶速度限制。
 *
 * 这两类是**机器自己的数** —— 笔尖偏移是逐台标定出来的、涂胶速度是自己调出来的手感，
 * 云端换默认值不等于"用户这台也该换"。所以：默认不勾、**全选也跳过**、
 * 单独一组排在末尾（要跟自己勾）。
 */
const NEVER_PRESET_KEYS: readonly string[] = [
  'toolhead.offset.x',
  'toolhead.offset.y',
  'toolhead.offset.z',
  'toolhead.speed_limit',
]

/** 这一组的小标题（单独分组排末尾，让人一眼看出它们为什么要分开） */
const NEVER_GROUP_LABEL: StringKey = 'params.sync.neverGroup'
/** 「没冲突」那一组的小标题 —— 排最上，默认勾上 */
const CLEAN_GROUP_LABEL: StringKey = 'params.sync.cleanGroup'
/** 「有冲突」那一组的小标题 —— 排中间，必须自己选 */
const CONFLICT_GROUP_LABEL: StringKey = 'params.sync.conflictGroup'

interface Props {
  open: boolean
  /** 这一份的云端更新账（`null` = 还没读到） */
  sync: PresetParamSync | null
  /** 参数定义：把值翻成人话（`18.6` → `18.6 mm`、`true` → `开启`） */
  defOf: (key: string) => ParamDef | undefined
  /** 遮罩挂哪一层；不给就原地渲染 */
  host?: HTMLElement | null
  /** 底栏**左侧**那句提示（不写就给「暂不修改」那句常驻说明） */
  hint?: string | null
  /**
   * 这一项在草稿层已经表过什么态（可选）。
   *
   * 打开时按它打勾：已经在行上点过「用新值」的项不能被这一屏的默认勾选逻辑
   * 当成"没表态"再问一遍 —— 用户一点「应用」，没勾的那些会被写成"保持原样"，
   * 反而把他刚做的采用推翻。
   */
  draftOf?: (key: string) => 'adopt' | 'hold' | null
  /**
   * 把这一屏的决定交回去 —— **全部待处理项**：勾的 `adopt`、没勾的 `hold`。
   * **只写进草稿**，「保存」才落盘。
   */
  onDecide: (decisions: ParamDecision[]) => void
  /**
   * **0 项待处理时点「应用本版」**：交回空决定，保存后水位照样推到云端当前版。
   * 缺它编译不过 —— 不允许这一屏只给「关闭」却让用户以为已经处理完。
   */
  onSettle: () => void
  onClose: () => void
}

/** 这一项是不是"不替用户勾"的那一类 */
function neverPreset(key: string): boolean {
  return NEVER_PRESET_KEYS.includes(key)
}

/**
 * 一批待处理项分三组（顺序就是界面顺序）：
 *   ① 没冲突（默认勾上）② 有冲突（自己选）③ 机器自己的那几项（不替你勾）
 *
 * "有没有冲突"由后端算好放在 `conflict` 上，这一层不再自己比三方值 ——
 * 判据只有一处（`param_sync::ParamSyncEntry::is_conflict`），两边各算一套必漂。
 */
function groupOf(pending: ParamSyncEntry[]): {
  key: string
  label: StringKey
  items: ParamSyncEntry[]
}[] {
  const machine = pending.filter((e) => neverPreset(e.key))
  const rest = pending.filter((e) => !neverPreset(e.key))
  const clean = rest.filter((e) => !e.conflict)
  const conflict = rest.filter((e) => e.conflict)
  const groups: { key: string; label: StringKey; items: ParamSyncEntry[] }[] = []
  if (clean.length > 0) groups.push({ key: 'clean', label: CLEAN_GROUP_LABEL, items: clean })
  if (conflict.length > 0) {
    groups.push({ key: 'conflict', label: CONFLICT_GROUP_LABEL, items: conflict })
  }
  if (machine.length > 0) groups.push({ key: 'machine', label: NEVER_GROUP_LABEL, items: machine })
  return groups
}

/**
 * **这一版的变化**（两段式入口）：一个分组里两行，左边是类目、右边是结论、末尾是展开钮。
 *
 * 明细不在这一层 —— 点哪一行，由 `onToggle` 告诉外层展开哪一段：
 *   · 参数值   → 全选 + 逐条勾选列表；
 *   · 说明与字段 → 云端这一版改了注释 / 新增字段那一句。
 * 这样一打开不会被几十条参数铺满，先看清"这一版改了哪几类"，再看某一类。
 */
function ChangesOverview({
  count,
  expanded,
  compact,
  onToggle,
  tr,
}: {
  count: number
  expanded: 'values' | 'notes' | null
  /** 展开内容多、要把上面两张卡片压矮腾地方时为 true（由外层按内容量决定） */
  compact: boolean
  onToggle: (which: 'values' | 'notes') => void
  tr: ReturnType<typeof useT>
}) {
  const card = (which: 'values' | 'notes', label: string, value: string, sub: string) => (
    <button
      type="button"
      className={s.changeCard}
      aria-expanded={expanded === which}
      onClick={() => onToggle(which)}
    >
      <span className={s.changeCardTop}>
        <span className={s.changeCardLabel}>{label}</span>
      </span>
      <span className={s.changeCardValue}>{value}</span>
      <span className={s.changeCardSub}>{sub}</span>
      <Icon name="chevron" size={14} className={s.changeChevron} />
    </button>
  )
  return (
    <div className={s.overview} data-compact={compact ? 'true' : undefined}>
      <div className={s.overviewTitle}>{tr('params.sync.changeTitle')}</div>
      <div className={s.changeCards}>
        {card(
          'values',
          tr('params.sync.changeValue'),
          count === 0 ? tr('params.sync.changeNone') : tr('params.sync.changeCount', { count }),
          tr('params.sync.changeValueSub'),
        )}
        {card(
          'notes',
          tr('params.sync.changeNotes'),
          tr('params.sync.changeUpdated'),
          tr('params.sync.changeNotesSub'),
        )}
      </div>
    </div>
  )
}

export default function ParamSyncModal({
  open,
  sync,
  defOf,
  host = null,
  hint = null,
  draftOf,
  onDecide,
  onSettle,
  onClose,
}: Props) {
  const tr = useT()
  const pending = useMemo(() => (sync?.entries ?? []).filter((e) => e.pending), [sync])
  const groups = useMemo(() => groupOf(pending), [pending])
  /*
   * **这一版已经处理过的项**（保存之后它不再是待处理，但 `decided` 还记着表态）。
   *
   * 必须留在列表里：重开这一屏就是来确认"上次我收的 / 否的是哪一个"的，直接消失
   * 等于把刚做过的事抹掉。**只读**：不给勾、不再交回去。
   * 采用过的排前面（它改了文件，是最该被确认的那一笔）。
   * 云端再发新版 ⇒ 水位不在当前版，`decided` 自动归空、这一组跟着消失：
   * 下一轮拿新的当前版重比，不把这一批的结论带过去。
   */
  const done = useMemo(() => {
    const rows = (sync?.entries ?? []).filter((e) => !e.pending && e.decided !== null)
    return [...rows.filter((e) => e.decided === 'adopt'), ...rows.filter((e) => e.decided !== 'adopt')]
  }, [sync])
  const [checked, setChecked] = useState<Record<string, boolean>>({})
  /** 概览两行是入口：点哪一行才展开那一段明细，默认两段都收着 */
  const [expanded, setExpanded] = useState<'values' | 'notes' | null>(null)
  const toggleExpanded = (which: 'values' | 'notes') =>
    setExpanded((cur) => (cur === which ? null : which))

  /*
   * 拖选：与预设列表同一套 —— 按下第一行就切换它，并把这一趟是"勾上"还是"取消"记进
   * ref，拖过的行统一应用。走 ref 不走 state（pointermove 每一格都重渲染没必要）。
   * 不用 setPointerCapture：那会把事件钉在起点行，别的行就收不到 enter。
   */
  const paintRef = useRef<{ shouldSelect: boolean; seen: Set<string> } | null>(null)
  useEffect(() => {
    const stop = () => {
      paintRef.current = null
    }
    window.addEventListener('pointerup', stop)
    window.addEventListener('pointercancel', stop)
    return () => {
      window.removeEventListener('pointerup', stop)
      window.removeEventListener('pointercancel', stop)
      paintRef.current = null
    }
  }, [])
  const paintStart = (key: string, shouldSelect: boolean) => {
    paintRef.current = { shouldSelect, seen: new Set([key]) }
  }
  const paintEnter = (key: string, setTo: boolean) => {
    const paint = paintRef.current
    if (paint === null || paint.seen.has(key)) return
    paint.seen.add(key)
    setChecked((cur) => ({ ...cur, [key]: setTo }))
  }

  /*
   * 每次打开（或账本身换了）按默认规矩重来一遍：**已经表过态的照旧**（行上点过
   * 「用新值 / 保持原样」不能被这一屏推翻），其余**没冲突的默认勾上**，
   * 冲突与机器自己的那几项一律不勾。
   * 不沿用上一次弹窗里的勾选 —— 那是上一批待处理项的事，套到新的一批上就是个
   * 静默的错误决定；这里沿用的是**这一屏之外的草稿表态**，那是用户刚做的决定。
   */
  useEffect(() => {
    if (!open) return
    const next: Record<string, boolean> = {}
    for (const e of pending) {
      const decided = draftOf?.(e.key) ?? null
      next[e.key] = decided === 'adopt' ? true : decided === 'hold' ? false : !e.conflict && !neverPreset(e.key)
    }
    setChecked(next)
  }, [open, pending, draftOf])

  const chosen = pending.filter((e) => checked[e.key] === true).length
  const all = pending.length
  /*
   * **云端这一版的字节还没取回来**（从预设页「更新」顺势进来时常见）：
   * 那一瞬间 `pendingCount` 天然是 0（缺新值就不报待处理）——
   * 那不是"这一版没有要改值的参数"，不许拿它显示「应用这 0 项」。
   */
  const fetching = sync !== null && sync.versionAdvanced && !sync.cloudReady
  /* 「全选」只覆盖**没冲突**那一组（冲突要自己选、机器自己的数从不替用户勾） */
  const selectable = pending.filter((e) => !e.conflict && !neverPreset(e.key)).length
  /*
   * 全选框的三种状态只看**它能勾的那一批**：用户手动勾了某个冲突项之后，
   * 全选框不该变成"没勾"（那会让人以为自己勾的东西又没了）。
   */
  const cleanChosen = pending.filter(
    (e) => checked[e.key] === true && !e.conflict && !neverPreset(e.key),
  ).length
  const text = (key: string, raw: string): string => valueText(defOf(key), raw, tr)
  const afterOf = (e: ParamSyncEntry): string => {
    if (checked[e.key] === true) {
      return e.cloudNew === null ? '—' : text(e.key, e.cloudNew)
    }
    return e.local === null ? '—' : text(e.key, e.local)
  }
  const releaseText =
    sync === null
      ? tr('params.sync.newRelease')
      : (sync.currentReleaseVersion ??
        longStatText(sync.currentReleaseTime ?? undefined) ??
        tr('params.sync.newRelease'))
  /* 两边版本都在才并排放；来源记录没记本地版就退回只报云端 */
  const versionPair =
    sync !== null && sync.currentReleaseVersion !== null && sync.basedOnReleaseVersion !== null
      ? { cloud: sync.currentReleaseVersion, local: sync.basedOnReleaseVersion }
      : null
  const subtitleText = (() => {
    if (sync === null) return tr('params.sync.reading')
    const count = all + done.length
    if (versionPair !== null)
      return count === 0
        ? tr('params.sync.summaryNoChangeVersions', versionPair)
        : tr('params.sync.summaryVersions', { ...versionPair, count })
    return count === 0
      ? tr('params.sync.summaryNoChange', { release: releaseText })
      : tr('params.sync.summary', { release: releaseText, count })
  })()
  /*
   * 0 项待处理 ≠ 结清：只有云端正文在手、且版本确实前进了，「应用本版」才推得动水位。
   * 拿不到正文（还在取）时不给这颗按钮 —— 那时点它等于空写一次。
   */
  const settleable = sync !== null && sync.cloudReady && sync.versionAdvanced
  const changed = useMemo(
    () => (sync?.entries ?? []).filter((e) => e.pending || e.decided !== null),
    [sync],
  )
  /*
   * 展开「参数值」且有逐条内容要列时，上方两张卡片压矮腾地方（高度过渡，不撑长）；
   * 展开「说明与字段」时只有**有逐条明细**才压 —— 只有一句总说明时装得下，不压。
   * 压不压只由"展开后有没有内容要摆"决定。
   */
  const notesHasDetail =
    sync?.notes != null && (sync.notes.comments.length > 0 || sync.notes.addedFields.length > 0)
  const compactCards =
    (expanded === 'values' && (all > 0 || done.length > 0)) ||
    (expanded === 'notes' && notesHasDetail)
  const settleCurrent = () => {
    onSettle()
    onClose()
  }

  /* 全选**只动没冲突那一组**：冲突与机器自己的数不替用户勾，也不因为全选被清掉 */
  const toggleAll = () => {
    const target = cleanChosen < selectable
    setChecked((cur) => {
      const next = { ...cur }
      for (const e of pending) {
        if (!e.conflict && !neverPreset(e.key)) next[e.key] = target
      }
      return next
    })
  }

  /*
   * 交回去的是**全部待处理项**：
   *
   *   · 勾上的 ⇒ 采用云端值；
   *   · 没勾的 ⇒ 保持原值。
   *
   * 「不勾」必须是一个决定。只交勾上的那几项，剩下的就还是"没表态"：来源记录不推进、
   * 行上永远挂「有新版本」—— 用户点了应用却没结束，那一趟等于白做。
   * 保持原值的项不会丢：值就在文件里，决定账也记着（「更多」里能查到）。
   */
  const confirm = () => {
    onDecide(
      pending.map((e) => ({
        paramKey: e.key,
        kind: checked[e.key] === true ? ('adopt' as const) : ('hold' as const),
      })),
    )
    onClose()
  }

  return (
    <Modal
      open={open}
      /* 没有要选的东西时不叫「去选择」 */
      title={
        all === 0 && done.length === 0
          ? tr('params.sync.titleChanges')
          : all === 0
            ? tr('params.sync.titleView')
            : tr('params.sync.title')
      }
      subtitle={subtitleText}
      /* 与「下载/更新记录」等大框同一档；高度仍交给列表区自己管，底栏贴着框底 */
      size="lg"
      boxClass={expanded !== null ? `${s.syncBox} ${s.syncBoxWide}` : s.syncBox}
      host={host}
      closeOnScrim={false}
      /* 「一项都还没处理」那句只在真有待选时成立；复查态（待选 0）退回「关闭」 */
      closeTitle={all > 0 ? tr('params.sync.closeTitle') : undefined}
      onClose={onClose}
      footer={
        <>
          {all > 0 && <span className={s.hint}>{hint ?? tr('params.sync.hint')}</span>}
          {all > 0 ? (
            <>
              <Btn variant="ghost" onClick={onClose}>
                {tr('params.sync.later')}
              </Btn>
              <Btn variant="primary" disabled={fetching} onClick={confirm}>
                {/* 数字 = 本次**采用**的项数；没勾的按保持原值一并处理完 */}
                {chosen > 0
                  ? tr('params.sync.apply', { count: chosen })
                  : tr('params.sync.holdAll')}
              </Btn>
            </>
          ) : settleable ? (
            /* 0 项时只留这一颗：右上角的 X 就是统一的关闭，底栏不再摆第二颗同义按钮 */
            <Btn variant="primary" onClick={settleCurrent}>
              {tr('params.sync.applyCurrent')}
            </Btn>
          ) : (
            <Btn variant="ghost" onClick={onClose}>
              {tr('params.sync.close')}
            </Btn>
          )}
        </>
      }
    >
      {fetching ? (
        <p className={s.empty}>{tr('params.sync.loading')}</p>
      ) : (
        <>
          {/* 概览两行常驻；明细收在下面，点哪一行才展开哪一段 */}
          {sync !== null && (
            <ChangesOverview
              count={changed.length}
              expanded={expanded}
              compact={compactCards}
              onToggle={toggleExpanded}
              tr={tr}
            />
          )}
          {/* 0 项时"这一屏要做什么"是决定用的话，常驻；不折进明细里 */}
          {!fetching && all === 0 && done.length === 0 && (
            <p className={s.empty}>
              {settleable ? tr('params.sync.nothing') : tr('params.sync.changeDetailNone')}
            </p>
          )}
          {/* 两段明细共用一个高度过渡：切换时只做一次高度变化，不会两段同时占高 */}
          <AutoHeight open={expanded !== null}>
            {expanded === 'notes' ? (
              <div className={s.changeDetail}>
                {sync?.notes !== undefined &&
                sync.notes !== null &&
                (sync.notes.comments.length > 0 || sync.notes.addedFields.length > 0) ? (
                <div className={s.noteList}>
                  {sync.notes.comments.map((c, i) => (
                    <div key={`c-${c.key}-${i}`} className={s.noteRow}>
                      <span className={s.noteTag}>{tr('params.sync.notesCommentTag')}</span>
                      <span className={s.noteName}>{defOf(c.key)?.label ?? c.key}</span>
                      <span className={s.noteVals}>
                        <span className={s.oldVal}>{c.before === '' ? '—' : c.before}</span>
                        <i className={s.arrow} aria-hidden="true">
                          →
                        </i>
                        <span className={s.newVal}>{c.after === '' ? '—' : c.after}</span>
                      </span>
                    </div>
                  ))}
                  {sync.notes.addedFields.map((f) => (
                    <div key={`f-${f}`} className={s.noteRow}>
                      <span className={s.noteTag}>{tr('params.sync.notesAddedTag')}</span>
                      <span className={s.noteName}>{defOf(f)?.label ?? f}</span>
                    </div>
                  ))}
                </div>
              ) : (
                <p className={s.changeNote}>{tr('params.sync.changeDetailNotes')}</p>
              )}
              </div>
            ) : (
              <>
            {/* 0 项时这一行也点得开，但要给一句回应 —— 别点开空着 */}
            {all === 0 && done.length === 0 && (
              <div className={s.changeDetail}>
                <p className={s.changeNote}>{tr('params.sync.changeDetailNone')}</p>
              </div>
            )}
            {all > 0 && (
              <div className={s.selectbar}>
                <Check
                  ariaLabel={tr('params.sync.selectAll')}
                  className={s.checkLabel}
                  checked={selectable > 0 && cleanChosen === selectable}
                  indeterminate={cleanChosen > 0 && cleanChosen < selectable}
                  onChange={toggleAll}
                >
                  {tr('params.sync.selectAll')}
                </Check>
                <span className={s.selHint}>
                  {tr('params.sync.chosen', { chosen, all })}
                </span>
              </div>
            )}
  
            {/* 三组共用一个滚动区（一组一个滚动框的话，三项就能把弹窗撑成半屏） */}
            <div className={s.list}>
              {groups.map((g) => (
                <div key={g.key} className={s.group}>
                  <div className={s.groupLabel} data-group={g.key}>
                    {tr(g.label)}
                  </div>
                  <div className={s.rows}>
                    {g.items.map((e) => {
                      const def = defOf(e.key)
                      const on = checked[e.key] === true
                      const localText = e.local === null ? null : text(e.key, e.local)
                      /* 「上次云端」用滚动记录；没有才退回水位那格（2026-10-31） */
                      const cloudOld = e.origin ?? e.baselineOld
                      return (
                        <div
                          key={e.key}
                          className={on ? `${s.row} ${s.rowOn}` : s.row}
                          data-selected={on}
                          /* 与预设列表同一套拖选：点住这一行往下滑，统一勾上 / 取消 */
                          onPointerDown={(ev) => {
                            const el = ev.target as HTMLElement
                            if (el.closest('input') !== null) return
                            paintStart(e.key, !on)
                            setChecked((cur) => ({ ...cur, [e.key]: !on }))
                          }}
                          onPointerEnter={() => paintEnter(e.key, paintRef.current?.shouldSelect ?? on)}
                        >
                          {/* 勾选框那一路走自己的 onToggle，不让行上的拖选再切一次 */}
                          <span onPointerDown={(ev) => ev.stopPropagation()}>
                            <Check
                              ariaLabel={def?.label ?? e.key}
                              checked={on}
                              onChange={() => setChecked((cur) => ({ ...cur, [e.key]: !on }))}
                            />
                          </span>
                          <div className={s.what}>
                            <div className={s.name}>
                              {def?.label ?? e.key}
                              {def?.unit !== undefined && <span className={s.unit}>{def.unit}</span>}
                            </div>
                            {/*
                             * 三方值这一行：**标签是小的、值是大的**。
                             * 当前值一律先摆出来（不只冲突项才显示）—— 用户要先看清
                             * "我现在是多少"，再看云端旧值 → 新值，和右侧「确认后」对得上。
                             */}
                            <div className={s.vals}>
                              {localText !== null && (
                                <>
                                  <span className={s.valsTag}>{tr('params.sync.local')}</span>{' '}
                                  <span className={s.local}>{localText}</span>
                                  <i className={s.dot} aria-hidden="true">
                                    ·
                                  </i>
                                </>
                              )}
                              {cloudOld !== null && e.cloudNew !== null ? (
                                <>
                                  <span className={s.valsTag}>{tr('params.sync.cloud')}</span>{' '}
                                  <span className={s.oldVal}>{text(e.key, cloudOld)}</span>
                                  <i className={s.arrow} aria-hidden="true">
                                    →
                                  </i>
                                  <span className={s.newVal}>{text(e.key, e.cloudNew)}</span>
                                </>
                              ) : (
                                tr('params.sync.unknownCloud')
                              )}
                            </div>
                          </div>
                          {/* 「确认后」与参数名同一条基线；勾 / 不勾当场换值、也换这一格的轻重 */}
                          <div className={s.after} data-on={on ? 'true' : 'false'}>
                            <span className={s.afterLabel}>{tr('params.sync.after')}</span>
                            <span className={s.afterVal}>{afterOf(e)}</span>
                          </div>
                        </div>
                      )
                    })}
                  </div>
                </div>
              ))}
  
              {/* 上次已处理的那几项：绿 = 收了的，灰 = 保持原样的 —— 排在最下面，不挡这一轮 */}
              {done.length > 0 && (
                <div className={s.group}>
                  <div className={s.groupLabel} data-group="done">
                    {tr('params.sync.doneGroup')}
                  </div>
                  <div className={s.rows}>
                    {done.map((e) => {
                      const def = defOf(e.key)
                      const adopted = e.decided === 'adopt'
                      /* 「上次云端」用滚动记录；没有才退回水位那格（采用后它等于新值） */
                      const before = e.origin ?? e.baselineOld
                      return (
                        <div
                          key={e.key}
                          className={adopted ? `${s.row} ${s.rowDone}` : s.row}
                        >
                          <span className={adopted ? s.doneMark : s.heldMark}>
                            <Icon name={adopted ? 'check' : 'min'} size={16} />
                          </span>
                          <div className={s.what}>
                            <div className={s.name}>
                              {def?.label ?? e.key}
                              {def?.unit !== undefined && <span className={s.unit}>{def.unit}</span>}
                              <span className={adopted ? s.doneTag : s.heldTag}>
                                {adopted
                                  ? tr('params.sync.adoptedShort')
                                  : tr('params.syncHold')}
                              </span>
                            </div>
                            <div className={s.vals}>
                              {e.cloudNew === null ? (
                                tr('params.sync.unknownCloud')
                              ) : adopted ? (
                                <>
                                  {/* 采用过的那一行：云端旧值 → 云端新值（收的就是后者，绿） */}
                                  <span className={s.valsTag}>{tr('params.sync.cloud')}</span>{' '}
                                  {before !== null && before !== e.cloudNew && (
                                    <>
                                      <span className={s.oldVal}>{text(e.key, before)}</span>
                                      <i className={s.arrow} aria-hidden="true">
                                        →
                                      </i>
                                    </>
                                  )}
                                  <span className={s.doneNew}>{text(e.key, e.cloudNew)}</span>
                                </>
                              ) : (
                                <>
                                  {/* 保持过的那一行：本地值 → 云端值 —— 拒绝的是哪个一眼看得出 */}
                                  <span className={s.valsTag}>{tr('params.sync.local')}</span>{' '}
                                  <span className={s.local}>
                                    {e.local === null ? '—' : text(e.key, e.local)}
                                  </span>
                                  <i className={s.arrow} aria-hidden="true">
                                    →
                                  </i>
                                  <span className={s.valsTag}>{tr('params.sync.cloud')}</span>{' '}
                                  <span className={s.newVal}>{text(e.key, e.cloudNew)}</span>
                                </>
                              )}
                            </div>
                          </div>
                          <div className={s.after} data-on={adopted ? 'true' : 'false'}>
                            <span className={s.afterLabel}>{tr('params.sync.now')}</span>
                            <span className={s.afterVal}>{afterOf(e)}</span>
                            {/*
                              保持过的那几项：**行上不再给回头路**，改在这里 ——
                              点它把云端新值写进草稿（保存才落盘），这一屏随即关掉。
                            */}
                            {!adopted && (
                              <button
                                type="button"
                                className={s.rowAdopt}
                                disabled={e.cloudNew === null}
                                onClick={() => {
                                  onDecide([{ paramKey: e.key, kind: 'adopt' }])
                                  onClose()
                                }}
                              >
                                {tr('params.row.adoptShort')}
                              </button>
                            )}
                          </div>
                        </div>
                      )
                    })}
                  </div>
                </div>
              )}
            </div>
              </>
            )}
          </AutoHeight>
        </>
      )}
    </Modal>
  )
}
