/*
 * **无稀疏层碰撞的说明页**（2026-12-21）—— 问句那一屏与失败那屏共用同一段文字表。
 * 两幅图在 `CompactTowerBoards`，这里只摆事实小表与倒计时（与旧 `RelocateNote` 同构）。
 */
import type { CompactTowerRecord, PostProcessQuestion, TowerTxnRecord } from '../../api/contract'
import { useT, type StringKey } from '../../i18n'
import { headLayersOf } from '../report/compactTower'
import s from './CompactTowerPanel.module.css'

function partKey(part: string | null | undefined): StringKey | null {
  switch (part) {
    case 'nozzle':
      return 'compact.part.nozzle'
    case 'toolhead':
      return 'compact.part.toolhead'
    case 'rod':
      return 'compact.part.rod'
    case 'lid':
      return 'compact.part.lid'
    default:
      return null
  }
}

export function CompactTowerNote({
  question,
  record,
  txn,
  countdown,
}: {
  question?: PostProcessQuestion | null
  record?: CompactTowerRecord | null
  txn?: TowerTxnRecord | null
  countdown?: string | null
}) {
  const tr = useT()
  const q = question ?? null
  const compact = q?.compact ?? null
  const facts = compact?.collision ?? record?.collision ?? txn?.collision?.compact ?? null
  const worst = facts?.worst ?? null
  const part = (() => {
    if (worst === null) return '—'
    const k = partKey(worst.part)
    return k === null ? worst.part : tr(k)
  })()
  return (
    <div className={s.note}>
      <p className={s.title}>{tr('compact.note.title')}</p>
      {worst !== null && (
        <p className={s.worst}>
          {tr('compact.note.worst', {
            part,
            layer: String(worst.layerIndex),
            layerZ: worst.layerZ.toFixed(2),
            allowed: worst.allowedRise.toFixed(2),
            rise: worst.maxRise.toFixed(2),
          })}
        </p>
      )}
      <dl className={s.grid}>
        {compact !== null && (
          <>
            <dt>{tr('compact.note.current')}</dt>
            <dd>
              ({compact.current[0].toFixed(1)}, {compact.current[1].toFixed(1)})
            </dd>
            <dt>{tr('compact.note.candidate')}</dt>
            <dd>
              {compact.candidate != null
                ? `(${compact.candidate[0].toFixed(1)}, ${compact.candidate[1].toFixed(1)})`
                : tr('compact.note.noCandidate')}
            </dd>
          </>
        )}
        {compact === null && txn?.collision != null && (
          <>
            <dt>{tr('compact.note.current')}</dt>
            <dd>
              ({txn.collision.current[0].toFixed(1)}, {txn.collision.current[1].toFixed(1)})
            </dd>
            <dt>{tr('compact.note.candidate')}</dt>
            <dd>
              {txn.collision.candidate != null
                ? `(${txn.collision.candidate[0].toFixed(1)}, ${txn.collision.candidate[1].toFixed(1)})`
                : tr('compact.note.noCandidate')}
            </dd>
          </>
        )}
        {compact === null && record?.relocation != null && (
          <>
            <dt>{tr('report.noSparse.relocationLabel')}</dt>
            <dd>
              {record.relocation.to != null
                ? `(${record.relocation.from[0].toFixed(1)}, ${record.relocation.from[1].toFixed(1)}) → (${record.relocation.to[0].toFixed(1)}, ${record.relocation.to[1].toFixed(1)})`
                : tr('report.noSparse.relocationNone')}
            </dd>
          </>
        )}
        <dt>{tr('compact.note.towerZ')}</dt>
        <dd>
          {(record?.compactedTopZ ?? facts?.compactedTopZ ?? 0).toFixed(2)} mm
        </dd>
      </dl>
      <p className={s.explain}>{tr('compact.note.explain')}</p>
      {facts !== null && (
        <div className={s.clearance}>
          <p className={s.sectionTitle}>{tr('compact.compare.clearanceTitle')}</p>
          <dl className={s.clearanceGrid}>
            <div className={s.clearanceItem}>
              <dt>{tr('compact.clearance.lid')}</dt>
              <dd>{facts.clearance.lidHeight.toFixed(1)} mm</dd>
            </div>
            <div className={s.clearanceItem}>
              <dt>{tr('compact.clearance.rod')}</dt>
              <dd>{facts.clearance.rodHeight.toFixed(1)} mm</dd>
            </div>
            <div className={s.clearanceItem}>
              <dt>{tr('compact.clearance.bodyRadius')}</dt>
              <dd>{facts.clearance.bodyRadius.toFixed(1)} mm</dd>
            </div>
            <div className={s.clearanceItem}>
              <dt>{tr('compact.clearance.nozzleHeight')}</dt>
              <dd>{facts.clearance.nozzleHeight.toFixed(2)} mm</dd>
            </div>
          </dl>
          <p className={s.explain}>
            {tr(
              headLayersOf(facts).length > 0
                ? 'compact.clearance.layerNote'
                : 'compact.clearance.enclosedNote',
            )}
          </p>
          {facts.profileFamily === 'p' && (
            <p className={s.explain}>{tr('compact.clearance.pSeriesNote')}</p>
          )}
        </div>
      )}
      {q !== null && q.text !== '' && <p className={s.ask}>{q.text}</p>}
      {countdown != null && countdown !== '' && <p className={s.countdown}>{countdown}</p>}
    </div>
  )
}

export default CompactTowerNote
