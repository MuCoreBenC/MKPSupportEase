/*
 * 支撑面面片（lab 侧，与内核 `support_face.rs` 同一口径）：
 * 当前层支撑材料（Support / Support interface / Support ironing）的线段按
 * 「端点相接 / 线间重叠」做连通分量。并排支撑线（间距 0.377mm，半宽各 0.21）
 * 连成同一面片；相隔较远的面各自成片。
 */

import type { BBox, Point, PrintModel, PrintKind } from './parse'
import type { Stroke } from './band'
import { layerStrokes } from './under'

/** 支撑材料类别（支撑本体 + 支撑面 + 熨烫面） */
export const FACE_SUPPORT_KINDS: readonly PrintKind[] = ['support', 'supportFace', 'ironing']

/** 线宽半宽估算（与内核默认 0.42 线宽一致） */
const HALF_MM = 0.21
/** 同面连通额外容差（与内核 LINK_EPS_MM 同值） */
const LINK_EPS_MM = 0.08
/** 点查询容差 */
const QUERY_PAD_MM = 0.25
/** 空间索引格子边长（mm） */
const GRID_CELL_MM = 2.0

export interface FacePatch {
  id: number
  bbox: BBox
  lengthMm: number
  strokeCount: number
}

export interface FaceStroke {
  from: Point
  to: Point
  face: number
}

export interface FaceAssignment {
  patches: FacePatch[]
  strokes: FaceStroke[]
}

function pointSegDist(p: Point, a: Point, b: Point): number {
  const dx = b.x - a.x
  const dy = b.y - a.y
  const len2 = dx * dx + dy * dy
  if (len2 < 1e-12) return Math.hypot(p.x - a.x, p.y - a.y)
  const t = Math.max(0, Math.min(1, ((p.x - a.x) * dx + (p.y - a.y) * dy) / len2))
  return Math.hypot(p.x - (a.x + t * dx), p.y - (a.y + t * dy))
}

function segSegDist(a0: Point, a1: Point, b0: Point, b1: Point): number {
  return Math.min(
    pointSegDist(a0, b0, b1),
    pointSegDist(a1, b0, b1),
    pointSegDist(b0, a0, a1),
    pointSegDist(b1, a0, a1),
  )
}

/** 取当前层支撑面面片；没有支撑路径返回 null */
export function buildLayerFaces(
  print: PrintModel,
  layerIndex: number,
): FaceAssignment | null {
  const strokes = layerStrokes(print, layerIndex, FACE_SUPPORT_KINDS)
  if (strokes.length === 0) return null
  const n = strokes.length
  const boxes = strokes.map((s) => ({
    minX: Math.min(s.from.x, s.to.x) - HALF_MM - LINK_EPS_MM,
    maxX: Math.max(s.from.x, s.to.x) + HALF_MM + LINK_EPS_MM,
    minY: Math.min(s.from.y, s.to.y) - HALF_MM - LINK_EPS_MM,
    maxY: Math.max(s.from.y, s.to.y) + HALF_MM + LINK_EPS_MM,
  }))
  const parent = Array.from({ length: n }, (_, i) => i)
  const find = (x: number): number => {
    let r = x
    while (parent[r] !== r) r = parent[r]!
    let cur = x
    while (parent[cur] !== r) {
      const next = parent[cur]!
      parent[cur] = r
      cur = next
    }
    return r
  }
  const union = (a: number, b: number): void => {
    const ra = find(a)
    const rb = find(b)
    if (ra !== rb) parent[rb] = ra
  }
  const buckets = new Map<string, number[]>()
  const keyOf = (cx: number, cy: number): string => `${cx},${cy}`
  const put = (map: Map<string, number[]>, cx: number, cy: number, i: number): void => {
    const k = keyOf(cx, cy)
    const list = map.get(k)
    if (list === undefined) map.set(k, [i])
    else list.push(i)
  }
  boxes.forEach((b, i) => {
    const [x0, x1] = [Math.floor(b.minX / GRID_CELL_MM), Math.floor(b.maxX / GRID_CELL_MM)]
    const [y0, y1] = [Math.floor(b.minY / GRID_CELL_MM), Math.floor(b.maxY / GRID_CELL_MM)]
    for (let cy = y0; cy <= y1; cy += 1) {
      for (let cx = x0; cx <= x1; cx += 1) put(buckets, cx, cy, i)
    }
  })
  const seen = new Map<number, number>()
  for (let i = 0; i < n; i += 1) {
    const b = boxes[i]!
    const [x0, x1] = [Math.floor(b.minX / GRID_CELL_MM), Math.floor(b.maxX / GRID_CELL_MM)]
    const [y0, y1] = [Math.floor(b.minY / GRID_CELL_MM), Math.floor(b.maxY / GRID_CELL_MM)]
    const candidates: number[] = []
    for (let cy = y0; cy <= y1; cy += 1) {
      for (let cx = x0; cx <= x1; cx += 1) {
        const list = buckets.get(keyOf(cx, cy))
        if (list === undefined) continue
        for (const j of list) {
          if (j <= i || seen.get(j) === i) continue
          seen.set(j, i)
          candidates.push(j)
        }
      }
    }
    const a = strokes[i]!
    for (const j of candidates) {
      const bStroke = strokes[j]!
      if (segSegDist(a.from, a.to, bStroke.from, bStroke.to) <= HALF_MM * 2 + LINK_EPS_MM) {
        union(i, j)
      }
    }
  }
  const rootToFace = new Map<number, number>()
  const faceOf = new Array<number>(n)
  const patchAcc: FacePatch[] = []
  for (let i = 0; i < n; i += 1) {
    const root = find(i)
    let fid = rootToFace.get(root)
    if (fid === undefined) {
      fid = patchAcc.length
      rootToFace.set(root, fid)
      patchAcc.push({
        id: fid,
        bbox: {
          minX: Number.POSITIVE_INFINITY,
          minY: Number.POSITIVE_INFINITY,
          maxX: Number.NEGATIVE_INFINITY,
          maxY: Number.NEGATIVE_INFINITY,
        },
        lengthMm: 0,
        strokeCount: 0,
      })
    }
    faceOf[i] = fid
    const s = strokes[i]!
    const p = patchAcc[fid]!
    p.bbox.minX = Math.min(p.bbox.minX, s.from.x, s.to.x)
    p.bbox.maxX = Math.max(p.bbox.maxX, s.from.x, s.to.x)
    p.bbox.minY = Math.min(p.bbox.minY, s.from.y, s.to.y)
    p.bbox.maxY = Math.max(p.bbox.maxY, s.from.y, s.to.y)
    p.lengthMm += Math.hypot(s.to.x - s.from.x, s.to.y - s.from.y)
    p.strokeCount += 1
  }
  return {
    patches: patchAcc,
    strokes: strokes.map((s, i) => ({ from: s.from, to: s.to, face: faceOf[i]! })),
  }
}

/** 点落在哪个面片（中心线 ± 半宽 + 查询容差）；落空 null */
export function faceOfPoint(assignment: FaceAssignment, x: number, y: number): number | null {
  const reach = HALF_MM + QUERY_PAD_MM
  let best: number | null = null
  let bestD = reach
  for (const s of assignment.strokes) {
    const d = pointSegDist({ x, y }, s.from, s.to)
    if (d <= bestD) {
      bestD = d
      best = s.face
    }
  }
  return best
}

/** 支撑面层（含 offset）里离某点最近的面片；未命中返回 null */
export function patchOfStroke(assignment: FaceAssignment, stroke: Stroke): number | null {
  const mid = {
    x: (stroke.from.x + stroke.to.x) / 2,
    y: (stroke.from.y + stroke.to.y) / 2,
  }
  return faceOfPoint(assignment, mid.x, mid.y)
}

export function faceColor(face: number, palette: readonly string[]): string {
  return palette[face % palette.length] as string
}
