/*
 * 旧版预设替换更新（两阶段模态框）：
 *   阶段 1 确认：旧版预设 / 已修改提示 → 单按钮「移入回收站并更新」
 *   阶段 2 结果：旧版进回收站 → 新版安装到本地，提供「对比参数」入口
 * 不自动关闭；旧版无修改时弱化警告与差异提示。
 */
import type { ReactNode } from 'react'

import type { ReplaceLegacyResult, UpdateReason } from '../../api'
import { Modal } from '../../components/modal'
import { useT } from '../../i18n'
import s from './ReplaceLegacyModal.module.css'

interface Props {
  open: boolean
  fileName: string
  oldModified: boolean
  reasons?: UpdateReason[]
  busy: boolean
  result: ReplaceLegacyResult | null
  error: string | null
  host?: HTMLElement | null
  onConfirm: () => void
  onCancel: () => void
  onCompare: () => void
  onDone: () => void
}

export default function ReplaceLegacyModal({
  open,
  fileName,
  oldModified,
  reasons = [],
  busy,
  result,
  error,
  host = null,
  onConfirm,
  onCancel,
  onCompare,
  onDone,
}: Props) {
  const tr = useT()
  const done = result !== null
  const reasonLines: string[] = []
  const contentReasons = reasons.filter((r) => r.kind === 'contentIncompatible')
  if (contentReasons.some((r) => r.compat === 'syntax')) {
    reasonLines.push(tr('presets.replace.reason.syntax'))
  }
  if (contentReasons.some((r) => r.compat !== 'syntax')) {
    reasonLines.push(tr('presets.replace.reason.structure'))
  }
  if (reasons.some((r) => r.kind === 'oldLayout')) {
    reasonLines.push(tr('presets.replace.reason.oldLayout'))
  } else if (reasons.some((r) => r.kind === 'incompleteSource')) {
    reasonLines.push(tr('presets.replace.reason.incompleteSource'))
  }

  const footer: ReactNode = done ? (
    <>
      <button type="button" className={s.secondary} onClick={onDone}>
        {tr('presets.replace.done')}
      </button>
      <button type="button" className={s.primary} onClick={onCompare}>
        {tr('presets.replace.compare')}
      </button>
    </>
  ) : (
    <>
      <button type="button" className={s.secondary} disabled={busy} onClick={onCancel}>
        {tr('presets.replace.cancel')}
      </button>
      <button type="button" className={s.primary} disabled={busy} onClick={onConfirm}>
        {busy ? tr('presets.replace.working') : tr('presets.replace.confirm')}
      </button>
    </>
  )

  return (
    <Modal
      open={open}
      title={tr(done ? 'presets.replace.title.done' : 'presets.replace.title.confirm')}
      size="md"
      host={host}
      closeTitle={tr('presets.replace.cancel')}
      onClose={busy ? () => {} : done ? onDone : onCancel}
      footer={footer}
    >
      {done && result !== null ? (
        <div className={s.result}>
          <div className={s.arrows}>
            <div className={s.side}>
              <div className={s.badgeRow}>
                <span className={`${s.badge} ${s.legacy}`}>{tr('presets.replace.badge.legacy')}</span>
                {oldModified && (
                  <span className={`${s.badge} ${s.modified}`}>
                    {tr('presets.replace.badge.modified')}
                  </span>
                )}
              </div>
              <div className={s.name}>{fileName}</div>
              <div className={s.arrow}>↓</div>
              <div className={s.dest}>
                <span className={`${s.dot} ${s.orange}`}>●</span>
                {tr('presets.replace.toTrash')}
              </div>
              <div className={s.meta}>{tr('presets.replace.oldKept')}</div>
            </div>
            <div className={s.side}>
              <div className={s.badgeRow}>
                <span className={`${s.badge} ${s.downloaded}`}>
                  {tr('presets.replace.badge.downloaded')}
                </span>
              </div>
              <div className={s.name}>{result.newFileName}</div>
              <div className={s.meta}>{tr('presets.replace.newMeta')}</div>
              <div className={s.arrow}>↓</div>
              <div className={s.dest}>
                <span className={`${s.dot} ${s.green}`}>●</span>
                {tr('presets.replace.toLocal')}
              </div>
              <div className={s.meta}>{tr('presets.replace.newInstalled')}</div>
            </div>
          </div>
          {oldModified ? (
            <div className={s.diffStrong}>
              <div className={s.diffTitle}>{tr('presets.replace.diffModified')}</div>
              <div className={s.diffHint}>{tr('presets.replace.diffHint')}</div>
            </div>
          ) : (
            <div className={s.diffWeak}>{tr('presets.replace.noModified')}</div>
          )}
        </div>
      ) : (
        <div className={s.confirm}>
          <div className={s.badgeRow}>
            <span className={`${s.badge} ${s.legacy}`}>{tr('presets.replace.badge.legacy')}</span>
            {oldModified && (
              <span className={`${s.badge} ${s.modified}`}>
                {tr('presets.replace.badge.modified')}
              </span>
            )}
          </div>
          <div className={s.name}>{fileName}</div>
          {oldModified && (
            <div className={s.warning}>{tr('presets.replace.warning.modified')}</div>
          )}
          <div className={s.ask}>{tr('presets.replace.ask')}</div>
          {reasonLines.length > 0 ? (
            <div className={s.desc}>
              {reasonLines.map((line, i) => (
                <span key={i}>
                  {i > 0 && ' '}
                  {line}
                </span>
              ))}
            </div>
          ) : (
            <div className={s.desc}>{tr('presets.replace.desc')}</div>
          )}
          {error !== null && <div className={s.error}>{tr('presets.replace.failed', { detail: error })}</div>}
        </div>
      )}
    </Modal>
  )
}
