/*
 * 垂直投影对照（lab 试验判据）。
 *
 * 回答一件事：某层支撑面的正上方（Z 更高）第一层有材料的层是什么——模型、支撑、还是空的。
 *   · 模型 → 该处垂直投影上有模型接触，可以涂胶；
 *   · 支撑 → 支撑叠支撑（多层支撑面/界面），不涂；
 *   · 无材料 → 上方是空气，不涂。
 *
 * 与内核 `contact_region` 的逐点口径一致：按层 Z 升序向上找，同一层先查模型再查支撑
 * （同层模型优先），该层该点没有材料就继续向上。判定半径按两层默认半宽和（0.42mm）估算。
 */

import type { Stroke } from './band'
import type { Point, PrintKind, PrintModel } from './parse'
import { layerStrokes } from './under'

export type ProjectionClass = 'model' | 'support' | 'none'
export type ProjectionMaterial = 'model' | 'support'

/** 模型类别（零件本体） */
export const PROJECTION_MODEL_KINDS: readonly PrintKind[] = ['outer', 'inner', 'fill']
/** 支撑材料类别（支撑本体 / 支撑面 / 熨烫） */
export const PROJECTION_SUPPORT_KINDS: readonly PrintKind[] = [
  'support',
  'supportFace',
  'ironing',
]

/** 判定「碰得到」的半宽和（mm）：模型与支撑各按 0.21 估 */
export const PROJECTION_REACH_MM = 0.42

/** 支撑面层取路径的退化链：支撑面 → 熨烫 → 支撑体 */
const FACE_KINDS_CHAIN: readonly (readonly PrintKind[])[] = [
  ['supportFace'],
  ['ironing'],
  ['support'],
]

/** 一条标注（或拆小的）线段归到哪一类 */
export interface ProjectionSegment {
  from: Point
  to: Point
  cls: ProjectionClass
  lengthMm: number
}

/** 上方第一材料层的投影线段（淡色背景） */
export interface ProjectionStroke {
  from: Point
  to: Point
  kind: ProjectionMaterial
}

export interface ProjectionLengths {
  model: number
  support: number
  none: number
}

export interface ProjectionResult {
  layerIndex: number
  layerZ: number
  /** 当前支撑面层按上方材料分好类的路径（已按 ≤ 2mm 拆段） */
  segments: ProjectionSegment[]
  /** 上方第一材料层的淡色投影 */
  aboveStrokes: ProjectionStroke[]
  /** 上方材料层在 print.layers 里的下标（去重升序） */
  aboveLayers: number[]
  lengths: ProjectionLengths
  /** 整层结论：有模型接触 → model；否则有支撑 → support；否则 none */
  verdict: ProjectionClass
  reachMm: number
}

export interface AboveVerdict {
  layerIndex: number
  kind: ProjectionMaterial
}

interface LayerMaterials {
  model: Stroke[]
  support: Stroke[]
}

const materialCache = new WeakMap<PrintModel, LayerMaterials[]>()

/** 每层的模型 / 支撑线段（按 print 缓存一次；换文件是新对象自然失效） */
export function layerMaterials(print: PrintModel): LayerMaterials[] {
  const hit = materialCache.get(print)
  if (hit !== undefined) return hit
  const out = print.layers.map((_, i) => ({
    model: layerStrokes(print, i, PROJECTION_MODEL_KINDS),
    support: layerStrokes(print, i, PROJECTION_SUPPORT_KINDS),
  }))
  materialCache.set(print, out)
  return out
}

function nearStroke(px: number, py: number, s: Stroke, reach: number): boolean {
  const { from, to } = s
  if (
    px < Math.min(from.x, to.x) - reach ||
    px > Math.max(from.x, to.x) + reach ||
    py < Math.min(from.y, to.y) - reach ||
    py > Math.max(from.y, to.y) + reach
  ) {
    return false
  }
  const dx = to.x - from.x
  const dy = to.y - from.y
  const len2 = dx * dx + dy * dy
  const t =
    len2 > 0 ? Math.max(0, Math.min(1, ((px - from.x) * dx + (py - from.y) * dy) / len2)) : 0
  return Math.hypot(px - (from.x + dx * t), py - (from.y + dy * t)) <= reach
}

function touchesAny(strokes: readonly Stroke[], x: number, y: number, reach: number): boolean {
  for (const s of strokes) {
    if (nearStroke(x, y, s, reach)) return true
  }
  return false
}

/** `layerIndex` 层之上第一个在该点有材料的层；先查模型再查支撑（同层模型优先） */
export function aboveMaterialAt(
  print: PrintModel,
  layerIndex: number,
  x: number,
  y: number,
  reach: number = PROJECTION_REACH_MM,
): AboveVerdict | null {
  const mats = layerMaterials(print)
  for (let li = layerIndex + 1; li < mats.length; li += 1) {
    const m = mats[li]
    if (m === undefined) continue
    if (touchesAny(m.model, x, y, reach)) return { layerIndex: li, kind: 'model' }
    if (touchesAny(m.support, x, y, reach)) return { layerIndex: li, kind: 'support' }
  }
  return null
}

function splitStroke(s: Stroke, maxPieceMm: number): Stroke[] {
  const dx = s.to.x - s.from.x
  const dy = s.to.y - s.from.y
  const len = Math.hypot(dx, dy)
  if (len <= maxPieceMm || len === 0) return [s]
  const n = Math.ceil(len / maxPieceMm)
  const out: Stroke[] = []
  let prev = s.from
  for (let k = 1; k <= n; k += 1) {
    const t = k / n
    const next = k === n ? s.to : { x: s.from.x + dx * t, y: s.from.y + dy * t }
    out.push({ from: prev, to: next })
    prev = next
  }
  return out
}

/**
 * 把某一支撑面层的路径按「正上方第一材料层」分类。
 * 该层没有支撑面路径（supportFace / ironing / support 都空）时返回 `null`。
 */
export function classifySupportLayer(
  print: PrintModel,
  layerIndex: number,
  reach: number = PROJECTION_REACH_MM,
): ProjectionResult | null {
  if (layerIndex < 0 || layerIndex >= print.layers.length) return null
  let face: Stroke[] = []
  for (const kinds of FACE_KINDS_CHAIN) {
    face = layerStrokes(print, layerIndex, kinds)
    if (face.length > 0) break
  }
  if (face.length === 0) return null

  const lengths: ProjectionLengths = { model: 0, support: 0, none: 0 }
  const segments: ProjectionSegment[] = []
  const aboveSet = new Set<number>()
  for (const s of face) {
    for (const piece of splitStroke(s, 2)) {
      const mid = { x: (piece.from.x + piece.to.x) / 2, y: (piece.from.y + piece.to.y) / 2 }
      const verdict = aboveMaterialAt(print, layerIndex, mid.x, mid.y, reach)
      const cls: ProjectionClass = verdict === null ? 'none' : verdict.kind
      if (verdict !== null) aboveSet.add(verdict.layerIndex)
      const lengthMm = Math.hypot(piece.to.x - piece.from.x, piece.to.y - piece.from.y)
      lengths[cls] += lengthMm
      segments.push({ from: piece.from, to: piece.to, cls, lengthMm })
    }
  }

  const mats = layerMaterials(print)
  const aboveLayers = [...aboveSet].sort((a, b) => a - b)
  const aboveStrokes: ProjectionStroke[] = []
  for (const li of aboveLayers) {
    const m = mats[li]
    if (m === undefined) continue
    for (const s of m.model) aboveStrokes.push({ from: s.from, to: s.to, kind: 'model' })
    for (const s of m.support) aboveStrokes.push({ from: s.from, to: s.to, kind: 'support' })
  }

  const verdict: ProjectionClass =
    lengths.model > 0 ? 'model' : lengths.support > 0 ? 'support' : 'none'
  return {
    layerIndex,
    layerZ: print.layers[layerIndex] as number,
    segments,
    aboveStrokes,
    aboveLayers,
    lengths,
    verdict,
    reachMm: reach,
  }
}

/** 结论文案（三类可能同时出现，用「；」分隔） */
export function describeProjection(result: ProjectionResult): string {
  const parts: string[] = []
  if (result.lengths.model > 0) parts.push('上方：模型 · 接触')
  if (result.lengths.support > 0) parts.push('上方：支撑（支撑叠支撑）· 不涂')
  if (result.lengths.none > 0) parts.push('上方：无材料 · 不涂')
  return parts.length === 0 ? '这一层没有支撑路径' : parts.join('；')
}
