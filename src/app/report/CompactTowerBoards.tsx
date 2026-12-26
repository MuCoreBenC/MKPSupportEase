/*
 * **无稀疏层碰撞图示**（三张正交线稿：顶视 / 正视 / 左侧视 · 可点击放大）。
 *
 * 1. 顶视图：热床板 + 机身外轮廓 + X 轴横梁 / 工具头范围 + 塔 / 模型 / 红区 / 挪塔箭头；
 * 2. 正视图：X-Z 正交线稿（机身轮廓、X 横梁、工具头、塔、模型真实高度剪影、红区）；
 * 3. 左侧视图：Y-Z 正交线稿（底座、立柱、工具头前后不对称轮廓、模型 Y 向剪影、红区）。
 *
 * 原来的「允许上升 / 实际高出 / 碰撞层」压成图组上方一条紧凑结论栏；三幅图都可点击
 * 打开通用放大层（`ZoomLayer`）。报告页与后处理弹窗共用，弹窗里走紧凑缩略图档。
 */
import { useRef, useState, type CSSProperties, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import type {
  CompactTowerCollisionFacts,
  CompactTowerRecord,
  CompactTowerRelocation,
  ReportBox4,
  ReportSnapshot,
} from '../../api'
import { useT } from '../../i18n'
import ZoomLayer from '../../components/zoom/ZoomLayer'
import { useInsideModal } from '../../components/modal/modalHeadSlot'
import { useMachinePlate } from './plateWorld'
import { frontFrameOf, leftFrameOf, nozzleConeOf, penShapeOf, topViewFrameOf } from './orthoView'
import { marginOf, partKey, profileFamilyOf, shiftOf } from './compactTower'
import CompactTowerTopView from './CompactTowerTopView'
import CompactTowerFrontView from './CompactTowerFrontView'
import CompactTowerSideView from './CompactTowerSideView'
import s from './CompactTowerBoards.module.css'

export interface CompactTowerBoardsProps {
  facts: CompactTowerCollisionFacts
  machineType?: string | null
  record?: CompactTowerRecord | null
  snapshot?: ReportSnapshot | null
  /** 询问屏上的建议塔位（左下角 = wiper 坐标） */
  candidate?: [number, number] | null
  /** 模态框里的紧凑用法（固定高度、三张缩略图并排、点击放大） */
  compact?: boolean
  /** 最终落位复检干净：结论栏显示“无碰撞”，不再展示旧位碰撞数字 */
  collisionFree?: boolean
  children?: ReactNode
}

/** 一视图的放大素材：缩略图与放大态共用一个参数化渲染函数 */
interface ZoomView {
  title: string
  legend: ReactNode
  zoomWidth: CSSProperties
  aspect?: string
  renderView: (zoomed: boolean) => ReactNode
}

function zoomWidthOf(aspect: string): CSSProperties {
  const [a, b] = aspect.split(' / ').map(Number)
  const ratio = (a / b).toFixed(4)
  /* 视口高度单独吃 `78vh` 会连图例一起顶出舞台；这里按「舞台高 − 标题栏 − 面板/图例固定开销」反算。 */
  return {
    width: `min(88vw, calc((100vh - var(--titlebar-h, 38px) - 180px) * ${ratio}), 1040px)`,
  }
}

function ViewFigure({
  title,
  legend,
  renderView,
  buttonRef,
  onRequestZoom,
}: ZoomView & {
  buttonRef: (el: HTMLButtonElement | null) => void
  onRequestZoom: (rect: DOMRect | null) => void
}) {
  const tr = useT()
  return (
    <figure className={s.fig}>
      <button
        ref={buttonRef}
        type="button"
        className={s.viewBtn}
        aria-label={tr('compact.view.zoomAria', { title })}
        title={title}
        onClick={(e) => {
          onRequestZoom(e.currentTarget.firstElementChild?.getBoundingClientRect() ?? null)
        }}
      >
        {renderView(false)}
      </button>
      <figcaption className={s.cap}>{title}</figcaption>
      {legend}
    </figure>
  )
}

/** 顶视放大层的宽高比：与 `CompactTowerTopView` 的视口同一份（覆盖板外几何）。 */
function topAspectOf(
  facts: CompactTowerCollisionFacts,
  plate: ReturnType<typeof useMachinePlate>,
  candidate: [number, number] | null,
  relocation: CompactTowerRelocation | null,
): string {
  const f = topViewFrameOf(facts, plate, candidate, relocation)
  return `${Math.max(1, f.w)} / ${Math.max(1, f.h)}`
}

export default function CompactTowerBoards({
  facts,
  machineType = null,
  record = null,
  snapshot = null,
  candidate = null,
  compact = false,
  collisionFree = false,
  children,
}: CompactTowerBoardsProps) {
  const tr = useT()
  const plate = useMachinePlate(machineType)
  const insideModal = useInsideModal()
  const [zoomIndex, setZoomIndex] = useState<number | null>(null)
  const fromRef = useRef<DOMRect | null>(null)
  const btnRefs = useRef<(HTMLButtonElement | null)[]>([])
  const measureAt = (i: number) =>
    btnRefs.current[i]?.firstElementChild?.getBoundingClientRect() ?? null
  const openZoom = (i: number, rect: DOMRect | null) => {
    fromRef.current = rect
    setZoomIndex(i)
  }
  /* 最终落位图的事实已经在目标位置；`collisionFree` 时不再叠加旧位→新位箭头。 */
  const relocation = collisionFree ? null : (record?.relocation ?? null)
  const boxOf = (b: ReportBox4 | undefined): {
    xMin: number
    xMax: number
    yMin: number
    yMax: number
  } | null => {
    if (b === undefined) return null
    const { xMin, xMax, yMin, yMax } = b
    if (xMin === undefined || xMax === undefined || yMin === undefined || yMax === undefined) {
      return null
    }
    return { xMin, xMax, yMin, yMax }
  }
  const towerBox = boxOf(facts.towerBbox)
  const hasRelocTo = relocation?.to != null
  const hasCand =
    towerBox !== null && shiftOf([towerBox.xMin, towerBox.yMin], candidate) !== null

  /* 紧凑结论栏：允许上升 / 实际高出 / 碰撞层与部件 */
  const worst = facts.worst
  const actualRise = worst.maxRise ?? worst.allowedRise + worst.excess
  const partLbl = (() => {
    const k = partKey(worst.part)
    return k === null ? worst.part : tr(k)
  })()

  const isPSeries = profileFamilyOf(facts) === 'p'
  const offsetExtra = facts.clearance?.frontExtra ?? 0
  const marginMm = marginOf(facts)
  const hasNozzleCone = nozzleConeOf(facts, 'x') !== null
  const hasPenShape = penShapeOf(facts, snapshot) !== null
  const topLegend = (
    <ul className={s.legend}>
      <li>
        <i className={`${s.sw} ${s.swTower}`} aria-hidden="true" />
        {tr('compact.top.tower')}
      </li>
      {!isPSeries && (
        <li>
          <i className={`${s.sw} ${s.swRod}`} aria-hidden="true" />
          {tr('compact.top.legendBeam')}
        </li>
      )}
      <li>
        <i className={`${s.sw} ${s.swBodyRing}`} aria-hidden="true" />
        {tr('compact.top.legendHead')}
      </li>
      {marginMm > 0 && (
        <li>
          <i className={`${s.sw} ${s.swMargin}`} aria-hidden="true" />
          {tr('compact.top.legendMargin')}
        </li>
      )}
      <li>
        <i className={`${s.sw} ${s.swModel}`} aria-hidden="true" />
        {tr('compact.top.model')}
      </li>
      <li>
        <i className={`${s.sw} ${s.swOffender}`} aria-hidden="true" />
        {tr('compact.top.offender')}
      </li>
      <li>
        <i className={`${s.sw} ${s.swNozzlePoint}`} aria-hidden="true" />
        {tr('compact.top.nozzlePoint')}
      </li>
      {offsetExtra > 0 && (
        <li>
          <i className={`${s.sw} ${s.swPenPoint}`} aria-hidden="true" />
          {tr('compact.top.penPoint')}
        </li>
      )}
      {hasRelocTo && (
        <li>
          <i className={`${s.sw} ${s.swNewTower}`} aria-hidden="true" />
          {tr('compact.top.legendNew')}
        </li>
      )}
      {hasCand && (
        <li>
          <i className={`${s.sw} ${s.swCandidate}`} aria-hidden="true" />
          {tr('compact.top.legendCandidate')}
        </li>
      )}
    </ul>
  )

  const orthoLegend = (
    <ul className={s.legend}>
      <li>
        <i className={`${s.sw} ${s.swHead}`} aria-hidden="true" />
        {tr('compact.legend.head')}
      </li>
      {hasNozzleCone && (
        <li>
          <i className={`${s.sw} ${s.swNozzleCone}`} aria-hidden="true" />
          {tr('compact.legend.nozzle')}
        </li>
      )}
      {hasPenShape && (
        <li>
          <i className={`${s.sw} ${s.swPen}`} aria-hidden="true" />
          {tr('compact.legend.pen')}
        </li>
      )}
      {!isPSeries && (
        <li>
          <i className={`${s.sw} ${s.swRod}`} aria-hidden="true" />
          {tr('compact.legend.rod')}
        </li>
      )}
      <li>
        <i className={`${s.sw} ${s.swTower}`} aria-hidden="true" />
        {tr('compact.legend.tower')}
      </li>
      <li>
        <i className={`${s.sw} ${s.swModel}`} aria-hidden="true" />
        {tr('compact.legend.model')}
      </li>
      <li>
        <i className={`${s.sw} ${s.swHitBlock}`} aria-hidden="true" />
        {tr('compact.legend.hit')}
      </li>
    </ul>
  )

  const topAspect = topAspectOf(facts, plate, candidate, relocation)
  const frontAspect = (() => {
    const f = frontFrameOf(facts)
    return `${Math.max(1, f.a1 - f.a0)} / ${Math.max(1, f.z1 - f.z0)}`
  })()
  const leftAspect = (() => {
    const f = leftFrameOf(facts)
    return `${Math.max(1, f.a1 - f.a0)} / ${Math.max(1, f.z1 - f.z0)}`
  })()

  const views: ZoomView[] = [
    {
      title: tr('compact.top.title'),
      legend: topLegend,
      zoomWidth: zoomWidthOf(topAspect),
      aspect: topAspect,
      renderView: (zoomed) => (
        <CompactTowerTopView
          facts={facts}
          plate={plate}
          relocation={relocation}
          candidate={candidate}
          snapshot={snapshot}
          zoomed={zoomed}
        />
      ),
    },
    {
      title: tr('compact.front.title'),
      legend: orthoLegend,
      zoomWidth: zoomWidthOf(frontAspect),
      aspect: frontAspect,
      renderView: (zoomed) => (
        <CompactTowerFrontView
          facts={facts}
          zoomed={zoomed}
          collisionFree={collisionFree}
          snapshot={snapshot}
        />
      ),
    },
    {
      title: tr('compact.left.title'),
      legend: orthoLegend,
      zoomWidth: zoomWidthOf(leftAspect),
      aspect: leftAspect,
      renderView: (zoomed) => (
        <CompactTowerSideView
          facts={facts}
          zoomed={zoomed}
          collisionFree={collisionFree}
          snapshot={snapshot}
        />
      ),
    },
  ]

  const zoomView = zoomIndex === null ? undefined : views[zoomIndex]

  return (
    <div className={compact ? s.compactWrap : s.wrap} data-debug-id="report.compact.boards">
      {/* 弹窗紧凑档不摆结论栏（下方说明页已经有一行「最严重点」）；报告页大图保留 */}
      {!compact && !collisionFree && (
        <div className={s.summary} data-debug-id="report.compact.summary">
          <span className={s.summaryItem}>
            <em>{tr('compact.compare.allowed')}</em>
            <b className={s.summaryAllowed}>{worst.allowedRise.toFixed(2)} mm</b>
          </span>
          <span className={s.summaryItem}>
            <em>{tr('compact.compare.actual')}</em>
            <b className={s.summaryBad}>{actualRise.toFixed(2)} mm</b>
          </span>
          <span className={s.summaryText}>
            {tr('compact.compare.conclusion', {
              excess: worst.excess.toFixed(2),
              part: partLbl,
            })}
            <span className={s.summarySep}>·</span>
            {tr('compact.compare.layer', {
              layer: String(worst.layerIndex),
              z: worst.layerZ.toFixed(1),
            })}
          </span>
        </div>
      )}
      <div className={s.grid}>
        <div className={s.slot} data-debug-id="report.compact.top">
          <ViewFigure
            {...views[0]}
            buttonRef={(el) => {
              btnRefs.current[0] = el
            }}
            onRequestZoom={(rect) => openZoom(0, rect)}
          />
        </div>
        <div className={s.slot} data-debug-id="report.compact.front">
          <ViewFigure
            {...views[1]}
            buttonRef={(el) => {
              btnRefs.current[1] = el
            }}
            onRequestZoom={(rect) => openZoom(1, rect)}
          />
        </div>
        <div className={s.slot} data-debug-id="report.compact.side">
          <ViewFigure
            {...views[2]}
            buttonRef={(el) => {
              btnRefs.current[2] = el
            }}
            onRequestZoom={(rect) => openZoom(2, rect)}
          />
        </div>
      </div>
      {zoomView !== undefined && zoomIndex !== null &&
        createPortal(
          <ZoomLayer
            from={fromRef.current ?? new DOMRect(0, 0, 0, 0)}
            returnTo={() => measureAt(zoomIndex)}
            onGone={() => setZoomIndex(null)}
            label={tr('compact.zoom.close')}
            elevated={insideModal}
            itemCount={views.length}
            index={zoomIndex}
            onStep={(delta) => setZoomIndex(zoomIndex + delta)}
            navPrevLabel={tr('zoom.prevImage')}
            navNextLabel={tr('zoom.nextImage')}
          >
            <div
              className={`${s.zoomed} ${s.zoomedPanel}`}
              data-debug-id="report.compact.zoom"
              style={zoomView.zoomWidth}
            >
              <div
                className={s.zoomedView}
                style={
                  zoomView.aspect !== undefined ? { aspectRatio: zoomView.aspect } : undefined
                }
              >
                {zoomView.renderView(true)}
              </div>
              <div className={s.zoomedMeta}>
                <p className={s.zoomedTitle}>{zoomView.title}</p>
                {zoomView.legend}
              </div>
            </div>
          </ZoomLayer>,
          document.body,
        )}
      {children}
    </div>
  )
}
