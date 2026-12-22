/*
 * 无稀疏层碰撞图示 · 正视图（X-Z 正交线稿）。
 *
 * 只留热床板与热床、塔、模型真实高度剪影（`frontProfile`）、碰撞红块，
 * 以及一个长方形工具头块和虚线 X 轴横杆 / 移动范围框；不再画机身底座立柱电机。
 * 旧归档缺剪影时退回等高灰块。
 */
import type { CompactTowerCollisionFacts } from '../../api'
import { useT } from '../../i18n'
import { profileFamilyOf } from './compactTower'
import {
  fallbackModelBlocks,
  fitLabelX,
  frontFrameOf,
  modelProfileOf,
  nozzleZOf,
  offenderBlocks,
  printableBoxOf,
  rodGeometryOf,
  towerBlock,
  towerCenterOf,
  toolheadBlockOf,
} from './orthoView'
import s from './CompactTowerBoards.module.css'

export interface CompactTowerFrontViewProps {
  facts: CompactTowerCollisionFacts
  zoomed?: boolean
}

export default function CompactTowerFrontView({
  facts,
  zoomed = false,
}: CompactTowerFrontViewProps) {
  const tr = useT()
  const pr = printableBoxOf(facts)
  const frame = frontFrameOf(facts)
  const { a0, a1, z0, z1 } = frame
  const W = Math.max(1, a1 - a0)
  const H = Math.max(1, z1 - z0)
  const nozzleZ = nozzleZOf(facts)
  const [tx] = towerCenterOf(facts)
  const sx = (x: number) => x - a0
  const sy = (z: number) => z1 - z

  const profile = modelProfileOf(facts, 'x')
  const modelPath = (() => {
    if (profile === null) return null
    const top = Math.max(...profile.map((p) => p.z))
    if (!(top > 0)) return null
    const first = profile[0]
    const last = profile[profile.length - 1]
    const base = sy(0)
    return (
      `M${sx(first.h).toFixed(2)} ${base.toFixed(2)} L` +
      profile.map((p) => `${sx(p.h).toFixed(2)} ${sy(p.z).toFixed(2)}`).join(' L') +
      ` L${sx(last.h).toFixed(2)} ${base.toFixed(2)} Z`
    )
  })()
  const fallbackBlocks = modelPath === null ? fallbackModelBlocks(facts, 'x') : []
  const offenders = offenderBlocks(facts, 'x')
  const tower = towerBlock(facts, 'x')
  const head = toolheadBlockOf(facts)
  const isPSeries = profileFamilyOf(facts) === 'p'
  const rod = rodGeometryOf(facts, 'x')
  const plateLeft = sx(Math.max(pr.xMin, a0))
  const plateW = Math.max(0, Math.min(pr.xMax, a1) - Math.max(pr.xMin, a0))

  return (
    <svg
      className={s.orthoSvg}
      viewBox={`0 0 ${W} ${H}`}
      preserveAspectRatio="xMidYMid meet"
      role="img"
      aria-label={tr('compact.front.title')}
    >
      {/* 热床与热床板（只保留板子） */}
      <rect
        className={s.bedSlab}
        x={plateLeft}
        y={sy(0)}
        width={plateW}
        height={Math.max(1, sy(z0) - sy(0))}
        rx={0.8}
      />
      <rect
        className={s.bedPlate}
        x={plateLeft}
        y={sy(0)}
        width={plateW}
        height={Math.max(1, sy(0) - sy(-1))}
        rx={0.5}
      />

      {/* X 轴横杆：A 系列/旧单档画杆与移动范围；P 系列按整块 XY 工具头范围判 */}
      {!isPSeries && (
        <>
          <rect
            className={s.rodSweep}
            x={sx(rod.sweepH[0])}
            y={sy(rod.sweepZ[1])}
            width={Math.max(1, rod.sweepH[1] - rod.sweepH[0])}
            height={Math.max(1, rod.sweepZ[1] - rod.sweepZ[0])}
          />
          <rect
            className={s.rodBar}
            x={sx(rod.barH[0])}
            y={sy(rod.currentZ[1])}
            width={Math.max(1, rod.barH[1] - rod.barH[0])}
            height={Math.max(1, rod.currentZ[1] - rod.currentZ[0])}
          />
        </>
      )}

      {/* 模型真实高度剪影 / 旧归档等高块 */}
      {modelPath !== null ? (
        <path className={s.orthoModel} d={modelPath} />
      ) : (
        fallbackBlocks.map((b, i) => (
          <rect
            key={`fb${i}`}
            className={s.orthoModel}
            x={sx(b.h0)}
            y={sy(b.z1)}
            width={Math.max(0.5, b.h1 - b.h0)}
            height={Math.max(0.5, b.z1 - b.z0)}
          />
        ))
      )}

      {/* 碰撞区红块 */}
      {offenders.map((b, i) => (
        <rect
          key={`off${i}`}
          className={s.orthoHit}
          x={sx(b.h0)}
          y={sy(b.z1)}
          width={Math.max(0.5, b.h1 - b.h0)}
          height={Math.max(0.5, b.z1 - b.z0)}
        />
      ))}

      {/* 压缩塔块 */}
      {tower !== null && (
        <rect
          className={s.orthoTower}
          x={sx(tower.h0)}
          y={sy(tower.z1)}
          width={Math.max(0.5, tower.h1 - tower.h0)}
          height={Math.max(0.5, tower.z1 - tower.z0)}
          rx={1}
        />
      )}

      {/* 单个长方形工具头块 */}
      {head !== null && (
        <rect
          className={s.headBlock}
          x={sx(tx + head.rx0)}
          y={sy(nozzleZ + head.topZ)}
          width={Math.max(1, head.rx1 - head.rx0)}
          height={Math.max(1, head.topZ - head.fromZ)}
          rx={1.5}
        />
      )}

      {/* 标注（字号 6px，夹在留白内防截断） */}
      {tower !== null && (() => {
        const label = tr('compact.side.towerBlock', {
          h: (facts.compactedTopZ ?? tower.z1).toFixed(1),
        })
        return (
          <text
            className={s.svgLabel}
            x={fitLabelX(sx(tower.h0), label, 6, 'start', 6, W - 8)}
            y={Math.max(11, sy(tower.z1) - 3)}
            textAnchor="start"
          >
            {label}
          </text>
        )
      })()}
      {head !== null && (() => {
        const label = tr('compact.ortho.headLabel')
        const midX = sx(tx + (head.rx0 + head.rx1) / 2)
        return (
          <text
            className={s.svgLabel}
            x={fitLabelX(midX, label, 6, 'middle', 6, W - 8)}
            y={Math.max(11, sy(nozzleZ + head.topZ) - 3)}
            textAnchor="middle"
          >
            {label}
          </text>
        )
      })()}
      {!isPSeries && (() => {
        const label = tr('compact.ortho.rodLabel')
        return (
          <text
            className={s.svgLabelRod}
            x={fitLabelX(8, label, 6, 'start', 6, W - 8)}
            y={Math.max(10, sy(rod.currentZ[1]) - 3)}
            textAnchor="start"
          >
            {label}
          </text>
        )
      })()}
      {zoomed && (() => {
        const label = tr('compact.ortho.frontHit', {
          h: (facts.worst?.maxRise ?? 0).toFixed(2),
          v: (facts.worst?.allowedRise ?? 0).toFixed(2),
        })
        return (
          <text
            className={s.svgLabelHit}
            x={fitLabelX(W - 8, label, 6, 'end', 6, W - 8)}
            y={Math.max(11, sy(nozzleZ + (facts.worst?.maxRise ?? 0)) + 8)}
            textAnchor="end"
          >
            {label}
          </text>
        )
      })()}
    </svg>
  )
}
