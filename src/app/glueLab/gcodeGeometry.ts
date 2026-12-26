/*
 * 产物 G-code 的全局移动索引。
 *
 * `blocks` 只装涂胶块，`PrintModel` 只装打印本体；这两边都不认识"第几行是哪条移动"。
 * 几何引用要落到真实路径上，就要有一份全文索引，保留每条移动的对象、层、类别、
 * 行号与端点。坐标只用来查候选，不冒充稳定身份。
 */

import { kindOfFeature } from './parse'
import type { BBox, Point, PrintKind } from './parse'

export interface Point3 extends Point {
  z: number
}

export interface GlobalMove {
  /** 产物全文 0 基行号 */
  line: number
  from: Point3
  to: Point3
  objectId: number
  kind: PrintKind
  /** `layers` 里的下标；涂胶块内或抬笔空走可能是 -1 */
  layerIndex: number
  domain: 'print' | 'paint'
  blockIndex?: number
  moveIndex?: number
  /** 这条移动是不是挤出（带正 E） */
  extrusion: boolean
}

export interface GlobalMoveIndex {
  moves: GlobalMove[]
  byLine: Map<number, GlobalMove>
  bySegment: Map<string, GlobalMove[]>
  /** 与 `PrintModel.layers` 同源：只由挤出移动的 Z 决定 */
  layers: number[]
}

const BLOCK_BEGIN = ';MKP_BEGIN paint'
const BLOCK_END = ';MKP_END paint'
const OBJECT_START = '; start printing object'
const OBJECT_STOP = '; stop printing object'
const LABEL = /label id:\s*(\d+)/
const AXIS = {
  X: /X(-?(?:\d+(?:\.\d*)?|\.\d+))/,
  Y: /Y(-?(?:\d+(?:\.\d*)?|\.\d+))/,
  Z: /Z(-?(?:\d+(?:\.\d*)?|\.\d+))/,
} as const
const E_VALUE = /\bE(-?(?:\d+(?:\.\d*)?|\.\d+))/

function axis(line: string, name: keyof typeof AXIS): number | null {
  const m = AXIS[name].exec(line)
  return m === null ? null : Number(m[1])
}

function keyOf(p: Point): string {
  return `${p.x.toFixed(3)},${p.y.toFixed(3)}`
}

function segmentKey(from: Point, to: Point): string {
  return `${keyOf(from)}|${keyOf(to)}`
}

interface RawGlobalMove {
  line: number
  from: Point3
  to: Point3
  objectId: number
  kind: PrintKind
  zKey: string
  domain: 'print' | 'paint'
  blockIndex: number
  moveIndex: number
  extrusion: boolean
}

/** 全文扫描一次；不复用 `blocks`，也不把非涂胶路径塞进 `blocks`。 */
export function buildGlobalMoveIndex(lines: readonly string[]): GlobalMoveIndex {
  const raw: RawGlobalMove[] = []
  const layerKeys = new Set<string>()
  let objectId = 0
  let kind: PrintKind = 'other'
  let x = 0
  let y = 0
  let z = 0
  let hasPos = false
  let inPaint = false
  let blockIndex = -1
  let moveInBlock = 0

  lines.forEach((rawLine, line) => {
    const t = rawLine.trim()
    if (t.startsWith(BLOCK_BEGIN)) {
      inPaint = true
      blockIndex += 1
      moveInBlock = 0
      return
    }
    if (t.startsWith(BLOCK_END)) {
      inPaint = false
      return
    }
    if (t.startsWith(OBJECT_START)) {
      const m = LABEL.exec(t)
      objectId = m === null ? 0 : Number(m[1])
      return
    }
    if (t.startsWith(OBJECT_STOP)) {
      objectId = 0
      return
    }
    if (t.startsWith('; FEATURE:')) {
      kind = kindOfFeature(t.slice('; FEATURE:'.length))
      return
    }
    if (!t.startsWith('G1 ') && !t.startsWith('G2 ') && !t.startsWith('G3 ')) return

    const nz = axis(t, 'Z')
    const nx = axis(t, 'X')
    const ny = axis(t, 'Y')
    if (nz !== null) z = nz
    if (nx === null && ny === null) return
    const from: Point3 = hasPos ? { x, y, z } : { x: nx ?? x, y: ny ?? y, z }
    if (nx !== null) x = nx
    if (ny !== null) y = ny
    hasPos = true

    const em = E_VALUE.exec(t)
    const extrusion = em !== null && Number(em[1]) > 0
    const moveKind: PrintKind = extrusion ? kind : 'travel'
    const zKey = z.toFixed(3)
    if (extrusion && !inPaint) layerKeys.add(zKey)

    raw.push({
      line,
      from,
      to: { x, y, z },
      objectId,
      kind: moveKind,
      zKey,
      domain: inPaint ? 'paint' : 'print',
      ...(inPaint ? { blockIndex, moveIndex: moveInBlock++ } : { blockIndex: -1, moveIndex: -1 }),
      extrusion,
    })
  })

  const layerZ = [...layerKeys].map(Number).sort((a, b) => a - b)
  const layerOf = new Map(layerZ.map((value, index) => [value.toFixed(3), index]))
  const moves: GlobalMove[] = raw.map((m) => ({
    line: m.line,
    from: m.from,
    to: m.to,
    objectId: m.objectId,
    kind: m.kind,
    layerIndex: layerOf.get(m.zKey) ?? -1,
    domain: m.domain,
    ...(m.blockIndex >= 0 ? { blockIndex: m.blockIndex, moveIndex: m.moveIndex } : {}),
    extrusion: m.extrusion,
  }))
  const byLine = new Map(moves.map((move) => [move.line, move]))
  const bySegment = new Map<string, GlobalMove[]>()
  for (const move of moves) {
    const key = segmentKey(move.from, move.to)
    const list = bySegment.get(key) ?? []
    list.push(move)
    bySegment.set(key, list)
  }
  return { moves, byLine, bySegment, layers: layerZ }
}

/**
 * 起终点完整匹配；正反两个方向都算同一条路径。
 * 命中多行时全部返回，由调用方决定是否唯一；不在这里静默挑一个。
 */
export function findGlobalMovesBySegment(
  index: GlobalMoveIndex,
  from: Point,
  to: Point,
): GlobalMove[] {
  const forward = index.bySegment.get(segmentKey(from, to)) ?? []
  const reverse = index.bySegment.get(segmentKey(to, from)) ?? []
  return [...new Map([...forward, ...reverse].map((move) => [move.line, move])).values()]
}

export function boundsOfGlobalMoves(moves: readonly GlobalMove[]): BBox | null {
  let minX = Infinity
  let minY = Infinity
  let maxX = -Infinity
  let maxY = -Infinity
  for (const move of moves) {
    for (const p of [move.from, move.to]) {
      minX = Math.min(minX, p.x)
      minY = Math.min(minY, p.y)
      maxX = Math.max(maxX, p.x)
      maxY = Math.max(maxY, p.y)
    }
  }
  return Number.isFinite(minX) ? { minX, minY, maxX, maxY } : null
}
