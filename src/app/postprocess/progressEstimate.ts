/*
 * 后处理进度的时间估算（2026-12-20，替换「已跑时间 × 剩余百分比 / 当前百分比」的旧 ETA）。
 *
 * 旧公式在进度卡住时会把「已经等的时间」按固定比例摊到剩余部分，于是真实百分比不动、
 * 剩余时间却一直变长（5:42 → 9:50 → 21:31）。这里只做两件事：
 *   1. 用最近一段**真实进度增量**估算剩余时间（长时间无新进度时不估，返回 null）；
 *   2. 给出「多久没有新进度 / 当前步骤已用时」，让界面在停滞时改说人话而不是撒谎的 ETA。
 *
 * 纯函数、可单测；React 组件只负责把时间点喂进来并每秒取一次结果。
 */

export interface ProgressPoint {
  /** Date.now() 毫秒 */
  at: number
  /** 当时的真实全局百分比（`percentOf` 计算值） */
  percent: number
}

export interface ProgressEstimate {
  /** 预计还需毫秒；无可靠速率时 null */
  etaMs: number | null
  /** 距上一次真实进度变化的毫秒数（无变化记录时 0） */
  stalledMs: number
  /** 当前步骤从开始到现在的毫秒数 */
  stepElapsedMs: number
}

/** 多久没有新进度就开始把 ETA 换成「当前步骤已用时」 */
export const PROGRESS_IDLE_MS = 15_000
/** 连续多久没有新进度显示「仍在处理当前步骤，已等待 …」（与看门狗早警阈值一致：2 分钟） */
export const PROGRESS_STALL_MS = 120_000
/** 估算速率只回看这么久（过老的样本不代表当前速度） */
export const RATE_WINDOW_MS = 30_000

/**
 * 记录一次真实进度变化，并压掉过老的样本。
 *
 * **相同百分比不重复记点** —— 否则停滞时点会一直追加，速率被摊成 0 又看不出停顿起点。
 */
export function recordProgressPoint(
  points: ProgressPoint[],
  at: number,
  percent: number,
): ProgressPoint[] {
  const last = points.length > 0 ? points[points.length - 1] : undefined
  if (last !== undefined && Math.abs(last.percent - percent) < 1e-9) return points
  const next = [...points, { at, percent }]
  while (next.length > 2 && at - next[0]!.at > RATE_WINDOW_MS) next.shift()
  return next
}

/** 根据最近的进度样本估算速率 / 剩余时间；进度不变或没有两个点时为 null。 */
export function estimateEtaMs(
  points: ProgressPoint[],
  now: number,
  percent: number,
): number | null {
  if (percent < 5 || points.length < 2) return null
  const latest = points[points.length - 1]!
  const earliest = points[0]!
  const dt = latest.at - earliest.at
  const dp = latest.percent - earliest.percent
  if (dt < 1000 || dp <= 0) return null
  /* 当前实际百分比比最新样本还小（重开/倒退）时不拿旧速率外推 */
  if (percent < latest.percent - 1e-6) return null
  const rate = dp / dt
  if (!(rate > 0) || !Number.isFinite(rate)) return null
  const left = (100 - percent) / rate
  if (!Number.isFinite(left) || left <= 0) return null
  /* `now` 留给未来按最新事件时间戳修正；这里只按最近一段真实速率算，停滞时不靠它增长 */
  void now
  return left
}

export function estimateProgress(
  points: ProgressPoint[],
  now: number,
  percent: number,
  lastProgressAt: number | null,
  stepStartedAt: number,
): ProgressEstimate {
  return {
    etaMs: estimateEtaMs(points, now, percent),
    stalledMs: lastProgressAt === null ? 0 : Math.max(0, now - lastProgressAt),
    stepElapsedMs: Math.max(0, now - stepStartedAt),
  }
}

export function formatSecondsParts(ms: number): { m: number; s: number; sec: number } {
  const sec = Math.max(0, Math.round(ms / 1000))
  return { m: Math.floor(sec / 60), s: sec % 60, sec }
}
