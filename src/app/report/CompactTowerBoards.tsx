/*
 * **无稀疏层碰撞图示**（2026-12-21）—— 独立于原有 `CollisionMap` 的两幅只读图：
 *
 * 1. 俯视图：可打印区、模型轮廓、塔体与螺旋包络、喷嘴/工具头净空圈、X 杆扫掠带、
 *    越界模型区与冲突格采样；配色为新功能专属（琥珀橙 / 青 / 紫），不使用旧碰撞红。
 * 2. 高度剖视图：按层画模型高度、压缩塔顶曲线、喷嘴与 X 杆高度上限，标出碰撞层。
 *
 * 两份输入（问句里的 `compact.collision` 与归档记录里的 `noSparseTower.collision`）
 * 是同一个结构体，所以报告页 / 失败弹窗 / 问句屏共用这一个组件。
 */
import type { ReactNode } from 'react'
import type { CompactLayerSample, CompactTowerCollisionFacts, ReportBox4 } from '../../api/contract'
import { useT, type StringKey } from '../../i18n'
import s from './CompactTowerBoards.module.css'

type Box = { xMin: number; xMax: number; yMin: number; yMax: number }

function fullBox(b: ReportBox4 | undefined): Box {
  return {
    xMin: b?.xMin ?? 0,
    xMax: b?.xMax ?? 0,
    yMin: b?.yMin ?? 0,
    yMax: b?.yMax ?? 0,
  }
}

function partLabel(part: string | null | undefined, tr: (k: StringKey) => string): string {
  switch (part) {
    case 'nozzle':
      return tr('compact.part.nozzle')
    case 'toolhead':
      return tr('compact.part.toolhead')
    case 'rod':
      return tr('compact.part.rod')
    case 'lid':
      return tr('compact.part.lid')
    default:
      return part ?? ''
  }
}

function polyPath(pts: [number, number][], tx: (x: number) => number, ty: (y: number) => number): string {
  if (pts.length === 0) return ''
  return (
    'M' +
    pts
      .map(([x, y]) => `${tx(x).toFixed(2)} ${ty(y).toFixed(2)}`)
      .join(' L') +
    ' Z'
  )
}

function TopMap({ facts }: { facts: CompactTowerCollisionFacts }) {
  const tr = useT()
  const box = fullBox(facts.printable)
  const tower = fullBox(facts.towerBbox)
  const rod = fullBox(facts.rodBand)
  const xMin = Math.min(box.xMin, tower.xMin, rod.xMin) - 2
  const xMax = Math.max(box.xMax, tower.xMax, rod.xMax) + 2
  const yMin = Math.min(box.yMin, tower.yMin, rod.yMin) - 2
  const yMax = Math.max(box.yMax, tower.yMax, rod.yMax) + 2
  const w = Math.max(1, xMax - xMin)
  const h = Math.max(1, yMax - yMin)
  const tx = (x: number) => x - xMin
  const ty = (y: number) => yMax - y
  const rect = (b: Box, cls: string, key?: string) => (
    <rect
      key={key}
      className={cls}
      x={tx(b.xMin)}
      y={ty(b.yMax)}
      width={Math.max(0, b.xMax - b.xMin)}
      height={Math.max(0, b.yMax - b.yMin)}
    />
  )
  return (
    <svg
      className={s.svg}
      viewBox={`0 0 ${w} ${h}`}
      preserveAspectRatio="xMidYMid meet"
      role="img"
      aria-label={tr('compact.top.title')}
      data-debug-id="report.compact.top"
    >
      <rect className={s.bed} x={tx(box.xMin)} y={ty(box.yMax)} width={box.xMax - box.xMin} height={box.yMax - box.yMin} />
      {rect(rod, s.rodBand, 'rod')}
      {facts.modelPolygons.map((p, i) => (
        <path key={`m${i}`} d={polyPath(p as [number, number][], tx, ty)} className={s.model} />
      ))}
      {facts.offenders.map((o, i) => (
        <path key={`o${i}`} d={polyPath(o.outline, tx, ty)} className={s.offender} />
      ))}
      {facts.bodyRing.length > 0 && (
        <path d={polyPath(facts.bodyRing, tx, ty)} className={s.bodyRing} />
      )}
      {facts.nozzleRing.length > 0 && (
        <path d={polyPath(facts.nozzleRing, tx, ty)} className={s.nozzleRing} />
      )}
      {facts.towerHull.length > 0 && (
        <path d={polyPath(facts.towerHull, tx, ty)} className={s.hull} />
      )}
      {rect(tower, s.tower, 'tower')}
      {facts.conflictPoints.map(([x, y], i) => (
        <circle key={`p${i}`} className={s.point} cx={tx(x)} cy={ty(y)} r={Math.max(0.7, w / 160)} />
      ))}
    </svg>
  )
}

function HeightChart({ facts }: { facts: CompactTowerCollisionFacts }) {
  const tr = useT()
  const samples = facts.layers.slice().sort((a, b) => a.layerIndex - b.layerIndex)
  const xMax = Math.max(1, facts.totalLayers - 1)
  const maxLine = samples.reduce((m, l) => Math.max(m, l.towerTopZ, l.towerZ + facts.clearance.rodHeight), 0)
  const yMax = Math.max(1, facts.modelMaxZ, facts.compactedTopZ, maxLine)
  const W = 260
  const H = 110
  const padL = 22
  const padR = 6
  const padT = 6
  const padB = 16
  const px = (i: number) => padL + ((W - padL - padR) * i) / xMax
  const py = (z: number) => H - padB - ((H - padT - padB) * z) / yMax
  const line = (pts: [number, number][]) =>
    pts.length === 0 ? '' : 'M' + pts.map(([x, y]) => `${x.toFixed(2)} ${y.toFixed(2)}`).join(' L')
  const modelPts: [number, number][] = [[px(0), py(0)], ...samples.map((l) => [px(l.layerIndex), py(l.layerZ)] as [number, number]), [px(xMax), py(facts.modelMaxZ)]]
  const modelArea = `${line(modelPts)} L${px(xMax).toFixed(2)} ${py(0).toFixed(2)} L${px(0).toFixed(2)} ${py(0).toFixed(2)} Z`
  const towerPts: [number, number][] = samples.map((l) => [px(l.layerIndex), py(l.towerTopZ)])
  const towerStart: [number, number][] = samples.map((l) => [px(l.layerIndex), py(l.towerZ)])
  const nozzleLine: [number, number][] = samples.map((l) => [px(l.layerIndex), py(l.towerZ + facts.clearance.nozzleHeight)])
  const rodLine: [number, number][] = samples.map((l) => [px(l.layerIndex), py(l.towerZ + facts.clearance.rodHeight)])
  const collided: CompactLayerSample[] = samples.filter((l) => l.collided)
  return (
    <svg
      className={s.svg}
      viewBox={`0 0 ${W} ${H}`}
      preserveAspectRatio="xMidYMid meet"
      role="img"
      aria-label={tr('compact.height.title')}
      data-debug-id="report.compact.height"
    >
      {[0, 0.25, 0.5, 0.75, 1].map((f) => (
        <line key={f} className={s.grid} x1={padL} x2={W - padR} y1={py(yMax * f)} y2={py(yMax * f)} />
      ))}
      <path d={modelArea} className={s.modelArea} />
      <path d={line(modelPts)} className={s.modelLine} />
      {towerStart.length > 1 && <path d={line(towerStart)} className={s.towerStart} />}
      {towerPts.length > 1 && <path d={line(towerPts)} className={s.towerLine} />}
      {nozzleLine.length > 1 && <path d={line(nozzleLine)} className={s.nozzleLine} />}
      {rodLine.length > 1 && <path d={line(rodLine)} className={s.rodLine} />}
      {collided.map((l) => (
        <circle
          key={l.layerIndex}
          className={s.collisionDot}
          cx={px(l.layerIndex)}
          cy={py(l.modelTopZ)}
          r={2}
        />
      ))}
      <text className={s.axis} x={padL - 3} y={py(yMax) + 3} textAnchor="end">
        {yMax.toFixed(0)}
      </text>
      <text className={s.axis} x={padL - 3} y={py(0) + 3} textAnchor="end">
        0
      </text>
      <text className={s.axis} x={padL} y={H - 3} textAnchor="start">
        0
      </text>
      <text className={s.axis} x={W - padR} y={H - 3} textAnchor="end">
        {xMax}
      </text>
    </svg>
  )
}

export default function CompactTowerBoards({
  facts,
  compact = false,
  children,
}: {
  facts: CompactTowerCollisionFacts
  /** 模态框里的紧凑用法（固定高度、图例压成一行） */
  compact?: boolean
  children?: ReactNode
}) {
  const tr = useT()
  return (
    <div className={compact ? s.compactWrap : s.wrap} data-debug-id="report.compact.boards">
      <div className={s.pair}>
        <figure className={s.fig}>
          <TopMap facts={facts} />
          <figcaption className={s.cap}>{tr('compact.top.title')}</figcaption>
        </figure>
        <figure className={s.fig}>
          <HeightChart facts={facts} />
          <figcaption className={s.cap}>{tr('compact.height.title')}</figcaption>
        </figure>
      </div>
      <div className={s.legend}>
        <span><i className={s.kTower} />{tr('compact.top.tower')}</span>
        <span><i className={s.kNozzle} />{tr('compact.top.nozzleRing')}</span>
        <span><i className={s.kBody} />{tr('compact.top.bodyRing')}</span>
        <span><i className={s.kRod} />{tr('compact.top.rodBand')}</span>
        <span><i className={s.kOffender} />{tr('compact.top.offender')}</span>
        <span><i className={s.kModel} />{tr('compact.top.model')}</span>
        <span><i className={s.kTowerLine} />{tr('compact.height.tower')}</span>
        <span><i className={s.kRodLine} />{tr('compact.height.rodLine')}</span>
        <span><i className={s.kNozzleLine} />{tr('compact.height.nozzleLine')}</span>
        <span><i className={s.kCollision} />{tr('compact.height.collision')}</span>
        {facts.worst.part !== '' && (
          <span className={s.worst}>
            {partLabel(facts.worst.part, (k) => tr(k))} · {tr('compact.note.towerZ')} {facts.compactedTopZ.toFixed(2)}mm
          </span>
        )}
      </div>
      {children}
    </div>
  )
}
