import { describe, expect, it } from 'vitest'

import type { CatalogParamDef, ParamMeta, ReportSnapshot, RuntimeCatalog } from '../../api'
import { buildSnapshotModel } from './snapshotParams'

/*
 * 快照模型的判据：分类计数只数**当时真有的项**、卡片顺序照注册表、注册表不认识的键
 * 落进「其他」、条件判据与参数页同一条、搜索带出条件 / 受控参数。
 */

const params: CatalogParamDef[] = [
  {
    key: 'wiping.outer_structure',
    section: 'wiping',
    layout: { order: 1, sectionId: 'wiping-pos' },
    label: '擦料方式',
    labelEn: 'Wipe mode',
    desc: '',
    uiComponent: 'segmented',
    valueType: 'string',
    choices: [
      { value: 'brim', label: '边缘', labelEn: 'Brim' },
      { value: 'rib', label: '斜肋', labelEn: 'Rib' },
    ],
  },
  {
    key: 'wiping.rib_width',
    section: 'wiping',
    layout: { order: 2, sectionId: 'wiping-pos' },
    label: '斜肋宽度',
    labelEn: 'Rib width',
    desc: '',
    uiComponent: 'number',
    valueType: 'float',
  },
  {
    key: 'wiping.wiper_x',
    section: 'wiping',
    layout: { order: 3, sectionId: 'wiping-pos' },
    label: '塔位 X',
    labelEn: 'Tower X',
    desc: '',
    uiComponent: 'number',
    valueType: 'float',
  },
  {
    key: 'toolhead.offset_x',
    section: 'toolhead',
    layout: { order: 1, sectionId: 'offset' },
    label: 'X 偏移',
    labelEn: 'X offset',
    desc: '',
    uiComponent: 'number',
    valueType: 'float',
  },
]

const tabs = [
  {
    id: 'wiping',
    label: '擦料',
    labelEn: 'Wiping',
    order: 1,
    sections: [
      { id: 'wiping-pos', label: '擦料塔位置', labelEn: 'Tower position', order: 1 },
    ],
  },
  {
    id: 'offset',
    label: '偏移',
    labelEn: 'Offset',
    order: 2,
    sections: [{ id: 'offset', label: '空间偏移', labelEn: 'Spatial offset', order: 1 }],
  },
]

const layout = [
  {
    id: 'wiping',
    sections: [
      {
        id: 'wiping-pos',
        items: [
          { id: 'i1', paramKey: 'wiping.outer_structure' },
          { id: 'i2', paramKey: 'wiping.rib_width' },
          { id: 'i3', paramKey: 'wiping.wiper_x' },
        ],
      },
    ],
  },
  {
    id: 'offset',
    sections: [{ id: 'offset', items: [{ id: 'i4', paramKey: 'toolhead.offset_x' }] }],
  },
]

const registry: RuntimeCatalog['registry'] = { params, tabs, layout }

function metaOf(key: string, patch: Partial<ParamMeta>): ParamMeta {
  const rd = params.find((p) => p.key === key)
  if (rd === undefined) throw new Error(`没有这个参数：${key}`)
  return {
    key,
    tomlKey: rd.key.split('.').pop() ?? key,
    jsonKey: key,
    configKey: key,
    section: rd.section,
    sectionId: rd.layout.sectionId,
    order: rd.layout.order,
    scope: 'universal',
    valueType: rd.valueType,
    uiComponent: rd.uiComponent,
    ...patch,
  }
}

const metaByKey = new Map<string, ParamMeta>([
  ['wiping.outer_structure', metaOf('wiping.outer_structure', {})],
  [
    'wiping.rib_width',
    metaOf('wiping.rib_width', {
      showWhen: { key: 'wiping.outer_structure', op: 'eq', value: 'rib' },
    }),
  ],
  ['wiping.wiper_x', metaOf('wiping.wiper_x', {})],
  ['toolhead.offset_x', metaOf('toolhead.offset_x', {})],
])

const snapped: ReportSnapshot = {
  params: {
    'wiping.outer_structure': 'rib',
    'wiping.rib_width': '6',
    'wiping.wiper_x': '101',
    'unknown.legacy': 'old',
  },
  ir: {},
}

const model = buildSnapshotModel(registry, metaByKey, snapped, 'zh-CN', '其他')

describe('参数快照 → 只读参数页模型', () => {
  it('分类与条数只数当时真有的项（这份快照里没有 toolhead；「其他」单独一档）', () => {
    expect(model.tabs.map((t) => t.id)).toEqual(['wiping', 'snapshot-other'])
    expect(model.tabs[0]?.count).toBe(3)
    expect(model.tabs[1]?.count).toBe(1)
    expect(model.count).toBe(4)
  })

  it('卡片按注册表的 order 排，值就是快照里的原文', () => {
    const cards = model.cardsOf('wiping')
    expect(cards).toHaveLength(1)
    expect(cards[0]?.title).toBe('擦料塔位置')
    expect(cards[0]?.fields.map((f) => f.key)).toEqual([
      'wiping.outer_structure',
      'wiping.rib_width',
      'wiping.wiper_x',
    ])
    expect(model.valueOf('wiping.rib_width')).toBe('6')
    expect(model.valueOf('不存在的键')).toBe('')
  })

  it('注册表不认识的键进「其他」卡，一个都不丢', () => {
    const other = model.cardsOf('snapshot-other')
    expect(other).toHaveLength(1)
    expect(other[0]?.title).toBe('其他')
    expect(other[0]?.fields.map((f) => f.key)).toEqual(['unknown.legacy'])
  })

  it('英文界面走英文那册（分类名 / 字段名）', () => {
    const en = buildSnapshotModel(registry, metaByKey, snapped, 'en', 'Other')
    expect(en.tabs[0]?.label).toBe('Wiping')
    expect(en.cardsOf('wiping')[0]?.fields[1]?.label).toBe('Rib width')
    expect(en.cardsOf('snapshot-other')[0]?.title).toBe('Other')
  })

  it('条件判据与参数页同一条：等式成立才摊开；缺的字段一律算「不适用」', () => {
    expect(model.condOn({ key: 'wiping.outer_structure', op: 'eq', value: 'rib' })).toBe(true)
    expect(model.condOn({ key: 'wiping.outer_structure', op: 'eq', value: 'brim' })).toBe(false)
    /* 快照里没有这个字段（这台机型没这一项 / 当时那份文件没写）= 不算被关着 */
    expect(model.condOn({ key: 'toolhead.offset_x', op: 'eq', value: '0' })).toBe(true)
  })

  it('搜索：命中受控参数会把条件行带出来，命中条件参数也会带出受控行', () => {
    const byChild = model.search('斜肋宽度')
    expect(byChild).toHaveLength(1)
    expect(byChild[0]?.fields.map((f) => f.key)).toEqual([
      'wiping.outer_structure',
      'wiping.rib_width',
    ])
    expect(byChild[0]?.subtitle).toBe('擦料')

    const byParent = model.search('擦料方式')
    expect(byParent[0]?.fields.map((f) => f.key)).toContain('wiping.rib_width')

    /* 选项名也命中（「斜肋」是 segmented 的一个选项） */
    expect(model.search('斜肋').length).toBeGreaterThan(0)
    expect(model.search('')).toEqual([])
  })
})
