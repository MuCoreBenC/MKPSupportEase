/* 文件记录弹窗的展开详情：更新逐项选择、复制来源、绑定/重绑与事务元数据。 */

import { useState } from 'react'
import type { ReactNode } from 'react'
import type { Locale, Tr } from '../../i18n'
import type {
  PresetFileHistoryEntry,
  PresetFileHistoryPresetRef,
  PresetUpdateDetail,
  PresetUpdateItem,
} from '../../api/contract'
import Icon from '../../components/Icon'
import {
  clientTextOf,
  entryFileSizeOf,
  fileSizeTextOf,
  formatTrackOf,
  formatUpdateValue,
  historyKindOf,
  historyStampOf,
  isLocatableRef,
  localizedAddedFieldLabel,
  localizedNoteLabel,
  localizedUpdateLabel,
  shaTextOf,
  sourcePartsOfEvent,
  sourcePartsOfTransaction,
  sourceTransitionOfTransaction,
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
  fallbackFileSize?: number | null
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
  if (platform == null && repo == null && gitRef == null) return null
  return (
    <>
      {platform != null && (
        <Cell label={tr('presets.transactions.detail.platform')}>{platform}</Cell>
      )}
      {repo != null && <Cell label={tr('presets.transactions.detail.repo')}>{repo}</Cell>}
      {gitRef != null && <Cell label={tr('presets.transactions.detail.gitRef')}>{gitRef}</Cell>}
    </>
  )
}

function FileSizeCell({
  entry,
  fallbackFileSize,
  tr,
}: {
  entry: PresetFileHistoryEntry
  fallbackFileSize?: number | null
  tr: Tr
}) {
  const text = fileSizeTextOf(entryFileSizeOf(entry, fallbackFileSize))
  return <Cell label={tr('presets.transactions.detail.fileSize')}>{text ?? '—'}</Cell>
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
  /* 默认两段都收起：展开一条记录时不再一上来就铺满参数行与说明字段 */
  const [openSection, setOpenSection] = useState<'params' | 'notes' | null>(null)
  const canParams = groups.length > 0
  const canNotes = hasNotes && detail.notes != null
  const toggle = (section: 'params' | 'notes') =>
    setOpenSection((cur) => (cur === section ? null : section))
  return (
    <div className={s.detailBlock} data-debug-id="preset.history.update">
      <div className={s.sectionTitle}>{tr('params.sync.changeTitle')}</div>
      <div className={s.summaryCards}>
        <button
          type="button"
          className={s.summaryCard}
          data-open={openSection === 'params'}
          aria-expanded={openSection === 'params'}
          disabled={!canParams}
          onClick={() => {
            if (canParams) toggle('params')
          }}
        >
          <span className={s.summaryCardText}>
            <span className={s.summaryCardLabel}>{tr('params.sync.changeValue')}</span>
            <span className={s.summaryCardValue}>
              {count === 0
                ? tr('params.sync.changeNone')
                : tr('params.sync.changeCount', { count })}
            </span>
          </span>
          {canParams && <Icon name="chevron" size={13} className={s.summaryChevron} />}
        </button>
        <button
          type="button"
          className={s.summaryCard}
          data-open={openSection === 'notes'}
          aria-expanded={openSection === 'notes'}
          disabled={!canNotes}
          onClick={() => {
            if (canNotes) toggle('notes')
          }}
        >
          <span className={s.summaryCardText}>
            <span className={s.summaryCardLabel}>{tr('params.sync.changeNotes')}</span>
            <span className={s.summaryCardValue}>
              {hasNotes ? tr('params.sync.changeUpdated') : tr('params.sync.changeNone')}
            </span>
          </span>
          {canNotes && <Icon name="chevron" size={13} className={s.summaryChevron} />}
        </button>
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
      {openSection === 'params' &&
        groups.map((g) => (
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
      {openSection === 'notes' && canNotes && detail.notes != null && (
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
  fallbackFileSize,
}: {
  entry: PresetFileHistoryEntry
  locale: Locale
  tr: Tr
  fallbackFileSize?: number | null
}) {
  const tx = entry.transaction
  if (tx == null) return null
  const kind = historyKindOf(entry)
  const parts = sourcePartsOfTransaction(tx)
  const sourceText = tx.fetchSource ?? tx.sourceRef ?? tx.cloudFile ?? tx.originSource
  const transition = sourceTransitionOfTransaction(tx)
  const trackText = formatTrackOf(tx.track ?? null, null)
  return (
    <div className={s.detailBlock}>
      <div className={s.grid}>
        <Cell label={tr('presets.transactions.detail.time')}>{historyStampOf(tx.at)}</Cell>
        <FileSizeCell entry={entry} fallbackFileSize={fallbackFileSize} tr={tr} />
        <Cell label={tr('presets.transactions.client')}>{clientTextOf(tx, tr)}</Cell>
        <Cell label={tr('presets.transactions.version')}>{versionTextOf(tx, tr)}</Cell>
        {sourceText != null && (
          <Cell label={tr('presets.transactions.source')}>{sourceText}</Cell>
        )}
        <Cell label={tr('presets.transactions.sha')} mono>
          {shaTextOf(tx, tr)}
        </Cell>
        <Cell label={tr('presets.transactions.record')} mono>
          {tx.id}
        </Cell>
        {transition != null && (
          <Cell label={tr('presets.transactions.detail.sourceSwitch')}>
            <span className={s.sourceTransition}>
              {transition.from}
              <span className={s.paramArrow}>→</span>
              {transition.to}
            </span>
          </Cell>
        )}
      </div>
      <div className={s.grid}>
        <SourceCells platform={parts.platform} repo={parts.repo} gitRef={parts.gitRef} tr={tr} />
        {trackText != null && (
          <Cell label={tr('presets.transactions.detail.track')}>{trackText}</Cell>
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
  fallbackFileSize,
}: {
  entry: PresetFileHistoryEntry
  tr: Tr
  onLocate?: (ref: PresetFileHistoryPresetRef) => void
  fallbackFileSize?: number | null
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
    formatTrackOf(copy.sourceTrack ?? null, null) ??
    copy.sourceBasedOn?.upstreamTrack ??
    copy.sourceUpstream?.track ??
    null
  return (
    <div className={s.detailBlock}>
      <div className={s.grid}>
        <Cell label={tr('presets.transactions.detail.time')}>{historyStampOf(ev.at)}</Cell>
        <FileSizeCell entry={entry} fallbackFileSize={fallbackFileSize} tr={tr} />
        <Cell label={tr('presets.transactions.record')} mono>
          {ev.id}
        </Cell>
        {name != null && (
          <Cell label={tr('presets.transactions.detail.origin')}>
            <span className={s.inlineCell}>
              <span>{name}</span>
              <LocateControl refInfo={entry.copySource} onLocate={onLocate} tr={tr} />
            </span>
          </Cell>
        )}
        {copy.sourcePath != null && (
          <Cell label={tr('presets.transactions.detail.sourcePath')} mono>
            {copy.sourcePath}
          </Cell>
        )}
        {upstream != null && (
          <Cell label={tr('presets.transactions.detail.upstream')}>{upstream}</Cell>
        )}
        {track != null && <Cell label={tr('presets.transactions.detail.track')}>{track}</Cell>}
      </div>
      <div className={s.grid}>
        <SourceCells platform={parts.platform} repo={parts.repo} gitRef={parts.gitRef} tr={tr} />
      </div>
    </div>
  )
}

function BindingDetail({
  entry,
  tr,
  fallbackFileSize,
}: {
  entry: PresetFileHistoryEntry
  tr: Tr
  fallbackFileSize?: number | null
}) {
  const ev = entry.event
  const change = ev?.binding
  if (ev == null || change == null) return null
  const parts = sourcePartsOfEvent(entry)
  const upstreamAsset = change.upstream?.assetKey ?? null
  const track = formatTrackOf(change.track ?? null, change.upstream?.track ?? null)
  return (
    <div className={s.detailBlock}>
      <div className={s.grid}>
        <Cell label={tr('presets.transactions.detail.time')}>{historyStampOf(ev.at)}</Cell>
        <FileSizeCell entry={entry} fallbackFileSize={fallbackFileSize} tr={tr} />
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
        {upstreamAsset != null && (
          <Cell label={tr('presets.transactions.detail.upstream')}>{upstreamAsset}</Cell>
        )}
        {track != null && <Cell label={tr('presets.transactions.detail.track')}>{track}</Cell>}
      </div>
      {change.reason === 'mother_removed' && (
        <p className={s.degradedNote}>{tr('presets.transactions.detail.autoDetachWhy')}</p>
      )}
      <div className={s.grid}>
        <SourceCells platform={parts.platform} repo={parts.repo} gitRef={parts.gitRef} tr={tr} />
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
  fallbackFileSize,
}: {
  entry: PresetFileHistoryEntry
  tr: Tr
  fallbackFileSize?: number | null
}) {
  const ev = entry.event
  const change = ev?.rebind
  if (ev == null || change == null) return null
  const parts = sourcePartsOfEvent(entry)
  const fromUpstream = change.fromUpstream?.assetKey ?? null
  const toUpstream = change.toUpstream?.assetKey ?? null
  const fromTrack = formatTrackOf(
    change.fromTrack ?? null,
    change.fromUpstream?.track ?? null,
  )
  const toTrack = formatTrackOf(change.toTrack ?? null, change.toUpstream?.track ?? null)
  return (
    <div className={s.detailBlock}>
      <div className={s.grid}>
        <Cell label={tr('presets.transactions.detail.time')}>{historyStampOf(ev.at)}</Cell>
        <FileSizeCell entry={entry} fallbackFileSize={fallbackFileSize} tr={tr} />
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
        {fromUpstream != null && (
          <Cell label={tr('presets.transactions.detail.fromUpstream')}>{fromUpstream}</Cell>
        )}
        {toUpstream != null && (
          <Cell label={tr('presets.transactions.detail.toUpstream')}>{toUpstream}</Cell>
        )}
        {fromTrack != null && (
          <Cell label={tr('presets.transactions.detail.fromTrack')}>{fromTrack}</Cell>
        )}
        {toTrack != null && (
          <Cell label={tr('presets.transactions.detail.toTrack')}>{toTrack}</Cell>
        )}
      </div>
      <div className={s.grid}>
        <SourceCells platform={parts.platform} repo={parts.repo} gitRef={parts.gitRef} tr={tr} />
      </div>
    </div>
  )
}

export default function PresetHistoryDetail({
  entry,
  locale,
  tr,
  onLocate,
  fallbackFileSize,
}: DetailProps) {
  if (entry.entryType === 'transaction') {
    return (
      <TransactionDetail
        entry={entry}
        locale={locale}
        tr={tr}
        fallbackFileSize={fallbackFileSize}
      />
    )
  }
  if (entry.kind === 'copy') {
    return (
      <CopyDetail
        entry={entry}
        tr={tr}
        onLocate={onLocate}
        fallbackFileSize={fallbackFileSize}
      />
    )
  }
  if (entry.kind === 'binding') {
    return <BindingDetail entry={entry} tr={tr} fallbackFileSize={fallbackFileSize} />
  }
  if (entry.kind === 'rebind') {
    return <RebindDetail entry={entry} tr={tr} fallbackFileSize={fallbackFileSize} />
  }
  return entry.event == null ? null : (
    <div className={s.detailBlock}>
      <div className={s.grid}>
        <Cell label={tr('presets.transactions.detail.time')}>
          {historyStampOf(entry.event.at)}
        </Cell>
        <FileSizeCell entry={entry} fallbackFileSize={fallbackFileSize} tr={tr} />
        <Cell label={tr('presets.transactions.record')} mono>
          {entry.event.id}
        </Cell>
      </div>
    </div>
  )
}
