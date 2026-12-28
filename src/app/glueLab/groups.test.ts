/*
 * 分组辅助判据：只拿合成 bbox 断言，不拿真产物 —— 真产物的分组随模型变，
 * 拿它当断言只会天天红；真实内核分组由产物注释在试验台里验收。
 */

import { describe, expect, it } from 'vitest'

import {
  bboxGap,
  bboxIoU,
  groupSegmentsBySurface,
  groupSegmentsGlobal,
  parseGroupMarks,
  polylineLength,
  segmentInfos,
} from './groups'
import type { SegInfo } from './groups'
import type { GroupMark } from './parse'
import type { LabBlock } from './parse'

const seg = (
  index: number,
  minX: number,
  minY: number,
  maxX: number,
  maxY: number,
  lengthMm = 0,
): SegInfo => ({
  index,
  firstLine: 100 + index,
  points: [],
  bbox: { minX, minY, maxX, maxY },
  lengthMm,
})

describe('bboxIoU / bboxGap', () => {
  it('重叠 bbox 的 IoU 大于 0', () => {
    expect(bboxIoU(seg(0, 0, 0, 10, 10).bbox, seg(1, 5, 5, 15, 15).bbox)).toBeGreaterThan(0)
  })

  it('退化 bbox（单点）的 IoU 记 0', () => {
    expect(bboxIoU(seg(0, 5, 5, 5, 5).bbox, seg(1, 0, 0, 10, 10).bbox)).toBe(0)
  })

  it('间隙是切比雪夫 max(gapX, gapY)，不是欧氏距离', () => {
    /* 对角相距 3 / 3：欧氏 4.24，切比雪夫 3 */
    expect(bboxGap(seg(0, 0, 0, 10, 10).bbox, seg(1, 13, 13, 20, 20).bbox)).toBe(3)
  })

  it('相交 bbox 的间隙为 0', () => {
    expect(bboxGap(seg(0, 0, 0, 10, 10).bbox, seg(1, 5, 5, 15, 15).bbox)).toBe(0)
  })
})

const mark = (
  line: number,
  kind: 'begin' | 'end',
  index: number,
  occ = 1,
  extra: Partial<GroupMark> = {},
): GroupMark => ({
  line,
  kind,
  index,
  lengthMm: 0,
  feedMmMin: null,
  waitMs: 0,
  protocol: true,
  occ,
  of: 2,
  run: null,
  ...extra,
})

describe('parseGroupMarks', () => {
  it('按行号读事务：同一 id 的重复 occ 归并成一个逻辑组', () => {
    const segs = [
      { ...seg(0, 0, 0, 1, 1, 3), firstLine: 15 },
      { ...seg(1, 10, 0, 11, 1, 5), firstLine: 35 },
      { ...seg(2, 0, 2, 1, 3, 4), firstLine: 55 },
    ]
    const marks = [
      mark(10, 'begin', 1, 1, { lengthMm: 7, feedMmMin: 4200, waitMs: 0 }),
      mark(20, 'end', 1, 1),
      mark(30, 'begin', 2, 1, { lengthMm: 5, feedMmMin: 5400, waitMs: 2000 }),
      mark(40, 'end', 2, 1),
      mark(50, 'begin', 1, 2),
      mark(60, 'end', 1, 2),
    ]
    const result = parseGroupMarks(segs, marks)
    expect(result.issues).toEqual([])
    expect(result.groups.map((g) => g.members)).toEqual([[0, 2], [1]])
    expect(result.groups[0]?.lengthMm).toBe(7)
    expect(result.groups[0]?.feedMmMin).toBe(4200)
    expect(result.groups[1]?.feedMmMin).toBe(5400)
    expect(result.groups[1]?.waitMs).toBe(2000)
  })

  it('发现 BEGIN 未闭合与无主 END', () => {
    const result = parseGroupMarks(
      [],
      [mark(5, 'end', 2, 1, { of: 1 }), mark(10, 'begin', 1, 1, { of: 1 })],
    )
    expect(result.issues.map((x) => x.code)).toEqual(['end-without-begin', 'begin-without-end'])
  })

  it('发现重复 occ 与 id 缺口', () => {
    const result = parseGroupMarks(
      [],
      [
        mark(10, 'begin', 1, 1),
        mark(20, 'end', 1, 1),
        mark(30, 'begin', 1, 1),
        mark(40, 'end', 1, 1),
        mark(50, 'begin', 3, 1),
        mark(60, 'end', 3, 1),
      ],
    )
    expect(result.issues.map((x) => x.code)).toContain('duplicate-occ')
    expect(result.issues.map((x) => x.code)).toContain('id-gap')
  })

  it('发现注释长度与 lab 实算不一致', () => {
    const segs = [{ ...seg(0, 0, 0, 1, 1, 10), firstLine: 15 }]
    const marks = [
      mark(10, 'begin', 1, 1, { lengthMm: 14, of: 1 }),
      mark(20, 'end', 1, 1),
    ]
    const result = parseGroupMarks(segs, marks)
    expect(result.issues.map((x) => x.code)).toContain('length-mismatch')
  })
})

describe('groupSegmentsGlobal', () => {
  it('空输入给空组', () => {
    expect(groupSegmentsGlobal([])).toEqual([])
  })

  it('隔着远段的两段，全局聚类会并回去', () => {
    /* A 在左、B 在右、C 回到 A 身边；A 与 C 重叠 ⇒ 同组。 */
    const segs = [seg(0, 0, 0, 10, 10, 3), seg(1, 30, 0, 40, 10, 4), seg(2, 5, 5, 15, 15, 5)]
    const groups = groupSegmentsGlobal(segs)
    expect(groups).toHaveLength(2)
    expect(groups[0]?.members).toEqual([0, 2])
    expect(groups[0]?.lengthMm).toBe(8)
    expect(groups[1]?.members).toEqual([1])
  })

  it('相交直接并组，依据记 iou', () => {
    const groups = groupSegmentsGlobal([
      seg(0, 0, 0, 10, 10, 3),
      seg(1, 5, 5, 15, 15, 4),
    ])
    expect(groups).toHaveLength(1)
    expect(groups[0]?.members).toEqual([0, 1])
    expect(groups[0]?.reasons[1]).toEqual({ kind: 'iou' })
    expect(groups[0]?.lengthMm).toBe(7)
  })

  it('间隙小于阈值才并，依据带毫米数', () => {
    const groups = groupSegmentsGlobal([
      seg(0, 0, 0, 10, 10),
      seg(1, 11.5, 0, 20, 10),
    ])
    expect(groups).toHaveLength(1)
    expect(groups[0]?.reasons[1]).toEqual({ kind: 'gap', mm: 1.5 })
  })

  it('间隙不小于阈值保持两组', () => {
    const groups = groupSegmentsGlobal([
      seg(0, 0, 0, 10, 10),
      seg(1, 13, 0, 20, 10),
    ])
    expect(groups).toHaveLength(2)
  })

  it('成员升序、组按首段排序', () => {
    const groups = groupSegmentsGlobal([
      seg(0, 0, 0, 10, 10),
      seg(1, 100, 0, 110, 10),
      seg(2, 5, 5, 15, 15),
    ])
    expect(groups.map((g) => g.members)).toEqual([[0, 2], [1]])
    expect(groups.map((g) => g.index)).toEqual([0, 1])
  })

  it('传递连通：A-B 相交、B-C 相交，A-C 不相交也算一组', () => {
    const groups = groupSegmentsGlobal([
      seg(0, 0, 0, 10, 10),
      seg(1, 8, 0, 18, 10),
      seg(2, 16, 0, 26, 10),
    ])
    expect(groups).toHaveLength(1)
    expect(groups[0]?.members).toEqual([0, 1, 2])
  })

  it('组 bbox 会跟着长大：先并成一条长条，再回头吞掉旁边的段', () => {
    /* 先把 1、3、4 并成 (0,0,22,5) 这一条，段 2 就在里面了。 */
    const segs = [
      seg(0, 0, 0, 10, 1),
      seg(1, 12, 0, 22, 1),
      seg(2, 0, 2, 10, 3),
      seg(3, 0, 4, 22, 5),
    ]
    const groups = groupSegmentsGlobal(segs)
    expect(groups).toHaveLength(1)
    expect(groups[0]?.members).toEqual([0, 1, 2, 3])
  })
})

describe('groupSegmentsBySurface', () => {
  const surfaces = [
    { id: 1, bbox: { minX: 0, minY: 0, maxX: 100, maxY: 100 } },
    { id: 2, bbox: { minX: 200, minY: 0, maxX: 300, maxY: 100 } },
  ]

  it('同一片面的段不管隔多远都归一组', () => {
    const groups = groupSegmentsBySurface(
      [seg(0, 10, 10, 20, 20, 3), seg(1, 80, 80, 90, 90, 4)],
      surfaces,
    )
    expect(groups).toHaveLength(1)
    expect(groups[0]?.members).toEqual([0, 1])
    expect(groups[0]?.reasons[1]).toEqual({ kind: 'surface' })
    expect(groups[0]?.lengthMm).toBe(7)
  })

  it('不同面分开，哪怕挨着', () => {
    const groups = groupSegmentsBySurface(
      [seg(0, 10, 10, 20, 20), seg(1, 210, 10, 220, 20)],
      surfaces,
    )
    expect(groups).toHaveLength(2)
    expect(groups[0]?.members).toEqual([0])
    expect(groups[1]?.members).toEqual([1])
  })

  it('一片都没落进去 ⇒ 面外组，排最后并打标', () => {
    const groups = groupSegmentsBySurface(
      [seg(0, 10, 10, 20, 20), seg(1, 150, 50, 160, 60)],
      surfaces,
    )
    expect(groups).toHaveLength(2)
    expect(groups[0]?.outside).toBeUndefined()
    expect(groups[1]?.outside).toBe(true)
    expect(groups[1]?.members).toEqual([1])
    expect(groups[1]?.reasons[0]).toEqual({ kind: 'first' })
  })

  it('没有面数据时全部算面外', () => {
    const groups = groupSegmentsBySurface([seg(0, 0, 0, 10, 10)], [])
    expect(groups).toHaveLength(1)
    expect(groups[0]?.outside).toBe(true)
  })

  it('段跨两片时按中心归属，不按包围盒重叠', () => {
    const groups = groupSegmentsBySurface(
      [seg(0, 90, 40, 210, 60)],
      surfaces,
    )
    /* 中心 (150,50) 不在任何一片里 */
    expect(groups[0]?.outside).toBe(true)
  })
})

describe('segmentInfos', () => {
  it('把 LabBlock 的段落翻成折线、bbox 与长度', () => {
    const block: LabBlock = {
      index: 0,
      beginLine: 1,
      endLine: 9,
      moves: [
        { line: 10, from: { x: 0, y: 0 }, to: { x: 10, y: 0 }, z: 1, level: 'normal', travel: false },
        { line: 11, from: { x: 10, y: 0 }, to: { x: 10, y: 5 }, z: 1, level: 'normal', travel: false },
        { line: 12, from: { x: 10, y: 5 }, to: { x: 30, y: 5 }, z: 5, level: 'up', travel: true },
        { line: 13, from: { x: 30, y: 5 }, to: { x: 30, y: 15 }, z: 1, level: 'normal', travel: false },
      ],
      segments: [
        { first: 0, last: 1, firstLine: 10 },
        { first: 3, last: 3, firstLine: 13 },
      ],
      layerZ: 0.6,
      normalZ: 1,
      raisedZ: null,
      liftMm: 0,
      bbox: { minX: 0, minY: 0, maxX: 30, maxY: 15 },
      note: null,
      groupMarks: [],
      dwellCount: 0,
    }

    const infos = segmentInfos(block)
    expect(infos).toHaveLength(2)
    expect(infos[0]?.points).toEqual([
      { x: 0, y: 0 },
      { x: 10, y: 0 },
      { x: 10, y: 5 },
    ])
    expect(infos[0]?.lengthMm).toBe(15)
    expect(infos[0]?.bbox).toEqual({ minX: 0, minY: 0, maxX: 10, maxY: 5 })
    expect(infos[1]?.lengthMm).toBe(10)
    expect(infos[1]?.firstLine).toBe(13)
  })

  it('段内短跳转（同高空走）不算涂胶长度', () => {
    const block: LabBlock = {
      index: 0,
      beginLine: 1,
      endLine: 9,
      moves: [
        { line: 10, from: { x: 0, y: 0 }, to: { x: 10, y: 0 }, z: 1, level: 'normal', travel: false },
        { line: 11, from: { x: 10, y: 0 }, to: { x: 12, y: 0 }, z: 1, level: 'normal', travel: true },
        { line: 12, from: { x: 12, y: 0 }, to: { x: 12, y: 10 }, z: 1, level: 'normal', travel: false },
      ],
      segments: [{ first: 0, last: 2, firstLine: 10 }],
      layerZ: 0.6,
      normalZ: 1,
      raisedZ: null,
      liftMm: 0,
      bbox: { minX: 0, minY: 0, maxX: 12, maxY: 10 },
      note: null,
      groupMarks: [],
      dwellCount: 0,
    }
    const infos = segmentInfos(block)
    /* 10 + 10；中间那 2mm 是空走 */
    expect(infos[0]?.lengthMm).toBe(20)
  })

  it('折线长度按相邻点累加', () => {
    expect(
      polylineLength([
        { x: 0, y: 0 },
        { x: 3, y: 4 },
        { x: 3, y: 4 },
      ]),
    ).toBe(5)
  })
})
