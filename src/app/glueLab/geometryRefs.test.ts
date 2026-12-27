/*
 * 几何引用必须落到产物里真实存在的移动上；层内序号不能当行号用。
 */

import { describe, expect, it } from 'vitest'

import { buildGlobalMoveIndex } from './gcodeGeometry'
import { parseGeometryRefId, resolveGeometryRefs } from './geometryRefs'
import type { GeometryRef } from './geometryRefs'
import { indexLines, splitLines } from './lines'
import { parseBlocks } from './parse'

const LINES = [
  ';MKP_BEGIN paint ev=1 z=0.2',
  'G1 Z6.80',
  ...Array.from({ length: 17 }, (_, i) => `G1 X${i + 1}.000 Y0.000`),
  ';MKP_END paint',
].join('\n')

const blocks = parseBlocks(LINES)
const index = indexLines(splitLines(LINES), blocks)

const edgeRef = (i: number): GeometryRef => ({
  kind: 'edge_move',
  id: `edge:${i}@${i.toFixed(3)},0.000,${(i + 1).toFixed(3)},0.000`,
})

describe('parseGeometryRefId', () => {
  it('带坐标的引用解析出起终点与层内序号', () => {
    expect(parseGeometryRefId('edge:7@1.500,2.000,3.500,4.000')).toEqual({
      localLine: 7,
      from: { x: 1.5, y: 2 },
      to: { x: 3.5, y: 4 },
    })
  })

  it('旧引用只有层内序号，不带坐标', () => {
    expect(parseGeometryRefId('edge:14')).toEqual({ localLine: 14 })
    expect(parseGeometryRefId('其它')).toEqual({})
  })
})

describe('resolveGeometryRefs', () => {
  it('16 个边缘引用全部命中真实移动', () => {
    const refs = Array.from({ length: 16 }, (_, i) => edgeRef(i + 1))
    const result = resolveGeometryRefs(refs, refs.map((r) => r.id), blocks, index)

    expect(result.unresolved).toEqual([])
    expect(result.resolved).toHaveLength(16)
    result.resolved.forEach((hit, i) => {
      expect(hit.blockIndex).toBe(0)
      expect(hit.moveIndex).toBe(i + 1)
      expect(hit.from).toEqual({ x: i + 1, y: 0 })
      expect(hit.to).toEqual({ x: i + 2, y: 0 })
      expect(hit.center).toEqual({ x: i + 1.5, y: 0 })
    })
  })

  it('反向写的坐标也命中同一条移动', () => {
    const ref: GeometryRef = { kind: 'edge_move', id: 'edge:1@2.000,0.000,1.000,0.000' }
    const result = resolveGeometryRefs([ref], ['edge:1'], blocks, index)
    expect(result.resolved[0]?.moveIndex).toBe(1)
    expect(result.unresolved).toEqual([])
  })

  it('全局索引能把不在涂胶块里的引用解析成真实 move', () => {
    const lines = [
      '; start printing object, unique label id: 321',
      '; FEATURE: Support ironing',
      'G1 Z6.12',
      'G1 X102.707 Y98.820',
      'G1 X102.707 Y103.694 E0.02363',
    ]
    const global = buildGlobalMoveIndex(lines)
    const result = resolveGeometryRefs(
      [{ kind: 'edge_move', id: 'edge:10@102.707,98.820,102.707,103.694' }],
      ['edge:10'],
      blocks,
      null,
      global,
    )

    expect(result.unresolved).toEqual([])
    expect(result.resolved[0]).toMatchObject({
      line: lines.length - 1,
      blockIndex: -1,
      objectId: 321,
      layerIndex: 0,
      printKind: 'ironing',
      domain: 'print',
    })
  })

  it('全局索引命中多行时明确报不可定位，不静默选一个', () => {
    const lines = [
      '; start printing object, unique label id: 321',
      '; FEATURE: Support ironing',
      'G1 Z6.12',
      'G1 X102.707 Y98.820',
      'G1 X102.707 Y103.694 E0.02',
      '; start printing object, unique label id: 376',
      'G1 Z7.00',
      'G1 X200.000 Y200.000',
      'G1 X102.707 Y98.820',
      'G1 X102.707 Y103.694 E0.02',
    ]
    const global = buildGlobalMoveIndex(lines)
    const result = resolveGeometryRefs(
      [{ kind: 'edge_move', id: 'edge:10@102.707,98.820,102.707,103.694' }],
      ['edge:10'],
      blocks,
      null,
      global,
    )

    expect(result.resolved).toEqual([])
    expect(result.unresolved[0]?.reason).toBe('坐标命中多条全局移动，无法唯一确定')
  })

  it('旧 ID 与找不到的坐标都明确报不可定位', () => {
    const result = resolveGeometryRefs(
      [
        { kind: 'edge_move', id: 'edge:14' },
        { kind: 'edge_move', id: 'edge:1@9.000,9.000,9.100,9.000' },
      ],
      ['edge:14', 'edge:1'],
      blocks,
      index,
    )

    expect(result.resolved).toEqual([])
    expect(result.unresolved.map((r) => r.reason)).toEqual([
      '旧 ID 只有层内序号，没有坐标，无法定位到真实路径',
      '坐标在产物里找不到对应移动',
    ])
  })
})
