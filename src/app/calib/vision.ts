import type { VisionFrame, VisionIssue, VisionMeasurement, VisionObservations, VisionPoint, VisionResult } from '../../api'

export interface Shot {
  name: string
  /** Object URL of the original, unmodified photo. */
  photo?: string
  analysis?: VisionResult<VisionFrame>
  confirmed?: boolean
  /** Tip picked by the operator on the original photo (normalized [0,1]). */
  picked?: VisionPoint
}

type Homo = readonly number[]

/** Board-normalized [0,1] -> CAD millimetres -> original-photo normalized [0,1]. */
export function boardToPhoto(p: VisionPoint, frame: VisionFrame): VisionPoint {
  const [a, b, c, d, e, f, g, h]: Homo = frame.mapNorm
  const x = (2 * p[0] - 1) * frame.half
  const y = (1 - 2 * p[1]) * frame.half
  const z = 1 + g * x + h * y
  return [(a * x + b * y + c) / z, (d * x + e * y + f) / z]
}

/** Original-photo normalized [0,1] -> CAD millimetres -> board-normalized [0,1]. */
export function photoToBoard(p: VisionPoint, frame: VisionFrame): VisionPoint {
  const [a, b, c, d, e, f, g, h]: Homo = frame.mapNorm
  // Solve the 2x2 linear system from (a-g*u)x + (b-h*u)y = u-c, etc.
  const A = a - g * p[0]
  const B = b - h * p[0]
  const C = d - g * p[1]
  const D = e - h * p[1]
  const det = A * D - B * C
  if (Math.abs(det) < 1e-9) return p
  const r1 = p[0] - c
  const r2 = p[1] - f
  const x = (r1 * D - B * r2) / det
  const y = (A * r2 - r1 * C) / det
  return [(1 + x / frame.half) / 2, (1 - y / frame.half) / 2]
}

export function reason(shot: Shot, mode: VisionObservations['kind']): VisionIssue | null {
  const result = shot.analysis
  if (!result) return null
  if ('rejected' in result) return result.rejected
  if (mode === 'shaft') return result.value.axis ? null : 'axis'
  // In contact mode the operator can pick the visible tip on any located plate,
  // so an automatic round-mark candidate is optional rather than required.
  return null
}

export type DetectionKey =
  | 'vision.loading'
  | 'vision.detected.contact'
  | 'vision.detected.axis'
  | 'vision.detected.none'
  | 'vision.picked'
  | `vision.issue.${VisionIssue}`

/** Per-photo detection status so the operator can see what was found, or the
 * exact rejection step, before confirming anything. */
export function detection(shot: Shot): DetectionKey {
  if (shot.picked) return 'vision.picked'
  const result = shot.analysis
  if (!result) return 'vision.loading'
  if ('rejected' in result) return `vision.issue.${result.rejected}`
  if (result.value.contact) return 'vision.detected.contact'
  if (result.value.axis) return 'vision.detected.axis'
  return 'vision.detected.none'
}

/** Only the current photo can supply a confirmed in-plane point. Never
 * pool those points with the free-height shaft silhouettes. */
export function observations(
  shots: Shot[],
  current: number,
  mode: VisionObservations['kind'],
): VisionObservations | null {
  if (mode === 'contact') {
    const shot = shots[current]
    const analysis = shot?.analysis
    if (!analysis || !('value' in analysis)) return null
    const frame = analysis.value
    const point = shot.picked
      ? photoToBoard(shot.picked, frame)
      : frame.contact
    if (!point) return null
    return { kind: mode, point, origin: frame.origin }
  }
  const axes = shots.flatMap(({ confirmed, analysis }) =>
    confirmed && analysis && 'value' in analysis && analysis.value.axis ? [analysis.value.axis] : [],
  )
  return axes.length >= 3 ? { kind: mode, axes } : null
}

export function copyValues({ compensation: [x, y] }: VisionMeasurement) {
  return `XOffset = ${x.toFixed(2)}\nYOffset = ${y.toFixed(2)}`
}
