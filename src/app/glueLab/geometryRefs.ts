/*
 * 把一个几何引用解析成试验台已有的移动对象。
 *
 * 内核给的是 `edge:<层内序号>@x1,y1,x2,y2`：层内序号不能跨块定位，
 * 坐标能与产物里某条移动的起终点对上，才把它变成 `(块, 移动下标)`。
 * 对不上就明确报不可定位，不猜一个行号出来。
 */

import { findGlobalMovesBySegment } from './gcodeGeometry'
import type { GlobalMove, GlobalMoveIndex } from './gcodeGeometry'
import type { LineIndex } from './lines'
import type { LabBlock, Point, PrintKind } from './parse'

export interface GeometryRef {
  kind: string
  id: string
}

const COORD_REF = /^edge:(\d+)@(-?\d+(?:\.\d+)?),(-?\d+(?:\.\d+)?),(-?\d+(?:\.\d+)?),(-?\d+(?:\.\d+)?)$/
const LOCAL_REF = /^edge:(\d+)$/

export interface ResolvedGeometryRef {
  /** 在事件 `geometryRefs` 里的下标，右栏点击就靠它回指 */
  index: number
  refId: string
  featureId?: string
  kind: string
  /** 内核 id 里的层内序号，只作展示，不参与定位 */
  localLine: number
  blockIndex: number
  moveIndex: number
  /** 产物全文 0 基行号 */
  line: number
  from: Point
  to: Point
  center: Point
  /** 全局 move 命中时带上真实身份；只命中涂胶块时留空 */
  global?: GlobalMove
  objectId?: number
  layerIndex?: number
  printKind?: PrintKind
  domain?: 'print' | 'paint'
}

export interface UnresolvedGeometryRef {
  index: number
  refId: string
  featureId?: string
  kind: string
  reason: string
}

export interface GeometryRefsResolution {
  resolved: ResolvedGeometryRef[]
  unresolved: UnresolvedGeometryRef[]
}

export interface ParsedGeometryRefId {
  localLine?: number
  from?: Point
  to?: Point
}

export function parseGeometryRefId(id: string): ParsedGeometryRefId {
  const text = id.trim()
  const withCoords = COORD_REF.exec(text)
  if (withCoords !== null) {
    return {
      localLine: Number(withCoords[1]),
      from: { x: Number(withCoords[2]), y: Number(withCoords[3]) },
      to: { x: Number(withCoords[4]), y: Number(withCoords[5]) },
    }
  }
  const localOnly = LOCAL_REF.exec(text)
  return localOnly === null ? {} : { localLine: Number(localOnly[1]) }
}

function keyOf(p: Point): string {
  return `${p.x.toFixed(3)},${p.y.toFixed(3)}`
}

interface MoveKey {
  blockIndex: number
  moveIndex: number
  line: number
}

function segmentKey(from: Point, to: Point): string {
  return `${keyOf(from)}|${keyOf(to)}`
}

/**
 * 全局索引优先：命中唯一真实 G-code move 就带上 object/layer/类别身份。
 * 没有全局索引或没命中时才退回涂胶块；`lineIndex` 只用来核对块内行号。
 */
export function resolveGeometryRefs(
  refs: readonly GeometryRef[],
  featureIds: readonly string[],
  blocks: readonly LabBlock[],
  lineIndex?: LineIndex | null,
  global?: GlobalMoveIndex | null,
): GeometryRefsResolution {
  const bySegment = new Map<string, MoveKey>()
  blocks.forEach((block, blockIndex) => {
    block.moves.forEach((move, moveIndex) => {
      const key = segmentKey(move.from, move.to)
      if (bySegment.has(key)) return
      if (lineIndex !== null && lineIndex !== undefined) {
        const at = lineIndex.moveOfLine[move.line]
        if (at !== moveIndex || lineIndex.blockOfLine[move.line] !== blockIndex) return
      }
      bySegment.set(key, { blockIndex, moveIndex, line: move.line })
    })
  })

  const resolved: ResolvedGeometryRef[] = []
  const unresolved: UnresolvedGeometryRef[] = []

  refs.forEach((ref, i) => {
    const featureId = featureIds[i]
    const base = { index: i, refId: ref.id, kind: ref.kind, ...(featureId === undefined ? {} : { featureId }) }
    const parsed = parseGeometryRefId(ref.id)
    if (parsed.from === undefined || parsed.to === undefined) {
      unresolved.push({
        ...base,
        reason: '旧 ID 只有层内序号，没有坐标，无法定位到真实路径',
      })
      return
    }

    if (global !== null && global !== undefined) {
      const globalHits = findGlobalMovesBySegment(global, parsed.from, parsed.to)
      if (globalHits.length > 1) {
        unresolved.push({ ...base, reason: '坐标命中多条全局移动，无法唯一确定' })
        return
      }
      const globalHit = globalHits[0]
      if (globalHit !== undefined) {
        resolved.push({
          ...base,
          localLine: parsed.localLine ?? 0,
          blockIndex: globalHit.blockIndex ?? -1,
          moveIndex: globalHit.moveIndex ?? -1,
          line: globalHit.line,
          from: globalHit.from,
          to: globalHit.to,
          center: {
            x: (globalHit.from.x + globalHit.to.x) / 2,
            y: (globalHit.from.y + globalHit.to.y) / 2,
          },
          global: globalHit,
          objectId: globalHit.objectId,
          layerIndex: globalHit.layerIndex,
          printKind: globalHit.kind,
          domain: globalHit.domain,
        })
        return
      }
    }

    const hit =
      bySegment.get(segmentKey(parsed.from, parsed.to)) ??
      bySegment.get(segmentKey(parsed.to, parsed.from))
    if (hit === undefined) {
      unresolved.push({ ...base, reason: '坐标在产物里找不到对应移动' })
      return
    }
    const move = blocks[hit.blockIndex].moves[hit.moveIndex]
    resolved.push({
      ...base,
      localLine: parsed.localLine ?? 0,
      blockIndex: hit.blockIndex,
      moveIndex: hit.moveIndex,
      line: hit.line,
      from: move.from,
      to: move.to,
      center: { x: (move.from.x + move.to.x) / 2, y: (move.from.y + move.to.y) / 2 },
    })
  })

  return { resolved, unresolved }
}
