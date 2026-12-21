/*
 * 无稀疏层碰撞图示 · 俯视图（热床 SVG 底）。
 *
 * 复用项目已有的 `Plate` 轮廓与配色：板绿底、余量环、塔琥珀、模型灰、碰撞红；
 * 无板规格时退回圆角矩形热床。几何全部来自 `CompactTowerCollisionFacts`
 * （机器坐标 → `bedPt()` 这一个出口换到板坐标）。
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
import { shiftOf } from './compactTower'
import s from './CompactTowerBoards.module.css'

type Pt = [number, number]
type Box = { xMin: number; xMax: number; yMin: number; yMax: number }

function boxOf(b: ReportBox4 | undefined): Box | null {
  if (b === undefined) return null
  const { xMin, xMax, yMin, yMax } = b
  if (xMin === undefined || xMax === undefined || yMin === undefined || yMax === undefined) {
    return null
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

function rec(v: unknown): Record<string, unknown> | null {
  return typeof v === 'object' && v !== null ? (v as Record<string, unknown>) : null
}

function num(v: unknown): number | null {
  return typeof v === 'number' && Number.isFinite(v) ? v : null
}

interface TowerLook {
  outer: 'brim' | 'rib' | 'sheath'
  ribWidth: number
  ribExtraLength: number
  ribFilletWall: boolean
}

function towerLookOf(snapshot: ReportSnapshot | null | undefined): TowerLook | null {
  const ir = rec(snapshot?.ir)
  if (ir === null) return null
  const wiping = rec(ir.Wiping)
  const rib = rec(ir.Rib)
  if (wiping === null && rib === null) return null
  const rawOuter = wiping?.OuterStructure
  const outer: TowerLook['outer'] =
    rawOuter === 'rib' || rawOuter === 'sheath' ? rawOuter : 'brim'
  return {
    outer,
    ribWidth: num(rib?.Width) ?? 0,
    ribExtraLength: num(rib?.ExtraLength) ?? 0,
    ribFilletWall: rib?.FilletWall === true,
  }
}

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
  const rodBand = boxOf(facts.rodBand)
  if (printable === null || towerBox === null || rodBand === null) return null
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
  const look = towerLookOf(snapshot)
  const tower = boxRect(towerBox)
  const towerW = Math.max(0, towerBox.xMax - towerBox.xMin)
  const towerH = Math.max(0, towerBox.yMax - towerBox.yMin)
  const expand = Math.max(0, (Math.min(towerW, towerH) - BODY_MM) / 2)
  const vm = TOWER_CORE_PX / BODY_MM
  const vbGuard = 2
  const vbOffset = -expand * vm - vbGuard
  const vbSize = TOWER_CORE_PX + expand * vm * 2 + vbGuard * 2

  /* 挪塔 / 建议塔位：几何事实是「原塔位」算出来的，新位置按位移平移画虚框 */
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
  const dotR = Math.max(1.2, bedW / 140)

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

      {/* X 杆扫掠带：低饱和青蓝半透明 */}
      {(() => {
        const r = boxRect(rodBand)
        return (
          <rect className={s.rodBand} x={r.x} y={r.y} width={r.w} height={r.h} />
        )
      })()}

      {/* 模型真实轮廓（中性灰） */}
      {facts.modelPolygons.map((poly, i) => (
        <path key={`m${i}`} className={s.model} d={polyPath(poly as Pt[], bedPt)} />
      ))}

      {/* 越界模型区（碰撞红） */}
      {facts.offenders.map((o, i) => (
        <path key={`o${i}`} className={s.offender} d={polyPath(o.outline as Pt[], bedPt)} />
      ))}

      {/* 净空圈：工具头外圈（虚线）与喷嘴内圈 */}
      {facts.bodyRing.length > 0 && (
        <path className={s.bodyRing} d={polyPath(facts.bodyRing, bedPt)} />
      )}
      {facts.nozzleRing.length > 0 && (
        <path className={s.nozzleRing} d={polyPath(facts.nozzleRing, bedPt)} />
      )}

      {/* 塔足迹（含螺旋包络）与判据框 */}
      {facts.towerHull.length > 0 && (
        <path className={s.hull} d={polyPath(facts.towerHull, bedPt)} />
      )}
      <rect className={s.towerBox} x={tower.x} y={tower.y} width={tower.w} height={tower.h} />

      {/* 真实塔形：有快照塔形参数走 TowerCoreSvg，拿不到就留琥珀矩形 */}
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
            labelScale={0.34}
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

      {/* 挪塔：新塔位虚框 + 旧→新箭头 */}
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
          <text
            className={s.svgLabel}
            x={tower.x}
            y={Math.max(8, tower.y - 2)}
            textAnchor="start"
          >
            {tr('compact.top.legendOld')}
          </text>
          {(() => {
            const r = plusBox(towerBox, relocDelta[0], relocDelta[1])
            return (
              <text
                className={`${s.svgLabel} ${s.svgLabelNew}`}
                x={r.x}
                y={Math.max(8, r.y - 2)}
                textAnchor="start"
              >
                {tr('compact.top.legendNew')}
              </text>
            )
          })()}
        </g>
      )}

      {/* 询问屏：建议塔位虚框 + 箭头 */}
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
            return (
              <text
                className={`${s.svgLabel} ${s.svgLabelCandidate}`}
                x={r.x}
                y={Math.max(8, r.y - 2)}
                textAnchor="start"
              >
                {tr('compact.top.legendCandidate')}
              </text>
            )
          })()}
        </g>
      )}

      {/* 冲突点：碰撞红 */}
      {facts.conflictPoints.map(([x, y], i) => {
        const [cx, cy] = bedPt(x, y)
        return <circle key={`p${i}`} className={s.point} cx={cx} cy={cy} r={dotR} />
      })}
    </svg>
  )
}
