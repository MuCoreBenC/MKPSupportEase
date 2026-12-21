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
  ReportBox4,
  ReportSnapshot,
} from '../../api'
import { useT } from '../../i18n'
import ZoomLayer from '../../components/zoom/ZoomLayer'
import { useInsideModal } from '../../components/modal/modalHeadSlot'
import { useMachinePlate } from './plateWorld'
import { frontFrameOf, leftFrameOf } from './orthoView'
import { partKey, shiftOf } from './compactTower'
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
  children?: ReactNode
}

function ZoomFigure({
  title,
  legend,
  zoomWidth,
  aspect,
  renderView,
}: {
  title: string
  legend: ReactNode
  zoomWidth: CSSProperties
  aspect?: string
  renderView: (zoomed: boolean) => ReactNode
}) {
  const tr = useT()
  const insideModal = useInsideModal()
  const [zoom, setZoom] = useState(false)
  const fromRef = useRef<DOMRect | null>(null)
  const btnRef = useRef<HTMLButtonElement>(null)
  const measure = () => btnRef.current?.firstElementChild?.getBoundingClientRect() ?? null
  return (
    <figure className={s.fig}>
      <button
        ref={btnRef}
        type="button"
        className={s.viewBtn}
        aria-label={tr('compact.view.zoomAria', { title })}
        title={title}
        onClick={() => {
          fromRef.current = measure()
          setZoom(true)
        }}
      >
        {renderView(false)}
      </button>
      <figcaption className={s.cap}>{title}</figcaption>
      {legend}
      {zoom &&
        createPortal(
          <ZoomLayer
            from={fromRef.current ?? new DOMRect(0, 0, 0, 0)}
            returnTo={measure}
            onGone={() => setZoom(false)}
            label={tr('compact.zoom.close')}
            elevated={insideModal}
          >
            <div
              className={`${s.zoomed} ${s.zoomedPanel}`}
              data-debug-id="report.compact.zoom"
              style={zoomWidth}
            >
              <div
                className={s.zoomedView}
                style={aspect !== undefined ? { aspectRatio: aspect } : undefined}
              >
                {renderView(true)}
              </div>
              <div className={s.zoomedMeta}>
                <p className={s.zoomedTitle}>{title}</p>
                {legend}
              </div>
            </div>
          </ZoomLayer>,
          document.body,
        )}
    </figure>
  )
}

/** 顶视放大层的宽高比：与顶视画布一致（板规格或热床）。 */
function topAspectOf(
  printable: { xMin: number; xMax: number; yMin: number; yMax: number } | null,
  plate: ReturnType<typeof useMachinePlate>,
): string {
  if (plate !== null) return `${Math.max(1, plate.w)} / ${Math.max(1, plate.d)}`
  if (printable === null) return '1 / 1'
  return `${Math.max(1, printable.xMax - printable.xMin)} / ${Math.max(1, printable.yMax - printable.yMin)}`
}

export default function CompactTowerBoards({
  facts,
  machineType = null,
  record = null,
  snapshot = null,
  candidate = null,
  compact = false,
  children,
}: CompactTowerBoardsProps) {
  const tr = useT()
  const plate = useMachinePlate(machineType)
  const relocation = record?.relocation ?? null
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
  const printable = boxOf(facts.printable)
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

  const offsetExtra = facts.clearance?.frontExtra ?? 0
  const topLegend = (
    <ul className={s.legend}>
      <li>
        <i className={`${s.sw} ${s.swTower}`} aria-hidden="true" />
        {tr('compact.top.tower')}
      </li>
      <li>
        <i className={`${s.sw} ${s.swRod}`} aria-hidden="true" />
        {tr('compact.top.legendBeam')}
      </li>
      <li>
        <i className={`${s.sw} ${s.swBodyRing}`} aria-hidden="true" />
        {tr('compact.top.legendHead')}
      </li>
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
      <li>
        <i className={`${s.sw} ${s.swRod}`} aria-hidden="true" />
        {tr('compact.legend.rod')}
      </li>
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

  const topAspect = topAspectOf(printable, plate)
  const frontAspect = (() => {
    const f = frontFrameOf(facts)
    return `${Math.max(1, f.a1 - f.a0)} / ${Math.max(1, f.z1 - f.z0)}`
  })()
  const leftAspect = (() => {
    const f = leftFrameOf(facts)
    return `${Math.max(1, f.a1 - f.a0)} / ${Math.max(1, f.z1 - f.z0)}`
  })()

  return (
    <div className={compact ? s.compactWrap : s.wrap} data-debug-id="report.compact.boards">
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
      <div className={s.grid}>
        <div className={s.slot} data-debug-id="report.compact.top">
          <ZoomFigure
            title={tr('compact.top.title')}
            legend={topLegend}
            zoomWidth={{
              width: `min(88vw, calc(78vh * ${(() => {
                const [a, b] = topAspect.split(' / ').map(Number)
                return (a / b).toFixed(4)
              })()}), 1040px)`,
            }}
            aspect={topAspect}
            renderView={(zoomed) => (
              <CompactTowerTopView
                facts={facts}
                plate={plate}
                relocation={relocation}
                candidate={candidate}
                snapshot={snapshot}
                zoomed={zoomed}
              />
            )}
          />
        </div>
        <div className={s.slot} data-debug-id="report.compact.front">
          <ZoomFigure
            title={tr('compact.front.title')}
            legend={orthoLegend}
            zoomWidth={{
              width: `min(88vw, calc(78vh * ${(() => {
                const [a, b] = frontAspect.split(' / ').map(Number)
                return (a / b).toFixed(4)
              })()}), 1040px)`,
            }}
            aspect={frontAspect}
            renderView={(zoomed) => (
              <CompactTowerFrontView facts={facts} zoomed={zoomed} />
            )}
          />
        </div>
        <div className={s.slot} data-debug-id="report.compact.side">
          <ZoomFigure
            title={tr('compact.left.title')}
            legend={orthoLegend}
            zoomWidth={{
              width: `min(88vw, calc(78vh * ${(() => {
                const [a, b] = leftAspect.split(' / ').map(Number)
                return (a / b).toFixed(4)
              })()}), 1040px)`,
            }}
            aspect={leftAspect}
            renderView={(zoomed) => (
              <CompactTowerSideView facts={facts} zoomed={zoomed} />
            )}
          />
        </div>
      </div>
      {children}
    </div>
  )
}
