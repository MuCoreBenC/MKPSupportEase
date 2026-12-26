/* 预设文件记录（下载/更新事务 + 复制/绑定/重绑事件）的纯展示模型。 */

import type {
  PresetBindingChange,
  PresetFileEvent,
  PresetFileHistoryEntry,
  PresetFileHistoryPresetRef,
  PresetFileHistorySummary,
  PresetRebindChange,
  PresetTrackKey,
  PresetTransaction,
  PresetUpdateAddedField,
  PresetUpdateDetail,
  PresetUpdateItem,
  PresetUpdateNoteComment,
} from '../../api/contract'
import type { Locale, StringKey, Tr } from '../../i18n'
import { clientBuildLabelOf } from '../shared/clientBuildLabel'
import { displayDecimals, formatNum } from '../../components/field/value'
import type { ParamChangeGroup } from '../params/paramChangeGroups'
import { groupOf } from '../params/paramChangeGroups'
import { sizeTextOf } from './presetTree'

export function clientTextOf(tx: PresetTransaction, tr: Tr): string {
  const build = clientBuildLabelOf(tx.clientBuildKind, tx.clientVersion, tr)
  if (tx.clientVersion == null || tx.clientVersion === '') {
    return tr('presets.transactions.unknown')
  }
  return `${tx.clientVersion}${build === null ? '' : ` · ${build}`}`
}

export function versionTextOf(tx: PresetTransaction, tr: Tr): string {
  const before = tx.beforeReleaseVersion ?? null
  const after = tx.afterReleaseVersion ?? null
  if (before === null && after === null) return tr('presets.transactions.unknown')
  return `${before ?? '—'} → ${after ?? tr('presets.transactions.unknown')}`
}

export function shaTextOf(tx: PresetTransaction, tr: Tr): string {
  return tx.afterSha256 ?? tx.sourceSha256 ?? tr('presets.transactions.unknown')
}

/* ---------- 日期分组 ---------- */

const pad2 = (n: number) => String(n).padStart(2, '0')

/** UTC 秒 → 本地自然日 `YYYY-MM-DD` */
export function localDayKey(seconds: number): string {
  const d = new Date(seconds * 1000)
  return `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())}`
}

/** UTC 秒 → 本地时刻 `HH:mm` */
export function localTimeOf(seconds: number): string {
  const d = new Date(seconds * 1000)
  return `${pad2(d.getHours())}:${pad2(d.getMinutes())}`
}

export interface HistoryDayGroup {
  day: string
  entries: PresetFileHistoryEntry[]
}

/** 旧版本残留的独立来源切换事务（仅内部流水）不作为文件记录展示。 */
export function visibleHistoryEntries(
  entries: PresetFileHistoryEntry[],
): PresetFileHistoryEntry[] {
  return entries.filter(
    (entry) => !(entry.entryType === 'transaction' && entry.kind === 'switch_source'),
  )
}

/** 按本地自然日分组；日期与组内条目都最新在前。 */
export function groupByLocalDay(entries: PresetFileHistoryEntry[]): HistoryDayGroup[] {
  const sorted = [...entries].sort((a, b) => (b.at !== a.at ? b.at - a.at : b.id.localeCompare(a.id)))
  const groups: HistoryDayGroup[] = []
  for (const entry of sorted) {
    const day = localDayKey(entry.at)
    const last = groups[groups.length - 1]
    if (last !== undefined && last.day === day) {
      last.entries.push(entry)
    } else {
      groups.push({ day, entries: [entry] })
    }
  }
  return groups
}

/* ---------- 条目类型 ---------- */

export type HistoryKind =
  | 'download'
  | 'update'
  | 'copy'
  | 'pause'
  | 'resume'
  | 'detach'
  | 'auto_detach'
  | 'rebind'
  | 'binding'
  | 'unknown'

/** 绑定变更细分：暂停 / 恢复 / 独立 / 母本删除自动独立 */
export function bindingKindOf(change: PresetBindingChange | null | undefined): HistoryKind {
  if (change == null) return 'binding'
  if (change.reason === 'mother_removed' && change.to === 'detached') return 'auto_detach'
  if (change.to === 'paused') return 'pause'
  if (change.from === 'paused' && change.to === 'following') return 'resume'
  if (change.to === 'detached') return 'detach'
  if (change.from === 'detached' && change.to === 'following') return 'rebind'
  return 'binding'
}

export function historyKindOf(entry: PresetFileHistoryEntry): HistoryKind {
  if (entry.entryType === 'transaction') {
    if (entry.kind === 'download' || entry.kind === 'update') {
      return entry.kind
    }
    return 'unknown'
  }
  if (entry.kind === 'copy') return 'copy'
  if (entry.kind === 'rebind') return 'rebind'
  if (entry.kind === 'binding') return bindingKindOf(entry.event?.binding)
  return 'unknown'
}

const KIND_LABEL: Record<HistoryKind, StringKey> = {
  download: 'presets.transactions.type.download',
  update: 'presets.transactions.type.update',
  copy: 'presets.transactions.type.copy',
  pause: 'presets.transactions.type.pause',
  resume: 'presets.transactions.type.resume',
  detach: 'presets.transactions.type.detach',
  auto_detach: 'presets.transactions.type.autoDetach',
  rebind: 'presets.transactions.type.rebind',
  binding: 'presets.transactions.type.binding',
  unknown: 'presets.transactions.type.unknown',
}

export function historyKindLabelKey(kind: HistoryKind): StringKey {
  return KIND_LABEL[kind]
}

/* ---------- 来源与状态文本 ---------- */

export interface SourceParts {
  platform: string | null
  repo: string | null
  gitRef: string | null
  raw: string | null
}

/** 拆 `平台#仓库@ref`（`sourceIdentity::key()`）。拆不开时保留原文，不猜。 */
export function parseSourceRef(raw: string | null | undefined): SourceParts {
  const value = raw?.trim() ?? ''
  if (value === '') return { platform: null, repo: null, gitRef: null, raw: null }
  const hash = value.indexOf('#')
  const at = value.lastIndexOf('@')
  if (hash <= 0 || at <= hash + 1) {
    return { platform: null, repo: null, gitRef: null, raw: value }
  }
  return {
    platform: value.slice(0, hash) || null,
    repo: value.slice(hash + 1, at) || null,
    gitRef: value.slice(at + 1) || null,
    raw: value,
  }
}

export function sourcePartsOfSummary(summary: PresetFileHistorySummary | null | undefined): SourceParts {
  const parsed = parseSourceRef(summary?.sourceRef)
  return {
    platform: summary?.platform ?? parsed.platform,
    repo: summary?.repo ?? summary?.track?.repo ?? parsed.repo,
    gitRef: summary?.gitRef ?? summary?.track?.gitRef ?? parsed.gitRef,
    raw: summary?.sourceRef ?? parsed.raw,
  }
}

export function sourcePartsOfEvent(entry: PresetFileHistoryEntry): SourceParts {
  const ev = entry.event
  if (ev == null) return { platform: null, repo: null, gitRef: null, raw: null }
  if (ev.copy != null) {
    const parsed = parseSourceRef(ev.copy.sourceRef)
    return {
      platform: ev.copy.platform ?? ev.copy.sourceUpstream?.platform ?? parsed.platform,
      repo: ev.copy.repo ?? ev.copy.sourceUpstream?.repo ?? parsed.repo,
      gitRef: ev.copy.gitRef ?? ev.copy.sourceUpstream?.gitRef ?? parsed.gitRef,
      raw: ev.copy.sourceRef ?? parsed.raw,
    }
  }
  if (ev.binding != null) {
    const parsed = parseSourceRef(ev.binding.sourceRef)
    return {
      platform: ev.binding.platform ?? ev.binding.upstream?.platform ?? parsed.platform,
      repo: ev.binding.repo ?? ev.binding.upstream?.repo ?? parsed.repo,
      gitRef: ev.binding.gitRef ?? ev.binding.upstream?.gitRef ?? parsed.gitRef,
      raw: ev.binding.sourceRef ?? parsed.raw,
    }
  }
  if (ev.rebind != null) {
    const parsed = parseSourceRef(ev.rebind.sourceRef)
    return {
      platform: ev.rebind.platform ?? ev.rebind.toUpstream?.platform ?? parsed.platform,
      repo: ev.rebind.repo ?? ev.rebind.toUpstream?.repo ?? parsed.repo,
      gitRef: ev.rebind.gitRef ?? ev.rebind.toUpstream?.gitRef ?? parsed.gitRef,
      raw: ev.rebind.sourceRef ?? parsed.raw,
    }
  }
  return { platform: null, repo: null, gitRef: null, raw: null }
}

export function formatTrackOf(
  track: PresetTrackKey | null | undefined,
  fallback?: string | null,
): string | null {
  if (track != null) {
    const head =
      track.catalogId != null && track.catalogId !== '' ? `${track.catalogId} · ` : ''
    if (track.repo != null || track.gitRef != null) {
      return `${head}${track.repo ?? '—'} @ ${track.gitRef ?? '—'}`
    }
  }
  return fallback ?? null
}

/** 完整日期时间 `YYYY-MM-DD HH:mm`（本地时区）。 */
export function historyStampOf(seconds: number): string {
  return `${localDayKey(seconds)} ${localTimeOf(seconds)}`
}

/** 事务实际取数源（fetchSource 优先，回退 sourceRef / track）。 */
export function sourcePartsOfTransaction(tx: PresetTransaction): SourceParts {
  const actualRaw = tx.fetchSource ?? tx.sourceRef ?? tx.originSource ?? null
  const parsed = parseSourceRef(actualRaw)
  const fallback = parseSourceRef(tx.sourceRef ?? tx.originSource)
  return {
    platform: parsed.platform ?? fallback.platform,
    repo: parsed.repo ?? tx.track?.repo ?? fallback.repo,
    gitRef: parsed.gitRef ?? tx.track?.gitRef ?? fallback.gitRef,
    raw: actualRaw ?? fallback.raw,
  }
}

/** 更新事务里前后实际来源不同 ⇒ 在更新详情里展示「来源切换」。 */
export function sourceTransitionOfTransaction(
  tx: PresetTransaction,
): { from: string; to: string } | null {
  if (tx.kind !== 'update') return null
  const from = tx.originSource ?? tx.sourceRef ?? null
  const to = tx.fetchSource ?? null
  if (from == null || to == null || from === to) return null
  return { from, to }
}

/** 文件大小：优先这条记录自带的字节数，旧记录回退当前文件大小。 */
export function entryFileSizeOf(
  entry: PresetFileHistoryEntry,
  fallback: number | null | undefined,
): number | null {
  if (entry.transaction?.afterSize != null) return entry.transaction.afterSize
  if (entry.event?.fileSize != null) return entry.event.fileSize
  return fallback ?? null
}

export function fileSizeTextOf(size: number | null | undefined): string | null {
  return size == null ? null : sizeTextOf(size)
}

/* ---------- 来源摘要（智能分类，不输出「未记录」占位） ---------- */

export type HistorySourceKind = 'copy' | 'cloud' | 'import' | 'unknown'

export interface HistorySummaryModel {
  sourceKind: HistorySourceKind
  /** 没有克隆源名时用来解释来源方式的文案 key */
  sourceModeKey: StringKey | null
  cloneName: string | null
  cloneRef: PresetFileHistoryPresetRef | null
  cloudAsset: string | null
  upstreamAsset: string | null
  trackText: string | null
  platform: string | null
  repo: string | null
  gitRef: string | null
  fileSize: number | null
}

function baseNameOf(path: string | null | undefined): string | null {
  if (path == null || path.trim() === '') return null
  const base = path.split(/[/\\]/).pop() ?? ''
  return base === '' ? null : base
}

function nonEmpty(value: string | null | undefined): string | null {
  return value != null && value.trim() !== '' ? value : null
}

export function summaryModelOf(
  summary: PresetFileHistorySummary | null | undefined,
): HistorySummaryModel {
  const origin = (summary?.originKind ?? '').trim().toLowerCase()
  const prov = (summary?.provenanceKind ?? '').trim().toLowerCase()
  const based = summary?.basedOn ?? null
  const cloneRef = summary?.cloneSource ?? null
  const copyHint =
    cloneRef != null ||
    origin === 'copy' ||
    origin === 'duplicate' ||
    (based != null && (based.motherIdentityId != null || based.motherPath != null))
  let sourceKind: HistorySourceKind = 'unknown'
  if (copyHint) sourceKind = 'copy'
  else if (origin === 'import' || prov === 'import') sourceKind = 'import'
  else if (origin === 'download' || origin === 'builtin' || prov === 'download') {
    sourceKind = 'cloud'
  } else if (summary != null && based == null && nonEmpty(summary.upstream?.assetKey) != null) {
    sourceKind = 'cloud'
  }

  let cloneName: string | null = null
  if (sourceKind === 'copy') {
    cloneName =
      nonEmpty(cloneRef?.fileName) ??
      baseNameOf(based?.motherPath) ??
      nonEmpty(based?.upstreamAssetKey) ??
      (based?.logicalKey != null && !based.logicalKey.startsWith('local:')
        ? nonEmpty(based.logicalKey)
        : null)
  }
  const upstreamAsset =
    sourceKind === 'copy'
      ? (nonEmpty(summary?.upstream?.assetKey) ?? nonEmpty(based?.upstreamAssetKey))
      : null
  const cloudAsset =
    sourceKind === 'cloud'
      ? (nonEmpty(summary?.upstream?.assetKey) ??
        (summary?.logicalKey != null && !summary.logicalKey.startsWith('local:')
          ? nonEmpty(summary.logicalKey)
          : null))
      : null
  const sourceModeKey: StringKey | null =
    sourceKind === 'cloud'
      ? 'presets.transactions.summary.sourceCloud'
      : sourceKind === 'import'
        ? 'presets.transactions.summary.sourceImport'
        : sourceKind === 'copy' && cloneName == null
          ? 'presets.transactions.summary.sourceCopy'
          : null
  const parts = sourcePartsOfSummary(summary)
  const platform = nonEmpty(parts.platform)
  const repo = nonEmpty(parts.repo)
  const gitRef = nonEmpty(parts.gitRef)
  return {
    sourceKind,
    sourceModeKey,
    cloneName,
    cloneRef,
    cloudAsset,
    upstreamAsset,
    trackText: formatTrackOf(summary?.track ?? null, summary?.upstream?.track ?? null),
    platform,
    repo,
    gitRef,
    fileSize: summary?.fileSize ?? null,
  }
}

export function bindingTextOf(binding: string | null | undefined, tr: Tr): string {
  if (binding === 'following') return tr('presets.transactions.binding.following')
  if (binding === 'paused') return tr('presets.transactions.binding.paused')
  if (binding === 'detached') return tr('presets.transactions.binding.detached')
  return tr('presets.transactions.unknown')
}

export function copySourceNameOf(entry: PresetFileHistoryEntry): string | null {
  const copy = entry.event?.copy
  if (copy == null) return null
  if (copy.sourceFileName != null && copy.sourceFileName !== '') return copy.sourceFileName
  const path = copy.sourcePath ?? ''
  const base = path.split(/[/\\]/).pop() ?? ''
  return base === '' ? null : base
}

/** 折叠行的一行摘要。 */
export function entrySummaryOf(entry: PresetFileHistoryEntry, tr: Tr): string {
  const kind = historyKindOf(entry)
  if (entry.entryType === 'transaction') {
    const tx = entry.transaction
    if (tx == null) return tr('presets.transactions.unknown')
    if (kind === 'update') return versionTextOf(tx, tr)
    if (kind === 'download') {
      return tx.sourceRef ?? tx.cloudFile ?? tr('presets.transactions.unknown')
    }
    return tr('presets.transactions.type.unknown')
  }
  const ev = entry.event
  if (ev == null) return tr('presets.transactions.type.unknown')
  if (kind === 'copy') {
    const name = copySourceNameOf(entry)
    return name == null
      ? tr('presets.transactions.type.copy')
      : tr('presets.transactions.summary.copyFrom', { name })
  }
  if (kind === 'rebind') {
    const key = ev.rebind?.toUpstream?.assetKey ?? null
    return key == null
      ? tr('presets.transactions.type.rebind')
      : tr('presets.transactions.summary.rebindTo', { key })
  }
  if (kind === 'binding') {
    return `${bindingTextOf(ev.binding?.from, tr)} → ${bindingTextOf(ev.binding?.to, tr)}`
  }
  if (ev.binding != null) {
    return `${bindingTextOf(ev.binding.from, tr)} → ${bindingTextOf(ev.binding.to, tr)}`
  }
  return tr(historyKindLabelKey(kind))
}

/* ---------- 更新明细 ---------- */

const localeLabel = (
  entity: { label?: string; labelEn?: string; labelJa?: string; labelTw?: string },
  locale: Locale,
  fallback: string,
): string => {
  const pick = (value: string | undefined) => (value == null ? '' : value.trim())
  const base = pick(entity.label)
  const chosen =
    locale === 'en'
      ? pick(entity.labelEn)
      : locale === 'ja'
        ? pick(entity.labelJa)
        : locale === 'zh-TW'
          ? pick(entity.labelTw)
          : ''
  return chosen || base || fallback
}

export function localizedUpdateLabel(item: PresetUpdateItem, locale: Locale): string {
  return localeLabel(item, locale, item.key)
}

export function localizedNoteLabel(comment: PresetUpdateNoteComment, locale: Locale): string {
  return localeLabel(comment, locale, comment.key)
}

export function localizedAddedFieldLabel(field: PresetUpdateAddedField, locale: Locale): string {
  return localeLabel(field, locale, field.key)
}

/** 更新记录里的值格式化：按落账时快照的控件/选项/单位渲染，缺定义回退原文。 */
export function formatUpdateValue(
  item: Pick<PresetUpdateItem, 'control' | 'unit' | 'step' | 'choices'>,
  raw: string | null | undefined,
  tr: Tr,
  locale: Locale,
): string {
  if (raw == null) return '—'
  if (raw === '') return tr('params.value.empty')
  if (item.control === 'switch') {
    return raw === 'true' ? tr('params.value.on') : tr('params.value.off')
  }
  if (item.control === 'choice') {
    const hit = item.choices.find((c) => c.value === raw)
    return hit === undefined ? raw : localeLabel(hit, locale, raw)
  }
  if (item.control === 'gcode') {
    return tr('params.value.lines', { count: raw.split('\n').length })
  }
  if (item.control === 'text') return raw
  const unit = item.unit ?? undefined
  const text = formatNum(raw, displayDecimals(unit, item.step ?? undefined))
  return unit === undefined ? text : `${text} ${unit}`
}

export function updateDetailGroups(detail: PresetUpdateDetail): ParamChangeGroup<PresetUpdateItem>[] {
  return groupOf(detail.items)
}

export function updateDecisionCounts(detail: PresetUpdateDetail): {
  adopted: number
  held: number
  unsettled: number
} {
  return {
    adopted: detail.selectedCount,
    held: detail.heldCount,
    unsettled: detail.unsettledCount,
  }
}

export function updateNotesHasDetail(detail: PresetUpdateDetail): boolean {
  const notes = detail.notes
  return notes != null && (notes.comments.length > 0 || notes.addedFields.length > 0)
}

/* ---------- 事件明细 ---------- */

export function bindingChangeOf(entry: PresetFileHistoryEntry): PresetBindingChange | null {
  return entry.event?.binding ?? null
}

export function rebindChangeOf(entry: PresetFileHistoryEntry): PresetRebindChange | null {
  return entry.event?.rebind ?? null
}

export function eventOf(entry: PresetFileHistoryEntry): PresetFileEvent | null {
  return entry.event ?? null
}

/** 一条记录能否展开详情：所有记录都有（旧更新也列出既有摘要与缺明细提示）。 */
export function canExpandEntry(entry: PresetFileHistoryEntry): boolean {
  return entry.transaction != null || entry.event != null
}

/** 复制源 / 克隆源是否可点击定位。 */
export function isLocatableRef(ref: PresetFileHistoryPresetRef | null | undefined): boolean {
  return ref != null && ref.locatable && (ref.path != null || ref.identityId != null)
}
