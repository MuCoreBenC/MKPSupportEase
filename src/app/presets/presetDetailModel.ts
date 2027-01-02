/*
 * 预设详情卡的**唯一数据模型**：本地行与云端行都调这一个纯函数。
 *
 * 三段各答一件事，互不顶替：
 *   - 本地：这份是哪一版、谁下的、什么时候、正文改过没
 *   - 云端：最新是哪一版、什么来源、能不能下到
 *   - 兼容：当前客户端能不能用**这一份的兼容快照**
 *
 * 这里只翻译结论，不重新判新旧（那是 `updateStatusOf` / `based_on` 的事），
 * 也不自己判兼容：兼容结论由后端用当前客户端能力对冻结快照重算（四段结论），
 * 前端只按 `compatible / blockedBy / missing` 翻成人话；缺就是 `null` + `missing`。
 */

import type { ClientBuildKind, CompatVerdict, LocalSituation, PresetCompatSnapshot } from '../../api/contract'
import type { StringKey, Tr } from '../../i18n'

export type CompatState = 'compatible' | 'incompatible' | 'unknown'
/** 兼容三行只属于本地下载事实；未下载的云端行没有 situation，就不画。 */
export function hasLocalCompatSituation(situation: LocalSituation | null | undefined): boolean {
  return situation !== null && situation !== undefined
}

export type CompatBlockedBy = 'version' | 'schema' | 'capability' | 'field' | null

export interface DetailInput {
  /** 取文案用（版本范围那几句跟随界面语言） */
  tr: Tr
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
    /** 卡在哪一段：`version` / `schema` / `capability` / `field`；不知道就 `null` */
    blockedBy: CompatBlockedBy
    /** 这一段缺了什么（能力名 / 字段名 / schema 版本） */
    missing: string[]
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
function parseClientVersion(
  value: string,
): { nums: [number, number, number]; preview: number | null } | null {
  const m = /^(\d+)\.(\d+)\.(\d+)(?:-preview\.(\d+))?$/i.exec(value.trim())
  if (m === null) return null
  return {
    nums: [Number(m[1]), Number(m[2]), Number(m[3])],
    preview: m[4] === undefined ? null : Number(m[4]),
  }
}

/** 开区间上界显示成用户能读的「最后一版」：`0.0.23` → `0.0.22`。 */
function previousStable(exclusive: string): string {
  const p = parseClientVersion(exclusive)
  if (p === null) return exclusive
  const [x, y, z] = p.nums
  return z > 0 ? `${x}.${y}.${z - 1}` : `${x}.${y}.${z}`
}

function isPrereleaseVersion(version: string): boolean {
  return version.includes('-')
}

export function rangeText(tr: Tr, snapshot: PresetCompatSnapshot | null): string | null {
  if (snapshot === null) return null
  const { minClient, maxClientExclusive } = snapshot
  const upper =
    maxClientExclusive === null
      ? null
      : isPrereleaseVersion(maxClientExclusive)
        ? maxClientExclusive
        : previousStable(maxClientExclusive)
  if (minClient !== null && upper !== null) {
    return `${minClient} ～ ${upper}`
  }
  if (minClient !== null) return tr('presets.version.minOnly', { v: minClient })
  if (upper !== null) return tr('presets.version.upTo', { v: upper })
  return null
}

/**
 * 没有发布版本号时的本地版本口径：开发快照有身份，但没有正式 Tag，
 * 不伪造版本，也不裸显「未知」。
 */
export function localVersionLabelOf(
  presetVersion: string | null,
  devRev: string | null,
  identityKind: string | null,
): { key: StringKey; params: Record<string, string> } | null {
  if (presetVersion !== null && presetVersion !== '') return null
  const isDevSnapshot =
    (devRev !== null && devRev !== '') ||
    identityKind === 'mkp-dev' ||
    identityKind === 'mkp-test'
  if (!isDevSnapshot) return null
  const sha = (devRev ?? '').replace(/^dev-rev-/, '').slice(0, 7)
  return sha === ''
    ? null
    : { key: 'presets.table.detail.devSnapshot', params: { sha } }
}

/** 最新版声明的兼容性要求（完整 SemVer，不截 prerelease 前缀）。 */
export function requirementTextOf(req: {
  minClient: string | null
  maxClientExclusive: string | null
  targets: string[]
}): string {
  const min = req.minClient ?? null
  const max = req.maxClientExclusive ?? null
  if (min !== null && max !== null) return `${min} ～ ${max}`
  if (min !== null) return `≥ ${min}`
  if (max !== null) return `< ${max}`
  if (req.targets.length > 0) return req.targets.join(' / ')
  return ''
}

/**
 * 翻译后端四段结论：只挑出第一段不通过的，不在前端重判。
 *
 * - 后端说 `compatible = true` ⇒ `compatible`；
 * - `false` ⇒ `incompatible`，`blockedBy` 指向第一段 `pass === false`，`missing` 带缺项；
 * - `null` / 没有结论（旧后端）⇒ `unknown`，不显示「兼容」。
 */
export function compatOfVerdict(verdict: CompatVerdict | null | undefined): {
  state: CompatState
  blockedBy: CompatBlockedBy
  missing: string[]
} {
  if (verdict === null || verdict === undefined) {
    return { state: 'unknown', blockedBy: null, missing: [] }
  }
  if (verdict.compatible === true) {
    return { state: 'compatible', blockedBy: null, missing: [] }
  }
  if (verdict.compatible === null) {
    return { state: 'unknown', blockedBy: null, missing: [] }
  }
  const segments: Array<[Exclude<CompatBlockedBy, null>, CompatVerdict['version']]> = [
    ['version', verdict.version],
    ['schema', verdict.schema],
    ['capability', verdict.capability],
    ['field', verdict.field],
  ]
  for (const [name, segment] of segments) {
    if (segment.pass === false) {
      return { state: 'incompatible', blockedBy: name, missing: segment.missing }
    }
  }
  return { state: 'incompatible', blockedBy: null, missing: [] }
}

export function detailModelOf(input: DetailInput): PresetDetailModel {
  const s = input.situation
  const snapshot = s?.compatibility ?? null
  const compat = compatOfVerdict(s?.compat)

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
      range: snapshot !== null ? rangeText(input.tr, snapshot) : input.pageClientRange,
      state: compat.state,
      blockedBy: compat.blockedBy,
      missing: compat.missing,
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
