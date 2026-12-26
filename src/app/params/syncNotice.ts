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
 * 云端更新待保存数：逐项表态 + 0 项待处理的 settle 表态。
 * 保存按钮可用、底栏待保存文案都读这一份。
 */
export function syncDirtyCount(decided: number, settle: boolean): number {
  return decided + (settle ? 1 : 0)
}

/** 还没表态的待处理项数；settle 不占待处理名额 */
export function syncUndecidedCount(pendingCount: number, decided: number): number {
  return Math.max(0, pendingCount - decided)
}

const EMPTY_KEYS: ReadonlySet<string> = new Set()

/**
 * 云端更新已在草稿里选好 / 结清（尚未保存）时，本次更新带入的新增字段
 * （`sync.notes.addedFields`）可以提前编辑；还没选更新或没有新增字段时返回空集。
 */
export function unlockedAddedKeys(
  addedFields: readonly string[] | null | undefined,
  syncDirty: number,
  syncSettle: boolean,
): ReadonlySet<string> {
  const updateActive = syncSettle || syncDirty > 0
  if (!updateActive || addedFields === undefined || addedFields === null || addedFields.length === 0) {
    return EMPTY_KEYS
  }
  return new Set(addedFields)
}

/**
 * 云端正文已取回、版本前进、0 项待选且还没结清 —— 参数页显示琥珀色「待更新」横幅。
 * 只改说明 / 新增字段的版本靠这一条留在界面上：取消或 X 关掉弹窗后横幅仍在。
 */
export function syncZeroPendingWaiting(input: {
  pendingCount: number
  versionAdvanced: boolean
  cloudReady: boolean
  ownAttribution: boolean
  settle: boolean
}): boolean {
  return (
    input.pendingCount === 0 &&
    input.versionAdvanced &&
    input.cloudReady &&
    !input.ownAttribution &&
    !input.settle
  )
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
