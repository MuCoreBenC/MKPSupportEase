/*
 * 参数对比台：按「修改参数」模态框的骨架摆多列参数。
 *
 * 标题栏与整块工作区沿用 `PresetParamsModal`（`Modal size="full" bodyFill`），
 * 顶部是 `CategoryPills` + 仅显示差异 + 加一份 + `SearchField`，正文按分区卡片排
 * 参数行；每行右侧按列并排 132px 值槽（`FieldControl` 同一套控件）。值槽固定一行高，
 * 采用按钮与值同排；编辑态的框不显示单位，只读态的值保留单位。
 *
 * 默认只读：点是某一列本地预设的值就进入那一列的编辑（其他列仍可点着切换）；
 * 回收站列只读，只作为对比来源。差异行整行淡琥珀底 + 左侧竖条。
 * 撤销/重做是这一台的本地栈（一次手势 = 一条，采用此值也是一条）；保存逐份写回
 * 本地预设的 `savePresetParams`，保存成功后重读并关闭。
 */

import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { api, errorText } from '../../api'
import { msg, t, useLocale, useText, useT, type Text, type Tr, type StringKey } from '../../i18n'
import type {
  CatalogRegistry,
  ParamEdit,
  ParamMeta,
  PresetParamValues,
  LocalPresetFile,
  RecoveryEntry,
  DeletedPresetRecord,
  PresetDraftSummary,
} from '../../api'
import type { Density } from '../../hooks/useDensity'
import { FieldControl, FieldLayer } from '../../components/field'
import { Tip } from '../../components/tooltip'
import { useCatalogRevision, useSourceRevision } from '../state/deliveryState'
import { draftShowsUnsaved, draftViewOf } from '../state/draftSummary'
import CategoryPills from '../params/CategoryPills'
import SearchField from '../params/SearchField'
import Highlight from '../params/highlight'
import { valueText } from '../params/valueText'
import type { ParamDef } from '../params/useParams'
import Icon from '../shell/icons'
import { Modal } from '../../components/modal'
import { EDIT_TEXT } from './presetTree'
import { canOpenComparePicker } from './comparePicker'
import {
  buildCompareModel,
  diffKeysOf,
  dirtyTabsOf,
  filterCompareSections,
  tabsForQuery,
  type CompareRow,
} from './compareModel'
import s from './CompareModal.module.css'

/** 最多同时比几份 —— 再多就摆不开了，也不符合"几个版本放一起看"这个用法 */
const MAX_PICKED = 3

/** 确认层里每份预设最多列几条改动，多了并成一行计数 */
const MAX_CONFIRM_ITEMS = 6

/** 对比来源：当前预设（可编辑）与回收站（只读来源，可把值采用到当前预设） */
export interface CompareCandidate {
  key: string
  kind: 'local' | 'recovery'
  path: string
  recoveryId?: string
  fileName: string
}

/** 一条手势：一次编辑一格；「采用此值」也是一条。`before === undefined` = 原来没有这一格 */
interface UndoEntry {
  path: string
  key: string
  before: string | undefined
  after: string
}

/** 列身份色：轴标三色（tokens 现成的 —— 校准页 / 报告页同源） */
const COL_COLORS = ['var(--accent)', 'var(--axis-y)', 'var(--axis-z)']

const TYPE_TEXT: Record<'float' | 'int' | 'bool' | 'string', StringKey> = {
  float: 'params.type.float',
  int: 'params.type.int',
  bool: 'params.type.bool',
  string: 'params.type.string',
}

const OP_TEXT: Record<'eq' | 'neq' | 'gt', string> = { eq: '=', neq: '≠', gt: '>' }

function rangeTextOf(def: ParamDef, tr: Tr): string {
  const f = def.field
  if (f.control !== 'number') return '—'
  const unit = f.unit !== undefined ? ` ${f.unit}` : ''
  const stepPart = f.step !== undefined ? tr('params.step', { step: f.step, unit }) : ''
  const bounded = f.min !== undefined || f.max !== undefined
  if (!bounded) {
    return stepPart === '' ? tr('params.noRange') : tr('params.noRangeStep', { step: stepPart })
  }
  const lo = f.min === undefined ? tr('params.unbounded') : String(f.min)
  const hi = f.max === undefined ? tr('params.unbounded') : String(f.max)
  return stepPart === '' ? `${lo} ~ ${hi}${unit}` : `${lo} ~ ${hi}${unit} · ${stepPart}`
}

function choicesTextOf(def: ParamDef, tr: Tr): string {
  if (def.field.control === 'switch') return tr('params.switchRange')
  if (def.field.control === 'choice') {
    return (def.field.choices ?? []).map((c) => c.label).join(' / ')
  }
  return rangeTextOf(def, tr)
}

/** 只读态的一格值（gcode 显示首行，避免把整段多行文本铺在 132px 里） */
function roTextOf(row: CompareRow, raw: string, tr: Tr): string {
  if (row.def.field.control === 'gcode') {
    return raw.split('\n')[0] || tr('presets.cmp.empty')
  }
  return valueText(row.def, raw, tr)
}

interface Props {
  open: boolean
  density?: Density
  /** 可比较的当前预设（用户自己的预设，读得出来的 MKP 预设） */
  files: LocalPresetFile[]
  /** 回收站候选（只读来源：可对比、可采用值到当前预设，不可原地保存） */
  recovery?: RecoveryEntry[]
  /** 删除记录（墓碑）：只展示，不可选、不可对比 */
  deleted?: DeletedPresetRecord[]
  /**
   * **这一次打开要直接选中的两份**（当前预设 path 或 `recovery:<id>` / 回收站 id）——
   * 入口是右键两下选或替换结果页/回收站「对比参数」。只在打开那一下生效。
   */
  preselect?: string[]
  host?: HTMLElement | null
  onClose: () => void
  /** 保存成功后给页面一句话（走页面那条提示条） */
  onSaved: (note: string) => void
}

export default function CompareModal({
  open,
  density = 'compact',
  files,
  recovery = [],
  deleted = [],
  preselect,
  host = null,
  onClose,
  onSaved,
}: Props) {
  const tr = useT()
  const say = useText()
  /* 数据（参数名/分组名）那一册 —— 与参数页同一个工具，别在这条路上再抄一遍 */
  const locale = useLocale()
  const [picked, setPicked] = useState<string[]>([])
  const [loaded, setLoaded] = useState<Record<string, PresetParamValues>>({})
  const [draft, setDraft] = useState<Record<string, Record<string, string>>>({})
  const [registry, setRegistry] = useState<CatalogRegistry | null>(null)
  const [metaList, setMetaList] = useState<ParamMeta[]>([])
  const [busy, setBusy] = useState(false)
  /** 这张台子自己的"没成"那句话（存键，渲染时再翻） */
  const [problem, setProblem] = useState<Text | null>(null)

  /* 只读 / 按列编辑：`editCol` 正在编辑的那一列（candidate key，只可能是本地预设） */
  const [editCol, setEditCol] = useState<string | null>(null)
  /** 本地撤销栈：一次手势一条 */
  const [past, setPast] = useState<UndoEntry[][]>([])
  const [future, setFuture] = useState<UndoEntry[][]>([])
  const [query, setQuery] = useState('')
  const [onlyDiff, setOnlyDiff] = useState(false)
  const [tabId, setTabId] = useState('')
  const [expandedKey, setExpandedKey] = useState<string | null>(null)
  const [addOpen, setAddOpen] = useState(false)
  const addRef = useRef<HTMLDivElement>(null)
  /** 保存确认层：点保存先看要写哪几份、改了什么，再提交 */
  const [askSave, setAskSave] = useState(false)
  /** 另有预设开着草稿时的那一份 —— 保存前先请用户处理，不然后端按 151 拒绝 */
  const [saveConflict, setSaveConflict] = useState<PresetDraftSummary | null>(null)
  const [otherBusy, setOtherBusy] = useState(false)

  const candidates = useMemo<CompareCandidate[]>(
    () => [
      ...files.map((f) => ({
        key: f.path,
        kind: 'local' as const,
        path: f.path,
        fileName: f.fileName,
      })),
      ...recovery
        .filter((r) => r.canCompare !== false)
        .map((r) => ({
          key: `recovery:${r.id}`,
          kind: 'recovery' as const,
          path: `recovery:${r.id}`,
          recoveryId: r.id,
          fileName: r.fileName,
        })),
    ],
    [files, recovery],
  )
  const candidateOf = useCallback(
    (key: string) => candidates.find((c) => c.key === key),
    [candidates],
  )
  const isLocal = useCallback(
    (key: string) => candidateOf(key)?.kind === 'local',
    [candidateOf],
  )
  const nameOf = useCallback(
    (key: string) =>
      candidateOf(key)?.fileName ??
      candidates.find((c) => c.path === key)?.fileName ??
      key.split('/').pop() ??
      key,
    [candidateOf, candidates],
  )
  const normalizeKey = useCallback(
    (raw: string): string | undefined => {
      const hit = candidates.find(
        (c) => c.key === raw || c.path === raw || c.recoveryId === raw,
      )
      return hit?.key
    },
    [candidates],
  )

  /* 换过数据源 ⇒ 注册表（字段中文名 / 分组名）按新目录重读，见下面那条 effect */
  const sourceRevision = useSourceRevision()
  const catalogRevision = useCatalogRevision()

  /* 打开时读一次注册表与字段元信息（与参数页同一份来源） */
  useEffect(() => {
    if (!open) return
    let alive = true
    /* 换源代次只当"该重读"的开关 —— 值本身不参与这一趟计算 */
    void sourceRevision
    void catalogRevision
    void Promise.all([api.getRuntimeCatalog(), api.getParamMeta()]).then(
      ([c, metas]) => {
        if (!alive) return
        setRegistry(c.registry)
        setMetaList(metas)
      },
      () => {
        if (alive) setProblem(msg('presets.cmp.registryFailed'))
      },
    )
    return () => {
      alive = false
    }
  }, [open, sourceRevision, catalogRevision])

  /*
   * 关掉就收回编辑态与小开关。**草稿的清理在下面「打开那一下」**（`justOpened` 的 first
   * 分支）—— 两处合起来的结果：**下次打开是一台干净的只读台**。
   */
  useEffect(() => {
    if (open) return
    setEditCol(null)
    setPast([])
    setFuture([])
    setQuery('')
    setOnlyDiff(false)
    setTabId('')
    setExpandedKey(null)
    setAddOpen(false)
    setAskSave(false)
    setSaveConflict(null)
    setOtherBusy(false)
  }, [open])

  /*
   * 每次打开：优先用右键带进来的那两份（`preselect`），没有就默认选前两份。
   * `justOpened` 认「打开的那一下」——之后用户自己增删列，不被它顶掉。
   */
  const justOpened = useRef(false)
  useEffect(() => {
    if (!open) {
      justOpened.current = false
      return
    }
    const first = !justOpened.current
    justOpened.current = true
    setProblem(null)
    if (first) {
      setDraft({})
      setEditCol(null)
      setPast([])
      setFuture([])
      setQuery('')
      setOnlyDiff(false)
      setTabId('')
      setExpandedKey(null)
      setAskSave(false)
      setSaveConflict(null)
    }
    setPicked((cur) => {
      if (first) {
        const want = Array.from(
          new Set(
            (preselect ?? [])
              .map(normalizeKey)
              .filter((p): p is string => p !== undefined),
          ),
        ).slice(0, MAX_PICKED)
        if (want.length > 0) {
          /* 只预选了一份（单一入口点开）时，自动补上另一份本地/回收站候选 */
          const filled = [...want]
          for (const c of candidates) {
            if (filled.length >= 2) break
            if (!filled.includes(c.key)) filled.push(c.key)
          }
          if (filled.length >= 2) return filled
        }
      }
      const alive = cur.filter((p) => candidateOf(p) !== undefined)
      if (alive.length >= 2) return alive
      return candidates.slice(0, Math.min(2, MAX_PICKED)).map((c) => c.key)
    })
  }, [open, candidates, candidateOf, normalizeKey, preselect])

  /* 字段模型：catalog registry + 元信息按当前语言摊开 */
  const model = useMemo(
    () => (registry === null ? null : buildCompareModel(registry, metaList, locale)),
    [registry, metaList, locale],
  )

  const loadCandidate = useCallback(
    (key: string): Promise<PresetParamValues> => {
      const c = candidateOf(key)
      if (c?.kind === 'recovery' && c.recoveryId !== undefined) {
        return api.readRecoveryParams(c.recoveryId).then(
          (v) => ({ ...v, path: key, fileName: c.fileName }),
          (e: unknown): PresetParamValues => ({
            path: key,
            fileName: c.fileName,
            values: {},
            problem: errorText(e),
          }),
        )
      }
      return api.readPresetParams(c?.path ?? key).then(
        (v) => ({ ...v, path: key, fileName: nameOf(key) }),
        (e: unknown): PresetParamValues => ({
          path: key,
          fileName: nameOf(key),
          values: {},
          problem: errorText(e),
        }),
      )
    },
    [candidateOf, nameOf],
  )

  /* 选中的每一列各读一次参数（回收站走只读命令；读不出来照实存 problem） */
  useEffect(() => {
    if (!open) return
    const missing = picked.filter((p) => loaded[p] === undefined)
    if (missing.length === 0) return
    let alive = true
    void Promise.all(missing.map(loadCandidate)).then((got) => {
      if (!alive) return
      setLoaded((cur) => {
        const next = { ...cur }
        for (const v of got) next[v.path] = v
        return next
      })
    })
    return () => {
      alive = false
    }
  }, [open, picked, loaded, loadCandidate])

  /* 点弹层外面收「加一份对比」的菜单 */
  useEffect(() => {
    if (!addOpen) return
    const onDown = (e: MouseEvent) => {
      if (addRef.current !== null && !addRef.current.contains(e.target as Node)) setAddOpen(false)
    }
    document.addEventListener('mousedown', onDown)
    return () => document.removeEventListener('mousedown', onDown)
  }, [addOpen])

  /* 移出或不再是本地列时，退出那一列的编辑 */
  useEffect(() => {
    if (editCol === null) return
    if (!picked.includes(editCol) || !isLocal(editCol)) setEditCol(null)
  }, [picked, editCol, isLocal])

  const valueAt = useCallback(
    (path: string, key: string): string | undefined =>
      draft[path]?.[key] ?? loaded[path]?.values[key],
    [draft, loaded],
  )

  const dirtyOf = useCallback((key: string) => Object.keys(draft[key] ?? {}).length, [draft])

  const dirtyTotal = picked.reduce((n, p) => n + (isLocal(p) ? dirtyOf(p) : 0), 0)
  const localPicked = picked.some((p) => isLocal(p))
  const saveTargets = useMemo(
    () => picked.filter((p) => isLocal(p) && dirtyOf(p) > 0),
    [picked, isLocal, dirtyOf],
  )
  const rowByKey = useMemo(() => {
    const map = new Map<string, CompareRow>()
    for (const row of model?.rows ?? []) map.set(row.key, row)
    return map
  }, [model])

  const allTabs = useMemo(
    () => (model === null ? [] : tabsForQuery(model, query, picked, valueAt)),
    [model, query, picked, valueAt],
  )
  /*
   * 没搜索时把当前这几列里一条参数都没有的分类收掉（机型专属分类在跨机型对比里
   * 常常整类为空）；搜索时保留全部，免得按分类切换时胶囊跟着消失。
   */
  const tabs = useMemo(() => {
    if (query.trim() !== '') return allTabs
    const nonEmpty = allTabs.filter((t) => t.count > 0)
    return nonEmpty.length > 0 ? nonEmpty : allTabs.slice(0, 1)
  }, [allTabs, query])
  const dirtyTabs = useMemo(
    () => (model === null ? new Set<string>() : dirtyTabsOf(model, draft)),
    [model, draft],
  )
  const diffKeys = useMemo(
    () => (model === null ? new Set<string>() : diffKeysOf(model, picked, valueAt)),
    [model, picked, valueAt],
  )
  const diffCount = diffKeys.size
  const currentTab = useMemo(() => {
    if (tabs.length === 0) return ''
    if (tabs.some((t) => t.id === tabId)) return tabId
    return tabs[0]?.id ?? ''
  }, [tabs, tabId])
  const filtered = useMemo(
    () =>
      model === null
        ? { sections: [], crossTab: false }
        : filterCompareSections(model, {
            query,
            onlyDiff,
            tabId: currentTab,
            picked,
            valueAt,
            diffKeys,
          }),
    [model, query, onlyDiff, currentTab, picked, valueAt, diffKeys],
  )

  /* ---------- 列的增删（候选只在弹层里出现） ---------- */

  const removePick = (key: string) => {
    if (picked.length <= 2) return
    setPicked((cur) => cur.filter((p) => p !== key))
    setDraft((cur) => {
      if (!(key in cur)) return cur
      const next = { ...cur }
      delete next[key]
      return next
    })
    const clearPath = (stack: UndoEntry[][]) =>
      stack
        .map((batch) => batch.filter((entry) => entry.path !== key))
        .filter((batch) => batch.length > 0)
    setPast(clearPath)
    setFuture(clearPath)
    if (editCol === key) setEditCol(null)
  }

  const availableCandidates = candidates.filter((c) => !picked.includes(c.key))

  const addPick = (key: string) => {
    setProblem(null)
    setPicked((cur) => (cur.length >= MAX_PICKED || cur.includes(key) ? cur : [...cur, key]))
    setAddOpen(false)
  }

  /* ---------- 改值（按列编辑） + 本地撤销/重做 ---------- */

  const pushUndo = (batch: UndoEntry[]) => {
    setPast((p) => [...p, batch])
    setFuture([])
  }

  const startEdit = (key: string) => {
    if (!isLocal(key)) return
    setEditCol(key)
  }

  /** 值又回到盘上那份就撤掉这一格：撤销/改回去不该留一条看不出差别的「改动」 */
  const putCell = (
    cur: Record<string, Record<string, string>>,
    path: string,
    paramKey: string,
    value: string | undefined,
  ) => {
    const cell = { ...(cur[path] ?? {}) }
    if (value === undefined || value === loaded[path]?.values[paramKey]) delete cell[paramKey]
    else cell[paramKey] = value
    const next = { ...cur }
    if (Object.keys(cell).length === 0) delete next[path]
    else next[path] = cell
    return next
  }

  const edit = (key: string, paramKey: string, next: string) => {
    if (!isLocal(key)) return
    const before = valueAt(key, paramKey)
    if (before === next) return
    setDraft((cur) => putCell(cur, key, paramKey, next))
    pushUndo([{ path: key, key: paramKey, before, after: next }])
  }

  /** **采用此值**：把来源列这一格复制到当前正在编辑的本地列 */
  const adopt = (fromPath: string, paramKey: string, value: string) => {
    const target = editCol
    if (target === null || target === fromPath || !isLocal(target)) return
    if (!picked.includes(fromPath) || !picked.includes(target)) return
    if (loaded[target]?.values[paramKey] === undefined) return
    const before = valueAt(target, paramKey)
    if (before === value) return
    setDraft((cur) => putCell(cur, target, paramKey, value))
    pushUndo([{ path: target, key: paramKey, before, after: value }])
  }

  const undo = () => {
    const entry = past[past.length - 1]
    if (entry === undefined) return
    setDraft((cur) => {
      let next = cur
      for (const { path, key, before } of entry) next = putCell(next, path, key, before)
      return next
    })
    setPast((p) => p.slice(0, -1))
    setFuture((f) => [...f, entry])
  }

  const redo = () => {
    const entry = future[future.length - 1]
    if (entry === undefined) return
    setDraft((cur) => {
      let next = cur
      for (const { path, key, after } of entry) next = putCell(next, path, key, after)
      return next
    })
    setFuture((f) => f.slice(0, -1))
    setPast((p) => [...p, entry])
  }

  const reloadPicked = useCallback(async () => {
    const again = await Promise.all(
      picked.map((key) =>
        loadCandidate(key).catch(
          (): PresetParamValues => ({
            path: key,
            fileName: nameOf(key),
            values: {},
            problem: t('presets.cmp.savedReloadFailed'),
          }),
        ),
      ),
    )
    setLoaded((cur) => {
      const next = { ...cur }
      for (const v of again) next[v.path] = v
      return next
    })
  }, [picked, loadCandidate, nameOf])

  /**
   * 只认**这张台子上摆着的**那几份：别处开着的草稿与本台无关，不拿来讲。
   * 干净草稿没有可丢的改动；要写的那一份后端会复用，也不算冲突。
   */
  const conflictOf = useCallback(
    (sum: PresetDraftSummary | null): PresetDraftSummary | null => {
      if (sum === null || !draftShowsUnsaved(draftViewOf(sum))) return null
      const of = (p: string) =>
        candidateOf(p)?.path === sum.path || nameOf(p) === sum.sourceFileName
      return picked.some(of) && !saveTargets.some(of) ? sum : null
    },
    [picked, saveTargets, candidateOf, nameOf],
  )

  /** 点保存先开确认层：同时问清有没有别的草稿挡着这次写回 */
  const beginSave = () => {
    if (saveTargets.length === 0 || busy) return
    setProblem(null)
    void api.getPresetDraftSummary().then(
      (sum) => {
        setSaveConflict(conflictOf(sum))
        setAskSave(true)
      },
      (e: unknown) => {
        /* 读不到有没有别的草稿挡路 ⇒ 不往下走：不能拿读失败当"没有冲突"去覆盖别的草稿 */
        setSaveConflict(null)
        setAskSave(false)
        setProblem(msg('presets.cmp.conflictFailed', { detail: errorText(e) }))
      },
    )
  }

  /** 在确认层里先处理挡路的那一份草稿，再回来存这次的 */
  const resolveConflict = (how: 'save' | 'discard') => {
    const target = saveConflict
    if (target === null || otherBusy || busy) return
    setOtherBusy(true)
    setProblem(null)
    void (async () => {
      const err = await (how === 'save' ? api.commitPresetDraft() : api.discardPresetDraft()).then(
        () => null,
        (e: unknown) => errorText(e),
      )
      if (err !== null) {
        setProblem(msg('presets.cmp.conflictFailed', { detail: err }))
      } else {
        onSaved(
          t(
            how === 'save' ? 'presets.cmp.savedOther' : 'presets.cmp.discardedOther',
            { name: target.sourceFileName },
          ),
        )
        await reloadPicked()
        try {
          const sum = await api.getPresetDraftSummary()
          setSaveConflict(conflictOf(sum))
        } catch (e: unknown) {
          /* 处理完挡路草稿后重新核对失败：关掉确认层并报原因，不让它当作"无冲突"放行 */
          setAskSave(false)
          setProblem(msg('presets.cmp.conflictFailed', { detail: errorText(e) }))
        }
      }
      setOtherBusy(false)
    })()
  }

  const save = () => {
    const targets = saveTargets
    if (targets.length === 0) return
    setBusy(true)
    setProblem(null)
    void (async () => {
      const failed: string[] = []
      for (const key of targets) {
        const candidate = candidateOf(key)
        if (candidate?.kind !== 'local') continue
        const edits: ParamEdit[] = Object.entries(draft[key] ?? {}).map(([paramKey, value]) => ({
          paramKey,
          value,
        }))
        const err = await api.savePresetParams(candidate.path, edits).then(
          () => null,
          (e: unknown) => errorText(e),
        )
        if (err !== null) failed.push(`${nameOf(key)}：${err}`)
      }
      /* 写完**重读那几列**（与别处同一条规矩：界面显示的必须是盘上那份的真实读数） */
      await reloadPicked()
      setBusy(false)
      if (failed.length === 0) {
        setDraft({})
        setPast([])
        setFuture([])
        setEditCol(null)
        onSaved(
          t('presets.cmp.savedOk', {
            names: targets.map(nameOf).join(t('presets.cmp.savedSep')),
          }),
        )
        onClose()
      } else {
        setProblem(
          msg('presets.cmp.savedFailed', {
            count: failed.length,
            names: failed.join(t('presets.cmp.savedFailSep')),
          }),
        )
      }
    })()
  }

  const discardAndExit = () => {
    setDraft({})
    setPast([])
    setFuture([])
    setEditCol(null)
  }

  /* ---------- 渲染 ---------- */

  const subtitle =
    picked.length > 0 ? picked.map(nameOf).join(tr('presets.cmp.nameJoin')) : undefined

  const columnProblems: string[] = []
  for (const path of picked) {
    const prob = loaded[path]?.problem
    if (prob !== undefined && prob !== null && prob !== '') {
      columnProblems.push(tr('presets.cmp.readFailed', { name: nameOf(path), detail: prob }))
    }
  }

  const body =
    model === null ? (
      <div className={s.stateWrap}>
        {problem !== null ? (
          <p className={s.problem}>{say(problem)}</p>
        ) : (
          <p className={s.loading}>{tr('params.loadingPack')}</p>
        )}
      </div>
    ) : picked.length < 2 ? (
      <div className={s.stateWrap}>
        <p className={s.note}>{tr('presets.cmp.needTwo')}</p>
      </div>
    ) : (
      <>
        <div className={s.bar}>
          <CategoryPills
            tabs={tabs}
            current={currentTab}
            dirty={dirtyTabs}
            onSelect={setTabId}
          />
          <div className={s.barRight}>
            <button
              type="button"
              className={onlyDiff ? `${s.diffPill} ${s.on}` : s.diffPill}
              aria-pressed={onlyDiff}
              data-tip={tr('presets.cmp.onlyDiffTitle')}
              data-debug-id="presets.compare.onlydiff"
              onClick={() => setOnlyDiff((v) => !v)}
            >
              {tr('presets.cmp.onlyDiff')} <b>{diffCount}</b>
            </button>
            <div className={s.addWrap} ref={addRef}>
              <button
                type="button"
                className={s.addBtn}
                data-debug-id="presets.compare.add"
                disabled={
                  !canOpenComparePicker(
                    picked.length,
                    availableCandidates.length,
                    deleted.length,
                    MAX_PICKED,
                  )
                }
                data-tip={
                  picked.length >= MAX_PICKED
                    ? tr('presets.cmp.maxPicked')
                    : tr('presets.cmp.addPick')
                }
                onClick={() => setAddOpen((v) => !v)}
              >
                {tr('presets.cmp.add')}
              </button>
              {addOpen && (
                <div className={s.addMenu}>
                  {(() => {
                    const localCands = availableCandidates.filter((c) => c.kind === 'local')
                    const recoveryCands = availableCandidates.filter((c) => c.kind === 'recovery')
                    return (
                      <>
                        {localCands.length > 0 && (
                          <div className={s.addGroup}>{tr('presets.cmp.source.current')}</div>
                        )}
                        {localCands.map((c) => (
                          <button key={c.key} type="button" onClick={() => addPick(c.key)}>
                            <i className={s.dot} style={{ background: COL_COLORS[0] }} />
                            <span>{c.fileName}</span>
                          </button>
                        ))}
                        {recoveryCands.length > 0 && (
                          <div className={s.addGroup}>{tr('presets.cmp.source.recovery')}</div>
                        )}
                        {recoveryCands.map((c) => (
                          <button key={c.key} type="button" onClick={() => addPick(c.key)}>
                            <i className={s.dot} style={{ background: '#f59e0b' }} />
                            <span>
                              {c.fileName} · {tr('presets.cmp.source.recovery')}
                            </span>
                          </button>
                        ))}
                        {availableCandidates.length === 0 && deleted.length === 0 && (
                          <button type="button" disabled>
                            <span>{tr('presets.cmp.noMore')}</span>
                          </button>
                        )}
                        {deleted.length > 0 && (
                          <div className={s.addGroup}>{tr('presets.cmp.source.deleted')}</div>
                        )}
                        {deleted.map((d) => (
                          <button
                            key={d.id}
                            type="button"
                            className={s.addDeleted}
                            disabled
                            title={tr('presets.cmp.source.deletedHint')}
                          >
                            <span className={s.addDeletedName}>{d.name}</span>
                            <span>{tr('presets.cmp.source.deletedHint')}</span>
                          </button>
                        ))}
                      </>
                    )
                  })()}
                </div>
              )}
            </div>
            <div className={s.searchSlot}>
              <SearchField value={query} density={density} onChange={setQuery} />
            </div>
          </div>
        </div>

        {(problem !== null || columnProblems.length > 0) && (
          <div className={s.problems}>
            {problem !== null && <p className={s.problem}>{say(problem)}</p>}
            {columnProblems.map((line, i) => (
              <p key={i} className={s.problem}>
                {line}
              </p>
            ))}
          </div>
        )}

        <div className={s.colHead}>
          <div className={s.colHeadInner}>
            <div className={s.colCaps}>
              {picked.map((path, i) => (
                <span key={path} className={s.fileCap}>
                  <i
                    className={s.dot}
                    style={{
                      background:
                        candidateOf(path)?.kind === 'recovery' ? '#f59e0b' : COL_COLORS[i],
                    }}
                  />
                  <span className={s.fileName} data-tip={nameOf(path)}>
                    {nameOf(path)}
                    {candidateOf(path)?.kind === 'recovery'
                      ? ` · ${tr('presets.cmp.source.recovery')}`
                      : ''}
                  </span>
                  {picked.length > 2 && (
                    <button
                      type="button"
                      className={s.fileRem}
                      aria-label={tr('presets.cmp.removeTitle')}
                      data-tip={tr('presets.cmp.removeTitle')}
                      data-debug-id="presets.compare.removecolumn"
                      onClick={() => removePick(path)}
                    >
                      <Icon name="close" size={11} />
                    </button>
                  )}
                </span>
              ))}
            </div>
          </div>
        </div>

        <div className={s.body}>
          {filtered.sections.length === 0 ? (
            <p className={s.emptyText}>{tr('params.noMatch')}</p>
          ) : (
            filtered.sections.map((sec) => (
              <section key={sec.id} className={s.card}>
                <h3 className={s.cardTitle}>
                  <Highlight text={sec.label} query={query} />
                  {filtered.crossTab && <span className={s.cardTab}>{sec.tabLabel}</span>}
                </h3>
                <div className={s.cardBody}>
                  {sec.rows.map((row) => {
                    const differs = diffKeys.has(row.key)
                    const expanded = expandedKey === row.key
                    const valueType = row.def.meta?.valueType ?? 'string'
                    return (
                      <div
                        key={row.key}
                        className={s.rowWrap}
                        data-key={row.key}
                        data-diff={differs || undefined}
                        data-open={expanded || undefined}
                        data-dep={row.def.deprecated || undefined}
                      >
                        <div className={s.row}>
                          <button
                            type="button"
                            className={s.left}
                            aria-expanded={expanded}
                            onClick={(e) => {
                              const sel = window.getSelection()
                              if (
                                sel !== null &&
                                !sel.isCollapsed &&
                                sel.anchorNode !== null &&
                                e.currentTarget.contains(sel.anchorNode)
                              ) {
                                return
                              }
                              setExpandedKey((cur) => (cur === row.key ? null : row.key))
                            }}
                          >
                            <span className={s.labelWrap}>
                              <span className={s.head}>
                                <span className={s.label}>
                                  <Highlight text={row.def.label} query={query} />
                                </span>
                                <Tip
                                  text={
                                    row.def.desc === ''
                                      ? tr('params.rowTitle')
                                      : row.def.desc
                                  }
                                  decorative
                                />
                              </span>
                            </span>
                          </button>
                          <div className={s.values}>
                            {picked.map((path) => {
                              const value = valueAt(path, row.key)
                              const editing = editCol === path && isLocal(path)
                              const roBody =
                                row.def.field.control === 'gcode' ? (
                                  <>
                                    <span className={s.roText}>
                                      {value !== undefined ? roTextOf(row, value, tr) : ''}
                                    </span>
                                    {value !== undefined && value.includes('\n') && (
                                      <span className={s.ellipsis}>…</span>
                                    )}
                                  </>
                                ) : (
                                  <span className={s.roText}>
                                    {value !== undefined ? roTextOf(row, value, tr) : ''}
                                  </span>
                                )
                              const adoptValue =
                                editCol !== null &&
                                editCol !== path &&
                                differs &&
                                value !== undefined &&
                                isLocal(editCol) &&
                                loaded[editCol]?.values[row.key] !== undefined
                                  ? value
                                  : undefined
                              return (
                                <div key={path} className={s.slot}>
                                  {adoptValue !== undefined && (
                                    <button
                                      type="button"
                                      className={s.adopt}
                                      data-debug-id="presets.compare.adopt"
                                      data-tip={tr('presets.cmp.adoptFrom', {
                                        name: nameOf(path),
                                      })}
                                      onClick={() => adopt(path, row.key, adoptValue)}
                                    >
                                      {tr('presets.cmp.adopt')}
                                    </button>
                                  )}
                                  {value === undefined ? (
                                    <span className={s.absent}>{tr('presets.cmp.na')}</span>
                                  ) : editing ? (
                                    row.def.field.control === 'gcode' ? (
                                      <textarea
                                        className={s.gcodeArea}
                                        value={value}
                                        rows={Math.min(
                                          4,
                                          Math.max(2, value.split('\n').length),
                                        )}
                                        spellCheck={false}
                                        aria-label={row.def.label}
                                        onChange={(e) => edit(path, row.key, e.target.value)}
                                      />
                                    ) : (
                                      <span className={s.editable}>
                                        <FieldControl
                                          field={row.def.field}
                                          raw={value}
                                          form={
                                            row.def.field.control === 'text' ? 'row' : 'cell'
                                          }
                                          onChange={(next) => edit(path, row.key, next)}
                                        />
                                      </span>
                                    )
                                  ) : isLocal(path) ? (
                                    <button
                                      type="button"
                                      className={s.roVal}
                                      data-diff={differs || undefined}
                                      aria-label={tr('presets.cmp.editColumnTip')}
                                      onClick={() => startEdit(path)}
                                    >
                                      {roBody}
                                    </button>
                                  ) : (
                                    <span
                                      className={s.roVal}
                                      data-static=""
                                      data-diff={differs || undefined}
                                    >
                                      {roBody}
                                    </span>
                                  )}
                                </div>
                              )
                            })}
                          </div>
                        </div>
                        {expanded && (
                          <dl className={s.detail}>
                            <dt className={s.dt}>{tr('params.row.dt.desc')}</dt>
                            <dd className={s.dd}>
                              <Highlight
                                text={
                                  row.def.desc === '' ? tr('params.row.noDesc') : row.def.desc
                                }
                                query={query}
                              />
                            </dd>
                            <dt className={s.dt}>{tr('params.row.dt.range')}</dt>
                            <dd className={s.dd}>
                              <Highlight text={choicesTextOf(row.def, tr)} query={query} />
                            </dd>
                            <dt className={s.dt}>{tr('params.row.dt.type')}</dt>
                            <dd className={s.dd}>
                              {tr(TYPE_TEXT[valueType])}
                              <span className={s.typeKey}> {valueType}</span>
                            </dd>
                            {row.def.meta?.showWhen !== undefined && (
                              <>
                                <dt className={s.dt}>{tr('params.row.dt.showWhen')}</dt>
                                <dd className={s.dd}>
                                  {tr('params.row.showWhen', {
                                    key: row.def.meta.showWhen.key,
                                    op: OP_TEXT[row.def.meta.showWhen.op],
                                    value: String(row.def.meta.showWhen.value),
                                  })}
                                </dd>
                              </>
                            )}
                            <dt className={s.dt}>{tr('params.row.dt.field')}</dt>
                            <dd className={s.ddKey}>
                              <Highlight
                                text={row.def.meta?.tomlKey ?? row.key}
                                query={query}
                              />
                            </dd>
                          </dl>
                        )}
                      </div>
                    )
                  })}
                </div>
              </section>
            ))
          )}
        </div>

        <footer className={s.foot}>
          <div className={s.footLeft}>
            {editCol === null ? (
              <span
                className={s.state}
                data-tip={!localPicked ? tr('presets.cmp.recoveryReadonly') : undefined}
              >
                {localPicked
                  ? tr('presets.cmp.readonlyNote')
                  : tr('presets.cmp.recoveryReadonly')}
              </span>
            ) : (
              <span className={s.state}>
                {dirtyTotal === 0
                  ? tr('presets.cmp.noDirty')
                  : tr('presets.cmp.dirtyCount', { count: dirtyTotal })}
                {' · '}
                {tr('presets.cmp.editingFile', { name: nameOf(editCol) })}
              </span>
            )}
          </div>
          {editCol !== null && (
            <div className={s.footRight}>
              <button
                type="button"
                className={s.iconBtn}
                disabled={past.length === 0 || busy}
                data-tip={tr('presets.cmp.undoTitle')}
                aria-label={tr('presets.cmp.undo')}
                data-debug-id="presets.compare.undo"
                onClick={undo}
              >
                <Icon name="undo" size={15} />
              </button>
              <button
                type="button"
                className={s.iconBtn}
                disabled={future.length === 0 || busy}
                data-tip={tr('presets.cmp.redo')}
                aria-label={tr('presets.cmp.redo')}
                data-debug-id="presets.compare.redo"
                onClick={redo}
              >
                <Icon name="redo" size={15} />
              </button>
              <button
                type="button"
                className={s.textBtn}
                disabled={busy}
                data-tip={tr(EDIT_TEXT.exitTitle)}
                data-debug-id="presets.compare.discard"
                onClick={discardAndExit}
              >
                {tr(EDIT_TEXT.exitMode)}
              </button>
              <button
                type="button"
                className={s.primary}
                data-debug-id="presets.compare.save"
                onClick={beginSave}
                disabled={busy || dirtyTotal === 0}
              >
                {busy ? tr('presets.cmp.saving') : tr('presets.cmp.save')}
              </button>
            </div>
          )}
        </footer>
      </>
    )

  const saveGroups = saveTargets.map((path) => ({
    path,
    name: nameOf(path),
    items: Object.entries(draft[path] ?? {}).map(([key, value]) => {
      const row = rowByKey.get(key)
      const from = loaded[path]?.values[key]
      return {
        key,
        label: row?.def.label ?? key,
        from: row !== undefined ? roTextOf(row, from, tr) : (from ?? tr('presets.cmp.na')),
        to: row !== undefined ? roTextOf(row, value, tr) : value,
      }
    }),
  }))

  return (
    <Modal
      open={open}
      title={tr('presets.cmp.title')}
      subtitle={subtitle}
      size="full"
      bodyFill
      host={host}
      /* 框里有没保存的改动 —— 手滑点一下遮罩不该把关掉变成丢东西 */
      closeOnScrim={false}
      closeTitle={dirtyTotal === 0 ? tr('presets.cmp.closeClean') : tr('presets.cmp.closeDirty')}
      onClose={onClose}
    >
      <FieldLayer>
        <div className={s.page} data-density={density}>
          {body}
          {askSave && (
            <div className={s.sheetScrim} role="presentation" onClick={() => setAskSave(false)}>
              <div
                className={s.sheet}
                role="dialog"
                aria-label={t('params.save.aria')}
                onClick={(e) => e.stopPropagation()}
              >
                <h3 className={s.sheetTitle}>{tr('params.save.title')}</h3>
                <p className={s.sheetText}>
                  {tr('presets.cmp.saveLead', { files: saveTargets.length, count: dirtyTotal })}
                </p>
                {saveConflict !== null && (
                  <div className={s.sheetConflict} role="alert">
                    <p className={s.conflictLead}>{tr('presets.cmp.saveConflict')}</p>
                    <p className={s.conflictName}>{saveConflict.sourceFileName}</p>
                    <div className={s.conflictActs}>
                      <button
                        type="button"
                        className={s.sheetGhost}
                        disabled={otherBusy || busy}
                        onClick={() => resolveConflict('save')}
                      >
                        {tr('presets.cmp.saveOther')}
                      </button>
                      <button
                        type="button"
                        className={s.sheetGhost}
                        disabled={otherBusy || busy}
                        onClick={() => resolveConflict('discard')}
                      >
                        {tr('presets.cmp.discardOther')}
                      </button>
                    </div>
                  </div>
                )}
                {saveGroups.map((g) => (
                  <div key={g.path} className={s.sheetGroup}>
                    <div className={s.sheetFileName} title={g.name}>
                      {g.name}
                    </div>
                    <ul className={s.changeList}>
                      {g.items.slice(0, MAX_CONFIRM_ITEMS).map((it) => (
                        <li key={it.key} className={s.changeItem}>
                          <span className={s.changeLabel}>{it.label}</span>
                          <span className={s.changeArrow}>
                            {it.from} → {it.to}
                          </span>
                        </li>
                      ))}
                      {g.items.length > MAX_CONFIRM_ITEMS && (
                        <li className={s.changeMore}>
                          {tr('params.save.more', { count: g.items.length - MAX_CONFIRM_ITEMS })}
                        </li>
                      )}
                    </ul>
                  </div>
                ))}
                <div className={s.sheetFoot}>
                  <button
                    type="button"
                    className={s.sheetGhost}
                    onClick={() => setAskSave(false)}
                  >
                    {tr('common.cancel')}
                  </button>
                  <button
                    type="button"
                    className={s.primary}
                    disabled={saveConflict !== null || otherBusy || busy}
                    data-debug-id="presets.compare.confirmsave"
                    onClick={() => {
                      setAskSave(false)
                      save()
                    }}
                  >
                    {tr('params.save.confirm')}
                  </button>
                </div>
              </div>
            </div>
          )}
        </div>
      </FieldLayer>
    </Modal>
  )
}
