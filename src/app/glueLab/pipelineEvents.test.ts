import { describe, expect, it } from 'vitest'

import { buildWorkbenchModel, eventsOfPass } from './pipelineEvents'
import { parseTrace } from './trace'

const DOC = [
  JSON.stringify({ kind: 'header', schema_version: 1, input_name: 'a.gcode', input_sha256: 'x', input_lines: 10 }),
  JSON.stringify({
    kind: 'record', id: 'edge_band/edge', name: '边缘带', order: 0,
    before_lines: 10, after_lines: 12, added: 0, removed: 0, hunks: [], layers: [], meta: {},
    pass: 1, stage: 'edge_band', feature_ids: ['F-1'], annotation_ids: ['A-1'],
    layer_indices: [2], input_range: { start: 3, end: 5 }, geometry_refs: [{ kind: 'edge_move', id: 'F-1' }],
  }),
  JSON.stringify({
    kind: 'record', id: 'pass2/insert_bottom_glue', name: '底面涂胶块插入', order: 1,
    before_lines: 12, after_lines: 20, added: 0, removed: 0, hunks: [], layers: [], meta: {},
    pass: 2, stage: 'pass2', annotation_ids: ['A-1'],
    output_range: { start: 13, end: 20 },
    operations: [{ type: 'insert', output_range: { start: 13, end: 20 } }],
  }),
  JSON.stringify({ kind: 'summary', schema_version: 1, output_name: 'a.gcode', output_sha256: 'y', output_lines: 20, records: 2 }),
].join('\n')

describe('buildWorkbenchModel', () => {
  it('按 pass 分组，建立事件与注释索引', () => {
    const model = buildWorkbenchModel(parseTrace(DOC))
    expect(eventsOfPass(model, 1).map((e) => e.id)).toEqual(['edge_band/edge'])
    expect(eventsOfPass(model, 2).map((e) => e.id)).toEqual(['pass2/insert_bottom_glue'])
    expect(model.features).toEqual([expect.objectContaining({ id: 'F-1', status: 'identified' })])
    expect(model.annotations).toEqual([
      expect.objectContaining({ id: 'A-1', createdBy: '0:edge_band/edge', consumedBy: ['1:pass2/insert_bottom_glue'] }),
    ])
    expect(model.byFeature.get('F-1')).toHaveLength(1)
    expect(model.byAnnotation.get('A-1')).toHaveLength(2)
    expect(model.byInstance.get('0:edge_band/edge')?.order).toBe(0)
  })

  it('同名事件按 order 保留全部实例', () => {
    const twice = DOC + '\n' + JSON.stringify({
      kind: 'record', id: 'edge_band/edge', name: '边缘带', order: 2,
      before_lines: 10, after_lines: 12, added: 0, removed: 0, hunks: [], layers: [], meta: {},
      pass: 1, stage: 'edge_band', feature_ids: ['F-2'], geometry_refs: [],
    })
    const doc = parseTrace(twice)
    const model = buildWorkbenchModel(doc)

    expect(model.events.filter((e) => e.id === 'edge_band/edge')).toHaveLength(2)
    expect(model.byInstance.has('0:edge_band/edge')).toBe(true)
    expect(model.byInstance.has('2:edge_band/edge')).toBe(true)
  })

  it('旧 trace 没有新字段时模型为空但不报错', () => {
    const old = DOC.replace(/,"pass":[12],"stage":"[^"]+"|,"feature_ids":\[[^\]]+\]|,"annotation_ids":\[[^\]]+\]|,"layer_indices":\[[^\]]+\]|,"input_range":\{[^}]+\}|,"geometry_refs":\[[^\]]+\]|,"output_range":\{[^}]+\}|,"operations":\[[^\]]+\]/g, '')
    const model = buildWorkbenchModel(parseTrace(old))
    expect(model.events).toHaveLength(2)
    expect(model.events.every((e) => !e.hasDetails)).toBe(true)
    expect(model.features).toEqual([])
    expect(model.annotations).toEqual([])
  })
})
