/*
 * 选中一份预设 → 解继承链 → 算基准 → 出 values / 改动清单 / 条件显隐。
 *
 * # 这一层为什么独立出来
 *
 * 取数（useBbsData）关心的是「文件在哪、拿到没有」；这一层关心的是
 * 「**这一份**预设摊开来是什么样」。两件事的生命周期不同：换预设只重算这一层，
 * 清单与元数据一动不动。
 *
 * # 三条不能改的口径
 *
 *   1. **选系统预设时不该有任何橙色。** 它自己就是基准 —— 链从它自己起算，
 *      userDoc 只留身份字段（META_ONLY）。这与 BBS 一致（BBS 的 diff 参照是父预设，
 *      选中系统预设时参照就是它本身）。
 *   2. **用户 / 导入的预设从 `inherits` 起算链。** 它只存「相对父预设改了哪几项」。
 *   3. **改值只在内存里。** 这一页没有写盘的口子，刷新即还原 —— 上游也是这样。
 *      `baseDoc` 是刚载入的原样、`userDoc` 是可改的那份，「全部还原」就是把前者克隆回去。
 */

import { useCallback, useEffect, useMemo, useState } from 'react'
import { msg, useT, type Text } from '../../i18n'
import { mergeChain, norm, resolvePreset, variantIndex } from './bbsMerge'
import type { VariantPick } from './bbsMerge'
import { inPickSource, resolveTarget } from './bbsSource'
import type { BbsPickSource } from './bbsSource'
import { illegalSupportStyle, styleFixNote } from './bbsSupportStyle'
import { evalToggles } from './bbsToggleRules'
import type { BbsData } from './useBbsData'
import type {
  BbsPresetDoc,
  BbsPresetItem,
  BbsScope,
  BbsToggle,
  BbsValue,
  BbsValues,
} from './bbsTypes'

/** 开页先选哪一份：优先那份 A1M 测试（试验场那份样例用户预设，本机用户目录里也有同名一份），
   否则第一份「我们自己的或你自己的」（`mkp` / `imported` / `user`），再否则第一份系统预设 */
const SAMPLE_NAME = '0.20mm Standard @BBL A1M 测试'

/**
 * 在**这一档的池子**里挑默认那一份。
 *
 * 传进来的必须是过滤过的池子（不是全量清单）：挑出来的那份若不在当前列表里，
 * 列表里就没有任何一项是高亮的 —— 人会以为自己看的是另一份预设。
 * `scope !== 'system'` 一并把 `mkp` 与 `imported` 算作"第一优先"。
 */
function pickInitial(pool: BbsPresetItem[]): string | null {
  const own = pool.filter((p) => p.scope !== 'system' && p.selectable)
  const hit = own.find((p) => p.name === SAMPLE_NAME) || own[0]
  if (hit) return hit.key
  const sys = pool.find((p) => p.scope === 'system' && p.selectable)
  return sys ? sys.key : null
}

/* 系统预设自己就是基准：只留身份字段，参数集合视为空 → 一行橙色都不该有 */
function metaOnly(doc: BbsPresetDoc): BbsPresetDoc {
  return {
    name: doc.name,
    inherits: doc.inherits,
    from: doc.from,
    print_extruder_variant: doc.print_extruder_variant,
    print_extruder_id: doc.print_extruder_id,
  }
}

/** 顺 inherits 往上走，返回「链底 → 链顶」的名字。看清单不看文档，所以不用等 fetch */
function chainNamesOf(
  startName: string | null | undefined,
  byName: Map<string, BbsPresetItem>,
  maxDepth = 12,
): { names: string[]; missing: string[]; looped: boolean } {
  const names: string[] = []
  const seen = new Set<string>()
  const missing: string[] = []
  let cur: string | null | undefined = startName
  let looped = false
  while (cur) {
    if (seen.has(cur)) { looped = true; break }
    seen.add(cur)
    const e = byName.get(cur)
    if (!e) { missing.push(cur); break }
    names.unshift(cur)
    if (names.length >= maxDepth) break
    cur = e.inherits || null
  }
  return { names, missing, looped }
}

export interface BbsPreset {
  currentKey: string | null
  current: BbsPresetItem | null
  scope: BbsScope | null
  /** 状态条第一格那个名字。有改动带 * */
  title: string
  pick: (key: string) => void

  chainNames: string[]
  chainTop: BbsPresetDoc | null
  variant: VariantPick

  baseline: BbsValues
  user: BbsValues
  values: BbsValues
  modifiedKeys: string[]
  unknownKeys: string[]
  toggles: Map<string, BbsToggle>

  editedKeys: Set<string>
  dirty: boolean
  /** 一句话：链缺了 / 有环 / 变体对不上 / support_style 被拉回默认 / 未登记多少项 */
  note: string
  /** 读文件失败这类真问题（存键：`msg` 或后端原话） */
  error: Text

  setValue: (key: string, value: BbsValue) => void
  resetKey: (key: string) => void
  revertAll: () => void
  /**
   * 正在重读这一份的那条链（「重扫本机」按下之后的那一小段）。
   * 详情栏那几格数字据此滚起来 —— 见 BbsRail 的 `refreshing`。
   */
  refreshing: boolean
  /**
   * 重扫本机时"右侧那半"：把**当前这一份**的那条链重新读一遍。
   *
   * 作者 2026-10-13：「我那边改了工艺预设保存了之后，我们这边是实时就出现了吗？」
   * —— 清单那一路由 `data.rescan` 管（新预设出现在列表里），这一路管"这一份的内容"。
   * 只在当前这条链上重读、且拉完才换（见 `loadDocs` 的 `force`），所以右侧不会先空一下。
   */
  refreshCurrent: () => Promise<void>
  /** 导入一份：进清单 +（如果能选）选中它 */
  importDoc: (fileName: string, doc: BbsPresetDoc) => void
  importError: Text
}

export function useBbsPreset(data: BbsData, source: BbsPickSource): BbsPreset {
  /* 这一屏的句子入口：钩子里产出的提示也要随语言换 */
  const tr = useT()
  const { presets, presetByName, registry, defaults, getDoc, loadDocs, docsVersion } = data

  const [currentKey, setCurrentKey] = useState<string | null>(null)
  /* 可改的那一份 + 原样那一份。null = 还没载入 */
  const [userDoc, setUserDoc] = useState<BbsPresetDoc | null>(null)
  const [baseDoc, setBaseDoc] = useState<BbsPresetDoc | null>(null)
  const [editedKeys, setEditedKeys] = useState<Set<string>>(() => new Set())
  const [error, setError] = useState<Text>('')
  const [importError, setImportError] = useState<Text>('')
  /** 切预设时丢掉的未还原改动数，要说一声 */
  const [dropped, setDropped] = useState(0)

  const current = useMemo(
    () => presets.find((p) => p.key === currentKey) ?? null,
    [presets, currentKey],
  )

  /*
   * 清单来了、或者当前那一项没了（换来源 / 重扫 / 换档）→ 落到**这一档**的默认那一份。
   *
   * 池子**空了**要落到 null，并且把上一次那份连同它的文档一起放下：
   * 不这么做的话，参数区会一边写着「一份都没有」一边照旧画着上一份的行 ——
   * 自相矛盾，而且那些行来路不正（表现上像「这一份还在」，实际是出厂默认摊出来的）。
   *
   * `source` 是池子的第一道闸（见 `inPickSource`）：切档之后原来选中的那一份不在新池子里，
   * 就会落到新档的默认那一份上 —— 而不是继续显示"列表里找不到的那一份"。
   */
  useEffect(() => {
    const pool = presets.filter((p) => inPickSource(p, source))
    if (!pool.length) {
      setCurrentKey(null)
      setUserDoc(null)
      setBaseDoc(null)
      setEditedKeys(new Set())
      setError('')
      return
    }
    if (currentKey && pool.some((p) => p.key === currentKey)) return
    setCurrentKey(pickInitial(pool))
  }, [presets, currentKey, source])

  /* 选中项变了：拉它自己 + 整条链，然后把 userDoc/baseDoc 换成新的 */
  useEffect(() => {
    if (!current) return
    if (!current.selectable) {
      setError(current.reasonKey !== undefined
        ? msg(current.reasonKey, current.reasonArgs)
        : msg('bbs.reason.namedNotSelectable', {
            name: current.name,
            reason: current.reason ?? tr('bbs.reason.notSelectable'),
          }))
      return
    }
    let alive = true
    void (async () => {
      const start = current.scope === 'system' ? current.name : (current.inherits ?? null)
      const { names } = chainNamesOf(start, presetByName)
      /* 自己那一份也要拉：系统预设的链已经含它，用户预设的不含 */
      await loadDocs(Array.from(new Set([current.name, ...names])))
      if (!alive) return
      const doc = getDoc(current.name)
      if (!doc) { setError(msg('bbs.preset.readFailed', { name: current.name })); return }
      setError('')
      setDropped(editedKeys.size)
      setBaseDoc(structuredClone(doc))
      setUserDoc(structuredClone(doc))
      setEditedKeys(new Set())
    })()
    return () => { alive = false }
    /* editedKeys 故意不进依赖：它只是用来报「丢了几处改动」，进来会把这段变成每改一次就重载 */
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [current, presetByName, loadDocs, getDoc])

  /* 链上的文档（按名字取缓存）。docsVersion 是「缓存又进货了」的信号 */
  const chain = useMemo(() => {
    if (!current) return { names: [] as string[], missing: [] as string[], looped: false }
    const start = current.scope === 'system' ? current.name : (current.inherits ?? null)
    return chainNamesOf(start, presetByName)
  }, [current, presetByName])

  const resolved = useMemo(() => {
    void docsVersion   // 缓存变了要重算
    const chainDocs = chain.names
      .map((n) => getDoc(n))
      .filter((d): d is BbsPresetDoc => Boolean(d))
    const chainMerged = mergeChain(chainDocs)
    const chainTop = chainDocs[chainDocs.length - 1] ?? null
    /* 变体登记在系统预设的 META 字段里，mergeChain 会把 META 剔掉，所以从链顶原文取 */
    const variant = variantIndex(userDoc, chainTop ?? {})
    const isSystem = current?.scope === 'system'

    const run = (doc: BbsPresetDoc | null) => resolvePreset({
      chainMerged,
      defaults,
      userDoc: doc && isSystem ? metaOnly(doc) : doc,
      registry,
      variantIdx: variant.index,
    })

    let r = run(userDoc)
    /*
     * BBS 会把「不在当前 support_type 候选集里」的 support_style 硬写回 default
     * （ConfigManipulation.cpp:658-668），所以「普通 + 有机树」这种组合在 BBS 里根本不存在。
     * 这里**不改 state**（在 useMemo 里 setState 会打成循环），而是就地拿一份改过的 doc 重算，
     * 并把原值记下来交给状态条说。系统预设是基准、不动它。
     */
    let styleFix = ''
    if (!isSystem && userDoc) {
      const bad = illegalSupportStyle(r.values, variant.index)
      if (bad) {
        styleFix = styleFixNote(bad, r.values, variant.index, tr)
        r = run({ ...userDoc, support_style: 'default' })
      }
    }

    /*
     * 条件显隐按「当前这份配置的值 + 同一个 resolveTarget 的机型结论」算：
     * 擦料塔那条规则只对 H2C/H2D/X2D 成立，判不出来就当显示。
     * 不再用第二套正则直接从 compatible_printers 抽机型。
     */
    const target = current === null ? null : resolveTarget(current, presetByName)
    const toggles = evalToggles(r.values, { printer_model: target?.printer ?? '' })

    return { ...r, chainTop, variant, toggles, styleFix }
  }, [chain.names, getDoc, docsVersion, userDoc, defaults, registry, current, presetByName, tr])

  const dirty = resolved.modifiedKeys.length > 0

  const note = useMemo(() => {
    const out: string[] = []
    /* 「读不到本机目录」不在这里说 —— 那时清单是空的、`current` 是 null，整块参数区都是空的，
       页面另有一块空态把理由说清楚（见 PageBbs）。在这儿再抄一遍只会重复。 */
    if (chain.missing.length) {
      out.push(tr('bbs.note.parentMissing', { name: chain.missing[0] ?? '' }))
    }
    if (chain.looped) out.push(tr('bbs.note.chainLoop'))
    if (resolved.variant.reason === 'not-listed') {
      out.push(
        tr('bbs.note.variantMissing', {
          want: resolved.variant.want ?? '',
          list: (resolved.variant.list ?? []).join(' / '),
        }),
      )
    }
    const n = Object.keys(resolved.user).length
    if (current?.scope !== 'system' && n > 0 && n < 5) {
      out.push(tr('bbs.note.fewParams', { count: n }))
    }
    if (resolved.unknownKeys.length) {
      out.push(tr('bbs.note.unknownKeys', { count: resolved.unknownKeys.length }))
    }
    const extruders = userDoc?.print_extruder_id
    if (Array.isArray(extruders) && extruders.length > 1) {
      out.push(
        tr('bbs.note.extruders', {
          count: extruders.length,
          index: resolved.variant.index + 1,
        }),
      )
    }
    if (dropped) out.push(tr('bbs.note.droppedEdits', { count: dropped }))
    if (resolved.styleFix) out.push(resolved.styleFix)
    return out.join(' · ')
  }, [chain.missing, chain.looped, resolved, current, userDoc, dropped, tr])

  const pick = useCallback((key: string) => {
    setCurrentKey(key)
  }, [])

  /* 写一个参数的值。数组值只写当前变体那个下标，其余元素原样留着 ——
     BBS 的多挤出头/多变体就是这么存的，整个替换会把别的变体抹掉。 */
  const setValue = useCallback((key: string, value: BbsValue) => {
    setUserDoc((prev) => {
      if (!prev) return prev
      const next: BbsPresetDoc = { ...prev }
      const cur = (prev[key] ?? undefined) as BbsValue | undefined
      if (Array.isArray(cur)) {
        const arr = [...cur]
        arr[resolved.variant.index] = value as never
        next[key] = arr
      } else {
        next[key] = value
      }
      /* Tab.cpp:2315-2320「BBS set support style to default when support type changes」：
         切支撑类型时样式无条件回默认，不是「只在非法时才回」。 */
      if (key === 'support_type') next.support_style = 'default'
      return next
    })
    setEditedKeys((prev) => {
      const s = new Set(prev)
      s.add(key)
      if (key === 'support_type') s.add('support_style')
      return s
    })
  }, [resolved.variant.index])

  /* 点 ↺：把这一项从预设里摘掉，值自然落回基准、橙色消失。
     只改内存里的副本，不写文件 —— 这一页没有写盘的口子。 */
  const resetKey = useCallback((key: string) => {
    setUserDoc((prev) => {
      if (!prev) return prev
      const next: BbsPresetDoc = {}
      for (const k of Object.keys(prev)) {
        if (k.toLowerCase() === key) continue
        next[k] = prev[k]
      }
      return next
    })
    setEditedKeys((prev) => new Set(prev).add(key))   // 摘掉一项也算改动，「还原」要能拿回来
  }, [])

  const revertAll = useCallback(() => {
    if (!baseDoc) return
    setUserDoc(structuredClone(baseDoc))
    setEditedKeys(new Set())
  }, [baseDoc])

  const [refreshing, setRefreshing] = useState(false)

  /*
   * 重读当前这一份的那条链（「重扫本机」的右侧那半）。
   *
   * 与"选中项换了"那个 effect 的区别：那条路只在**换预设**时走、而且它会先清掉
   * `userDoc/baseDoc`；这一条是"同一份，重新读一遍"，所以读到的正文要跟着换到
   * `baseDoc/userDoc` 上（否则参数区还画着旧的那份）。
   */
  const refreshCurrent = useCallback(async () => {
    if (!current) return
    const start = current.scope === 'system' ? current.name : (current.inherits ?? null)
    const { names } = chainNamesOf(start, presetByName)
    setRefreshing(true)
    try {
      await loadDocs(Array.from(new Set([current.name, ...names])), true)
      const doc = getDoc(current.name)
      if (!doc) return
      setError('')
      setBaseDoc(structuredClone(doc))
      setUserDoc(structuredClone(doc))
      setEditedKeys(new Set())
    } finally {
      setRefreshing(false)
    }
  }, [current, presetByName, loadDocs, getDoc])

  /*
   * 外部数据的边界：整份要么收下、要么拒掉，不做「部分收下」那种半吊子状态。
   *
   * ★ 2026-10-13：这颗入口**目前没有 UI 在调**了 —— 抽屉里那颗「载入随包配置」退役，
   *   我们自己的切片器配置改由页面整批读进来（走 `useBbsData` 的 `setSlicerPresets`），
   *   不再一份份手动载入。留着的理由有两条：它是「external 数据要么整份收下、要么拒掉」
   *   这条口径唯一的实现处；将来拖拽导入落地时入口还是这儿（`importError` 同理）。
   */
  const importDoc = useCallback((fileName: string, doc: BbsPresetDoc) => {
    if (!doc || typeof doc !== 'object' || Array.isArray(doc)) {
      setImportError(msg('bbs.import.notObject', { file: fileName }))
      return
    }
    const probe = resolvePreset({ userDoc: doc, registry })
    if (Object.keys(probe.user).length === 0) {
      setImportError(msg('bbs.import.noProcessParams', { file: fileName }))
      return
    }
    setImportError('')
    const key = data.addImported(fileName, doc)
    setCurrentKey(key)
  }, [registry, data])

  const title = useMemo(() => {
    const name = String(userDoc?.name ?? current?.name ?? '—')
    return `${dirty ? '* ' : ''}${name}`
  }, [userDoc, current, dirty])

  return {
    currentKey,
    current,
    scope: current?.scope ?? null,
    title,
    pick,
    chainNames: chain.names,
    chainTop: resolved.chainTop,
    variant: resolved.variant,
    baseline: resolved.baseline,
    user: resolved.user,
    values: resolved.values,
    modifiedKeys: resolved.modifiedKeys,
    unknownKeys: resolved.unknownKeys,
    toggles: resolved.toggles,
    editedKeys,
    dirty,
    note,
    error,
    setValue,
    resetKey,
    revertAll,
    refreshing,
    refreshCurrent,
    importDoc,
    importError,
  }
}

/** 变体角标 `[1/2]` 的 title 要用到它 —— 放这里免得渲染层再 import bbsMerge */
export { norm }
