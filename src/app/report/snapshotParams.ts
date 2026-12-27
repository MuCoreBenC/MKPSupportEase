/*
 * 参数快照 → 「参数页」的只读模型（2026-12-06）。
 *
 * 报告里记的那一份 `snapshot.params` 是**切片那一刻预设 TOML 读到的全量参数**
 * （注册表 key → 控件看得懂的字符串）。这里把它摊成与「修改参数」同一套形状：
 * 页签 / 分组 / 卡片 / 字段定义 —— 显示件（`ParamCard`、`CategoryPills`）原样复用，
 * 只是值来自快照、没有任何写入口。
 *
 * **以快照的键为准**：快照里有、注册表里没有的键落进「其他」卡（不许丢 ——
 * 用户来查的就是"当时那个值到底是什么"）。反过来，注册表里有、快照里没有的项不列
 * （当时那份文件里就没有这一行）。
 */

import type { CatalogParamDef, ParamMeta, ParamTab, ReportSnapshot, RuntimeCatalog } from '../../api'
import type { FieldSchema } from '../../components/field'
import type { Locale } from '../../i18n'
import { localizeParamDef, localizeTab } from '../shared/dataLabel'
import { ancestorsOf, descendantsOf } from '../params/paramTreeSearch'
import { normalizeRaw, tabsOf, testCondition } from '../params/paramRegistry'
import type { ParamDef } from '../params/useParams'
import { unitOf } from '../params/valueText'

/** 快照里的一张卡（与参数页的 `ShownCard` 同形：标题 + 字段） */
export interface SnapshotCard {
  id: string
  title: string
  /** 搜索结果里标出这张卡属于哪一类（浏览态不画） */
  subtitle?: string
  fields: ParamDef[]
}

export interface SnapshotModel {
  /** 只有快照里真有的那些分类（计数也是真有的条数） */
  tabs: ParamTab[]
  /** 某一分类下的卡片（顺序与参数页一致：按 layout.order） */
  cardsOf: (tabId: string) => SnapshotCard[]
  /** 快照里真有的参数条数（含「其他」那一卡） */
  count: number
  /** 显示值：快照里的原文（没有就是空串） */
  valueOf: (key: string) => string
  /** 条件参数现在满不满足（与参数页 `condOn` 同一条口径） */
  condOn: (cond: { key: string; op: 'eq' | 'neq' | 'gt'; value: string }) => boolean
  /** 跨分类搜索：命中项 + 同一张卡里的条件 / 受控参数（与参数页搜索同一条口径） */
  search: (query: string) => SnapshotCard[]
}

/** 定义侧的 `uiComponent` → 共用件的控件档（与 `useParams` 里那一对映射同口径） */
function controlOf(ui: string, meta: ParamMeta | undefined): FieldSchema['control'] {
  if (meta?.uiComponent === 'gcode') return 'gcode'
  if (ui === 'switch') return 'switch'
  if (ui === 'segmented' || ui === 'select') return 'choice'
  if (ui === 'gcode') return 'text'
  return 'number'
}

/** 一条注册表定义 → 参数页那一份 `ParamDef`（值不在这里，走 `valueOf`） */
function paramDefOf(rd: CatalogParamDef, meta: ParamMeta | undefined): ParamDef {
  const sectionId = meta?.sectionId ?? rd.layout.sectionId
  const unit = unitOf(rd.unit)
  return {
    key: rd.key,
    label: rd.label,
    labelEn: rd.labelEn,
    labelJa: rd.labelJa,
    labelTw: rd.labelTw,
    desc: rd.desc,
    descEn: rd.descEn,
    descJa: rd.descJa,
    descTw: rd.descTw,
    group: sectionId,
    sectionId,
    unit,
    meta,
    deprecated: rd.deprecated === true || meta?.deprecated === true,
    field: {
      key: rd.key,
      label: rd.label,
      desc: rd.desc,
      control: controlOf(rd.uiComponent, meta),
      unit,
      min: rd.min,
      max: rd.max,
      step: rd.step,
      zeroMeansAuto: meta?.zeroMeansAuto === true ? true : undefined,
      zeroSemantics: meta?.zeroSemantics,
      autoValue: meta?.autoValue,
      choices: rd.choices?.map((c) => ({
        value: c.value,
        label: c.label,
        labelEn: c.labelEn,
        labelJa: c.labelJa,
        labelTw: c.labelTw,
        deprecated: c.deprecated === true ? true : undefined,
      })),
    },
  }
}

/**
 * 快照 + 目录 → 只读模型。
 *
 * `otherLabel` 是「注册表不认识的键」那张卡的标题（由界面按当前语言给）：
 * 纯函数不碰字典。
 */
export function buildSnapshotModel(
  registry: RuntimeCatalog['registry'],
  metaByKey: ReadonlyMap<string, ParamMeta>,
  snap: ReportSnapshot,
  locale: Locale,
  otherLabel: string,
): SnapshotModel {
  const params = snap.params
  const present = new Set(Object.keys(params).filter((k) => params[k] !== undefined))

  const tabs = tabsOf(registry, present).map((tab) => localizeTab(tab, locale))

  const orderOf = new Map<string, number>()
  const defsBySection = new Map<string, ParamDef[]>()
  const defByKey = new Map<string, ParamDef>()
  for (const rd of registry.params) {
    if (!present.has(rd.key)) continue
    const def = localizeParamDef(paramDefOf(rd, metaByKey.get(rd.key)), locale)
    orderOf.set(def.key, rd.layout.order)
    const list = defsBySection.get(def.sectionId)
    if (list === undefined) defsBySection.set(def.sectionId, [def])
    else list.push(def)
    defByKey.set(def.key, def)
  }
  for (const list of defsBySection.values()) {
    list.sort((a, b) => (orderOf.get(a.key) ?? 0) - (orderOf.get(b.key) ?? 0))
  }

  /* 每张卡记着自己属于哪个分类（浏览态按分类取，搜索态要标 subtitle） */
  const built = tabs.flatMap((tab) =>
    tab.sections
      .map((sec) => ({
        id: `${tab.id}-${sec.id}`,
        tabId: tab.id,
        tabLabel: tab.label,
        title: sec.label,
        fields: defsBySection.get(sec.id) ?? [],
      }))
      .filter((card) => card.fields.length > 0),
  )

  /*
   * **没落进任何分组的键**（注册表不认识的老参数 / 已删字段 / 定义里指了一个不存在
   * 的 section）：单独一个「其他」分类 + 一张卡，谁都不丢。
   * 不塞进某个既有分类：那些键可能来自任何一个 TOML 节，混进去只会让人以为它们属于那一组。
   */
  const placed = new Set(built.flatMap((card) => card.fields.map((f) => f.key)))
  const leftover = [...present].filter((k) => !placed.has(k)).sort()
  if (leftover.length > 0) {
    const otherFields = leftover.map(
      (key): ParamDef =>
        defByKey.get(key) ?? {
          key,
          label: key,
          desc: '',
          group: otherLabel,
          sectionId: 'snapshot-other',
          deprecated: false,
          field: { key, label: key, desc: '', control: 'text' as const },
        },
    )
    tabs.push({
      id: 'snapshot-other',
      label: otherLabel,
      count: otherFields.length,
      sections: [{ id: 'snapshot-other', label: otherLabel, count: otherFields.length }],
    })
    built.push({
      id: 'snapshot-other',
      tabId: 'snapshot-other',
      tabLabel: otherLabel,
      title: otherLabel,
      fields: otherFields,
    })
  }

  const valueOf = (key: string): string => params[key] ?? ''

  const condOn = (cond: { key: string; op: 'eq' | 'neq' | 'gt'; value: string }): boolean => {
    /* 条件参数不在快照里（这台机型没有 / 当时那份文件没写）= 不适用，不算被关着 */
    if (!present.has(cond.key)) return true
    const expected = normalizeRaw(cond.value, metaByKey.get(cond.key)?.valueType)
    return testCondition(cond.op, valueOf(cond.key), expected)
  }

  const toCard = (card: (typeof built)[number]): SnapshotCard => ({
    id: card.id,
    title: card.title,
    fields: card.fields,
  })

  return {
    tabs,
    cardsOf: (tabId) =>
      built.filter((card) => card.tabId === tabId).map(toCard),
    count: present.size,
    valueOf,
    condOn,
    search: (query) => {
      const q = query.trim().toLowerCase()
      if (q === '') return []
      const cards: SnapshotCard[] = []
      for (const card of built) {
        const hit = new Set(
          card.fields
            .filter((def) => {
              if (def.label.toLowerCase().includes(q)) return true
              if (def.key.toLowerCase().includes(q)) return true
              if (def.meta?.tomlKey?.toLowerCase().includes(q) === true) return true
              return (def.field.choices ?? []).some((c) => c.label.toLowerCase().includes(q))
            })
            .map((def) => def.key),
        )
        if (hit.size === 0) continue
        const carried = new Set([
          ...descendantsOf(card.fields, hit),
          ...ancestorsOf(card.fields, hit),
        ])
        cards.push({
          id: card.id,
          title: card.title,
          subtitle: card.tabLabel,
          fields: card.fields.filter((d) => hit.has(d.key) || carried.has(d.key)),
        })
      }
      return cards
    },
  }
}
