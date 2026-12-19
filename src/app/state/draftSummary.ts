/*
 * 参数草稿摘要的**唯一判定**：把后端 `PresetDraftSummary | null` 或一次读取失败
 * 归成三态，各处不再各写一遍 `changed || unverifiable`、也不再拿 `false` 兜读失败。
 *
 *   clean    真正未修改（没有草稿 / `absent` / `clean`）
 *   dirty    存在未保存改动（`changed`）
 *   unknown  无法确认（`unverifiable` 有草稿但比不了；或摘要还没读到 / 读失败）
 *
 * 读失败 / 状态未知**不是** `clean`：关窗前该拦还要拦（`draftNeedsGuard`），
 * 参数页也不会拿它当成「可以安全丢弃草稿」。
 */
import type { DraftEditState, PresetDraftSummary } from '../../api/contract'

export type DraftKind = 'clean' | 'dirty' | 'unknown'

export interface DraftView {
  kind: DraftKind
  /** 后端草稿状态；`null` = 这次没读到（loading / error） */
  state: DraftEditState | null
  /** 改的是哪一份；读失败 / 没草稿时为 null */
  fileName: string | null
  /** 用户线落点；云端线或没有时为 null */
  path: string | null
  /** 读失败时的技术细节（原样，由界面翻译） */
  detail: string | null
}

export const DRAFT_CLEAN: DraftView = {
  kind: 'clean',
  state: 'absent',
  fileName: null,
  path: null,
  detail: null,
}

export function draftReading(): DraftView {
  return { kind: 'unknown', state: null, fileName: null, path: null, detail: null }
}

export function draftReadFailed(detail: string): DraftView {
  return { kind: 'unknown', state: null, fileName: null, path: null, detail }
}

/** 把一次成功读到的摘要（或 `null`=没有草稿）归成三态 */
export function draftViewOf(summary: PresetDraftSummary | null): DraftView {
  if (summary === null) return DRAFT_CLEAN
  const base = {
    state: summary.state,
    fileName: summary.sourceFileName ?? null,
    path: summary.path ?? null,
    detail: null,
  }
  if (summary.state === 'changed') return { ...base, kind: 'dirty' }
  if (summary.state === 'unverifiable') return { ...base, kind: 'unknown' }
  return { ...base, kind: 'clean' }
}

/**
 * 界面要不要标「未保存」/ 算不算确实有一份能放弃的草稿：
 * 只认后端确实说跟来源不同或比不了的那两态（读失败不知道是哪一份，不标行）。
 */
export function draftShowsUnsaved(view: DraftView): boolean {
  return view.state === 'changed' || view.state === 'unverifiable'
}

/** 关窗 / 覆盖前要不要防一手：只能确认 `clean` 才放行 */
export function draftNeedsGuard(view: DraftView): boolean {
  return view.kind !== 'clean'
}
