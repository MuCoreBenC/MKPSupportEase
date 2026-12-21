/* 文件记录：事务（下载/更新/来源切换）+ 文件操作事件（复制/绑定/重绑），按本地自然日分组，点开看详情。 */

import { useEffect, useMemo, useState } from 'react'
import { api } from '../../api'
import type {
  PresetFileHistory,
  PresetFileHistoryEntry,
  PresetFileHistoryPresetRef,
} from '../../api/contract'
import { useLocale, useT } from '../../i18n'
import Modal from '../../components/modal/Modal'
import AutoHeight from '../../components/motion/AutoHeight'
import Icon from '../../components/Icon'
import { startOp } from '../log/op'
import { longStatText } from '../store/package'
import { UNKNOWN } from './presetTree'
import PresetHistoryDetail from './PresetHistoryDetail'
import {
  bindingTextOf,
  canExpandEntry,
  entrySummaryOf,
  fileSizeTextOf,
  groupByLocalDay,
  historyKindLabelKey,
  historyKindOf,
  isLocatableRef,
  localTimeOf,
  summaryModelOf,
  visibleHistoryEntries,
} from './presetTransactionsModel'
import s from './PresetTransactionsModal.module.css'

interface Props {
  open: boolean
  host: HTMLElement | null
  fileName: string
  identityId?: string | null
  path?: string | null
  generatedText?: string | null
  onLocate?: (ref: PresetFileHistoryPresetRef) => void
  onClose: () => void
}

export default function PresetTransactionsModal({
  open,
  host,
  fileName,
  identityId,
  path,
  generatedText,
  onLocate,
  onClose,
}: Props) {
  const tr = useT()
  const locale = useLocale()
  const [history, setHistory] = useState<PresetFileHistory | null>(null)
  const [loading, setLoading] = useState(false)
  const [failed, setFailed] = useState(false)
  const [expandedId, setExpandedId] = useState<string | null>(null)

  useEffect(() => {
    if (!open) {
      setExpandedId(null)
      return
    }
    setExpandedId(null)
    if ((identityId ?? null) === null && (path ?? null) === null) {
      setHistory(null)
      setFailed(false)
      return
    }
    let cancelled = false
    const op = startOp({
      action: 'preset.history',
      target: fileName,
      debugId: 'preset.detail.history.open',
    })
    setLoading(true)
    setFailed(false)
    setHistory(null)
    void api
      .getPresetFileHistory(identityId ?? null, path ?? null, op.id)
      .then((data) => {
        if (cancelled) return
        setHistory(data)
        op.stage('history_loaded', { count: data.entries.length })
        op.end('ok')
      })
      .catch((e: unknown) => {
        if (cancelled) return
        console.error('[preset history] load failed', e)
        setHistory(null)
        setFailed(true)
        op.end('failed', 'history_load_failed')
      })
      .finally(() => {
        if (!cancelled) setLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [open, identityId, path, fileName])

  const entries = useMemo(() => visibleHistoryEntries(history?.entries ?? []), [history])
  const groups = useMemo(() => groupByLocalDay(entries), [entries])
  const summary = history?.summary ?? null
  const model = useMemo(() => summaryModelOf(summary), [summary])
  const fileSizeText = fileSizeTextOf(model.fileSize)
  const cloneSource = model.cloneRef

  const toggle = (entry: PresetFileHistoryEntry) => {
    if (!canExpandEntry(entry)) return
    setExpandedId((cur) => (cur === entry.id ? null : entry.id))
  }

  const summaryCell = (label: string, value: string, key?: string) => (
    <div className={s.sumCell} key={key ?? label}>
      <span className={s.key}>{label}</span>
      <span className={s.val}>{value}</span>
    </div>
  )

  return (
    <Modal
      open={open}
      title={tr('presets.transactions.title')}
      subtitle={tr('presets.transactions.count', {
        file: fileName,
        count: entries.length,
      })}
      size="lg"
      host={host}
      onClose={onClose}
    >
      <AutoHeight open>
        <div className={s.body}>
          {!loading && history !== null && (
            <div className={s.summaryBox} data-debug-id="preset.history.summary">
              <div className={s.summaryGrid}>
                {generatedText !== undefined && (
                  <div className={s.sumCell}>
                    <span className={s.key}>{tr('presets.table.detail.more.generated')}</span>
                    <span className={s.val}>
                      {generatedText === null
                        ? tr(UNKNOWN)
                        : (longStatText(generatedText) ?? tr(UNKNOWN))}
                    </span>
                  </div>
                )}
                {fileSizeText != null &&
                  summaryCell(tr('presets.transactions.detail.fileSize'), fileSizeText)}
                {summary?.updateBinding != null &&
                  summaryCell(
                    tr('presets.transactions.summary.currentBinding'),
                    bindingTextOf(summary.updateBinding, tr),
                  )}
                {model.sourceModeKey != null &&
                  summaryCell(tr('presets.transactions.summary.sourceMode'), tr(model.sourceModeKey))}
                {model.sourceKind === 'copy' && model.cloneName != null && (
                  <div className={s.sumCell}>
                    <span className={s.key}>{tr('presets.transactions.summary.cloneSource')}</span>
                    <span className={`${s.val} ${s.inlineCell}`}>
                      <span>{model.cloneName}</span>
                      {cloneSource != null &&
                        isLocatableRef(cloneSource) &&
                        onLocate !== undefined && (
                          <button
                            type="button"
                            className={s.locateBtn}
                            data-debug-id="preset.history.locate.clone"
                            onClick={() => onLocate(cloneSource)}
                          >
                            <Icon name="target" size={13} />
                            {tr('presets.transactions.detail.locate')}
                          </button>
                        )}
                      {cloneSource != null && !isLocatableRef(cloneSource) && (
                        <span className={s.goneNote}>
                          {tr('presets.transactions.detail.sourceGone')}
                        </span>
                      )}
                    </span>
                  </div>
                )}
                {model.upstreamAsset != null &&
                  summaryCell(tr('presets.transactions.detail.upstream'), model.upstreamAsset)}
                {model.cloudAsset != null &&
                  summaryCell(tr('presets.transactions.summary.cloudAsset'), model.cloudAsset)}
                {model.trackText != null &&
                  summaryCell(tr('presets.transactions.detail.track'), model.trackText)}
                {model.platform != null &&
                  summaryCell(tr('presets.transactions.detail.platform'), model.platform)}
                {model.repo != null &&
                  summaryCell(tr('presets.transactions.detail.repo'), model.repo)}
                {model.gitRef != null &&
                  summaryCell(tr('presets.transactions.detail.gitRef'), model.gitRef)}
              </div>
            </div>
          )}

          {loading && <p className={s.loading}>…</p>}
          {!loading && (failed || entries.length === 0) && (
            <p className={s.empty}>{tr('presets.transactions.empty')}</p>
          )}
          {!loading && !failed && entries.length > 0 && (
            <div className={s.timeline} data-debug-id="preset.history.list">
              {groups.map((group) => (
                <section key={group.day} className={s.dayGroup}>
                  <h3 className={s.dayHead}>
                    {tr('presets.transactions.dayCount', {
                      day: group.day,
                      count: group.entries.length,
                    })}
                  </h3>
                  <ol className={s.dayList}>
                    {group.entries.map((entry) => {
                      const kind = historyKindOf(entry)
                      const openRow = expandedId === entry.id
                      return (
                        <li key={entry.id} className={s.item} data-kind={kind} data-open={openRow}>
                          <button
                            type="button"
                            className={s.entryButton}
                            aria-expanded={openRow}
                            data-debug-id="preset.history.row"
                            data-kind={kind}
                            onClick={() => toggle(entry)}
                          >
                            <span className={s.kind} data-kind={kind}>
                              {tr(historyKindLabelKey(kind))}
                            </span>
                            <span className={s.time}>{localTimeOf(entry.at)}</span>
                            <span className={s.entrySummary}>{entrySummaryOf(entry, tr)}</span>
                            <Icon
                              name="chevron"
                              size={14}
                              className={s.chevron}
                            />
                          </button>
                          <AutoHeight open={openRow}>
                            <div className={s.entryDetail} data-debug-id="preset.history.detail">
                              {openRow && (
                                <PresetHistoryDetail
                                  entry={entry}
                                  locale={locale}
                                  tr={tr}
                                  onLocate={onLocate}
                                  fallbackFileSize={summary?.fileSize ?? null}
                                />
                              )}
                            </div>
                          </AutoHeight>
                        </li>
                      )
                    })}
                  </ol>
                </section>
              ))}
            </div>
          )}
        </div>
      </AutoHeight>
    </Modal>
  )
}
