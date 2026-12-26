/*
 * 高度分档（试验台口径）：按每步移动的 Z 档把涂胶块分成低/中/高三类。
 *
 *   · low    —— normalZ：正常落笔高度（真正贴面涂胶）
 *   · raised —— raisedZ：边缘带抬升（EdgeLift，笔离面 0.5mm）
 *   · high   —— up：段间跳转/平飞高度（不涂胶）
 *
 * `hideRaised` 时只保留 low，用来直接看「实际低位涂到多少」。
 */

import type { LabBlock, LabMove, Point } from './parse'

export type HeightClass = 'low' | 'raised' | 'high'

/** 内核短段免边缘抬升 / 小面积停留的判定长度（mm），用于 lab 同口径统计 */
export const SMALL_AREA_MAX_LENGTH_MM = 2.0

export interface HeightPiece {
  points: Point[]
  cls: HeightClass
  lengthMm: number
}

export interface HeightStats {
  /** 正常落笔高度（贴面）的移动长度 */
  lowMm: number
  /** 边缘抬升档的移动长度 */
  raisedMm: number
  /** 跳转/平飞档的移动长度（不涂胶） */
  highMm: number
  /** 低位占落笔总量（low + raised）的比例 0..1；没落笔为 0 */
  lowRatio: number
  /** 连续低位涂胶段里长度 ≤ SMALL_AREA_MAX_LENGTH_MM 的段数 */
  smallLowRuns: number
  /** 产物里「小面积低位停留」G4 次数 */
  dwellCount: number
}

export function heightClassOf(level: LabMove['level']): HeightClass {
  return level === 'normal' ? 'low' : level === 'raised' ? 'raised' : 'high'
}

function moveLen(m: LabMove): number {
  return Math.hypot(m.to.x - m.from.x, m.to.y - m.from.y)
}

export function heightStats(block: LabBlock): HeightStats {
  let lowMm = 0
  let raisedMm = 0
  let highMm = 0
  for (const m of block.moves) {
    const len = moveLen(m)
    if (len <= 0) continue
    const cls = heightClassOf(m.level)
    if (cls === 'low') lowMm += len
    else if (cls === 'raised') raisedMm += len
    else highMm += len
  }
  const coating = lowMm + raisedMm
  return {
    lowMm,
    raisedMm,
    highMm,
    lowRatio: coating > 0 ? lowMm / coating : 0,
    smallLowRuns: heightPieces(block, true).filter(
      (p) => p.lengthMm <= SMALL_AREA_MAX_LENGTH_MM,
    ).length,
    dwellCount: block.dwellCount,
  }
}

/** 把连续同档的移动拼成折线；`hideRaised` = 只保留低位（正常落笔） */
export function heightPieces(block: LabBlock, hideRaised = false): HeightPiece[] {
  const out: HeightPiece[] = []
  let cur: HeightPiece | null = null
  let last: Point | null = null
  for (const m of block.moves) {
    const cls = heightClassOf(m.level)
    if (hideRaised && cls !== 'low') {
      cur = null
      last = null
      continue
    }
    const len = moveLen(m)
    if (len <= 1e-9) continue
    const contiguous =
      cur !== null &&
      last !== null &&
      cur.cls === cls &&
      Math.abs(last.x - m.from.x) < 1e-6 &&
      Math.abs(last.y - m.from.y) < 1e-6
    if (!contiguous || cur === null) {
      cur = { points: [m.from, m.to], cls, lengthMm: len }
      out.push(cur)
    } else {
      cur.points.push(m.to)
      cur.lengthMm += len
    }
    last = m.to
  }
  return out
}
