/**
 * 云端更新横幅与「更多」底行入口的纯判据：这一份能不能显示、忽略键怎么算、
 * 待保存数怎么数、底行该给哪一种入口。
 *
 * 判据按预设身份隔离：同一云端版在两份预设上是两条独立的偏好，互不串。
 */

export interface SyncNoticeTarget {
  identityId?: string | null
  contentId?: string | null
  path?: string | null
  updateBinding?: 'following' | 'paused' | 'detached' | null
  originDetached?: boolean | null
}

/** 身份优先，旧数据缺身份时依次退回 contentId / path */
export function syncDismissKey(target: SyncNoticeTarget, cloudRelease: string): string {
  const id = target.identityId ?? target.contentId ?? target.path ?? ''
  return `mkp:sync-dismissed:${encodeURIComponent(id)}:${encodeURIComponent(cloudRelease)}`
}

/** 暂停跟随、独立预设与已脱离来源的副本不显示横幅 */
export function syncBannerAllowed(target: SyncNoticeTarget): boolean {
  if (target.originDetached === true) return false
  return (
    target.updateBinding === undefined ||
    target.updateBinding === null ||
    target.updateBinding === 'following'
  )
}

/**
 * 云端更新待保存数：逐项表态 + 「应用本版」（0 项待处理）的 settle 表态。
 * 保存按钮可用、底栏待保存文案都读这一份。
 */
export function syncDirtyCount(decided: number, settle: boolean): number {
  return decided + (settle ? 1 : 0)
}

/** 还没表态的待处理项数；settle 不占待处理名额 */
export function syncUndecidedCount(pendingCount: number, decided: number): number {
  return Math.max(0, pendingCount - decided)
}

/** 「更多」最下面那一行该给哪一种入口（null = 不显示） */
export type SyncMoreRow = 'restore' | 'review' | 'review-unsettled' | null

export function syncMoreRow(input: {
  dismissed: boolean
  pendingCount: number
  syncNeedsFetch: boolean
  syncHandled: number
  versionAdvanced: boolean
  cloudReady: boolean
}): SyncMoreRow {
  const { dismissed, pendingCount, syncNeedsFetch, syncHandled, versionAdvanced, cloudReady } = input
  if (dismissed && (pendingCount > 0 || syncNeedsFetch)) return 'restore'
  if (pendingCount === 0 && versionAdvanced && cloudReady) return 'review-unsettled'
  if (pendingCount === 0 && syncHandled > 0) return 'review'
  return null
}
