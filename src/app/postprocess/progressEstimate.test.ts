import { describe, expect, it } from 'vitest'

import {
  PROGRESS_IDLE_MS,
  PROGRESS_STALL_MS,
  estimateEtaMs,
  estimateProgress,
  formatSecondsParts,
  recordProgressPoint,
} from './progressEstimate'

describe('进度时间估算', () => {
  it('相同百分比不重复记点，进度变化才记', () => {
    let pts = recordProgressPoint([], 1000, 16)
    pts = recordProgressPoint(pts, 2000, 16)
    expect(pts).toHaveLength(1)
    pts = recordProgressPoint(pts, 3000, 20)
    expect(pts).toHaveLength(2)
    expect(pts[1]).toEqual({ at: 3000, percent: 20 })
  })

  it('停滞时剩余时间不再随时间增长（旧公式会越等越久）', () => {
    const pts = recordProgressPoint(
      recordProgressPoint([], 1000, 16),
      3000,
      20,
    )
    const early = estimateEtaMs(pts, 4000, 20)
    const later = estimateEtaMs(pts, 60_000, 20)
    expect(early).not.toBeNull()
    expect(later).not.toBeNull()
    expect(later).toBeLessThanOrEqual(early!)
  })

  it('没有两个样本 / 进度太低 / 无增量时不给 ETA', () => {
    expect(estimateEtaMs([], Date.now(), 20)).toBeNull()
    expect(estimateEtaMs([{ at: 1000, percent: 3 }], 2000, 3)).toBeNull()
    const flat = [
      { at: 1000, percent: 16 },
      { at: 2000, percent: 16 },
    ]
    expect(estimateEtaMs(flat, 3000, 16)).toBeNull()
  })

  it('给出停滞时长与当前步骤已用时', () => {
    const est = estimateProgress(
      [{ at: 1000, percent: 16 }],
      1000 + PROGRESS_STALL_MS + 500,
      16,
      1000,
      500,
    )
    expect(est.stalledMs).toBe(PROGRESS_STALL_MS + 500)
    expect(est.stepElapsedMs).toBe(PROGRESS_STALL_MS + 1000)
    expect(PROGRESS_IDLE_MS).toBeLessThan(PROGRESS_STALL_MS)
    expect(formatSecondsParts(125_000)).toEqual({ m: 2, s: 5, sec: 125 })
  })
})
