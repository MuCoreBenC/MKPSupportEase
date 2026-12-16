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
          <div className={s.flow}>
            <div className={s.step}>
              <div className={s.stepHead}>
                <span className={`${s.badge} ${s.legacy}`}>{tr('presets.replace.badge.legacy')}</span>
                {oldModified && (
                  <span className={`${s.badge} ${s.modified}`}>
                    {tr('presets.replace.badge.modified')}
                  </span>
                )}
                <span className={s.stepName} data-tip={fileName}>{fileName}</span>
              </div>
              <div className={s.stepFoot}>
                <span className={`${s.dot} ${s.orange}`}>●</span>
                {tr('presets.replace.toTrash')}
                <span className={s.meta}>{tr('presets.replace.oldKept')}</span>
              </div>
            </div>
            <div className={s.flowArrow}>↓</div>
            <div className={s.step}>
              <div className={s.stepHead}>
                <span className={`${s.badge} ${s.downloaded}`}>
                  {tr('presets.replace.badge.downloaded')}
                </span>
                <span className={s.stepName} data-tip={result.newFileName}>{result.newFileName}</span>
              </div>
              <div className={s.stepFoot}>
                <span className={`${s.dot} ${s.green}`}>●</span>
                {tr('presets.replace.toLocal')}
                <span className={s.meta}>{tr('presets.replace.newInstalled')}</span>
              </div>
              <div className={s.meta}>{tr('presets.replace.newMeta')}</div>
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
          <div className={s.confirmFile}>
            <div className={s.confirmTags}>
              <span className={s.tag}>{tr('presets.replace.badge.legacy')}</span>
              {oldModified && <span className={s.tag}>{tr('presets.replace.badge.modified')}</span>}
            </div>
            <div className={s.confirmName} data-tip={fileName}>{fileName}</div>
          </div>
          <div className={s.confirmAsk}>{tr('presets.replace.ask')}</div>
          {reasonLines.length > 0 ? (
            <ul className={s.reasonList}>
              {reasonLines.map((line, i) => (
                <li key={i}>{line}</li>
              ))}
            </ul>
          ) : (
            <div className={s.desc}>{tr('presets.replace.desc')}</div>
          )}
          {oldModified && (
            <div className={s.recoverNote}>{tr('presets.replace.warning.modified')}</div>
          )}
          {error !== null && <div className={s.error}>{tr('presets.replace.failed', { detail: error })}</div>}
        </div>
      )}
    </Modal>
  )
}
