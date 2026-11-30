/*
 * 引导状态机 —— **纯函数**（不碰 DOM、不碰 localStorage），判据都住在这里。
 *
 * 三个动作，别的一律不许有：
 *   推进（点了目标）· 跳过（= 完成）· 重置（设置页「重看引导」/ 关掉再打开）
 *
 * ★ "这一步现在显不显示"不在这里 —— 那要看锚点还在不在页面上（`dom.ts`）。
 *   这里只回答"该做第几步""做完了没有"，于是切页 / 开关模态框都不会把进度弄丢。
 */
import type { TourDef, TourProgress, TourStep } from './types'

/** 还没开始 */
export const EMPTY_PROGRESS: TourProgress = { step: 0, done: false }

/** 一份存下来的进度收敛到合法值：越界 / 坏值一律当"还没开始" */
export function normalizeProgress(raw: unknown, total: number): TourProgress {
  if (typeof raw !== 'object' || raw === null) return EMPTY_PROGRESS
  const v = raw as { step?: unknown; done?: unknown }
  const step = typeof v.step === 'number' && Number.isInteger(v.step) ? v.step : 0
  if (step < 0 || step >= total) return EMPTY_PROGRESS
  return { step, done: v.done === true }
}

/** 当前该做哪一步（做完了 / 没有步骤 ⇒ `null`） */
export function stepAt(tour: TourDef, p: TourProgress): TourStep | null {
  if (p.done) return null
  return tour.steps[p.step] ?? null
}

/** 走一步；最后一步之后就是"做完了" */
export function advance(p: TourProgress, total: number): TourProgress {
  const next = p.step + 1
  return next >= total ? { step: 0, done: true } : { step: next, done: false }
}

/** 跳过 = 这一趟做完了（不在本次会话再出现） */
export function finish(): TourProgress {
  return { step: 0, done: true }
}

/** 这一趟现在要不要参与渲染：开关开着、且没做完 */
export function isRunning(p: TourProgress, enabled: boolean): boolean {
  return enabled && !p.done
}

/** 一趟引导的进度表（一个 localStorage 键装全部：一次读、一次写、一处广播） */
export type TourMap = Record<string, TourProgress>

/** 从进度表里取某一趟；没有 / 坏了 = 还没开始 */
export function progressIn(map: TourMap, id: string, total: number): TourProgress {
  return normalizeProgress(map[id], total)
}

/** 把某一趟写回进度表（**不改原表**） */
export function withProgress(map: TourMap, id: string, p: TourProgress): TourMap {
  return { ...map, [id]: p }
}
