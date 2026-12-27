/*
 * 个人参数排序（稀疏覆盖）的纯函数：合并默认布局、跨组移动、按频率预览与导出。
 * 只影响界面显示顺序，不改参数值 / 默认值 / 预设文件。
 */
import type { ParamTab, PersonalParamLayout, ParamUsageEntry, ParamUsageStats } from '../../api'
import type { ParamDef } from './useParams'

export interface LayoutSectionView {
  id: string
  label: string
  count: number
  fields: ParamDef[]
}

export interface LayoutTabView {
  id: string
  label: string
  count: number
  sections: LayoutSectionView[]
}

export interface LayoutView {
  tabs: LayoutTabView[]
  defsOfSection: Map<string, ParamDef[]>
}

/** 默认分组结构升级时递增；旧版个人覆盖会被后端忽略，避免旧顺序遮住新默认。 */
export const PERSONAL_LAYOUT_SCHEMA = 2

const EMPTY: PersonalParamLayout = {
  schema: PERSONAL_LAYOUT_SCHEMA,
  tabOrder: [],
  sectionOrder: {},
  itemOrder: {},
  movedItems: {},
}

export function emptyPersonalLayout(): PersonalParamLayout {
  return { ...EMPTY, tabOrder: [], sectionOrder: {}, itemOrder: {}, movedItems: {} }
}

function uniqueValid(order: readonly string[], valid: ReadonlySet<string>): string[] {
  const seen = new Set<string>()
  const out: string[] = []
  for (const id of order) {
    if (!valid.has(id) || seen.has(id)) continue
    seen.add(id)
    out.push(id)
  }
  return out
}

/** 按覆盖顺序重排，同时把新版本出现的 id 按默认顺序补进来（先列已排，再补未列）。 */
function mergeOrder(defaultOrder: readonly string[], override: readonly string[]): string[] {
  const valid = new Set(defaultOrder)
  const picked = uniqueValid(override, valid)
  const seen = new Set(picked)
  return [...picked, ...defaultOrder.filter((id) => !seen.has(id))]
}

/** 把个人覆盖合并到当前默认 tabs + defs，生成可直接渲染的布局。 */
export function buildLayoutView(
  tabs: readonly ParamTab[],
  defs: readonly ParamDef[],
  override: PersonalParamLayout,
): LayoutView {
  const baseTabIds = new Set(tabs.map((t) => t.id))
  const tabOrder = mergeOrder(
    tabs.map((t) => t.id),
    override.tabOrder ?? [],
  ).filter((id) => baseTabIds.has(id))

  const sectionOwner = new Map<string, string>()
  const baseSectionIds = new Set<string>()
  for (const tab of tabs) {
    for (const sec of tab.sections) {
      baseSectionIds.add(sec.id)
      sectionOwner.set(sec.id, tab.id)
    }
  }

  /* 先按 movedItems 决定每个参数属于哪个组（目标不存在就留默认组） */
  const bySection = new Map<string, ParamDef[]>()
  for (const def of defs) {
    const target = override.movedItems?.[def.key]
    const sectionId =
      target !== undefined && baseSectionIds.has(target) ? target : def.sectionId
    const list = bySection.get(sectionId)
    if (list !== undefined) list.push(def)
    else bySection.set(sectionId, [def])
  }

  const defsOfSection = new Map<string, ParamDef[]>()
  const tabById = new Map(tabs.map((t) => [t.id, t]))
  const outTabs: LayoutTabView[] = []
  for (const tabId of tabOrder) {
    const base = tabById.get(tabId)
    if (base === undefined) continue
    const baseSections = base.sections
    const secIds = baseSections.map((s) => s.id)
    const orderedSecIds = mergeOrder(secIds, override.sectionOrder?.[tabId] ?? [])
    const sections: LayoutSectionView[] = []
    for (const secId of orderedSecIds) {
      const meta = baseSections.find((s) => s.id === secId)
      if (meta === undefined) continue
      const defaultFields = bySection.get(secId) ?? []
      const orderedKeys = mergeOrder(
        defaultFields.map((d) => d.key),
        override.itemOrder?.[secId] ?? [],
      )
      const byKey = new Map(defaultFields.map((d) => [d.key, d]))
      const fields = orderedKeys
        .map((k) => byKey.get(k))
        .filter((d): d is ParamDef => d !== undefined)
      if (fields.length === 0) continue
      defsOfSection.set(secId, fields)
      sections.push({ id: secId, label: meta.label, count: fields.length, fields })
    }
    if (sections.length === 0) continue
    outTabs.push({
      id: base.id,
      label: base.label,
      count: sections.reduce((n, s) => n + s.count, 0),
      sections,
    })
  }
  return { tabs: outTabs, defsOfSection }
}

export function usageMapOf(stats: ParamUsageStats | null): Map<string, ParamUsageEntry> {
  const map = new Map<string, ParamUsageEntry>()
  if (stats === null) return map
  for (const item of stats.params) {
    if (item.known) map.set(item.key, item)
  }
  return map
}

function usageScore(entry: ParamUsageEntry | undefined): [number, number] {
  if (entry === undefined) return [0, 0]
  return [entry.batches, entry.lastTs]
}

/** 按当前统计生成“常用度预览覆盖”：只排序组内参数与组，页签顺序保持不变。 */
export function previewOrderByUsage(
  view: LayoutView,
  stats: ParamUsageStats | null,
): PersonalParamLayout {
  const usage = usageMapOf(stats)
  const sectionOrder: Record<string, string[]> = {}
  const itemOrder: Record<string, string[]> = {}
  for (const tab of view.tabs) {
    const rankedSections = tab.sections
      .map((sec, index) => {
        let batches = 0
        let lastTs = 0
        for (const def of sec.fields) {
          const [b, t] = usageScore(usage.get(def.key))
          batches += b
          if (t > lastTs) lastTs = t
        }
        return { sec, index, score: [batches, lastTs] as [number, number] }
      })
      .sort((a, b) => {
        if (b.score[0] !== a.score[0]) return b.score[0] - a.score[0]
        if (b.score[1] !== a.score[1]) return b.score[1] - a.score[1]
        return a.index - b.index
      })
    sectionOrder[tab.id] = rankedSections.map((x) => x.sec.id)
    for (const sec of tab.sections) {
      itemOrder[sec.id] = sec.fields
        .map((def, index) => ({ key: def.key, index, score: usageScore(usage.get(def.key)) }))
        .sort((a, b) => {
          if (b.score[0] !== a.score[0]) return b.score[0] - a.score[0]
          if (b.score[1] !== a.score[1]) return b.score[1] - a.score[1]
          return a.index - b.index
        })
        .map((x) => x.key)
    }
  }
  return { ...emptyPersonalLayout(), sectionOrder, itemOrder }
}

/** 导出为可复制的纯 JSON（只含个人主动调整过的项）。 */
export function exportLayoutJson(layout: PersonalParamLayout): string {
  return JSON.stringify(
    {
      schema: PERSONAL_LAYOUT_SCHEMA,
      tabOrder: layout.tabOrder,
      sectionOrder: layout.sectionOrder,
      itemOrder: layout.itemOrder,
      movedItems: layout.movedItems,
    },
    null,
    2,
  )
}

/** 供测试/调试：判断参数是否属于开发者区域（内部参数 tab 或 /dev 搜索）。 */
export function isDeveloperContext(tabId: string, query: string): boolean {
  return tabId === 'internal' || query.trim().toLowerCase() === '/dev'
}
