/* 文件记录弹窗的展开详情：更新逐项选择、复制来源、绑定/重绑与事务元数据。 */

import type { ReactNode } from 'react'
import type { Locale, Tr } from '../../i18n'
import type {
  PresetFileHistoryEntry,
  PresetFileHistoryPresetRef,
  PresetTrackKey,
  PresetUpdateDetail,
  PresetUpdateItem,
} from '../../api/contract'
import Icon from '../../components/Icon'
import {
  clientTextOf,
  formatUpdateValue,
  historyKindOf,
  isLocatableRef,
  localDayKey,
  localTimeOf,
  localizedAddedFieldLabel,
  localizedNoteLabel,
  localizedUpdateLabel,
  parseSourceRef,
  shaTextOf,
  sourcePartsOfEvent,
  updateDetailGroups,
  updateNotesHasDetail,
  versionTextOf,
} from './presetTransactionsModel'
import s from './PresetTransactionsModal.module.css'

interface DetailProps {
  entry: PresetFileHistoryEntry
  locale: Locale
  tr: Tr
  onLocate?: (ref: PresetFileHistoryPresetRef) => void
}

function stampOf(seconds: number): string {
  return `${localDayKey(seconds)} ${localTimeOf(seconds)}`
}

function formatTrack(track: PresetTrackKey | null | undefined): string | null {
  if (track == null) return null
  const repo = track.repo ?? null
  const ref = track.gitRef ?? null
  if (repo == null && ref == null && (track.catalogId ?? null) == null) return null
  const head = track.catalogId != null && track.catalogId !== '' ? `${track.catalogId} · ` : ''
  return `${head}${repo ?? '—'} @ ${ref ?? '—'}`
}

function Cell({
  label,
  children,
  mono = false,
}: {
  label: string
  children: ReactNode
  mono?: boolean
}) {
  return (
    <div className={s.cell}>
      <span className={s.key}>{label}</span>
      <span className={mono ? `${s.val} ${s.mono}` : s.val}>{children}</span>
    </div>
  )
}

function LocateControl({
  refInfo,
  onLocate,
  tr,
}: {
  refInfo: PresetFileHistoryPresetRef | null | undefined
  onLocate?: (ref: PresetFileHistoryPresetRef) => void
  tr: Tr
}) {
  if (refInfo == null) return null
  if (!isLocatableRef(refInfo)) {
    return <span className={s.goneNote}>{tr('presets.transactions.detail.sourceGone')}</span>
  }
  if (onLocate === undefined) return null
  return (
    <button
      type="button"
      className={s.locateBtn}
      data-debug-id="preset.history.locate"
      onClick={() => onLocate(refInfo)}
    >
      <Icon name="target" size={13} />
      {tr('presets.transactions.detail.locate')}
    </button>
  )
}

function SourceCells({
  platform,
  repo,
  gitRef,
  tr,
}: {
  platform: string | null
  repo: string | null
  gitRef: string | null
  tr: Tr
}) {
  const unrecorded = tr('presets.transactions.detail.unrecorded')
  if (platform == null && repo == null && gitRef == null) return null
  return (
    <>
      <Cell label={tr('presets.transactions.detail.platform')}>{platform ?? unrecorded}</Cell>
      <Cell label={tr('presets.transactions.detail.repo')}>{repo ?? unrecorded}</Cell>
      <Cell label={tr('presets.transactions.detail.gitRef')}>{gitRef ?? unrecorded}</Cell>
    </>
  )
}

function decisionTagOf(item: PresetUpdateItem, tr: Tr): string {
  if (item.decision === 'adopt') return tr('params.sync.adoptedShort')
  if (item.decision === 'hold') return tr('params.syncHold')
  return tr('presets.transactions.detail.unsettled')
}

function UpdateItemRow({
  item,
  locale,
  tr,
}: {
  item: PresetUpdateItem
  locale: Locale
  tr: Tr
}) {
  const adopted = item.decision === 'adopt'
  const held = item.decision === 'hold'
  const rowClass = adopted
    ? `${s.paramRow} ${s.paramAdopt}`
    : held
      ? `${s.paramRow} ${s.paramHold}`
      : `${s.paramRow} ${s.paramUnsettled}`
  const localText = item.local == null ? null : formatUpdateValue(item, item.local, tr, locale)
  const oldText =
    item.cloudOld == null ? null : formatUpdateValue(item, item.cloudOld, tr, locale)
  const newText =
    item.cloudNew == null ? null : formatUpdateValue(item, item.cloudNew, tr, locale)
  const finalText =
    item.finalValue == null ? '—' : formatUpdateValue(item, item.finalValue, tr, locale)
  return (
    <div className={rowClass} data-decision={item.decision} data-debug-id="preset.history.param">
      <span className={s.paramMark}>
        {adopted ? (
          <Icon name="check" size={16} />
        ) : held ? (
          <Icon name="min" size={16} />
        ) : (
          <span className={s.paramDot}>·</span>
        )}
      </span>
      <div className={s.paramMain}>
        <div className={s.paramName}>
          {localizedUpdateLabel(item, locale)}
          {item.unit != null && item.unit !== '' && (
            <span className={s.paramUnit}>{item.unit}</span>
          )}
          <span className={s.decisionTag} data-decision={item.decision}>
            {decisionTagOf(item, tr)}
          </span>
        </div>
        <div className={s.paramVals}>
          {localText != null && (
            <>
              <span className={s.valsTag}>{tr('params.sync.local')}</span>
              <span className={s.paramLocal}>{localText}</span>
              <span className={s.paramDotSep}>·</span>
            </>
          )}
          {oldText != null && newText != null ? (
            <>
              <span className={s.valsTag}>{tr('params.sync.cloud')}</span>
              <span className={s.paramOld}>{oldText}</span>
              <span className={s.paramArrow}>→</span>
              <span className={s.paramNew}>{newText}</span>
            </>
          ) : newText != null ? (
            <>
              <span className={s.valsTag}>{tr('params.sync.cloud')}</span>
              <span className={s.paramNew}>{newText}</span>
            </>
          ) : (
            tr('params.sync.unknownCloud')
          )}
        </div>
      </div>
      <div className={s.paramFinal} data-decision={item.decision}>
        <span className={s.paramFinalLabel}>
          {item.decision === 'unsettled'
            ? tr('presets.transactions.detail.currentValue')
            : tr('params.sync.after')}
        </span>
        <span className={s.paramFinalVal}>{finalText}</span>
      </div>
    </div>
  )
}

function UpdateDetailBlock({
  detail,
  locale,
  tr,
}: {
  detail: PresetUpdateDetail
  locale: Locale
  tr: Tr
}) {
  const groups = updateDetailGroups(detail)
  const hasNotes = updateNotesHasDetail(detail)
  const count = detail.items.length
  return (
    <div className={s.detailBlock} data-debug-id="preset.history.update">
      <div className={s.sectionTitle}>{tr('params.sync.changeTitle')}</div>
      <div className={s.summaryCards}>
        <div className={s.summaryCard}>
          <span className={s.summaryCardLabel}>{tr('params.sync.changeValue')}</span>
          <span className={s.summaryCardValue}>
            {count === 0
              ? tr('params.sync.changeNone')
              : tr('params.sync.changeCount', { count })}
          </span>
        </div>
        <div className={s.summaryCard}>
          <span className={s.summaryCardLabel}>{tr('params.sync.changeNotes')}</span>
          <span className={s.summaryCardValue}>
            {hasNotes ? tr('params.sync.changeUpdated') : tr('params.sync.changeNone')}
          </span>
        </div>
      </div>
      {detail.totalPending > 0 && (
        <div className={s.selectionSummary}>
          {tr('presets.transactions.detail.selectionSummary', {
            adopted: detail.selectedCount,
            held: detail.heldCount,
            unsettled: detail.unsettledCount,
          })}
        </div>
      )}
      {detail.remaining > 0 && (
        <p className={s.partialNote}>
          {tr('presets.transactions.detail.partialRemaining', { count: detail.remaining })}
        </p>
      )}
      {groups.map((g) => (
        <div key={g.key} className={s.group}>
          <div className={s.groupLabel} data-group={g.key}>
            {tr(g.label)}
          </div>
          <div className={s.paramRows}>
            {g.items.map((item) => (
              <UpdateItemRow key={item.key} item={item} locale={locale} tr={tr} />
            ))}
          </div>
        </div>
      ))}
      {hasNotes && detail.notes != null && (
        <div className={s.notesBlock}>
          {detail.notes.comments.map((c, i) => (
            <div key={`c-${c.key}-${i}`} className={s.noteRow}>
              <span className={s.noteTag}>{tr('params.sync.notesCommentTag')}</span>
              <span className={s.noteName}>{localizedNoteLabel(c, locale)}</span>
              <span className={s.noteVals}>
                <span className={s.paramOld}>{c.before === '' ? '—' : c.before}</span>
                <i className={s.paramArrow} aria-hidden="true">
                  →
                </i>
                <span className={s.paramNew}>{c.after === '' ? '—' : c.after}</span>
              </span>
            </div>
          ))}
          {detail.notes.addedFields.map((f) => (
            <div key={`f-${f.key}`} className={s.noteRow}>
              <span className={s.noteTag}>{tr('params.sync.notesAddedTag')}</span>
              <span className={s.noteName}>{localizedAddedFieldLabel(f, locale)}</span>
              {f.value != null && <span className={s.noteVals}> = {f.value}</span>}
            </div>
          ))}
        </div>
      )}
    </div>
  )
}

function TransactionDetail({
  entry,
  locale,
  tr,
}: {
  entry: PresetFileHistoryEntry
  locale: Locale
  tr: Tr
}) {
  const tx = entry.transaction
  if (tx == null) return null
  const kind = historyKindOf(entry)
  const parsed = parseSourceRef(tx.sourceRef)
  const platform = parsed.platform
  const repo = tx.track?.repo ?? parsed.repo
  const gitRef = tx.track?.gitRef ?? parsed.gitRef
  const sourceText = tx.sourceRef ?? tx.cloudFile ?? tx.originSource
  return (
    <div className={s.detailBlock}>
      {kind === 'switch_source' && (
        <div className={s.grid}>
          <Cell label={tr('presets.transactions.detail.fromSource')}>
            {tx.sourceRef ?? tr('presets.transactions.detail.unrecorded')}
          </Cell>
          <Cell label={tr('presets.transactions.detail.toSource')}>
            {tx.fetchSource ?? tr('presets.transactions.detail.unrecorded')}
          </Cell>
        </div>
      )}
      <div className={s.grid}>
        <Cell label={tr('presets.transactions.client')}>{clientTextOf(tx, tr)}</Cell>
        <Cell label={tr('presets.transactions.version')}>{versionTextOf(tx, tr)}</Cell>
        <Cell label={tr('presets.transactions.source')}>
          {sourceText ?? tr('presets.transactions.unknown')}
        </Cell>
        <Cell label={tr('presets.transactions.sha')} mono>
          {shaTextOf(tx, tr)}
        </Cell>
        <Cell label={tr('presets.transactions.record')} mono>
          {tx.id}
        </Cell>
      </div>
      <div className={s.grid}>
        <SourceCells platform={platform} repo={repo} gitRef={gitRef} tr={tr} />
        {tx.track != null && (
          <Cell label={tr('presets.transactions.detail.track')}>
            {formatTrack(tx.track) ?? tr('presets.transactions.detail.unrecorded')}
          </Cell>
        )}
      </div>
      {kind === 'update' &&
        (tx.updateDetail != null ? (
          <UpdateDetailBlock detail={tx.updateDetail} locale={locale} tr={tr} />
        ) : (
          <p className={s.degradedNote}>{tr('presets.transactions.detail.noSelection')}</p>
        ))}
      {tx.partial === true && tx.updateDetail == null && (
        <p className={s.partialNote}>{tr('presets.transactions.detail.partialNoDetail')}</p>
      )}
    </div>
  )
}

function CopyDetail({
  entry,
  tr,
  onLocate,
}: {
  entry: PresetFileHistoryEntry
  tr: Tr
  onLocate?: (ref: PresetFileHistoryPresetRef) => void
}) {
  const ev = entry.event
  const copy = ev?.copy
  if (ev == null || copy == null) return null
  const name =
    copy.sourceFileName ??
    (copy.sourcePath == null ? null : copy.sourcePath.split(/[/\\]/).pop() ?? null)
  const parts = sourcePartsOfEvent(entry)
  const upstream =
    copy.sourceUpstream?.assetKey ?? copy.sourceBasedOn?.upstreamAssetKey ?? copy.sourceLogicalKey
  const track =
    formatTrack(copy.sourceTrack) ??
    copy.sourceBasedOn?.upstreamTrack ??
    copy.sourceUpstream?.track ??
    null
  const unrecorded = tr('presets.transactions.detail.unrecorded')
  return (
    <div className={s.detailBlock}>
      <div className={s.grid}>
        <Cell label={tr('presets.transactions.detail.time')}>{stampOf(ev.at)}</Cell>
        <Cell label={tr('presets.transactions.record')} mono>
          {ev.id}
        </Cell>
        <Cell label={tr('presets.transactions.detail.origin')}>
          <span className={s.inlineCell}>
            <span>{name ?? unrecorded}</span>
            {name != null && (
              <LocateControl refInfo={entry.copySource} onLocate={onLocate} tr={tr} />
            )}
          </span>
        </Cell>
        {copy.sourcePath != null && (
          <Cell label={tr('presets.transactions.detail.sourcePath')} mono>
            {copy.sourcePath}
          </Cell>
        )}
        <Cell label={tr('presets.transactions.detail.upstream')}>{upstream ?? unrecorded}</Cell>
        <Cell label={tr('presets.transactions.detail.track')}>{track ?? unrecorded}</Cell>
      </div>
      <div className={s.grid}>
        <SourceCells
          platform={parts.platform}
          repo={parts.repo}
          gitRef={parts.gitRef}
          tr={tr}
        />
      </div>
    </div>
  )
}

function BindingDetail({
  entry,
  tr,
}: {
  entry: PresetFileHistoryEntry
  tr: Tr
}) {
  const ev = entry.event
  const change = ev?.binding
  if (ev == null || change == null) return null
  const parts = sourcePartsOfEvent(entry)
  const upstreamState = change.upstream
  const track = formatTrack(change.track) ?? change.upstream?.track ?? null
  const unrecorded = tr('presets.transactions.detail.unrecorded')
  return (
    <div className={s.detailBlock}>
      <div className={s.grid}>
        <Cell label={tr('presets.transactions.detail.time')}>{stampOf(ev.at)}</Cell>
        <Cell label={tr('presets.transactions.record')} mono>
          {ev.id}
        </Cell>
        <Cell label={tr('presets.transactions.detail.statusChange')}>
          <span className={s.bindingPair}>
            <span className={s.bindingChip} data-binding={change.from}>
              {bindingLabel(change.from, tr)}
            </span>
            <span className={s.paramArrow}>→</span>
            <span className={s.bindingChip} data-binding={change.to}>
              {bindingLabel(change.to, tr)}
            </span>
          </span>
        </Cell>
        <Cell label={tr('presets.transactions.detail.upstream')}>
          {upstreamState?.assetKey ?? unrecorded}
        </Cell>
        <Cell label={tr('presets.transactions.detail.track')}>{track ?? unrecorded}</Cell>
      </div>
      {change.reason === 'mother_removed' && (
        <p className={s.degradedNote}>{tr('presets.transactions.detail.autoDetachWhy')}</p>
      )}
      <div className={s.grid}>
        <SourceCells
          platform={parts.platform}
          repo={parts.repo}
          gitRef={parts.gitRef}
          tr={tr}
        />
      </div>
    </div>
  )
}

function bindingLabel(binding: string, tr: Tr): string {
  if (binding === 'following') return tr('presets.transactions.binding.following')
  if (binding === 'paused') return tr('presets.transactions.binding.paused')
  if (binding === 'detached') return tr('presets.transactions.binding.detached')
  return binding
}

function RebindDetail({
  entry,
  tr,
}: {
  entry: PresetFileHistoryEntry
  tr: Tr
}) {
  const ev = entry.event
  const change = ev?.rebind
  if (ev == null || change == null) return null
  const parts = sourcePartsOfEvent(entry)
  const unrecorded = tr('presets.transactions.detail.unrecorded')
  return (
    <div className={s.detailBlock}>
      <div className={s.grid}>
        <Cell label={tr('presets.transactions.detail.time')}>{stampOf(ev.at)}</Cell>
        <Cell label={tr('presets.transactions.record')} mono>
          {ev.id}
        </Cell>
        <Cell label={tr('presets.transactions.detail.statusChange')}>
          <span className={s.bindingPair}>
            <span className={s.bindingChip} data-binding={change.fromBinding}>
              {bindingLabel(change.fromBinding, tr)}
            </span>
            <span className={s.paramArrow}>→</span>
            <span className={s.bindingChip} data-binding={change.toBinding}>
              {bindingLabel(change.toBinding, tr)}
            </span>
          </span>
        </Cell>
        <Cell label={tr('presets.transactions.detail.fromUpstream')}>
          {change.fromUpstream?.assetKey ?? unrecorded}
        </Cell>
        <Cell label={tr('presets.transactions.detail.toUpstream')}>
          {change.toUpstream?.assetKey ?? unrecorded}
        </Cell>
        <Cell label={tr('presets.transactions.detail.fromTrack')}>
          {formatTrack(change.fromTrack) ??
            change.fromUpstream?.track ??
            unrecorded}
        </Cell>
        <Cell label={tr('presets.transactions.detail.toTrack')}>
          {formatTrack(change.toTrack) ?? change.toUpstream?.track ?? unrecorded}
        </Cell>
      </div>
      <div className={s.grid}>
        <SourceCells
          platform={parts.platform}
          repo={parts.repo}
          gitRef={parts.gitRef}
          tr={tr}
        />
      </div>
    </div>
  )
}

export default function PresetHistoryDetail({ entry, locale, tr, onLocate }: DetailProps) {
  if (entry.entryType === 'transaction') {
    return <TransactionDetail entry={entry} locale={locale} tr={tr} />
  }
  if (entry.kind === 'copy') return <CopyDetail entry={entry} tr={tr} onLocate={onLocate} />
  if (entry.kind === 'binding') return <BindingDetail entry={entry} tr={tr} />
  if (entry.kind === 'rebind') return <RebindDetail entry={entry} tr={tr} />
  return entry.event == null ? null : (
    <div className={s.detailBlock}>
      <div className={s.grid}>
        <Cell label={tr('presets.transactions.detail.time')}>{stampOf(entry.event.at)}</Cell>
        <Cell label={tr('presets.transactions.record')} mono>
          {entry.event.id}
        </Cell>
      </div>
    </div>
  )
}
