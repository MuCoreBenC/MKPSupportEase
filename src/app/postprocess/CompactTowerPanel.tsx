/*
 * **无稀疏层碰撞的说明页**（2026-12-21，2026-12-22 两轮重排）—— 问句那一屏与失败那屏共用同一段文字表。
 * 两幅/三幅图在 `CompactTowerBoards`；这里按参考图排成四段：组头（与其它页共用 `.groupHead`，
 * 绿点与标题位置一致）、塔位与塔顶一行箭头、问句或按原因分派的红色失败陈述、净空参数虚线分组。
 * 长说明与最严重点细节不进弹窗（报告页另有完整说明）。
 */
import type {
  CompactTowerCollisionFacts,
  CompactTowerRecord,
  PostProcessQuestion,
  TowerTxnRecord,
} from '../../api/contract'
import { useT, type StringKey } from '../../i18n'
import p from './PostProcessModal.module.css'
import s from './CompactTowerPanel.module.css'

/** 塔位两栏之间、塔顶之前的细箭头 */
function SwapArrow() {
  return (
    <svg viewBox="0 0 20 14" fill="none" aria-hidden="true">
      <path d="M1 7h14.6" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
      <path
        d="M11.8 2.9 16.6 7l-4.8 4.1"
        stroke="currentColor"
        strokeWidth="1.5"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  )
}

/** 失败陈述前的红色叹号（与结果红卡同一枚记号） */
function FailMark() {
  return (
    <svg viewBox="0 0 14 14" fill="none" aria-hidden="true">
      <circle cx="7" cy="7" r="5.4" stroke="currentColor" strokeWidth="1.2" />
      <path d="M7 3.9v3.8" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" />
      <circle cx="7" cy="10.1" r="0.7" fill="currentColor" />
    </svg>
  )
}

/** 失败原因 → 弹窗短句（后端 messages.toml 的整句放悬停气泡，这里只给一行结论） */
function failureKey(choice: string | null | undefined, verified: boolean | null | undefined): StringKey {
  if (verified === false) return 'compact.note.failStill'
  switch (choice) {
    case 'timeout':
      return 'compact.note.failTimeout'
    case 'unavailable':
      return 'compact.note.failUnavailable'
    case 'model':
      return 'compact.note.failModel'
    default:
      return 'compact.note.failStopped'
  }
}

/** 组头右侧：压缩塔顶原高 → 压缩后高度（问句屏、失败屏、已自动挪塔屏共用） */
export function CompactTowerZ({
  topZ,
  originalZ,
}: {
  topZ: number | null | undefined
  originalZ: number | null | undefined
}) {
  const tr = useT()
  const z = topZ ?? 0
  const orig = originalZ ?? 0
  return (
    <span className={s.headTowerZ}>
      <span className={s.colLabel}>{tr('compact.note.towerZ')}</span>
      <span className={s.colValue}>
        {orig > 0 && (
          <>
            {orig.toFixed(1)} <span className={s.swapInline} aria-hidden="true">→</span>{' '}
          </>
        )}
        {z.toFixed(2)} mm
      </span>
    </span>
  )
}

/** 净空四格（上2下2、虚线分隔、悬停解释，三屏共用） */
export function CompactClearance({ facts }: { facts: CompactTowerCollisionFacts }) {
  const tr = useT()
  return (
    <div className={s.clearance}>
      <div className={s.clearanceGrid}>
        <span className={s.clearanceItem} data-tip={tr('compact.clearance.tipLid')} data-tip-always="">
          <span className={s.clearanceLabel}>{tr('compact.clearance.shortLid')}</span>
          <span className={s.clearanceValue}>{facts.clearance.lidHeight.toFixed(1)} mm</span>
        </span>
        <span className={s.clearanceItem} data-tip={tr('compact.clearance.tipRod')} data-tip-always="">
          <span className={s.clearanceLabel}>{tr('compact.clearance.shortRod')}</span>
          <span className={s.clearanceValue}>{facts.clearance.rodHeight.toFixed(1)} mm</span>
        </span>
        <span className={s.clearanceItem} data-tip={tr('compact.clearance.tipBody')} data-tip-always="">
          <span className={s.clearanceLabel}>{tr('compact.clearance.shortBody')}</span>
          <span className={s.clearanceValue}>{facts.clearance.bodyRadius.toFixed(1)} mm</span>
        </span>
        <span className={s.clearanceItem} data-tip={tr('compact.clearance.tipNozzle')} data-tip-always="">
          <span className={s.clearanceLabel}>{tr('compact.clearance.shortNozzle')}</span>
          <span className={s.clearanceValue}>{facts.clearance.nozzleHeight.toFixed(2)} mm</span>
        </span>
      </div>
    </div>
  )
}

export function CompactTowerNote({
  question,
  record,
  txn,
  countdown,
  failureMessage,
}: {
  question?: PostProcessQuestion | null
  record?: CompactTowerRecord | null
  txn?: TowerTxnRecord | null
  countdown?: string | null
  /** 后端按原因分派的完整失败句（带码已在调用处剥掉），悬停看全 */
  failureMessage?: string | null
}) {
  const tr = useT()
  const q = question ?? null
  const compact = q?.compact ?? null
  const facts = compact?.collision ?? record?.collision ?? txn?.collision?.compact ?? null
  const rel = txn?.relocation ?? null
  const current = compact?.current ?? txn?.collision?.current ?? rel?.from ?? null
  const candidate =
    compact?.candidate ?? txn?.collision?.candidate ?? rel?.before?.candidate ?? null
  const hasCoords = current !== null || candidate !== null || compact !== null || txn?.collision != null
  const coordText = (pair: [number, number] | null | undefined): string =>
    pair != null ? `(${pair[0].toFixed(1)}, ${pair[1].toFixed(1)})` : '—'
  const topZ = record?.compactedTopZ ?? facts?.compactedTopZ ?? 0
  const originalZ = facts?.modelMaxZ ?? 0
  const candidateText =
    candidate != null
      ? coordText(candidate)
      : rel?.choice === 'unavailable'
        ? tr('compact.note.noCandidate')
        : '—'
  return (
    <div className={s.note}>
      {/* 组头复用信息页的 `.groupHead/.groupDot/.groupTitle`（绿点与标题落点一致），
          右侧补上压缩塔顶原高 → 压缩后高度，把塔位那一行让出来 */}
      <div className={p.groupHead}>
        <span className={p.groupDot} aria-hidden="true" />
        <span className={p.groupTitle}>{tr('compact.note.title')}</span>
        {hasCoords && <CompactTowerZ topZ={topZ} originalZ={originalZ} />}
      </div>
      {q !== null && q.text !== '' ? (
        <div className={s.askRow}>
          <p className={s.ask}>{q.text}</p>
          {countdown != null && countdown !== '' && (
            <span className={s.countdown}>{countdown}</span>
          )}
        </div>
      ) : (
        <div
          className={s.failRow}
          data-tip={failureMessage ?? undefined}
          data-tip-always={failureMessage != null && failureMessage !== '' ? '' : undefined}
        >
          <span className={s.failIcon} aria-hidden="true">
            <FailMark />
          </span>
          <p className={s.failText}>{tr(failureKey(rel?.choice, rel?.verified))}</p>
        </div>
      )}
      {hasCoords && (
        <div className={s.cols}>
          <span className={s.colLabel}>{tr('compact.note.current')}</span>
          <span className={s.colValue}>{coordText(current)}</span>
          <span className={s.swap} aria-hidden="true">
            <SwapArrow />
          </span>
          <span className={s.colLabel}>{tr('compact.note.candidate')}</span>
          <span className={candidate != null ? s.colValue : `${s.colValue} ${s.colValueMuted}`}>
            {candidateText}
          </span>
        </div>
      )}
      {facts !== null && <CompactClearance facts={facts} />}
    </div>
  )
}

export default CompactTowerNote
