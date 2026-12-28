import type { VisionFrame, VisionIssue, VisionMeasurement, VisionObservations, VisionResult } from '../../api'

export interface Shot {
  name: string
  analysis?: VisionResult<VisionFrame>
  confirmed?: boolean
}

export function reason(shot: Shot, mode: VisionObservations['kind']): VisionIssue | null {
  const result = shot.analysis
  if (!result) return null
  if ('rejected' in result) return result.rejected
  if (mode === 'shaft') return result.value.axis ? null : 'axis'
  return result.value.contact ? null : 'contact'
}

export type DetectionKey =
  | 'vision.loading'
  | 'vision.detected.contact'
  | 'vision.detected.axis'
  | 'vision.detected.none'
  | `vision.issue.${VisionIssue}`

/** Per-photo detection status so the operator can see what was found, or the
 * exact rejection step, before confirming anything. */
export function detection(shot: Shot): DetectionKey {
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
    const analysis = shots[current]?.analysis
    if (!analysis || !('value' in analysis) || !analysis.value.contact) return null
    return { kind: mode, point: analysis.value.contact, origin: analysis.value.origin }
  }
  const axes = shots.flatMap(({ confirmed, analysis }) =>
    confirmed && analysis && 'value' in analysis && analysis.value.axis ? [analysis.value.axis] : [],
  )
  return axes.length >= 3 ? { kind: mode, axes } : null
}

export function copyValues({ compensation: [x, y] }: VisionMeasurement) {
  return `XOffset = ${x.toFixed(2)}\nYOffset = ${y.toFixed(2)}`
}
