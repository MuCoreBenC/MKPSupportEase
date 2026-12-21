/*
 * 无稀疏层碰撞图示 · 侧面高度剖视（面向普通用户的示意图）。
 *
 * 横向不按真实坐标，只分「塔 / 模型」两块；纵向是高度，画：
 *   床面基线、压缩后的塔块、模型块、降到塔顶的喷头、X 杆允许线、上盖净空线、
 *   允许上升与实际上升、会碰撞的层。坐标刻度只留 0 / 塔顶 / 模型顶。
 */
import type { CompactTowerCollisionFacts } from '../../api'
import { useT } from '../../i18n'
import { partKey } from './compactTower'
import s from './CompactTowerBoards.module.css'

export interface CompactTowerSideViewProps {
  facts: CompactTowerCollisionFacts
  zoomed?: boolean
}

const W = 400
const H = 234
const BASELINE = 194
const TOP_Y = 24
const AXIS_X = 48
const PLOT_L = 56
const PLOT_R = 390
const TOWER_L = 84
const TOWER_W = 52
const MODEL_L = 208
const MODEL_W = 88

export default function CompactTowerSideView({ facts }: CompactTowerSideViewProps) {
  const tr = useT()
  const c = facts.clearance
  const worst = facts.worst
  const towerTop = Math.max(0, facts.compactedTopZ)
  const modelTop = Math.max(0.1, facts.modelMaxZ)
  const rodZ = towerTop + c.rodHeight
  const lidZ = towerTop + c.lidHeight
  const baseTowerZ = worst.towerZ > 0 ? worst.towerZ : towerTop
  const actualRise = worst.maxRise ?? worst.allowedRise + worst.excess
  const allowedZ = baseTowerZ + worst.allowedRise
  const actualZ = baseTowerZ + actualRise
  const yMax = Math.max(1, modelTop, actualZ, rodZ, lidZ, allowedZ)
  const py = (z: number) => BASELINE - (Math.max(0, Math.min(z, yMax)) / yMax) * (BASELINE - TOP_Y)
  const partLabel = (() => {
    const k = partKey(worst.part)
    return k === null ? worst.part : tr(k)
  })()

  const towerY = py(towerTop)
  const modelY = py(modelTop)
  const allowedY = py(allowedZ)
  const actualY = py(actualZ)
  const rodY = py(rodZ)
  const lidY = py(lidZ)
  const nozzleX = TOWER_L + TOWER_W / 2

  const riseText = worst.maxRise !== undefined && worst.maxRise !== null
  const excessBandTop = Math.min(actualY, allowedY)
  const excessBandBottom = Math.max(actualY, allowedY)
  const nozzleTopY = Math.max(TOP_Y + 2, towerY - 12)
  const nozzleBodyY = Math.max(TOP_Y, nozzleTopY - 12)
  const nozzleArrowTop = Math.max(TOP_Y, nozzleBodyY - 12)
  const nozzleArrowTip = Math.max(TOP_Y + 1, nozzleBodyY - 1)

  return (
    <svg
      className={s.sideSvg}
      viewBox={`0 0 ${W} ${H}`}
      preserveAspectRatio="xMidYMid meet"
      role="img"
      aria-label={tr('compact.side.title')}
    >
      {/* 床面基线 */}
      <line className={s.sideBed} x1={32} y1={BASELINE} x2={PLOT_R + 4} y2={BASELINE} />
      <text className={s.sideAxisLabel} x={32} y={BASELINE + 14}>
        {tr('compact.side.bed')}
      </text>

      {/* 高度轴：只留 0 / 塔顶 / 模型顶三个刻度 */}
      <line className={s.sideAxis} x1={AXIS_X} y1={BASELINE} x2={AXIS_X} y2={TOP_Y} />
      {[
        { z: 0, text: '0' },
        { z: towerTop, text: towerTop.toFixed(1) },
        { z: modelTop, text: modelTop.toFixed(0) },
      ].map((tick, i) => (
        <g key={`t${i}`}>
          <line className={s.sideAxis} x1={AXIS_X - 3} y1={py(tick.z)} x2={AXIS_X} y2={py(tick.z)} />
          <text
            className={s.sideAxisLabel}
            x={AXIS_X - 5}
            y={py(tick.z) + 3}
            textAnchor="end"
          >
            {tick.text}
          </text>
        </g>
      ))}

      {/* 上盖净空线 */}
      <line className={s.sideLidLine} x1={PLOT_L} y1={lidY} x2={PLOT_R} y2={lidY} />
      <text className={s.sideLineLabel} x={PLOT_R} y={Math.max(TOP_Y - 2, lidY - 4)} textAnchor="end">
        {tr('compact.side.lidLine', { h: c.lidHeight.toFixed(0) })}
      </text>

      {/* X 杆允许高度线 */}
      <line className={s.sideRodLine} x1={PLOT_L} y1={rodY} x2={PLOT_R} y2={rodY} />
      <text className={s.sideLineLabelRod} x={PLOT_R} y={rodY - 4} textAnchor="end">
        {tr('compact.side.rodLine', { h: c.rodHeight.toFixed(0) })}
      </text>

      {/* 压缩塔块 */}
      <rect
        className={s.sideTower}
        x={TOWER_L}
        y={towerY}
        width={TOWER_W}
        height={Math.max(1, BASELINE - towerY)}
        rx={1.5}
      />
      <text
        className={s.sideMainLabel}
        x={TOWER_L + TOWER_W / 2}
        y={BASELINE + 14}
        textAnchor="middle"
      >
        {tr('compact.side.towerBlock', { h: towerTop.toFixed(1) })}
      </text>

      {/* 模型块 */}
      <rect
        className={s.sideModel}
        x={MODEL_L}
        y={modelY}
        width={MODEL_W}
        height={Math.max(1, BASELINE - modelY)}
        rx={1.5}
      />
      <text
        className={s.sideMainLabel}
        x={MODEL_L + MODEL_W / 2}
        y={Math.max(TOP_Y - 2, modelY - 6)}
        textAnchor="middle"
      >
        {tr('compact.side.modelBlock', { h: modelTop.toFixed(0) })}
      </text>

      {/* 模型上超出允许上升的那一段（红色） */}
      {worst.maxRise !== undefined &&
        worst.maxRise !== null &&
        actualRise > worst.allowedRise && (
          <rect
            className={s.sideHitBand}
            x={MODEL_L}
            y={excessBandTop}
            width={MODEL_W}
            height={Math.max(2, excessBandBottom - excessBandTop)}
          />
        )}

      {/* 允许上升线：只在塔与模型之间画一截 */}
      <line
        className={s.sideAllowedLine}
        x1={TOWER_L + TOWER_W}
        y1={allowedY}
        x2={MODEL_L}
        y2={allowedY}
      />
      <text
        className={s.sideSmallLabel}
        x={(TOWER_L + TOWER_W + MODEL_L) / 2}
        y={allowedY - 4}
        textAnchor="middle"
      >
        {tr('compact.side.allowedRise', { v: worst.allowedRise.toFixed(2) })}
      </text>

      {/* 实际高出标注（模型左侧竖线 + 右侧文字） */}
      {riseText && actualRise > worst.allowedRise && (
        <>
          <line
            className={s.sideActualLine}
            x1={MODEL_L - 6}
            y1={actualY}
            x2={MODEL_L - 6}
            y2={allowedY}
          />
          <line
            className={s.sideActualLine}
            x1={MODEL_L + MODEL_W}
            y1={(actualY + allowedY) / 2}
            x2={PLOT_R - 2}
            y2={(actualY + allowedY) / 2}
            strokeDasharray="2 2"
          />
          <text
            className={s.sideActualLabel}
            x={PLOT_R - 4}
            y={(actualY + allowedY) / 2 + 3}
            textAnchor="end"
          >
            {tr('compact.side.actualRise', { v: actualRise.toFixed(2) })}
          </text>
        </>
      )}

      {/* 碰撞层标注 */}
      <text className={s.sideHitLabel} x={MODEL_L + MODEL_W / 2} y={modelY + 14} textAnchor="middle">
        {tr('compact.side.collision', {
          layer: String(worst.layerIndex),
          part: partLabel,
        })}
      </text>

      {/* 喷头：降到塔顶高度打塔 */}
      <g>
        <line
          className={s.sideArrow}
          x1={nozzleX}
          y1={nozzleArrowTop}
          x2={nozzleX}
          y2={nozzleArrowTip}
        />
        <polygon
          className={s.sideArrowHead}
          points={`${nozzleX},${nozzleArrowTip + 2} ${nozzleX - 4},${nozzleArrowTip - 5} ${nozzleX + 4},${nozzleArrowTip - 5}`}
        />
        <polygon
          className={s.sideNozzle}
          points={`${nozzleX},${towerY} ${nozzleX - 9},${nozzleBodyY} ${nozzleX + 9},${nozzleBodyY}`}
        />
        <text
          className={s.sideNozzleLabel}
          x={TOWER_L - 6}
          y={Math.max(TOP_Y + 2, nozzleArrowTop - 5)}
          textAnchor="start"
        >
          {tr('compact.side.nozzle')}
        </text>
      </g>
    </svg>
  )
}
