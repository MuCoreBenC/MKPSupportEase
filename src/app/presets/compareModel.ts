/*
 * 参数对比台的纯函数模型。
 *
 * 对比台不走 `useParams`（那一份是一个编辑目标的整页状态），但字段定义、分类条、
 * 分区与行文案要跟「修改参数」同一口径 —— 所以把 catalog registry + 参数元信息
 * 摊成对比台自己的行与分组，和差异判定、过滤、计数一起住在这里，方便单测。
 */

import type { CatalogRegistry, CatalogParamDef, ParamMeta, ParamSection, ParamTab } from '../../api'
import type { Locale } from '../../i18n'
import type { FieldSchema } from '../../components/field'
import { localizeParamDef, multiLang } from '../shared/dataLabel'
import { unitOf } from '../params/valueText'
import type { ParamDef } from '../params/useParams'

export interface CompareRow {
  key: string
  /** 与参数页同形的字段定义（含说明 / 范围 / 类型，供行详情复用文案） */
  def: ParamDef
  tabId: string
  sectionId: string
  sectionLabel: string
  /** 排序键：分区顺序 * 1000 + 组内顺序 */
  order: number
}

export interface CompareSection {
  id: string
  label: string
  tabId: string
  tabLabel: string
  rows: CompareRow[]
  order: number
}

export interface CompareModel {
  rows: CompareRow[]
  tabs: ParamTab[]
  sections: CompareSection[]
  tabOfKey: Map<string, string>
}

function controlOf(rd: CatalogParamDef): FieldSchema['control'] {
  if (rd.uiComponent === 'switch') return 'switch'
  if (rd.uiComponent === 'segmented' || rd.uiComponent === 'select') return 'choice'
  if (rd.uiComponent === 'gcode') return 'gcode'
  if (rd.uiComponent === 'number') return 'number'
  return 'text'
}

/**
 * `ParamMeta` 缺失时只补界面需要的那几格（正常由 `getParamMeta` 给出完整元信息）。
 * 不伪造值，只把定义侧已有的事实摆成同一形状。
 */
function fallbackMeta(rd: CatalogParamDef, sectionId: string): ParamMeta {
  return {
    key: rd.key,
    tomlKey: rd.tomlKey ?? rd.key,
    jsonKey: '',
    configKey: '',
    section: rd.section,
    sectionId,
    order: rd.layout.order,
    scope: 'universal',
    valueType: rd.valueType,
    uiComponent: rd.uiComponent,
    unit: rd.unit,
    deprecated: rd.deprecated === true ? true : undefined,
    showWhen: rd.showWhen,
  }
}

function defOf(rd: CatalogParamDef, meta: ParamMeta, sectionLabel: string, sectionId: string): ParamDef {
  const unit = unitOf(rd.unit ?? meta.unit)
  const def: ParamDef = {
    key: rd.key,
    label: rd.label,
    labelEn: rd.labelEn,
    labelJa: rd.labelJa,
    labelTw: rd.labelTw,
    desc: rd.desc,
    descEn: rd.descEn,
    descJa: rd.descJa,
    descTw: rd.descTw,
    group: sectionLabel,
    sectionId,
    unit,
    meta,
    deprecated: rd.deprecated === true || meta.deprecated === true,
    requiresClientVersion: rd.requiresClientVersion,
    field: {
      key: rd.key,
      label: rd.label,
      desc: rd.desc,
      control: controlOf(rd),
      unit,
      min: rd.min,
      max: rd.max,
      step: rd.step,
      zeroMeansAuto: meta.zeroMeansAuto === true ? true : undefined,
      zeroSemantics: meta.zeroSemantics,
      autoValue: meta.autoValue,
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
  return def
}

function localizedTabLabel(meta: CatalogRegistry['tabs'][number], locale: Locale): string {
  return multiLang(
    meta.label,
    { En: meta.labelEn, Tw: meta.labelTw, Ja: meta.labelJa },
    locale,
  )
}

function localizedSectionLabel(
  sec: CatalogRegistry['tabs'][number]['sections'][number],
  locale: Locale,
): string {
  return multiLang(
    sec.label,
    { En: sec.labelEn, Tw: sec.labelTw, Ja: sec.labelJa },
    locale,
  )
}

/** catalog registry + 字段元信息 → 对比台的行、分区与分类条 */
export function buildCompareModel(
  registry: CatalogRegistry,
  metas: readonly ParamMeta[],
  locale: Locale,
): CompareModel {
  const metaByKey = new Map(metas.map((m) => [m.key, m]))
  const tabMetas = [...registry.tabs].sort((a, b) => a.order - b.order)

  interface SectionInfo {
    id: string
    label: string
    tabId: string
    tabLabel: string
    order: number
    rank: number
  }
  const sectionInfo = new Map<string, SectionInfo>()
  const sectionsInOrder: SectionInfo[] = []
  for (const tab of tabMetas) {
    const tabLabel = localizedTabLabel(tab, locale)
    const sections = [...tab.sections].sort((a, b) => a.order - b.order)
    for (const sec of sections) {
      const info: SectionInfo = {
        id: sec.id,
        label: localizedSectionLabel(sec, locale),
        tabId: tab.id,
        tabLabel,
        order: sec.order,
        rank: sectionsInOrder.length,
      }
      sectionInfo.set(sec.id, info)
      sectionsInOrder.push(info)
    }
  }

  const rowsBySection = new Map<string, CompareRow[]>()
  const tabOfKey = new Map<string, string>()
  for (const rd of registry.params) {
    const meta = metaByKey.get(rd.key) ?? fallbackMeta(rd, rd.layout.sectionId)
    const sectionId = meta.sectionId ?? rd.layout.sectionId
    const info = sectionInfo.get(sectionId)
    if (info === undefined) continue
    const def = localizeParamDef(defOf(rd, meta, info.label, sectionId), locale)
    const row: CompareRow = {
      key: rd.key,
      def,
      tabId: info.tabId,
      sectionId,
      sectionLabel: info.label,
      order: info.rank * 1000 + (meta.order ?? rd.layout.order),
    }
    const list = rowsBySection.get(sectionId) ?? []
    list.push(row)
    rowsBySection.set(sectionId, list)
    tabOfKey.set(rd.key, info.tabId)
  }

  const sections: CompareSection[] = []
  for (const info of sectionsInOrder) {
    const list = rowsBySection.get(info.id)
    if (list === undefined || list.length === 0) continue
    list.sort((a, b) => a.order - b.order)
    sections.push({
      id: info.id,
      label: info.label,
      tabId: info.tabId,
      tabLabel: info.tabLabel,
      rows: list,
      order: info.rank,
    })
  }

  const rows = sections.flatMap((sec) => sec.rows)

  const tabs: ParamTab[] = []
  for (const tab of tabMetas) {
    const tabLabel = localizedTabLabel(tab, locale)
    const tabSections = sections.filter((sec) => sec.tabId === tab.id)
    if (tabSections.length === 0) continue
    const secMetas: ParamSection[] = tabSections.map((sec) => ({
      id: sec.id,
      label: sec.label,
      count: sec.rows.length,
    }))
    tabs.push({
      id: tab.id,
      label: tabLabel,
      count: tabSections.reduce((n, sec) => n + sec.rows.length, 0),
      sections: secMetas,
    })
  }

  return { rows, tabs, sections, tabOfKey }
}

/** 多列值是否不一致：少于两个有值的列不算差异（缺值由「不适用」单独表示） */
export function valuesDiffer(values: readonly (string | undefined)[]): boolean {
  const present = values.filter((v): v is string => v !== undefined)
  return present.length > 1 && new Set(present).size > 1
}

/** 当前各列哪些参数行有差异 */
export function diffKeysOf(
  model: CompareModel,
  picked: readonly string[],
  valueAt: (path: string, key: string) => string | undefined,
): Set<string> {
  const out = new Set<string>()
  for (const row of model.rows) {
    if (valuesDiffer(picked.map((path) => valueAt(path, row.key)))) out.add(row.key)
  }
  return out
}

export function rowMatchesQuery(row: CompareRow, query: string): boolean {
  const q = query.trim().toLowerCase()
  if (q === '') return true
  if (row.def.label.toLowerCase().includes(q)) return true
  if (row.key.toLowerCase().includes(q)) return true
  const tomlKey = row.def.meta?.tomlKey
  return tomlKey !== undefined && tomlKey.toLowerCase().includes(q)
}

export interface CompareFilter {
  query: string
  onlyDiff: boolean
  /** 当前分类（有搜索词或仅显示差异时跨分类展示） */
  tabId: string
  picked: readonly string[]
  valueAt: (path: string, key: string) => string | undefined
  diffKeys: ReadonlySet<string>
}

/** 这一行至少在某一列里有值 —— 所有列都没有的机器专属参数不摆出来 */
export function rowPresent(
  row: CompareRow,
  picked: readonly string[],
  valueAt: (path: string, key: string) => string | undefined,
): boolean {
  return picked.some((path) => valueAt(path, row.key) !== undefined)
}

/** 过滤后可展示的分区（只留还有行的分区） */
export function filterCompareSections(
  model: CompareModel,
  filter: CompareFilter,
): { sections: CompareSection[]; crossTab: boolean } {
  const crossTab = filter.query.trim() !== '' || filter.onlyDiff
  const out: CompareSection[] = []
  for (const sec of model.sections) {
    if (!crossTab && sec.tabId !== filter.tabId) continue
    const rows = sec.rows.filter((row) => {
      if (!rowMatchesQuery(row, filter.query)) return false
      if (!rowPresent(row, filter.picked, filter.valueAt)) return false
      return !filter.onlyDiff || filter.diffKeys.has(row.key)
    })
    if (rows.length === 0) continue
    out.push({ ...sec, rows })
  }
  return { sections: out, crossTab }
}

/** 分类胶囊的条数：按搜索词统计每个分类里匹配且至少一列有值的参数数 */
export function tabsForQuery(
  model: CompareModel,
  query: string,
  picked?: readonly string[],
  valueAt?: (path: string, key: string) => string | undefined,
): ParamTab[] {
  const counts = new Map<string, number>()
  const sectionCounts = new Map<string, number>()
  for (const row of model.rows) {
    if (!rowMatchesQuery(row, query)) continue
    if (picked !== undefined && valueAt !== undefined && !rowPresent(row, picked, valueAt)) continue
    counts.set(row.tabId, (counts.get(row.tabId) ?? 0) + 1)
    sectionCounts.set(row.sectionId, (sectionCounts.get(row.sectionId) ?? 0) + 1)
  }
  return model.tabs.map((tab) => ({
    ...tab,
    count: counts.get(tab.id) ?? 0,
    sections: tab.sections.map((sec) => ({
      ...sec,
      count: sectionCounts.get(sec.id) ?? 0,
    })),
  }))
}

/** 草稿落在哪些分类里（分类胶囊右上角那颗点） */
export function dirtyTabsOf(
  model: CompareModel,
  draft: Record<string, Record<string, string>>,
): Set<string> {
  const out = new Set<string>()
  for (const cells of Object.values(draft)) {
    for (const key of Object.keys(cells)) {
      const tabId = model.tabOfKey.get(key)
      if (tabId !== undefined) out.add(tabId)
    }
  }
  return out
}
