/* 下载/更新事务历史：读取 `PresetIdentity.transactions`（最新在前）。 */

import { useEffect, useState } from 'react'
import { api } from '../../api'
import type { PresetTransaction } from '../../api/contract'
import { useT } from '../../i18n'
import Modal from '../../components/modal/Modal'
import AutoHeight from '../../components/motion/AutoHeight'
import { startOp } from '../log/op'
import { clientTextOf, shaTextOf, versionTextOf } from './presetTransactionsModel'
import { longStatText } from '../store/package'
import { UNKNOWN } from './presetTree'
import s from './PresetTransactionsModal.module.css'

interface Props {
  open: boolean
  host: HTMLElement | null
  fileName: string
  identityId?: string | null
  path?: string | null
  generatedText?: string | null
  onClose: () => void
}

export default function PresetTransactionsModal({
  open,
  host,
  fileName,
  identityId,
  path,
  generatedText,
  onClose,
}: Props) {
  const tr = useT()
  const [items, setItems] = useState<PresetTransaction[]>([])
  const [loading, setLoading] = useState(false)
  const [failed, setFailed] = useState(false)

  useEffect(() => {
    if (!open) return
    if ((identityId ?? null) === null && (path ?? null) === null) {
      setItems([])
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
    void api
      .getPresetTransactions(identityId ?? null, path ?? null, op.id)
      .then((list) => {
        if (cancelled) return
        setItems(list)
        op.stage('transactions_loaded', { count: list.length })
        op.end('ok')
      })
      .catch((e: unknown) => {
        if (cancelled) return
        console.error('[preset transactions] load failed', e)
        setItems([])
        setFailed(true)
        op.end('failed', 'transactions_load_failed')
      })
      .finally(() => {
        if (!cancelled) setLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [open, identityId, path, fileName])

  return (
    <Modal
      open={open}
      title={tr('presets.transactions.title')}
      subtitle={tr('presets.transactions.count', {
        file: fileName,
        count: items.length,
      })}
      size="lg"
      host={host}
      onClose={onClose}
    >
      {/* loading ↔ 时间线：条数不定，交给 AutoHeight 平滑换高 */}
      <AutoHeight open>
      <div className={s.body}>
        {generatedText !== undefined && (
          <p className={s.generated}>
            <span className={s.key}>{tr('presets.table.detail.more.generated')}</span>
            <span className={s.val}>
              {generatedText === null
                ? tr(UNKNOWN)
                : (longStatText(generatedText) ?? tr(UNKNOWN))}
            </span>
          </p>
        )}
        {loading && <p className={s.loading}>…</p>}
        {!loading && failed && (
          <p className={s.empty}>{tr('presets.transactions.empty')}</p>
        )}
        {!loading && !failed && items.length === 0 && (
          <p className={s.empty}>{tr('presets.transactions.empty')}</p>
        )}
        {!loading && !failed && items.length > 0 && (
          <ol className={s.timeline} data-debug-id="preset.history.list">
            {items.map((tx) => (
              <li key={tx.id} className={s.item} data-kind={tx.kind}>
                <div className={s.head}>
                  <span className={s.kind} data-kind={tx.kind}>
                    {tx.kind === 'update'
                      ? tr('presets.transactions.type.update')
                      : tr('presets.transactions.type.download')}
                  </span>
                  <span className={s.time}>
                    {longStatText(new Date(tx.at * 1000).toISOString()) ??
                      tr(UNKNOWN)}
                  </span>
                  <span className={s.record}>{tx.id}</span>
                </div>
                <div className={s.grid}>
                  <div className={s.cell}>
                    <span className={s.key}>{tr('presets.transactions.client')}</span>
                    <span className={s.val}>{clientTextOf(tx, tr)}</span>
                  </div>
                  <div className={s.cell}>
                    <span className={s.key}>{tr('presets.transactions.version')}</span>
                    <span className={s.val}>{versionTextOf(tx, tr)}</span>
                  </div>
                  <div className={s.cell}>
                    <span className={s.key}>{tr('presets.transactions.source')}</span>
                    <span className={s.val}>
                      {tx.sourceRef ?? tx.cloudFile ?? tr('presets.transactions.unknown')}
                    </span>
                  </div>
                  <div className={s.cell}>
                    <span className={s.key}>{tr('presets.transactions.sha')}</span>
                    <span className={`${s.val} ${s.mono}`}>{shaTextOf(tx, tr)}</span>
                  </div>
                </div>
              </li>
            ))}
          </ol>
        )}
      </div>
      </AutoHeight>
    </Modal>
  )
}
