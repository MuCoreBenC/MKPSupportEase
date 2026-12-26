/*
 * catalog 注册表 → 参数页形状的**纯函数**（从 `useParams.ts` 搬出来，2026-12-06）。
 *
 * 那一份是整整一页的状态（碰 `window` / 订阅 / 网络），一行都不该为了摊一份页签
 * 或判一个条件而吊起来 —— 「当时的参数」快照弹框与单元测试都只用这里。
 */

import type { ParamMeta, ParamTab, RuntimeCatalog } from '../../api'

/**
 * catalog 的 definition → 页签与分组（名字、顺序、条数全部来自 catalog，客户端不排一遍）。
 *
 * 只留**装参数**的 section：registry 里 27 个 section 有 11 个是设置页的 `component`
 * 占位（一个参数都没有），按 27 个建分类会多出 12 个永远为空的页签 ——
 * 与 Rust 侧 `ParamRegistry::param_tabs` 同一条过滤。参数归属按 **layout** 摊
 * （`layout_schema` 的 items 是权威：哪个参数落在哪个 section），中文名取 `[[tabs]]`。
 *
 * `only`（可选）：只数**这几个 key**（参数快照弹框用）—— 计数于是只算当时真有的项，
 * 不传就是全量（参数页那条既有调用不变）。
 */
export function tabsOf(
  registry: RuntimeCatalog['registry'],
  only?: ReadonlySet<string>,
): ParamTab[] {
  const paramKeys = new Set(
    registry.params.filter((p) => only === undefined || only.has(p.key)).map((p) => p.key),
  )
  const itemsBySection = new Map<string, number>()
  for (const tab of registry.layout) {
    for (const sec of tab.sections) {
      itemsBySection.set(
        sec.id,
        (itemsBySection.get(sec.id) ?? 0) +
          sec.items.filter((i) => paramKeys.has(i.paramKey)).length,
      )
    }
  }

  const out: { tab: ParamTab; order: number }[] = []
  for (const meta of registry.tabs) {
    const sections = meta.sections
      .map((s) => ({
        id: s.id,
        label: s.label,
        labelEn: s.labelEn,
        labelJa: s.labelJa,
        labelTw: s.labelTw,
        desc: s.description,
        descEn: s.descriptionEn,
        descJa: s.descriptionJa,
        descTw: s.descriptionTw,
        count: itemsBySection.get(s.id) ?? 0,
      }))
      .filter((s) => s.count > 0)
    if (sections.length === 0) continue
    out.push({
      tab: {
        id: meta.id,
        label: meta.label,
        labelEn: meta.labelEn,
        labelJa: meta.labelJa,
        labelTw: meta.labelTw,
        count: sections.reduce((n, s) => n + s.count, 0),
        sections,
      },
      order: meta.order,
    })
  }
  /* 页签先后以 [[tabs]] 的 order 为准；没声明 order 的排最后 */
  return out.sort((a, b) => a.order - b.order).map((x) => x.tab)
}

/** 条件判据（`showWhen` 的三种算子）—— 只此一处，参数页与快照弹框共用 */
export function testCondition(op: 'eq' | 'neq' | 'gt', actual: string, expected: string): boolean {
  if (op === 'eq') return actual === expected
  if (op === 'neq') return actual !== expected
  return Number(actual) > Number(expected)
}

/**
 * 布尔的写法归一。
 *
 * 假后端的 `toText()` 把 JSON 的 true/false 转成了 `'on'` / `'off'`（对齐旧程序的两段文案），
 * 而共用件的 `boolOf` 只认 `'true'` —— TOML 里那一行写的也是 `true`。
 * 所以在这里、也只在这里归一。不在共用件里多认一种写法：那等于默许数据层长出第二种形态。
 */
export function normalizeRaw(
  raw: string | undefined,
  valueType: ParamMeta['valueType'] | undefined,
): string {
  if (raw === undefined) return ''
  if (valueType !== 'bool') return raw
  if (raw === 'on' || raw === 'true') return 'true'
  if (raw === 'off' || raw === 'false') return 'false'
  return raw
}
