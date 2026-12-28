/*
 * 无稀疏层碰撞图示 · 左侧视图（从用户左手侧看：热床前沿在右、后沿在左）。
 *
 * 只留热床板与热床、模型 Y 向真实高度剪影（`sideProfile`，可叠真实走线投影）、
 * 碰撞红块、塔、单个长方形工具头块、尖锥喷嘴、笔轮廓与上下行程（上实线下虚线）、
 * 虚线 X 轴横杆与移动范围框；旧归档缺剪影时退回等高灰块。
 */
import { useId } from 'react'
import type { CompactTowerCollisionFacts, ReportSnapshot } from '../../api'
import { useT } from '../../i18n'
import { profileFamilyOf } from './compactTower'
import { layoutLabels, type LabelRequest } from './labelLayout'
import {
  fallbackModelBlocks,
  leftFrameOf,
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
  touchPointsOf,
} from './orthoView'
import s from './CompactTowerBoards.module.css'

export interface CompactTowerSideViewProps {
  facts: CompactTowerCollisionFacts
  zoomed?: boolean
  collisionFree?: boolean
  snapshot?: ReportSnapshot | null
}

export default function CompactTowerSideView({
  facts,
  zoomed = false,
  collisionFree = false,
  snapshot = null,
}: CompactTowerSideViewProps) {
  const tr = useT()
  const rawId = useId()
  const textureClipId = `ct-side-tex-${rawId.replace(/[^a-zA-Z0-9_-]/g, '')}`
  const pr = printableBoxOf(facts)
  const frame = leftFrameOf(facts)
  const { a0, a1, z0, z1 } = frame
  const W = Math.max(1, a1 - a0)
  const H = Math.max(1, z1 - z0)
  const nozzleZ = nozzleZOf(facts)
  const [, ty] = towerCenterOf(facts)
  const pts = touchPointsOf(facts)

  /* 从用户左侧看：物理 Y 越大（越靠后）越靠屏幕左 */
  const sx = (y: number) => a1 - y
  const sy = (z: number) => z1 - z
  const rectFor = (h0: number, h1: number, zb: number, zt: number) => {
    const x0 = Math.min(sx(h0), sx(h1))
    const x1 = Math.max(sx(h0), sx(h1))
    return { x: x0, y: sy(zt), w: Math.max(0.5, x1 - x0), h: Math.max(0.5, zt - zb) }
  }

  const profile = modelProfileOf(facts, 'y')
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
  const fallbackBlocks = modelPath === null ? fallbackModelBlocks(facts, 'y') : []
  const offenders = offenderBlocks(facts, 'y')
  const tower = towerBlock(facts, 'y')
  const head = toolheadBlockOf(facts)
  const cone = nozzleConeOf(facts, 'y')
  const pen = penShapeOf(facts, snapshot)
  const penW = 2.6
  const penTipH = 1.8
  const proj = projectionRectOf(facts.sideRaster, 'y')
  const projImage = proj !== null && facts.sideRaster?.pngBase64
    ? {
        x: sx(proj.hMax),
        y: sy(proj.zMax),
        w: Math.max(0.1, proj.hMax - proj.hMin),
        h: Math.max(0.1, proj.zMax - proj.zMin),
        mirror: proj.mirrorX,
      }
    : null
  const isPSeries = profileFamilyOf(facts) === 'p'
  const rod = rodGeometryOf(facts, 'y')
  const bedRect = rectFor(Math.max(pr.yMin, a0), Math.min(pr.yMax, a1), z0, 0)
  const plateRect = rectFor(Math.max(pr.yMin, a0), Math.min(pr.yMax, a1), -1, 0)
  const nozzleX = sx(pts.nozzle[1])
  const penX = sx(pen !== null ? pen.tipY : pts.pen[1])
  const offsetMm = pen !== null ? Math.abs(pen.offsetY) : pts.offset
  const pointY = sy(nozzleZ)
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
      x: sx(tower.h1),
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
      x: sx(ty + (head.ry0 + head.ry1) / 2),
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
      y: Math.max(11, sy(rod.currentZ[1]) - 3),
      bounds: labelBounds,
      priority: 2,
    })
  }
  if (offsetMm > 0) {
    labelReqs.push({
      id: 'offset',
      text: tr('compact.top.offsetValue', { v: offsetMm.toFixed(1) }),
      fontSize: 6,
      anchor: 'middle',
      x: (nozzleX + penX) / 2,
      y: Math.max(10, pointY - 6),
      bounds: labelBounds,
      priority: 3,
    })
  }
  if (zoomed && !collisionFree) {
    labelReqs.push({
      id: 'hit',
      text: tr('compact.ortho.leftHit', {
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
    labelReqs.push({
      id: 'axisHint',
      text: tr('compact.ortho.leftAxisHint'),
      fontSize: 6,
      anchor: 'start',
      x: 6,
      y: 10,
      bounds: labelBounds,
      priority: 1,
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
      aria-label={tr('compact.left.title')}
    >
      {modelPath !== null && projImage !== null && (
        <defs>
          <clipPath id={textureClipId}>
            <path d={modelPath} />
          </clipPath>
        </defs>
      )}
      {/* 热床与热床板 */}
      <rect className={s.bedSlab} x={bedRect.x} y={bedRect.y} width={bedRect.w} height={bedRect.h} rx={0.8} />
      <rect className={s.bedPlate} x={plateRect.x} y={plateRect.y} width={plateRect.w} height={plateRect.h} rx={0.5} />

      {/* X 轴横杆：A 系列/旧单档画杆与移动范围；P 系列按整块 XY 工具头范围判 */}
      {!isPSeries && (() => {
        const sr = rectFor(rod.sweepH[0], rod.sweepH[1], rod.sweepZ[0], rod.sweepZ[1])
        return <rect className={s.rodSweep} x={sr.x} y={sr.y} width={sr.w} height={sr.h} />
      })()}
      {!isPSeries && (() => {
        const br = rectFor(rod.barH[0], rod.barH[1], rod.currentZ[0], rod.currentZ[1])
        return <rect className={s.rodBar} x={br.x} y={br.y} width={br.w} height={br.h} />
      })()}

      {/* 模型真实高度剪影 / 旧归档等高块；有真实走线投影时裁剪在剪影内（侧视水平镜像） */}
      {modelPath !== null ? (
        <>
          {projImage !== null && (
            <g clipPath={`url(#${textureClipId})`} className={s.orthoProjection}>
              <image
                href={`data:image/png;base64,${facts.sideRaster?.pngBase64 ?? ''}`}
                transform={
                  projImage.mirror
                    ? `translate(${projImage.x + projImage.w} ${projImage.y}) scale(-1 1)`
                    : undefined
                }
                x={projImage.mirror ? 0 : projImage.x}
                y={projImage.mirror ? 0 : projImage.y}
                width={projImage.w}
                height={projImage.h}
                preserveAspectRatio="none"
              />
            </g>
          )}
          <path className={s.orthoModel} d={modelPath} />
        </>
      ) : (
        fallbackBlocks.map((b, i) => {
          const r = rectFor(b.h0, b.h1, b.z0, b.z1)
          return <rect key={`fb${i}`} className={s.orthoModel} x={r.x} y={r.y} width={r.w} height={r.h} />
        })
      )}

      {offenders.map((b, i) => {
        const r = rectFor(b.h0, b.h1, b.z0, b.z1)
        return <rect key={`off${i}`} className={s.orthoHit} x={r.x} y={r.y} width={r.w} height={r.h} />
      })}

      {tower !== null && (() => {
        const r = rectFor(tower.h0, tower.h1, tower.z0, tower.z1)
        return <rect className={s.orthoTower} x={r.x} y={r.y} width={r.w} height={r.h} rx={1} />
      })()}

      {/* 单个长方形工具头块 */}
      {head !== null && (() => {
        const r = rectFor(ty + head.ry0, ty + head.ry1, nozzleZ + head.fromZ, nozzleZ + head.topZ)
        return <rect className={s.headBlock} x={r.x} y={r.y} width={r.w} height={r.h} rx={1.5} />
      })()}

      {/* 尖锥形喷嘴（尖端 = 喷嘴高度，底边贴工具头底面） */}
      {cone !== null && (
        <polygon
          className={s.nozzleCone}
          points={`${sx(cone.tipH)},${sy(cone.tipZ)} ${sx(cone.baseH0)},${sy(cone.baseZ)} ${sx(cone.baseH1)},${sy(cone.baseZ)}`}
        />
      )}

      {/* 笔的轮廓与上下行程（纯展示，不参与碰撞判定）：上段实线、下段虚线尖头 */}
      {pen !== null && (() => {
        const yTop = sy(pen.highTipZ)
        const yTravel = sy(pen.travelTopZ)
        const yLow = sy(pen.lowTipZ)
        const yNib = sy(pen.lowTipZ + penTipH)
        const half = penW / 2
        return (
          <g>
            <rect
              className={s.penBody}
              x={penX - half}
              y={yTop}
              width={penW}
              height={Math.max(0.5, yTravel - yTop)}
              rx={penW * 0.28}
            />
            <path
              className={s.penTravel}
              d={`M${penX - half} ${yTravel.toFixed(2)} L${penX - half} ${yNib.toFixed(2)} L${penX} ${yLow.toFixed(2)} L${penX + half} ${yNib.toFixed(2)} L${penX + half} ${yTravel.toFixed(2)} Z`}
            />
          </g>
        )
      })()}

      {/* 偏移尺寸 */}
      {offsetMm > 0 && (
        <g>
          <line className={s.offsetDim} x1={nozzleX} y1={pointY} x2={penX} y2={pointY} />
          <line className={s.offsetDim} x1={nozzleX} y1={pointY - 3} x2={nozzleX} y2={pointY + 3} />
          <line className={s.offsetDim} x1={penX} y1={pointY - 3} x2={penX} y2={pointY + 3} />
        </g>
      )}

      {/* 标注：统一经 labelLayout 避让，不互相叠压、不越出图框 */}
      {(['tower', 'head', 'rod', 'offset', 'hit', 'axisHint'] as const).map((id) => {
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
