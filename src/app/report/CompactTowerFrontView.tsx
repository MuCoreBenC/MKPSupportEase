/*
 * 无稀疏层碰撞图示 · 正视图（X-Z 正交线稿）。
 *
 * 只留热床板与热床、塔、模型真实高度剪影（`frontProfile`，可叠真实走线投影）、
 * 碰撞红块、长方形工具头块、尖锥喷嘴、笔轮廓与上下行程（上实线下虚线）、
 * 虚线 X 轴横杆 / 移动范围框；旧归档缺剪影时退回等高灰块。
 */
import { useId } from 'react'
import type { CompactTowerCollisionFacts, ReportSnapshot } from '../../api'
import { useT } from '../../i18n'
import { profileFamilyOf } from './compactTower'
import { layoutLabels, type LabelRequest } from './labelLayout'
import {
  fallbackModelBlocks,
  frontFrameOf,
  modelProfileOf,
  nozzleConeOf,
  nozzleZOf,
  offenderBlocks,
  penShapeOf,
  printableBoxOf,
  projectionRectOf,
  rodGeometryOf,
  towerBlock,
  towerCenterOf,
  toolheadBlockOf,
} from './orthoView'
import s from './CompactTowerBoards.module.css'

export interface CompactTowerFrontViewProps {
  facts: CompactTowerCollisionFacts
  zoomed?: boolean
  collisionFree?: boolean
  snapshot?: ReportSnapshot | null
}

export default function CompactTowerFrontView({
  facts,
  zoomed = false,
  collisionFree = false,
  snapshot = null,
}: CompactTowerFrontViewProps) {
  const tr = useT()
  const rawId = useId()
  const textureClipId = `ct-front-tex-${rawId.replace(/[^a-zA-Z0-9_-]/g, '')}`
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
  const cone = nozzleConeOf(facts, 'x')
  const pen = penShapeOf(facts, snapshot)
  const penW = 2.6
  const penTipH = 1.8
  const proj = projectionRectOf(facts.frontRaster, 'x')
  const projImage = proj !== null && facts.frontRaster?.pngBase64
    ? {
        x: sx(proj.hMin),
        y: sy(proj.zMax),
        w: Math.max(0.1, proj.hMax - proj.hMin),
        h: Math.max(0.1, proj.zMax - proj.zMin),
      }
    : null
  const isPSeries = profileFamilyOf(facts) === 'p'
  const rod = rodGeometryOf(facts, 'x')
  const plateLeft = sx(Math.max(pr.xMin, a0))
  const plateW = Math.max(0, Math.min(pr.xMax, a1) - Math.max(pr.xMin, a0))
  const labelReqs: LabelRequest[] = []
  const labelBounds = { x0: 0, x1: W, y0: 0, y1: H }
  if (tower !== null) {
    labelReqs.push({
      id: 'tower',
      text: tr('compact.side.towerBlock', {
        h: (facts.compactedTopZ ?? tower.z1).toFixed(1),
      }),
      fontSize: 6,
      anchor: 'end',
      x: sx(tower.h0) - 4,
      y: Math.max(11, sy(tower.z1) - 3),
      bounds: labelBounds,
      priority: 4,
    })
  }
  if (head !== null) {
    labelReqs.push({
      id: 'head',
      text: tr('compact.ortho.headLabel'),
      fontSize: 6,
      anchor: 'middle',
      x: sx(tx + (head.rx0 + head.rx1) / 2),
      y: Math.max(11, sy(nozzleZ + head.topZ) - 3),
      bounds: labelBounds,
      priority: 3,
    })
  }
  if (!isPSeries) {
    labelReqs.push({
      id: 'rod',
      text: tr('compact.ortho.rodLabel'),
      fontSize: 6,
      anchor: 'start',
      x: 8,
      y: Math.max(10, sy(rod.currentZ[1]) - 3),
      bounds: labelBounds,
      priority: 2,
    })
  }
  if (zoomed && !collisionFree) {
    labelReqs.push({
      id: 'hit',
      text: tr('compact.ortho.frontHit', {
        h: (facts.worst?.maxRise ?? 0).toFixed(2),
        v: (facts.worst?.allowedRise ?? 0).toFixed(2),
      }),
      fontSize: 6,
      anchor: 'end',
      x: W - 8,
      y: Math.max(11, sy(nozzleZ + (facts.worst?.maxRise ?? 0)) + 8),
      bounds: labelBounds,
      priority: 5,
    })
  }
  const labels = layoutLabels(labelReqs)
  const labelText: Record<string, string> = Object.fromEntries(
    labelReqs.map((r) => [r.id, r.text]),
  )

  return (
    <svg
      className={s.orthoSvg}
      viewBox={`0 0 ${W} ${H}`}
      preserveAspectRatio="xMidYMid meet"
      role="img"
      aria-label={tr('compact.front.title')}
    >
      {modelPath !== null && projImage !== null && (
        <defs>
          <clipPath id={textureClipId}>
            <path d={modelPath} />
          </clipPath>
        </defs>
      )}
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

      {/* 模型真实高度剪影 / 旧归档等高块；有真实走线投影时裁剪在剪影内 */}
      {modelPath !== null ? (
        <>
          {projImage !== null && (
            <g clipPath={`url(#${textureClipId})`} className={s.orthoProjection}>
              <image
                href={`data:image/png;base64,${facts.frontRaster?.pngBase64 ?? ''}`}
                x={projImage.x}
                y={projImage.y}
                width={projImage.w}
                height={projImage.h}
                preserveAspectRatio="none"
              />
            </g>
          )}
          <path className={s.orthoModel} d={modelPath} />
        </>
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

      {/* 尖锥形喷嘴（尖端 = 喷嘴高度，底边贴工具头底面） */}
      {cone !== null && (
        <polygon
          className={s.nozzleCone}
          points={`${sx(cone.tipH)},${sy(cone.tipZ)} ${sx(cone.baseH0)},${sy(cone.baseZ)} ${sx(cone.baseH1)},${sy(cone.baseZ)}`}
        />
      )}

      {/* 笔的轮廓与上下行程（纯展示，不参与碰撞判定）：上段实线、下段虚线尖头 */}
      {pen !== null && (() => {
        const px = sx(pen.tipX)
        const yTop = sy(pen.highTipZ)
        const yTravel = sy(pen.travelTopZ)
        const yLow = sy(pen.lowTipZ)
        const yNib = sy(pen.lowTipZ + penTipH)
        const half = penW / 2
        return (
          <g>
            <rect
              className={s.penBody}
              x={px - half}
              y={yTop}
              width={penW}
              height={Math.max(0.5, yTravel - yTop)}
              rx={penW * 0.28}
            />
            <path
              className={s.penTravel}
              d={`M${px - half} ${yTravel.toFixed(2)} L${px - half} ${yNib.toFixed(2)} L${px} ${yLow.toFixed(2)} L${px + half} ${yNib.toFixed(2)} L${px + half} ${yTravel.toFixed(2)} Z`}
            />
          </g>
        )
      })()}

      {/* 标注：统一经 labelLayout 避让，不互相叠压、不越出图框 */}
      {(['tower', 'head', 'rod', 'hit'] as const).map((id) => {
        const p = labels[id]
        const text = labelText[id]
        if (p === undefined || text === undefined) return null
        const cls = id === 'rod' ? s.svgLabelRod : id === 'hit' ? s.svgLabelHit : s.svgLabel
        return (
          <text key={id} className={cls} x={p.x} y={p.y} textAnchor={p.anchor}>
            {text}
          </text>
        )
      })}
    </svg>
  )
}
