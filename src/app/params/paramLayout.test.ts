import { describe, expect, it } from 'vitest'
import type { ParamTab, ParamUsageStats } from '../../api'
import type { ParamDef } from './useParams'
import {
  buildLayoutView,
  emptyPersonalLayout,
  exportLayoutJson,
  isDeveloperContext,
  previewOrderByUsage,
} from './paramLayout'

function tab(id: string, label: string, sections: Array<[string, string, number]>): ParamTab {
  return {
    id,
    label,
    count: sections.reduce((n, [, , c]) => n + c, 0),
    sections: sections.map(([sid, slabel, count]) => ({
      id: sid,
      label: slabel,
      count,
    })),
  }
}

function def(key: string, label: string, sectionId: string): ParamDef {
  return { key, label, sectionId, group: sectionId, deprecated: false } as unknown as ParamDef
}

const baseTabs: ParamTab[] = [
  tab('offset', '偏移与高度', [
    ['space_offset', '空间偏移', 2],
    ['motion', '运动与挤出', 1],
  ]),
  tab('glue', '涂胶', [
    ['glue_params', '涂胶基础', 2],
    ['glue_grouping', '涂胶分组', 1],
  ]),
]

const baseDefs: ParamDef[] = [
  def('toolhead.offset.x', '笔尖偏移：X', 'space_offset'),
  def('toolhead.offset.y', '笔尖偏移：Y', 'space_offset'),
  def('toolhead.speed_limit', '涂胶移动速度', 'motion'),
  def('wiping.glue_pass_count', '涂胶遍数', 'glue_params'),
  def('wiping.glue_sparse_ratio', '小喷嘴涂胶：保留比例', 'glue_params'),
  def('wiping.glue_group_mode', '涂胶分组：方式', 'glue_grouping'),
]

describe('个人参数排序合并', () => {
  it('未覆盖时保持默认；只改被指定项，新增/删除字段安全合并', () => {
    const base = buildLayoutView(baseTabs, baseDefs, emptyPersonalLayout())
    expect(base.tabs.map((t) => t.id)).toEqual(['offset', 'glue'])
    expect(base.tabs[0].sections.map((s) => s.id)).toEqual(['space_offset', 'motion'])
    expect(base.defsOfSection.get('space_offset')?.map((d) => d.key)).toEqual([
      'toolhead.offset.x',
      'toolhead.offset.y',
    ])

    const override = emptyPersonalLayout()
    override.tabOrder = ['glue', 'unknown-tab', 'offset']
    override.sectionOrder = { glue: ['glue_grouping', 'gone', 'glue_params'] }
    override.itemOrder = {
      space_offset: ['toolhead.offset.y', 'toolhead.offset.x'],
    }
    override.movedItems = {
      'toolhead.speed_limit': 'space_offset',
      'ghost.key': 'space_offset',
    }
    const merged = buildLayoutView(
      baseTabs,
      [...baseDefs, def('wiping.new_param', '新增字段', 'glue_params')],
      override,
    )
    expect(merged.tabs.map((t) => t.id)).toEqual(['glue', 'offset'])
    expect(merged.tabs[0].sections.map((s) => s.id)).toEqual(['glue_grouping', 'glue_params'])
    expect(merged.defsOfSection.get('glue_params')?.map((d) => d.key)).toEqual([
      'wiping.glue_pass_count',
      'wiping.glue_sparse_ratio',
      'wiping.new_param',
    ])
    expect(merged.tabs[1].sections.map((s) => s.id)).toEqual(['space_offset'])
    expect(merged.defsOfSection.get('space_offset')?.map((d) => d.key)).toEqual([
      'toolhead.offset.y',
      'toolhead.offset.x',
      'toolhead.speed_limit',
    ])
    expect(merged.defsOfSection.has('motion')).toBe(false)
  })

  it('支持跨组移动与组内顺序，非法目标退回原组', () => {
    const override = emptyPersonalLayout()
    override.movedItems = { 'wiping.glue_group_mode': 'glue_params' }
    override.itemOrder = {
      glue_params: ['wiping.glue_group_mode', 'wiping.glue_pass_count'],
    }
    const merged = buildLayoutView(baseTabs, baseDefs, override)
    expect(merged.defsOfSection.get('glue_params')?.map((d) => d.key)).toEqual([
      'wiping.glue_group_mode',
      'wiping.glue_pass_count',
      'wiping.glue_sparse_ratio',
    ])
    expect(merged.defsOfSection.has('glue_grouping')).toBe(false)

    const bad = emptyPersonalLayout()
    bad.movedItems = { 'wiping.glue_group_mode': 'no_such_section' }
    const fallback = buildLayoutView(baseTabs, baseDefs, bad)
    expect(fallback.defsOfSection.get('glue_grouping')?.map((d) => d.key)).toEqual([
      'wiping.glue_group_mode',
    ])
  })
})

describe('按使用频率预览排序', () => {
  it('组内按批次数、最近时间降序；预览只产生覆盖不直接保存', () => {
    const stats: ParamUsageStats = {
      windowDays: 30,
      generatedAt: 1,
      files: 1,
      ignoredFiles: 0,
      totalEntries: 4,
      params: [
        {
          key: 'wiping.glue_sparse_ratio',
          label: '',
          tab: '',
          tabId: '',
          section: '',
          sectionId: '',
          known: true,
          batches: 3,
          rawChanges: 10,
          firstTs: 1,
          lastTs: 20,
          lastFrom: '',
          lastTo: '',
        },
        {
          key: 'wiping.glue_group_mode',
          label: '',
          tab: '',
          tabId: '',
          section: '',
          sectionId: '',
          known: true,
          batches: 1,
          rawChanges: 1,
          firstTs: 1,
          lastTs: 10,
          lastFrom: '',
          lastTo: '',
        },
      ],
    }
    const view = buildLayoutView(baseTabs, baseDefs, emptyPersonalLayout())
    const preview = previewOrderByUsage(view, stats)
    expect(preview.sectionOrder.glue[0]).toBe('glue_params')
    expect(preview.itemOrder.glue_params[0]).toBe('wiping.glue_sparse_ratio')
    expect(preview.itemOrder.glue_grouping[0]).toBe('wiping.glue_group_mode')
    expect(view.defsOfSection.get('glue_params')?.map((d) => d.key)).toEqual([
      'wiping.glue_pass_count',
      'wiping.glue_sparse_ratio',
    ])
  })

  it('导出 JSON 只包含排序覆盖，开发者判据正确', () => {
    const layout = emptyPersonalLayout()
    layout.tabOrder = ['glue']
    const parsed = JSON.parse(exportLayoutJson(layout)) as Record<string, unknown>
    expect(parsed.schema).toBe(1)
    expect(parsed.tabOrder).toEqual(['glue'])
    expect(isDeveloperContext('internal', '')).toBe(true)
    expect(isDeveloperContext('offset', '/DEV')).toBe(true)
    expect(isDeveloperContext('offset', 'glue')).toBe(false)
  })
})
