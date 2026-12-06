import { describe, expect, it } from 'vitest'

import { parseTrace, pairsWithTrace, traceLayersOf, traceNameOf } from './trace'

const DOC = [
  JSON.stringify({
    kind: 'header',
    schema_version: 1,
    input_name: 'a.gcode',
    input_sha256: 'abc',
    input_lines: 3,
  }),
  JSON.stringify({
    kind: 'record',
    id: 'scan',
    name: '第一遍扫描',
    order: 0,
    before_lines: 3,
    after_lines: 4,
    added: 1,
    removed: 0,
    hunks: [
      {
        before_start: 2,
        before_end: 2,
        after_start: 2,
        after_end: 3,
        before: ['b'],
        after: ['b', 'MARK'],
        truncated: false,
      },
    ],
    layers: [{ layer_index: 2, after_start: 2, after_end: 3 }],
    meta: { glueLayers: 1 },
  }),
  JSON.stringify({
    kind: 'summary',
    schema_version: 1,
    output_name: 'a.gcode',
    output_sha256: 'def',
    output_lines: 4,
    records: 1,
  }),
].join('\n')

describe('trace 文件配对与解析', () => {
  it('trace 名与产物名一一对应', () => {
    expect(traceNameOf('a/b.gcode')).toBe('b_trace.jsonl')
    expect(pairsWithTrace('b.gcode', 'b_trace.jsonl')).toBe(true)
    expect(pairsWithTrace('b.gcode', 'other_trace.jsonl')).toBe(false)
  })

  it('解析 header / record / summary', () => {
    const doc = parseTrace(DOC)
    expect(doc.issues).toEqual([])
    expect(doc.header.inputSha256).toBe('abc')
    expect(doc.records).toHaveLength(1)
    expect(doc.records[0]?.hunks[0]?.after).toEqual(['b', 'MARK'])
    expect(doc.summary.outputSha256).toBe('def')
    expect(traceLayersOf(doc.records[0]!)).toEqual([2])
  })

  it('版本不符与条数不符都要报出来', () => {
    const bad = DOC.replace('"schema_version":1', '"schema_version":9')
    expect(parseTrace(bad).issues).toContain('trace 版本 9，lab 只认 1')
    const broken = DOC.replace('"records":1', '"records":2')
    expect(parseTrace(broken).issues.some((x) => x.includes('记录条数不符'))).toBe(true)
  })

  it('坏 JSON 不抛异常', () => {
    const doc = parseTrace('{oops\n' + DOC)
    expect(doc.issues.some((x) => x.includes('不是 JSON'))).toBe(true)
  })

  it('旧 trace 缺新字段时给空集合，不臆造', () => {
    const rec = parseTrace(DOC).records[0]
    expect(rec?.pass).toBeUndefined()
    expect(rec?.stage).toBeUndefined()
    expect(rec?.inputRange).toBeUndefined()
    expect(rec?.layerIndices).toEqual([])
    expect(rec?.operations).toEqual([])
  })

  it('解析 additive 事件字段并过滤未知操作', () => {
    const doc = [
      JSON.stringify({ kind: 'header', schema_version: 1, input_name: 'a.gcode', input_sha256: 'x', input_lines: 10 }),
      JSON.stringify({
        kind: 'record', id: 'edge_band/edge', name: '边缘带', order: 0,
        before_lines: 10, after_lines: 12, added: 0, removed: 0, hunks: [], layers: [], meta: {},
        pass: 1, stage: 'edge_band',
        input_range: { start: 3, end: 5 }, output_range: { start: 4, end: 6 },
        layer_indices: [2], feature_ids: ['F-1'], annotation_ids: ['A-128'],
        operations: [
          { type: 'insert', source_range: { start: 3, end: 5 }, output_range: { start: 4, end: 6 } },
          { type: 'bogus' },
        ],
        geometry_refs: [{ kind: 'feature', id: 'F-1' }], reason: 'edge distance',
      }),
      JSON.stringify({ kind: 'summary', schema_version: 1, output_name: 'a.gcode', output_sha256: 'y', output_lines: 12, records: 1 }),
    ].join('\n')
    const rec = parseTrace(doc).records[0]
    expect(rec?.pass).toBe(1)
    expect(rec?.stage).toBe('edge_band')
    expect(rec?.inputRange).toEqual({ start: 3, end: 5 })
    expect(rec?.outputRange).toEqual({ start: 4, end: 6 })
    expect(rec?.layerIndices).toEqual([2])
    expect(rec?.featureIds).toEqual(['F-1'])
    expect(rec?.annotationIds).toEqual(['A-128'])
    expect(rec?.geometryRefs).toEqual([{ kind: 'feature', id: 'F-1' }])
    expect(rec?.reason).toBe('edge distance')
    expect(rec?.operations).toEqual([{ type: 'insert', sourceRange: { start: 3, end: 5 }, outputRange: { start: 4, end: 6 } }])
  })
})
