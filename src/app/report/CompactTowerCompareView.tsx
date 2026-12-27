/*
 * 无稀疏层碰撞图示 · 高度对比卡（用大数、横条和人话讲清「差多少、会撞哪」）。
 *
 * 左侧/上方是允许上升 vs 实际高出，下面列出本机四项净空参数（来自 G-code 头部），
 * 面向普通用户：不要求看懂坐标轴，先看懂结论再看数值。
 */
import type { CompactTowerCollisionFacts } from '../../api'
import { useT } from '../../i18n'
import { headLayersOf, layerLabelKey, partKey } from './compactTower'
import s from './CompactTowerBoards.module.css'

export interface CompactTowerCompareViewProps {
  facts: CompactTowerCollisionFacts
  zoomed?: boolean
}

export default function CompactTowerCompareView({ facts, zoomed = false }: CompactTowerCompareViewProps) {
  const tr = useT()
  const w = facts.worst
  const c = facts.clearance
  const actual = w.maxRise ?? w.allowedRise + w.excess
  const scale = Math.max(w.allowedRise, actual, 0.01)
  const allowedPct = Math.min(100, Math.max(0, (w.allowedRise / scale) * 100))
  const actualPct = Math.min(100, Math.max(0, (actual / scale) * 100))
  const allowedShareOfActual = actual > 0 ? Math.min(100, (w.allowedRise / actual) * 100) : 0
  const partLbl = (() => {
    const k = partKey(w.part)
    return k === null ? w.part : tr(k)
  })()
  const layers = headLayersOf(facts).filter((l) => l.id !== 'beam')
  const beam = headLayersOf(facts).find((l) => l.id === 'beam')
  const layered = layers.length > 0

  return (
    <div className={zoomed ? `${s.compareView} ${s.compareZoomed}` : s.compareView}>
      <div className={s.compareTop}>
        <div className={s.compareMetric}>
          <span className={s.compareLabel}>{tr('compact.compare.allowed')}</span>
          <span className={`${s.compareValue} ${s.compareValueAllowed}`}>
            {w.allowedRise.toFixed(2)}
            <em className={s.compareUnit}>mm</em>
          </span>
        </div>
        <div className={s.compareMetric}>
          <span className={s.compareLabel}>{tr('compact.compare.actual')}</span>
          <span className={`${s.compareValue} ${s.compareValueBad}`}>
            {actual.toFixed(2)}
            <em className={s.compareUnit}>mm</em>
          </span>
        </div>
      </div>

      <div className={s.compareBars} aria-hidden="true">
        <div className={s.barTrack}>
          <div
            className={`${s.barFill} ${s.barAllowed}`}
            style={{ width: `${allowedPct}%` }}
          />
        </div>
        <div className={s.barTrack}>
          <div
            className={`${s.barFill} ${s.barActual}`}
            style={{ width: `${actualPct}%` }}
          >
            <div
              className={`${s.barSegment} ${s.barAllowed}`}
              style={{ width: `${allowedShareOfActual}%` }}
            />
            <div
              className={`${s.barSegment} ${s.barOver}`}
              style={{ width: `${100 - allowedShareOfActual}%` }}
            />
          </div>
        </div>
      </div>

      <p className={s.compareConclusion}>
        {tr('compact.compare.conclusion', {
          excess: w.excess.toFixed(2),
          part: partLbl,
        })}
      </p>
      <p className={s.compareLayer}>
        {tr('compact.compare.layer', {
          layer: String(w.layerIndex),
          z: w.layerZ.toFixed(1),
        })}
      </p>

      <div className={s.compareClearance}>
        <p className={s.clearanceTitle}>
          {tr(layered ? 'compact.compare.tierTitle' : 'compact.compare.clearanceTitle')}
        </p>
        {layered ? (
          <>
            <dl className={s.clearanceGrid}>
              {layers.map((l) => {
                const k = layerLabelKey(l.id)
                return (
                  <div key={l.id} className={s.clearanceItem}>
                    <dt>{k !== null ? tr(k) : l.id}</dt>
                    <dd>{l.fromZ.toFixed(l.fromZ < 10 ? 1 : 0)} mm</dd>
                  </div>
                )
              })}
              <div className={s.clearanceItem}>
                <dt>{tr('compact.tier.beam')}</dt>
                <dd>{(beam?.fromZ ?? c.rodHeight).toFixed(0)} mm</dd>
              </div>
              <div className={s.clearanceItem}>
                <dt>{tr('compact.clearance.lid')}</dt>
                <dd>{c.lidHeight.toFixed(0)} mm</dd>
              </div>
            </dl>
            <p className={s.clearanceNote}>{tr('compact.clearance.layerNote')}</p>
          </>
        ) : (
          <>
            <dl className={s.clearanceGrid}>
              <div className={s.clearanceItem}>
                <dt>{tr('compact.clearance.lid')}</dt>
                <dd>{c.lidHeight.toFixed(1)} mm</dd>
              </div>
              <div className={s.clearanceItem}>
                <dt>{tr('compact.clearance.rod')}</dt>
                <dd>{c.rodHeight.toFixed(1)} mm</dd>
              </div>
              <div className={s.clearanceItem}>
                <dt>{tr('compact.clearance.bodyRadius')}</dt>
                <dd>{c.bodyRadius.toFixed(1)} mm</dd>
              </div>
              <div className={s.clearanceItem}>
                <dt>{tr('compact.clearance.nozzleHeight')}</dt>
                <dd>{c.nozzleHeight.toFixed(2)} mm</dd>
              </div>
            </dl>
            <p className={s.clearanceNote}>{tr('compact.clearance.enclosedNote')}</p>
          </>
        )}
      </div>
    </div>
  )
}
