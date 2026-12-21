/**
 * 云端更新横幅的两条纯判据：这一份能不能显示、忽略键怎么算。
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
