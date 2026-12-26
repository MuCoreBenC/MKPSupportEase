/*
 * 参数修改历史的状态纯函数：稳定身份钥匙、读回规范化、悬空未保存校正与落盘快照。
 *
 * 历史账本按「文件稳定身份」存在盘上，但前端状态机还额外持有内存 log / savedBatches。
 * 2026-12-21 实测的竞态：保存后重开弹窗，历史从「已保存」退成「未保存」甚至消失。
 * 这里把钥匙、状态派生与快照构造收成纯函数，让 useParams 只管时机，不再各写一遍口径。
 */

export type HistoryOrigin = 'local' | 'preset'

export interface HistoryIdentityInput {
  origin: HistoryOrigin
  path?: string | null
  fileName?: string | null
  identityId?: string | null
  contentId?: string | null
}

function firstNonEmpty(...values: Array<string | null | undefined>): string {
  for (const value of values) {
    const trimmed = value?.trim() ?? ''
    if (trimmed !== '') return trimmed
  }
  return ''
}

/**
 * 当前编辑目标的稳定历史身份（不是完整 key）：本地文件优先稳定 identityId，
 * 旧数据退回 contentId / 路径；云端线用文件名。
 *
 * contentId 会随文件内容/版本变化，不能作为新数据的主钥匙 —— 只在旧数据没有
 * identityId 时兜底。
 */
export function historyIdentityOf(input: HistoryIdentityInput): string {
  if (input.origin === 'preset') {
    return firstNonEmpty(input.fileName, input.identityId, input.contentId, input.path)
  }
  return firstNonEmpty(input.identityId, input.contentId, input.path, input.fileName)
}

export function historyKeyOf(origin: HistoryOrigin, identity: string): string {
  return `${origin}:${identity}`
}

export interface HistoryEntryStateLike {
  state: 'draft' | 'saved' | 'undone'
  batch: number | null
}

/**
 * 状态以 batch 为准：只有「撤销」保留 undone；落过盘的（batch != null）一律 saved，
 * 没有批号的才是 draft。旧账/竞态里可能出现 state=saved 但 batch=null 的矛盾组合。
 */
export function normalizedEntryState(entry: HistoryEntryStateLike): 'draft' | 'saved' | 'undone' {
  if (entry.state === 'undone') return 'undone'
  return entry.batch != null ? 'saved' : 'draft'
}

export interface HistoryBookLike<T extends HistoryEntryStateLike> {
  batches: number
  entries: T[]
  prevSaved?: Record<string, string>
}

export interface NormalizedHistoryBook<T extends HistoryEntryStateLike> {
  entries: T[]
  batches: number
  prevSaved: Record<string, string>
  changed: boolean
}

export function normalizeHistoryBook<T extends HistoryEntryStateLike>(
  book: HistoryBookLike<T>,
): NormalizedHistoryBook<T> {
  let maxBatch = 0
  let changed = false
  const entries = book.entries.map((entry) => {
    if (entry.batch != null && entry.batch > maxBatch) maxBatch = entry.batch
    const state = normalizedEntryState(entry)
    if (state === entry.state) return entry
    changed = true
    return { ...entry, state }
  })
  const batches = Math.max(book.batches ?? 0, maxBatch)
  if (batches !== (book.batches ?? 0)) changed = true
  return {
    entries,
    batches,
    prevSaved: { ...(book.prevSaved ?? {}) },
    changed,
  }
}

export interface PromotedDrafts<T extends HistoryEntryStateLike> {
  entries: T[]
  batches: number
  changed: boolean
}

/**
 * 悬空未保存校正：当草稿已确认干净（当前实际没有未保存改动），历史里还挂着
 * `batch === null` 的旧未保存条目（旧版本竞态遗留）时，把它们归入下一已保存批次。
 *
 * 真正有未保存改动（dirty / unknown / draft 非空）时调用方不得调用本函数。
 */
export function promoteDanglingDrafts<T extends HistoryEntryStateLike>(
  entries: T[],
  batches: number,
): PromotedDrafts<T> {
  const dangling = entries.filter(
    (entry) => entry.state === 'draft' && entry.batch === null,
  )
  if (dangling.length === 0) return { entries, batches, changed: false }
  const nextBatch = Math.max(batches, 0) + 1
  const promoted = entries.map((entry) =>
    entry.state === 'draft' && entry.batch === null
      ? { ...entry, state: 'saved' as const, batch: nextBatch }
      : entry,
  )
  return { entries: promoted, batches: nextBatch, changed: true }
}

export interface HistoryLogLike<Item> {
  id: number
  no: number
  action: string
  state: 'draft' | 'saved' | 'undone'
  batch: number | null
  tsUnix?: number
  fromSync?: boolean
  items: Item[]
}

export interface HistoryWriteEntry<Item> {
  id: number
  no: number
  action: string
  state: 'draft' | 'saved' | 'undone'
  batch: number | null
  tsUnix: number
  fromSync: boolean
  items: Item[]
}

export interface HistoryWritePayload<Item> {
  batches: number
  prevSaved: Record<string, string>
  entries: HistoryWriteEntry<Item>[]
}

/** 整本落盘快照：给没有时间的旧条目补当前时刻，并固定 fromSync 布尔值。 */
export function historyWritePayload<Item, T extends HistoryLogLike<Item>>(input: {
  batches: number
  prevSaved: Record<string, string>
  log: T[]
  nowSec: number
}): HistoryWritePayload<Item> {
  return {
    batches: input.batches,
    prevSaved: { ...input.prevSaved },
    entries: input.log.map((entry) => ({
      id: entry.id,
      no: entry.no,
      action: entry.action,
      state: entry.state,
      batch: entry.batch,
      tsUnix: entry.tsUnix ?? input.nowSec,
      fromSync: entry.fromSync === true,
      items: entry.items,
    })),
  }
}
