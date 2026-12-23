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
  expandRect,
  headLayersOf,
  marginOf,
  modelPolysOf,
  primaryToolheadLayer,
  profileFamilyOf,
  resolveTowerLook,
  shiftOf,
  sweepRectOf,
  type LayerRect,
} from './compactTower'
import { rodGeometryOf, topViewFrameOf, touchPointsOf, type TopViewFrame } from './orthoView'
import { fineArrowOf } from './arrowGeometry'
import { rasterScreenRect } from './rasterRect'
import { layoutLabels, type LabelRequest } from './labelLayout'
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
  /** 小尺寸并排缩略图不画文字标注（字号缩到不可读，形状与配色已足够表达） */
  hideLabels?: boolean
  /**
   * **外部指定的视口**（挪前/挪后并排时两幅共用同一个并集视口）：
   * 两幅图严格等宽等高、坐标比例一致，板间箭头恒定居中不随几何漂移。
   * 不给就按本幅几何自己算（单幅 / 放大层）。
   */
  frame?: TopViewFrame | null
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

export default function CompactTowerTopView({
  facts,
  plate,
  relocation = null,
  candidate = null,
  snapshot = null,
  zoomed = false,
  hideLabels = false,
  frame: externalFrame = null,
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
  const modelRaster = facts.modelRaster ?? null
  const modelRasterRect =
    modelRaster !== null && modelRaster.pngBase64 !== ''
      ? rasterScreenRect(modelRaster, bedPt)
      : null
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

  const isPSeries = profileFamilyOf(facts) === 'p'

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
    newCenterScreen !== null ? fineArrowOf(oldCenterScreen, newCenterScreen) : null
  const candArrow =
    candCenterScreen !== null ? fineArrowOf(oldCenterScreen, candCenterScreen) : null

  const headRangeLabel = tr('compact.top.toolheadRange', {
    h: (primary?.fromZ ?? facts.clearance.nozzleHeight ?? 4).toFixed(1),
  })
  const marginMm = marginOf(facts)
  const headR = headRect !== null ? boxRect(headRect) : null
  const marginR =
    headRect !== null && marginMm > 0 ? boxRect(expandRect(headRect, marginMm)) : null
  const marginLabel =
    marginMm > 0 ? tr('compact.top.marginLabel', { v: marginMm.toFixed(1) }) : ''
  const rodSweepRect = boxRect({
    xMin: rodX0,
    xMax: rodX1,
    yMin: rodSweepY[0],
    yMax: rodSweepY[1],
  })
  const rodBarRect = boxRect({
    xMin: rodX0,
    xMax: rodX1,
    yMin: rodBarY[0],
    yMax: rodBarY[1],
  })
  const relocRect = relocDelta !== null ? plusBox(towerBox, relocDelta[0], relocDelta[1]) : null
  const candRect = candDelta !== null ? plusBox(towerBox, candDelta[0], candDelta[1]) : null

  const labelReqs: LabelRequest[] = []
  const labelBounds = {
    x0: printableRect.x + 4,
    x1: printableRect.x + printableRect.w - 4,
    y0: printableRect.y + 4,
    y1: printableRect.y + printableRect.h - 4,
  }
  let headLabelPos: { x: number; y: number } | null = null
  if (headR !== null && headR.w > 0 && headR.h > 0) {
    const ly = Math.min(
      Math.max(printableRect.y + 10, headR.y + (headR.h < 22 ? Math.max(4, headR.h - 4) : 11)),
      printableRect.y + printableRect.h - 4,
    )
    headLabelPos = { x: headR.x + headR.w - 3, y: ly }
    labelReqs.push({
      id: 'headRange',
      text: headRangeLabel,
      fontSize: 6,
      anchor: 'end',
      x: headLabelPos.x,
      y: headLabelPos.y,
      bounds: labelBounds,
      priority: 4,
    })
  }
  if (marginR !== null && marginLabel !== '') {
    /* 安全余量固定贴在“工具头范围”下方（工具头框内空白处），不再参与自动避让被挤到横杆旁。 */
    const belowY = headLabelPos !== null ? headLabelPos.y + 11 : null
    const useBelow = belowY !== null && belowY <= printableRect.y + printableRect.h - 6
    labelReqs.push({
      id: 'margin',
      text: marginLabel,
      fontSize: 6,
      anchor: headLabelPos !== null ? 'end' : 'start',
      x: headLabelPos !== null ? headLabelPos.x : marginR.x + 3,
      y:
        headLabelPos === null
          ? marginR.y + 8
          : (useBelow ? belowY : Math.max(printableRect.y + 10, headLabelPos.y - 11)),
      bounds: labelBounds,
      priority: 3.5,
    })
  }
  if (!isPSeries) {
    labelReqs.push({
      id: 'rod',
      text: tr('compact.ortho.rodLabel'),
      fontSize: 6,
      anchor: 'end',
      x: printableRect.x + printableRect.w - 4,
      y: Math.max(printableRect.y + 10, rodSweepRect.y - 3),
      bounds: labelBounds,
      priority: 2,
    })
  }
  if (touch.offset > 0) {
    labelReqs.push({
      id: 'offset',
      text: tr('compact.top.offsetValue', { v: touch.offset.toFixed(1) }),
      fontSize: 6,
      anchor: 'start',
      x: tower.x + tower.w + 4,
      y: (nozzlePt[1] + penPt[1]) / 2 + 2,
      bounds: labelBounds,
      priority: 3,
    })
  }
  if (relocDelta !== null && relocRect !== null) {
    labelReqs.push({
      id: 'old',
      text: tr('compact.top.legendOld'),
      fontSize: 6,
      anchor: 'start',
      x: tower.x,
      y: tower.y - 2,
      bounds: labelBounds,
      priority: 4,
    })
    labelReqs.push({
      id: 'new',
      text: tr('compact.top.legendNew'),
      fontSize: 6,
      anchor: 'start',
      x: relocRect.x,
      y: relocRect.y - 2,
      bounds: labelBounds,
      priority: 4,
    })
  }
  if (candDelta !== null && candRect !== null) {
    labelReqs.push({
      id: 'cand',
      text: tr('compact.top.legendCandidate'),
      fontSize: 6,
      anchor: 'start',
      x: candRect.x,
      y: candRect.y - 2,
      bounds: labelBounds,
      priority: 5,
    })
  }
  const labels = layoutLabels(labelReqs)
  const labelText: Record<string, string> = Object.fromEntries(
    labelReqs.map((r) => [r.id, r.text]),
  )
  const renderHeadBox = () => {
    if (headR === null || headR.w <= 0 || headR.h <= 0) return null
    return (
      <>
        {marginR !== null && (
          <rect
            className={s.headMargin}
            x={marginR.x}
            y={marginR.y}
            width={marginR.w}
            height={marginR.h}
            rx={3}
          />
        )}
        <rect className={s.headRange} x={headR.x} y={headR.y} width={headR.w} height={headR.h} rx={2} />
      </>
    )
  }
  /* 视口覆盖板面之外的几何（工具头范围 / 横杆 / 挪塔框等），缩略与放大都不裁边；
     并排挪前/挪后两幅共用外部并集视口 ⇒ 等宽、箭头恒定居中 */
  const view = externalFrame ?? topViewFrameOf(facts, plate, candidate, relocation)

  return (
    <svg
      className={s.topSvg}
      viewBox={`${view.x.toFixed(2)} ${view.y.toFixed(2)} ${view.w.toFixed(2)} ${view.h.toFixed(2)}`}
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

      {/* X 轴横杆：A 系列/旧单档画杆与移动范围；P 系列画整个热床范围（20mm 统一净空），不单独画横杆 */}
      {!isPSeries && (
        <g>
          <rect
            className={s.rodSweep}
            x={rodSweepRect.x}
            y={rodSweepRect.y}
            width={rodSweepRect.w}
            height={rodSweepRect.h}
            rx={1}
          />
          <rect
            className={s.rodBar}
            x={rodBarRect.x}
            y={rodBarRect.y}
            width={rodBarRect.w}
            height={rodBarRect.h}
            rx={1}
          />
        </g>
      )}

      {/* 模型走线投影（与报告页同一张 PNG；旧归档缺省不画） */}
      {modelRaster !== null && modelRasterRect !== null && (
        <image
          className={s.modelRaster}
          href={`data:image/png;base64,${modelRaster.pngBase64}`}
          x={modelRasterRect.x}
          y={modelRasterRect.y}
          width={modelRasterRect.w}
          height={modelRasterRect.h}
          preserveAspectRatio="none"
        />
      )}

      {/* 模型真实轮廓（中性灰；优先真实外形，旧归档退回凸包） */}
      {modelPolysOf(facts).map((poly, i) => (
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
        </g>
      )}
      {/* 顶视图标签：统一避让，不叠压、不越界 */}
      {!hideLabels &&
        (
          [
            ['headRange', s.svgLabel],
            ['margin', s.svgLabel],
            ['rod', s.svgLabelRod],
            ['offset', s.svgLabel],
            ['old', s.svgLabel],
            ['new', `${s.svgLabel} ${s.svgLabelNew}`],
            ['cand', `${s.svgLabel} ${s.svgLabelCandidate}`],
          ] as const
        ).map(([id, cls]) => {
          const p = labels[id]
          const text = labelText[id]
          if (p === undefined || text === undefined) return null
          return (
            <text key={id} className={cls} x={p.x} y={p.y} textAnchor={p.anchor}>
              {text}
            </text>
          )
        })}
    </svg>
  )
}
