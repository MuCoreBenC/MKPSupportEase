import { describe, expect, it } from 'vitest'
import type { CatalogRegistry, ParamMeta } from '../../api'
import {
  buildCompareModel,
  diffKeysOf,
  dirtyTabsOf,
  filterCompareSections,
  rowMatchesQuery,
  tabsForQuery,
  valuesDiffer,
} from './compareModel'

const registry: CatalogRegistry = {
  tabs: [
    {
      id: 'offset',
      label: '偏移',
      order: 1,
      sections: [{ id: 'space', label: '空间偏移', order: 1 }],
    },
    {
      id: 'wiping',
      label: '擦料',
      labelEn: 'Wiping',
      order: 2,
      sections: [{ id: 'tower', label: '擦料塔', order: 1 }],
    },
  ],
  layout: [],
  params: [
    {
      key: 'wiping.y',
      tomlKey: 'wiper_y',
      section: 'wiping',
      layout: { order: 2, sectionId: 'tower' },
      label: '塔 Y',
      desc: '',
      uiComponent: 'number',
      valueType: 'float',
      unit: 'mm',
    },
    {
      key: 'offset.x',
      tomlKey: 'offset_x',
      section: 'toolhead',
      layout: { order: 2, sectionId: 'space' },
      label: 'X 偏移',
      labelEn: 'X offset',
      desc: '横向偏移',
      descEn: 'Horizontal offset',
      uiComponent: 'segmented',
      valueType: 'float',
      unit: 'mm',
      choices: [{ value: 'a', label: '甲', labelEn: 'A' }],
    },
    {
      key: 'offset.z',
      tomlKey: 'offset_z',
      section: 'toolhead',
      layout: { order: 1, sectionId: 'space' },
      label: 'Z 偏移',
      desc: '',
      uiComponent: 'switch',
      valueType: 'bool',
    },
    {
      key: 'ghost.missing',
      section: 'x',
      layout: { order: 0, sectionId: 'not-a-section' },
      label: '不在任何分组',
      desc: '',
      uiComponent: 'number',
      valueType: 'float',
    },
  ],
}

const meta: ParamMeta = {
  key: 'offset.x',
  tomlKey: 'offset_x',
  jsonKey: 'offsetX',
  configKey: 'offset_x',
  section: 'toolhead',
  sectionId: 'space',
  order: 3,
  scope: 'universal',
  valueType: 'float',
  uiComponent: 'segmented',
  unit: 'mm',
  showWhen: { key: 'offset.z', op: 'eq', value: '1' },
}

describe('buildCompareModel', () => {
  it('按分类、分区与组内顺序摊开，并跳过不属于任何分区的参数', () => {
    const model = buildCompareModel(registry, [meta], 'zh-CN')
    expect(model.rows.map((r) => r.key)).toEqual(['offset.z', 'offset.x', 'wiping.y'])
    expect(model.tabs.map((t) => [t.id, t.label, t.count])).toEqual([
      ['offset', '偏移', 2],
      ['wiping', '擦料', 1],
    ])
    expect(model.sections.map((s) => [s.id, s.label, s.rows.length])).toEqual([
      ['space', '空间偏移', 2],
      ['tower', '擦料塔', 1],
    ])
    expect(model.tabOfKey.get('wiping.y')).toBe('wiping')
  })

  it('字段定义与参数页同形（控件、选项、条件、本地化）', () => {
    const model = buildCompareModel(registry, [meta], 'en')
    const x = model.rows.find((r) => r.key === 'offset.x')
    expect(x?.def.label).toBe('X offset')
    expect(x?.def.desc).toBe('Horizontal offset')
    expect(x?.def.field.control).toBe('choice')
    expect(x?.def.field.choices?.[0]?.label).toBe('A')
    expect(x?.def.meta?.tomlKey).toBe('offset_x')
    expect(x?.def.meta?.showWhen).toEqual({ key: 'offset.z', op: 'eq', value: '1' })

    const z = model.rows.find((r) => r.key === 'offset.z')
    expect(z?.def.field.control).toBe('switch')
    expect(z?.def.meta?.tomlKey).toBe('offset_z')

    const wiping = model.rows.find((r) => r.key === 'wiping.y')
    expect(wiping?.def.unit).toBe('mm')
    expect(model.tabs[1]?.label).toBe('Wiping')
  })
})

describe('valuesDiffer', () => {
  it('都相同或只有一份有值不算差异', () => {
    expect(valuesDiffer(['1', '1'])).toBe(false)
    expect(valuesDiffer(['1', undefined])).toBe(false)
    expect(valuesDiffer([undefined, undefined])).toBe(false)
  })

  it('两份以上且值不全相同算差异', () => {
    expect(valuesDiffer(['1', '2'])).toBe(true)
    expect(valuesDiffer(['1', '1', '2'])).toBe(true)
    expect(valuesDiffer(['1', '2', undefined])).toBe(true)
  })
})

describe('过滤与计数', () => {
  const model = buildCompareModel(registry, [meta], 'zh-CN')
  const values: Record<string, string> = {
    'offset.x': '1',
    'offset.z': '1',
    'wiping.y': '9',
  }
  const valueAt = (path: string, key: string): string | undefined =>
    path === 'other' ? values[key] : '1'

  it('diffKeysOf 找出值不一样的行', () => {
    const keys = diffKeysOf(model, ['a', 'other'], valueAt)
    expect([...keys].sort()).toEqual(['wiping.y'])
  })

  it('搜索命中参数名、键名与 TOML 键名', () => {
    const x = model.rows.find((r) => r.key === 'offset.x')!
    expect(rowMatchesQuery(x, '横向')).toBe(false)
    expect(rowMatchesQuery(x, 'X 偏移')).toBe(true)
    expect(rowMatchesQuery(x, 'offset.x')).toBe(true)
    expect(rowMatchesQuery(x, 'offset_x')).toBe(true)
    expect(rowMatchesQuery(x, 'wiper')).toBe(false)
  })

  it('无搜索词时按当前分类，搜索或仅差异时跨分类；所有列都没有的行不显示', () => {
    const diffKeys = diffKeysOf(model, ['a', 'other'], valueAt)
    const plain = filterCompareSections(model, {
      query: '',
      onlyDiff: false,
      tabId: 'offset',
      picked: ['a', 'other'],
      valueAt,
      diffKeys,
    })
    expect(plain.crossTab).toBe(false)
    expect(plain.sections.map((s) => s.id)).toEqual(['space'])

    const search = filterCompareSections(model, {
      query: 'wiper',
      onlyDiff: false,
      tabId: 'offset',
      picked: ['a', 'other'],
      valueAt,
      diffKeys,
    })
    expect(search.crossTab).toBe(true)
    expect(search.sections.map((s) => s.id)).toEqual(['tower'])

    const diff = filterCompareSections(model, {
      query: '',
      onlyDiff: true,
      tabId: 'offset',
      picked: ['a', 'other'],
      valueAt,
      diffKeys,
    })
    expect(diff.crossTab).toBe(true)
    expect(diff.sections.flatMap((s) => s.rows.map((r) => r.key))).toEqual(['wiping.y'])

    const noValues = filterCompareSections(model, {
      query: '',
      onlyDiff: false,
      tabId: 'wiping',
      picked: ['a', 'other'],
      valueAt: () => undefined,
      diffKeys: new Set(),
    })
    expect(noValues.sections).toEqual([])
  })

  it('分类条按搜索词计数，并可只数至少一列有值的参数', () => {
    const tabs = tabsForQuery(model, 'offset')
    expect(tabs.map((t) => [t.id, t.count])).toEqual([
      ['offset', 2],
      ['wiping', 0],
    ])
    expect(tabs[0]?.sections[0]?.count).toBe(2)

    const present = tabsForQuery(model, '', ['a'], (path, key) =>
      path === 'a' && key === 'offset.z' ? '1' : undefined,
    )
    expect(present.map((t) => [t.id, t.count])).toEqual([
      ['offset', 1],
      ['wiping', 0],
    ])
  })

  it('草稿落在哪些分类', () => {
    expect([...dirtyTabsOf(model, { a: { 'offset.x': '2' }, b: { 'wiping.y': '3' } })]).toEqual([
      'offset',
      'wiping',
    ])
  })
})
