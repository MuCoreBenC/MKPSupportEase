/*
 * **无稀疏层碰撞图示**（三视角 · 可点击放大）。
 *
 * 1. 俯视图：热床 `Plate` SVG 底 + 塔/净空圈/X 杆带/模型/越界区/冲突点 + 挪塔前后关系；
 * 2. 侧面高度剖视：面向普通用户，看懂「喷头要降到塔顶打塔，模型太高会撞」；
 * 3. 高度对比卡：允许上升 vs 实际高出，列出本机四项净空参数。
 *
 * 三幅图都可点击打开通用放大层（`ZoomLayer`，滚轮/捏合缩放、拖动、Esc 关闭）；
 * 报告页与后处理弹窗共用同一个组件，弹窗里走紧凑缩略图档。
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
import { shiftOf } from './compactTower'
import CompactTowerTopView from './CompactTowerTopView'
import CompactTowerSideView from './CompactTowerSideView'
import CompactTowerCompareView from './CompactTowerCompareView'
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
  pickPanel,
  zoomWidth,
  aspect,
  renderView,
}: {
  title: string
  legend: ReactNode
  /** 放大层内部不透明面板（侧视 / 对比是文字卡片；俯视图靠板形实底） */
  pickPanel: boolean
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
              className={pickPanel ? `${s.zoomed} ${s.zoomedPanel}` : s.zoomed}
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
  const bedW = printable !== null ? Math.max(1, printable.xMax - printable.xMin) : 1
  const bedH = printable !== null ? Math.max(1, printable.yMax - printable.yMin) : 1
  const canvasW = plate !== null ? plate.w : bedW
  const canvasH = plate !== null ? plate.d : bedH
  const topAspect = `${canvasW} / ${canvasH}`

  const hasRelocTo = relocation?.to != null
  const hasCand =
    towerBox !== null && shiftOf([towerBox.xMin, towerBox.yMin], candidate) !== null

  const topLegend = (
    <ul className={s.legend}>
      <li>
        <i className={`${s.sw} ${s.swTower}`} aria-hidden="true" />
        {tr('compact.top.tower')}
      </li>
      <li>
        <i className={`${s.sw} ${s.swRod}`} aria-hidden="true" />
        {tr('compact.top.rodBand')}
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
        <i className={`${s.sw} ${s.swNozzleRing}`} aria-hidden="true" />
        {tr('compact.top.nozzleRing')}
      </li>
      <li>
        <i className={`${s.sw} ${s.swBodyRing}`} aria-hidden="true" />
        {tr('compact.top.bodyRing')}
      </li>
      <li>
        <i className={`${s.sw} ${s.swHit}`} aria-hidden="true" />
        {tr('compact.top.points')}
      </li>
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

  const sideLegend = (
    <ul className={s.legend}>
      <li>
        <i className={`${s.sw} ${s.swTower}`} aria-hidden="true" />
        {tr('compact.side.legendTower')}
      </li>
      <li>
        <i className={`${s.sw} ${s.swModel}`} aria-hidden="true" />
        {tr('compact.side.legendModel')}
      </li>
      <li>
        <i className={`${s.sw} ${s.swNozzle}`} aria-hidden="true" />
        {tr('compact.side.legendNozzle')}
      </li>
      <li>
        <i className={`${s.sw} ${s.swRodLine}`} aria-hidden="true" />
        {tr('compact.side.legendRod')}
      </li>
      <li>
        <i className={`${s.sw} ${s.swLidLine}`} aria-hidden="true" />
        {tr('compact.side.legendLid')}
      </li>
      <li>
        <i className={`${s.sw} ${s.swHit}`} aria-hidden="true" />
        {tr('compact.side.legendHit')}
      </li>
    </ul>
  )

  const compareLegend = (
    <ul className={s.legend}>
      <li>
        <i className={`${s.sw} ${s.swBarAllowed}`} aria-hidden="true" />
        {tr('compact.compare.legendAllowed')}
      </li>
      <li>
        <i className={`${s.sw} ${s.swBarOver}`} aria-hidden="true" />
        {tr('compact.compare.legendActual')}
      </li>
    </ul>
  )

  return (
    <div className={compact ? s.compactWrap : s.wrap} data-debug-id="report.compact.boards">
      <div className={s.grid}>
        <div className={s.slot} data-debug-id="report.compact.top">
          <ZoomFigure
            title={tr('compact.top.title')}
            legend={topLegend}
            pickPanel={false}
            zoomWidth={{
              width: `min(86vw, calc(78vh * ${(canvasW / canvasH).toFixed(4)}), 920px)`,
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
        <div className={s.slot} data-debug-id="report.compact.side">
          <ZoomFigure
            title={tr('compact.side.title')}
            legend={sideLegend}
            pickPanel
            zoomWidth={{ width: 'min(86vw, calc(78vh * 1.71), 960px)' }}
            aspect="400 / 234"
            renderView={(zoomed) => <CompactTowerSideView facts={facts} zoomed={zoomed} />}
          />
        </div>
        <div className={s.slot} data-debug-id="report.compact.compare">
          <ZoomFigure
            title={tr('compact.compare.title')}
            legend={compareLegend}
            pickPanel
            zoomWidth={{ width: 'min(86vw, 720px)' }}
            renderView={(zoomed) => <CompactTowerCompareView facts={facts} zoomed={zoomed} />}
          />
        </div>
      </div>
      {children}
    </div>
  )
}
