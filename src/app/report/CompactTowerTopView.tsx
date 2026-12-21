/*
 * 无稀疏层碰撞图示 · 顶视轮廓图（热床 SVG 底）。
 *
 * 只画热床板、塔与模型轮廓、蓝色长方形工具头范围、虚线 X 轴横杆（杆的宽度×长度，
 * 以及它在 Y 向的移动范围）、碰撞红区，以及喷嘴点和笔尖点（相差偏移值）。
 * 不再画机身底座/立柱/电机；旧归档缺 `headLayers` 退回旧 `bodyRing` 轮廓。
 */
import { useId } from 'react'
import type {
  CompactTowerCollisionFacts,
  CompactTowerRelocation,
  Plate,
  ReportBox4,
  ReportSnapshot,
} from '../../api'
import TowerCoreSvg from '../params/TowerCoreSvg'
import { useT } from '../../i18n'
import {
  headLayersOf,
  primaryToolheadLayer,
  resolveTowerLook,
  shiftOf,
  sweepRectOf,
  type LayerRect,
} from './compactTower'
import { rodGeometryOf, touchPointsOf } from './orthoView'
import s from './CompactTowerBoards.module.css'

type Pt = [number, number]
type Box = LayerRect

function boxOf(b: ReportBox4 | undefined): Box | null {
  if (b === undefined) return null
  const { xMin, xMax, yMin, yMax } = b
  if (xMin === undefined || xMax === undefined || yMin === undefined || yMax === undefined) {
    return null
  }
  return { xMin, xMax, yMin, yMax }
}

function boundsOfPoly(pts: readonly Pt[]): Box | null {
  if (pts.length === 0) return null
  let xMin = Infinity
  let xMax = -Infinity
  let yMin = Infinity
  let yMax = -Infinity
  for (const [x, y] of pts) {
    if (x < xMin) xMin = x
    if (x > xMax) xMax = x
    if (y < yMin) yMin = y
    if (y > yMax) yMax = y
  }
  return { xMin, xMax, yMin, yMax }
}

export interface CompactTowerTopViewProps {
  facts: CompactTowerCollisionFacts
  plate: Plate | null
  relocation?: CompactTowerRelocation | null
  /** 询问屏上的建议塔位（左下角 = wiper 坐标） */
  candidate?: [number, number] | null
  snapshot?: ReportSnapshot | null
  zoomed?: boolean
}

const BODY_MM = 19.58
const TOWER_CORE_PX = 44
const BRIM_LOOP_COUNT = 5
const GRID = 6

function polyPath(pts: Pt[], map: (x: number, y: number) => Pt): string {
  if (pts.length === 0) return ''
  return (
    'M' +
    pts
      .map(([x, y]) => {
        const [px, py] = map(x, y)
        return `${px.toFixed(2)} ${py.toFixed(2)}`
      })
      .join(' L') +
    ' Z'
  )
}

function shiftBox(b: Box, dx: number, dy: number): Box {
  return { xMin: b.xMin + dx, xMax: b.xMax + dx, yMin: b.yMin + dy, yMax: b.yMax + dy }
}

function arrowOf(a: Pt, b: Pt): { x1: number; y1: number; x2: number; y2: number; head: string } | null {
  const dx = b[0] - a[0]
  const dy = b[1] - a[1]
  const len = Math.hypot(dx, dy)
  if (len < 1e-6) return null
  const ux = dx / len
  const uy = dy / len
  const h = Math.min(Math.max(4, len * 0.12), 9)
  const bx = b[0] - ux * h
  const by = b[1] - uy * h
  const px = -uy * h * 0.5
  const py = ux * h * 0.5
  return {
    x1: a[0],
    y1: a[1],
    x2: bx,
    y2: by,
    head: `${b[0].toFixed(2)},${b[1].toFixed(2)} ${(bx + px).toFixed(2)},${(by + py).toFixed(2)} ${(bx - px).toFixed(2)},${(by - py).toFixed(2)}`,
  }
}

export default function CompactTowerTopView({
  facts,
  plate,
  relocation = null,
  candidate = null,
  snapshot = null,
  zoomed = false,
}: CompactTowerTopViewProps) {
  const tr = useT()
  const clipId = `compact-top-bed-${useId().replace(/:/g, '')}`
  const printable = boxOf(facts.printable)
  const towerBox = boxOf(facts.towerBbox)
  if (printable === null || towerBox === null) return null
  const bedW = Math.max(1, printable.xMax - printable.xMin)
  const bedH = Math.max(1, printable.yMax - printable.yMin)
  const frame = plate !== null ? plate.frame : { x: 0, y: 0, w: bedW, h: bedH }
  const canvasW = plate !== null ? plate.w : bedW
  const canvasH = plate !== null ? plate.d : bedH
  const bedPt = (x: number, y: number): Pt => [
    frame.x + (x - printable.xMin),
    frame.y + (frame.h - (y - printable.yMin)),
  ]
  const boxRect = (b: Box) => {
    const [x, y] = bedPt(b.xMin, b.yMax)
    return {
      x,
      y,
      w: Math.max(0, b.xMax - b.xMin),
      h: Math.max(0, b.yMax - b.yMin),
    }
  }
  const plusBox = (b: Box, dx: number, dy: number) => boxRect(shiftBox(b, dx, dy))
  const printableRect = boxRect(printable)
  const look = resolveTowerLook(facts.towerShape, snapshot)
  const tower = boxRect(towerBox)
  const towerW = Math.max(0, towerBox.xMax - towerBox.xMin)
  const towerH = Math.max(0, towerBox.yMax - towerBox.yMin)
  const bodyMm = look?.bodyMm ?? BODY_MM
  const expand = Math.max(0, (Math.min(towerW, towerH) - bodyMm) / 2)
  const vm = TOWER_CORE_PX / (bodyMm > 0 ? bodyMm : BODY_MM)
  const vbGuard = 2
  const vbOffset = -expand * vm - vbGuard
  const vbSize = TOWER_CORE_PX + expand * vm * 2 + vbGuard * 2

  /* 工具头范围：分层表主工具头档（导风罩）；旧归档退回旧 bodyRing。 */
  const layers = headLayersOf(facts)
  const primary = primaryToolheadLayer(layers)
  const primaryRect = primary !== null ? sweepRectOf(primary) : null
  const legacyBodyRect = boundsOfPoly(facts.bodyRing)
  const headRect = layers.length > 0 ? primaryRect : legacyBodyRect

  /* X 轴横杆：只有一根（杆自身宽×长）；上/下虚线框表示它在塔足迹内的移动范围 */
  const rod = rodGeometryOf(facts, 'x')
  const rodX0 = rod.barH[0]
  const rodX1 = rod.barH[1]
  const rodSweepY = rod.topSweepY
  const rodBarY = rod.topBarY

  /* 喷嘴点 / 笔尖点（差一个偏移值） */
  const touch = touchPointsOf(facts)
  const nozzlePt = bedPt(touch.nozzle[0], touch.nozzle[1])
  const penPt = bedPt(touch.pen[0], touch.pen[1])

  /* 按文字估算宽度把标签夹在热床可打印区内，避免贴边被裁掉（中文按 1em，ASCII 按 0.56em）。 */
  const clampLabelX = (
    x: number,
    anchor: 'start' | 'middle' | 'end',
    text: string,
    fontSize = 7,
  ) => {
    const pad = 3
    const lo = printableRect.x + pad
    const hi = printableRect.x + printableRect.w - pad
    let tw = 0
    for (const ch of [...text]) tw += ch.charCodeAt(0) > 0xff ? fontSize : fontSize * 0.56
    if (anchor === 'start') return Math.min(Math.max(x, lo), Math.max(lo, hi - tw))
    if (anchor === 'end') return Math.max(Math.min(x, hi), Math.min(hi, lo + tw))
    return Math.min(Math.max(x, lo + tw / 2), Math.max(lo + tw / 2, hi - tw / 2))
  }

  /* 挪塔 / 建议塔位 */
  const relocDelta =
    relocation != null ? shiftOf([relocation.from[0], relocation.from[1]], relocation.to) : null
  const candDelta = shiftOf([towerBox.xMin, towerBox.yMin], candidate)
  const towerCenter: Pt = [
    (towerBox.xMin + towerBox.xMax) / 2,
    (towerBox.yMin + towerBox.yMax) / 2,
  ]
  const oldCenterScreen = bedPt(towerCenter[0], towerCenter[1])
  const newCenterScreen =
    relocDelta !== null
      ? bedPt(towerCenter[0] + relocDelta[0], towerCenter[1] + relocDelta[1])
      : null
  const candCenterScreen =
    candDelta !== null
      ? bedPt(towerCenter[0] + candDelta[0], towerCenter[1] + candDelta[1])
      : null
  const relocArrow =
    newCenterScreen !== null ? arrowOf(oldCenterScreen, newCenterScreen) : null
  const candArrow =
    candCenterScreen !== null ? arrowOf(oldCenterScreen, candCenterScreen) : null

  const headRangeLabel = tr('compact.top.toolheadRange', {
    h: (primary?.fromZ ?? facts.clearance.nozzleHeight ?? 4).toFixed(1),
  })
  const renderHeadBox = () => {
    if (headRect === null) return null
    const r = boxRect(headRect)
    if (r.w <= 0 || r.h <= 0) return null
    const ly = Math.min(
      Math.max(
        printableRect.y + 10,
        r.y + (r.h < 22 ? Math.max(4, r.h - 4) : 11),
      ),
      printableRect.y + printableRect.h - 4,
    )
    return (
      <g>
        <rect className={s.headRange} x={r.x} y={r.y} width={r.w} height={r.h} rx={2} />
        <text
          className={s.svgLabel}
          x={clampLabelX(r.x + r.w - 3, 'end', headRangeLabel)}
          y={ly}
          textAnchor="end"
        >
          {headRangeLabel}
        </text>
      </g>
    )
  }

  return (
    <svg
      className={s.topSvg}
      viewBox={`0 0 ${canvasW} ${canvasH}`}
      preserveAspectRatio="xMidYMid meet"
      role="img"
      aria-label={tr('compact.top.title')}
    >
      {plate !== null ? (
        <>
          <defs>
            <clipPath id={clipId}>
              <path d={plate.path} clipRule="evenodd" />
            </clipPath>
          </defs>
          {zoomed && (
            <rect
              className={s.bedSolid}
              x={0}
              y={0}
              width={plate.w}
              height={plate.d}
              clipPath={`url(#${clipId})`}
            />
          )}
          <path className={s.platePath} d={plate.path} fillRule="evenodd" />
          <path
            className={s.ring}
            fillRule="evenodd"
            d={`${plate.bodyPath} M${frame.x},${frame.y}h${frame.w}v${frame.h}h${-frame.w}Z`}
          />
        </>
      ) : (
        <rect
          className={zoomed ? `${s.bedFallback} ${s.bedFallbackSolid}` : s.bedFallback}
          x={0}
          y={0}
          width={canvasW}
          height={canvasH}
          rx={Math.min(canvasW, canvasH) / 40}
        />
      )}

      <g className={s.gridLines}>
        {Array.from({ length: GRID - 1 }, (_, i) => {
          const x = printableRect.x + ((i + 1) * printableRect.w) / GRID
          return (
            <line
              key={`v${i}`}
              x1={x}
              y1={printableRect.y}
              x2={x}
              y2={printableRect.y + printableRect.h}
            />
          )
        })}
        {Array.from({ length: GRID - 1 }, (_, i) => {
          const y = printableRect.y + ((i + 1) * printableRect.h) / GRID
          return (
            <line
              key={`h${i}`}
              x1={printableRect.x}
              y1={y}
              x2={printableRect.x + printableRect.w}
              y2={y}
            />
          )
        })}
      </g>

      {/* X 轴横杆：一根实线横杆 + 上下虚线框标出移动范围 */}
      <g>
        {(() => {
          const sweep = boxRect({
            xMin: rodX0,
            xMax: rodX1,
            yMin: rodSweepY[0],
            yMax: rodSweepY[1],
          })
          const bar = boxRect({
            xMin: rodX0,
            xMax: rodX1,
            yMin: rodBarY[0],
            yMax: rodBarY[1],
          })
          const rodLabel = tr('compact.ortho.rodLabel')
          return (
            <>
              <rect
                className={s.rodSweep}
                x={sweep.x}
                y={sweep.y}
                width={sweep.w}
                height={sweep.h}
                rx={1}
              />
              <rect
                className={s.rodBar}
                x={bar.x}
                y={bar.y}
                width={bar.w}
                height={bar.h}
                rx={1}
              />
              <text
                className={s.svgLabelRod}
                x={clampLabelX(printableRect.x + printableRect.w - 4, 'end', rodLabel, 6)}
                y={Math.max(printableRect.y + 10, sweep.y - 3)}
                textAnchor="end"
              >
                {rodLabel}
              </text>
            </>
          )
        })()}
      </g>

      {/* 模型真实轮廓（中性灰） */}
      {facts.modelPolygons.map((poly, i) => (
        <path key={`m${i}`} className={s.model} d={polyPath(poly as Pt[], bedPt)} />
      ))}

      {/* 越界模型区（碰撞红：实线描边 + 淡红填充） */}
      {facts.offenders.map((o, i) => (
        <path key={`o${i}`} className={s.offender} d={polyPath(o.outline as Pt[], bedPt)} />
      ))}

      {/* 工具头范围：蓝色长方形 */}
      {renderHeadBox()}

      {/* 塔足迹与真实塔形 */}
      {facts.towerHull.length > 0 && (
        <path className={s.hull} d={polyPath(facts.towerHull, bedPt)} />
      )}
      <rect className={s.towerBox} x={tower.x} y={tower.y} width={tower.w} height={tower.h} />

      {look !== null ? (
        <svg
          x={tower.x}
          y={tower.y}
          width={tower.w}
          height={tower.h}
          overflow="visible"
          aria-hidden="true"
        >
          <TowerCoreSvg
            outerVal={look.outer}
            isRibVisible={look.outer === 'rib' && look.ribWidth > 0}
            ribWidthMm={look.ribWidth}
            ribExtraLengthMm={look.ribExtraLength}
            ribFilletWall={look.ribFilletWall}
            vbOffset={vbOffset}
            vbSize={vbSize}
            vm={vm}
            brimLoopCount={BRIM_LOOP_COUNT}
            labelScale={zoomed ? 0.34 : 0.42}
            className={s.towerCore}
          />
        </svg>
      ) : (
        <rect
          className={s.towerBody}
          x={tower.x}
          y={tower.y}
          width={tower.w}
          height={tower.h}
          rx={Math.min(tower.w, tower.h) * 0.06}
        />
      )}

      {/* 喷嘴点 / 笔尖点 + 偏移标注 */}
      <g>
        {touch.offset > 0 && (
          <>
            <line
              className={s.offsetDim}
              x1={nozzlePt[0]}
              y1={nozzlePt[1]}
              x2={penPt[0]}
              y2={penPt[1]}
            />
            <line
              className={s.offsetDim}
              x1={nozzlePt[0] - 3}
              y1={nozzlePt[1]}
              x2={nozzlePt[0] + 3}
              y2={nozzlePt[1]}
            />
            <line
              className={s.offsetDim}
              x1={penPt[0] - 3}
              y1={penPt[1]}
              x2={penPt[0] + 3}
              y2={penPt[1]}
            />
          </>
        )}
        <circle className={s.nozzlePoint} cx={nozzlePt[0]} cy={nozzlePt[1]} r={2.7} />
        {touch.offset > 0 && (
          <>
            <circle className={s.penPoint} cx={penPt[0]} cy={penPt[1]} r={2.7} />
            {(() => {
              const offsetLabel = tr('compact.top.offsetValue', { v: touch.offset.toFixed(1) })
              return (
                <text
                  className={s.svgLabel}
                  x={clampLabelX(tower.x + tower.w + 4, 'start', offsetLabel)}
                  y={(nozzlePt[1] + penPt[1]) / 2 + 2}
                  textAnchor="start"
                >
                  {offsetLabel}
                </text>
              )
            })()}
          </>
        )}
      </g>

      {/* 挪塔：旧框弱化、新框实线 + 实线箭头 */}
      {relocDelta !== null && (
        <g>
          <rect
            className={s.oldTowerBox}
            x={tower.x}
            y={tower.y}
            width={tower.w}
            height={tower.h}
          />
          {(() => {
            const r = plusBox(towerBox, relocDelta[0], relocDelta[1])
            return <rect className={s.newTower} x={r.x} y={r.y} width={r.w} height={r.h} />
          })()}
          {relocArrow !== null && (
            <>
              <line
                className={s.relocArrow}
                x1={relocArrow.x1}
                y1={relocArrow.y1}
                x2={relocArrow.x2}
                y2={relocArrow.y2}
              />
              <polygon className={s.relocArrow} points={relocArrow.head} />
            </>
          )}
          {(() => {
            const oldLabel = tr('compact.top.legendOld')
            return (
              <text
                className={s.svgLabel}
                x={clampLabelX(tower.x, 'start', oldLabel)}
                y={Math.max(printableRect.y + 10, tower.y - 2)}
                textAnchor="start"
              >
                {oldLabel}
              </text>
            )
          })()}
          {(() => {
            const r = plusBox(towerBox, relocDelta[0], relocDelta[1])
            const newLabel = tr('compact.top.legendNew')
            return (
              <text
                className={`${s.svgLabel} ${s.svgLabelNew}`}
                x={clampLabelX(r.x, 'start', newLabel)}
                y={Math.max(printableRect.y + 10, r.y - 2)}
                textAnchor="start"
              >
                {newLabel}
              </text>
            )
          })()}
        </g>
      )}

      {/* 询问屏：建议塔位实线框 + 实线箭头 */}
      {candDelta !== null && (
        <g>
          {(() => {
            const r = plusBox(towerBox, candDelta[0], candDelta[1])
            return <rect className={s.candidateTower} x={r.x} y={r.y} width={r.w} height={r.h} />
          })()}
          {candArrow !== null && (
            <>
              <line
                className={s.candidateArrow}
                x1={candArrow.x1}
                y1={candArrow.y1}
                x2={candArrow.x2}
                y2={candArrow.y2}
              />
              <polygon className={s.candidateArrow} points={candArrow.head} />
            </>
          )}
          {(() => {
            const r = plusBox(towerBox, candDelta[0], candDelta[1])
            const candLabel = tr('compact.top.legendCandidate')
            return (
              <text
                className={`${s.svgLabel} ${s.svgLabelCandidate}`}
                x={clampLabelX(r.x, 'start', candLabel)}
                y={Math.max(printableRect.y + 10, r.y - 2)}
                textAnchor="start"
              >
                {candLabel}
              </text>
            )
          })()}
        </g>
      )}
    </svg>
  )
}
