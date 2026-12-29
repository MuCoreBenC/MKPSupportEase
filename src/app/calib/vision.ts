import type { VisionFrame, VisionIssue, VisionMeasurement, VisionObservations, VisionPoint, VisionResult } from '../../api'

export interface Shot {
  name: string
  /** Identity of the source file so re-importing the same photo is a no-op. */
  key?: string
  /** Object URL of the original, unmodified photo. */
  photo?: string
  analysis?: VisionResult<VisionFrame>
  /** Tip picked by the operator on the original photo (normalized [0,1]). */
  picked?: VisionPoint
}

/** Same name, size and modification time => same source photo. */
export function fileKey(file: File): string {
  return `${file.name}\u0000${file.size}\u0000${file.lastModified}`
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

/** A fit that corroborates too few locator marks is likely a mis-match. */
export function suspect(frame: VisionFrame): boolean {
  return frame.confidence < 0.85
}

export function reason(shot: Shot): VisionIssue | null {
  const result = shot.analysis
  if (!result) return null
  if ('rejected' in result) return result.rejected
  return null
}

export type DetectionKey =
  | 'vision.loading'
  | 'vision.ready'
  | 'vision.picked'
  | `vision.issue.${VisionIssue}`

/** Per-photo detection status so the operator can see what was found, or the
 * exact rejection step, before confirming anything. */
export function detection(shot: Shot): DetectionKey {
  if (shot.picked) return 'vision.picked'
  const result = shot.analysis
  if (!result) return 'vision.loading'
  if ('rejected' in result) return `vision.issue.${result.rejected}`
  // Analysis only locates the calibration plate. Whether the tip is raised or
  // touching the plate is an operator decision, so never infer that state here.
  return 'vision.ready'
}

/** Only the current photo can supply a confirmed in-plane point. Never
 * pool those points with the free-height shaft silhouettes. */
export function observations(
  shots: Shot[],
  current: number,
): VisionObservations | null {
  const shot = shots[current]
  const analysis = shot?.analysis
  if (!analysis || !('value' in analysis) || !shot.picked) return null
  const frame = analysis.value
  return {
    kind: 'contact',
    point: photoToBoard(shot.picked, frame),
    origin: frame.origin,
  }
}

export function copyValues({ compensation: [x, y] }: VisionMeasurement) {
  return `XOffset = ${x.toFixed(2)}\nYOffset = ${y.toFixed(2)}`
}
