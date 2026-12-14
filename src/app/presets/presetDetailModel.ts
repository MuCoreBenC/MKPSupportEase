/*
 * 预设详情卡的**唯一数据模型**：本地行与云端行都调这一个纯函数。
 *
 * 三段各答一件事，互不顶替：
 *   - 本地：这份是哪一版、谁下的、什么时候、正文改过没
 *   - 云端：最新是哪一版、什么来源、能不能下到
 *   - 兼容：当前客户端能不能用**这一份的兼容快照**
 *
 * 这里只翻译结论，不重新判新旧（那是 `updateStatusOf` / `based_on` 的事），
 * 也不猜字段（缺就是 `null` + `missing`）。
 */

import type { ClientBuildKind, LocalSituation, PresetCompatSnapshot } from '../../api/contract'

export type CompatState = 'compatible' | 'needsClient' | 'unknown'

export interface DetailInput {
  fileName: string
  /** 行徽章（已由 `updateStatusOf` 判好） */
  badge: string
  /** 溯源视图；旧后端没有这一格 */
  situation?: LocalSituation
  /** 云端最新（不做兼容过滤） */
  currentReleaseVersion: string | null
  /** 统一解析器选出的可下载版本 */
  downloadableVersion: string | null
  cloudChannel: string | null
  cloudPublishedAt: string | null
  /** 当前客户端版本（进程身份） */
  clientVersion: string
  /** 目录级适用范围，仅在缺本份快照时做展示兜底 */
  pageClientRange: string | null
  updateState: string
  /* 诊断信息：只进折叠区 */
  sourceRef: string | null
  catalogId: string | null
  revision: string | null
  sha8: string | null
}

export interface PresetDetailModel {
  header: {
    fileName: string
    badge: string
    presetVersion: string | null
  }
  local: {
    currentVersion: string | null
    clientVersion: string | null
    clientBuildKind: ClientBuildKind | null
    downloadedUnix: number | null
    firstDownloadedUnix: number | null
    /** `modified` / `unmodified` / `unknown` */
    fileState: 'modified' | 'unmodified' | 'unknown'
  }
  cloud: {
    latestVersion: string | null
    channel: string | null
    publishedAt: string | null
    downloadableVersion: string | null
    updateState: string
  }
  compat: {
    clientVersion: string
    range: string | null
    state: CompatState
    blockedBy: 'targetVersions' | 'clientRange' | null
  }
  /** 缺哪几格（稳定词，界面翻成人话） */
  missing: string[]
  diagnostics: {
    sourceRef: string | null
    catalogId: string | null
    revision: string | null
    recordId: string | null
    sha8: string | null
  }
}

/** 客户端版本三段拆分；`0.0.20-preview.8` 的预发布段单独放。 */
export function parseClientVersion(
  value: string,
): { nums: [number, number, number]; preview: number | null } | null {
  const m = /^(\d+)\.(\d+)\.(\d+)(?:-preview\.(\d+))?$/i.exec(value.trim())
  if (m === null) return null
  return {
    nums: [Number(m[1]), Number(m[2]), Number(m[3])],
    preview: m[4] === undefined ? null : Number(m[4]),
  }
}

/**
 * 客户端版本比较：主段按数值；同主段时**预发布 < 正式**，预发布之间按号。
 * 认不出的形状返回 `null`（调用方给 `unknown`，不猜）。
 */
export function compareClientVersions(a: string, b: string): number | null {
  const pa = parseClientVersion(a)
  const pb = parseClientVersion(b)
  if (pa === null || pb === null) return null
  for (let i = 0; i < 3; i += 1) {
    if (pa.nums[i] !== pb.nums[i]) return pa.nums[i] < pb.nums[i] ? -1 : 1
  }
  const va = pa.preview ?? Number.POSITIVE_INFINITY
  const vb = pb.preview ?? Number.POSITIVE_INFINITY
  if (va === vb) return 0
  return va < vb ? -1 : 1
}

/** 开区间上界显示成用户能读的「最后一版」：`0.0.23` → `0.0.22`。 */
function previousStable(exclusive: string): string {
  const p = parseClientVersion(exclusive)
  if (p === null) return exclusive
  const [x, y, z] = p.nums
  return z > 0 ? `${x}.${y}.${z - 1}` : `${x}.${y}.${z}`
}

export function rangeText(snapshot: PresetCompatSnapshot | null): string | null {
  if (snapshot === null) return null
  const { minClient, maxClientExclusive } = snapshot
  if (minClient !== null && maxClientExclusive !== null) {
    return `${minClient} ～ ${previousStable(maxClientExclusive)}`
  }
  if (minClient !== null) return `${minClient} 起`
  if (maxClientExclusive !== null) return `到 ${previousStable(maxClientExclusive)}`
  return null
}

/**
 * 判「当前客户端能不能用这一份」。
 *
 * 只看**下载时冻结的快照**：`targetClientVersions` 精确名单、`[min, max)` 区间。
 * 能力与结构版本由后端解析器管；这里不重复那套判据，缺快照就 `unknown`。
 */
export function compatOf(
  snapshot: PresetCompatSnapshot | null,
  clientVersion: string,
): { state: CompatState; blockedBy: 'targetVersions' | 'clientRange' | null } {
  if (snapshot === null || clientVersion === '') {
    return { state: 'unknown', blockedBy: null }
  }
  if (snapshot.targetClientVersions.length > 0) {
    if (!snapshot.targetClientVersions.includes(clientVersion)) {
      return { state: 'needsClient', blockedBy: 'targetVersions' }
    }
  }
  if (snapshot.minClient !== null) {
    const cmp = compareClientVersions(clientVersion, snapshot.minClient)
    if (cmp === null) return { state: 'unknown', blockedBy: null }
    if (cmp < 0) return { state: 'needsClient', blockedBy: 'clientRange' }
  }
  if (snapshot.maxClientExclusive !== null) {
    const cmp = compareClientVersions(clientVersion, snapshot.maxClientExclusive)
    if (cmp === null) return { state: 'unknown', blockedBy: null }
    if (cmp >= 0) return { state: 'needsClient', blockedBy: 'clientRange' }
  }
  return { state: 'compatible', blockedBy: null }
}

export function detailModelOf(input: DetailInput): PresetDetailModel {
  const s = input.situation
  const snapshot = s?.compatibility ?? null
  const compat = compatOf(snapshot, input.clientVersion)

  const fileState: PresetDetailModel['local']['fileState'] =
    s?.contentModified === true
      ? 'modified'
      : s?.contentModified === false
        ? 'unmodified'
        : 'unknown'

  return {
    header: {
      fileName: input.fileName,
      badge: input.badge,
      presetVersion: s?.presetVersion ?? null,
    },
    local: {
      currentVersion: s?.presetVersion ?? null,
      /* 下载那一刻的客户端，不是当前进程的版本 */
      clientVersion: s?.clientVersion ?? null,
      clientBuildKind: s?.clientBuildKind ?? null,
      downloadedUnix: s?.downloadedUnix ?? null,
      firstDownloadedUnix: s?.firstDownloadedUnix ?? null,
      fileState,
    },
    cloud: {
      latestVersion: input.currentReleaseVersion,
      channel: input.cloudChannel,
      publishedAt: input.cloudPublishedAt,
      downloadableVersion: input.downloadableVersion,
      updateState: input.updateState,
    },
    compat: {
      clientVersion: input.clientVersion,
      /* 本份快照优先；没有快照时退回目录级区间，并明确写进 missing */
      range: snapshot !== null ? rangeText(snapshot) : input.pageClientRange,
      state: compat.state,
      blockedBy: compat.blockedBy,
    },
    missing: s?.missing ?? [
      'clientVersion',
      'clientBuildKind',
      'downloadTime',
      'downloadRecord',
      'presetVersion',
      'compatibilitySnapshot',
    ],
    diagnostics: {
      sourceRef: input.sourceRef,
      catalogId: input.catalogId,
      revision: input.revision,
      recordId: s?.recordId ?? null,
      sha8: input.sha8,
    },
  }
}
