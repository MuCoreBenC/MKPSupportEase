/**
 * 顶视 SVG 画布：分层实体底图、刻度槽参考、走法叠加、可编辑线条与端点手柄。
 * 坐标 = 网格归零后的 mm（x 向右、y 向上），SVG 的 y 轴翻转为 `H - y`。
 */
import type { PointerEvent as ReactPointerEvent, RefObject } from 'react'
import type { PlateModel } from './mesh3mf'
import type { BoardLayers } from './boardGeo'
import { lineLen, type Step, type Stroke, type WalkKind } from './strokes'
import p from '../CalibPathPage.module.css'

export interface WalkRunView {
  kind: WalkKind
  steps: Step[]
}

export interface SlotView {
  slotY: number[]
  slotX: number[]
  hx: [number, number]
  vy: [number, number]
}

export interface CalibTopSvgProps {
  plate: PlateModel
  layers: BoardLayers
  lines: Stroke[]
  sel: Set<number>
  slots: SlotView
  showGrid: boolean
  showSlot: boolean
  showBase: boolean
  showTeeth: boolean
  showPath: boolean
  both: boolean
  moveMode: boolean
  runs: WalkRunView[]
  playHead: { x: number; y: number; z?: number } | null
  box: { x0: number; y0: number; x1: number; y1: number } | null
  svgRef: RefObject<SVGSVGElement>
  onPointerDown: (e: ReactPointerEvent<SVGSVGElement>) => void
  onPointerMove: (e: ReactPointerEvent<SVGSVGElement>) => void
  onPointerUp: (e: ReactPointerEvent<SVGSVGElement>) => void
}

const PAD = 3

export default function CalibTopSvg({
  plate,
  layers,
  lines,
  sel,
  slots,
  showGrid,
  showSlot,
  showBase,
  showTeeth,
  showPath,
  both,
  moveMode,
  runs,
  playHead,
  box,
  svgRef,
  onPointerDown,
  onPointerMove,
  onPointerUp,
}: CalibTopSvgProps) {
  const W = plate.W
  const H = plate.H
  const gridN = Math.ceil(W)
  const gridM = Math.ceil(H)

  return (
    <svg
      id="calib-board"
      ref={svgRef}
      className={p.board}
      viewBox={`${-PAD} ${-PAD} ${W + 2 * PAD} ${H + 2 * PAD}`}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onPointerCancel={onPointerUp}
    >
      {showGrid && (
        <g stroke="var(--cp-grid)" strokeWidth={0.06} pointerEvents="none">
          {Array.from({ length: gridN + 1 }, (_, x) => (
            <line key={'gx' + x} x1={x} y1={0} x2={x} y2={H} />
          ))}
          {Array.from({ length: gridM + 1 }, (_, y) => (
            <line key={'gy' + y} x1={0} y1={y} x2={W} y2={y} />
          ))}
        </g>
      )}

      {/* 水平顶面按 z 分层着色（低 = 底灰，最高 = 刻度齿） */}
      {layers.zs.map((z, i) => {
        const isTop = i === layers.zs.length - 1
        if (isTop ? !showTeeth : !showBase) return null
        const tris = layers.layers.get(z)
        if (!tris || !tris.length) return null
        const frac = layers.zs.length > 1 ? i / (layers.zs.length - 1) : 1
        const col = isTop
          ? 'var(--cp-board-teeth)'
          : frac > 0.5
            ? 'var(--cp-board-plate)'
            : 'var(--cp-board-base)'
        const edge = isTop ? 'var(--cp-board-edge)' : col
        const d = tris
          .map(
            (t) =>
              `M${t[0][0].toFixed(2)} ${(H - t[0][1]).toFixed(2)}L${t[1][0].toFixed(2)} ${(H - t[1][1]).toFixed(2)}L${t[2][0].toFixed(2)} ${(H - t[2][1]).toFixed(2)}Z`,
          )
          .join('')
        return (
          <path
            key={'layer' + z}
            d={d}
            fill={col}
            stroke={edge}
            strokeWidth={0.04}
            strokeOpacity={0.6}
            pointerEvents="none"
          />
        )
      })}

      {showSlot && (
        <>
          <g
            stroke="var(--cp-slot)"
            strokeWidth={0.12}
            strokeDasharray="0.6 0.4"
            opacity={0.85}
            pointerEvents="none"
          >
            {slots.slotY.map((y, i) => (
              <line key={'sy' + i} x1={slots.hx[0]} y1={H - y} x2={slots.hx[1]} y2={H - y} />
            ))}
            {slots.slotX.map((x, i) => (
              <line key={'sx' + i} x1={x} y1={H - slots.vy[0]} x2={x} y2={H - slots.vy[1]} />
            ))}
          </g>
          <g fill="var(--cp-slot)" fontSize={0.9} pointerEvents="none">
            {slots.slotY.map((y, i) => (
              <text key={'st' + i} x={slots.hx[0] - 0.4} y={H - y + 0.3} textAnchor="end">
                S{i + 1}
              </text>
            ))}
            {slots.slotX.map((x, i) => (
              <text key={'tt' + i} x={x} y={H - slots.vy[0] - 0.4} textAnchor="middle">
                T{i + 1}
              </text>
            ))}
          </g>
        </>
      )}

      {/* 走法叠加（空驶虚线 + 涂胶/斜降实线） */}
      {showPath &&
        runs.map((run) => (
          <g key={'run-' + run.kind} fill="none" opacity={both ? 0.78 : 0.62} pointerEvents="none">
            {run.steps.map((s, i) => {
              if (!s.from) return null
              const col = run.kind === 'legacy' ? 'var(--cp-legacy)' : 'var(--cp-ease)'
              const sw = both ? 0.22 : 0.2
              if (s.k === 'travel') {
                return (
                  <line
                    key={'p' + i}
                    x1={s.from.x}
                    y1={H - s.from.y}
                    x2={s.x}
                    y2={H - s.y}
                    stroke="var(--cp-travel)"
                    strokeWidth={sw}
                    strokeDasharray="0.6 0.5"
                  />
                )
              }
              if (s.k === 'glue' || s.k === 'slant') {
                return (
                  <line
                    key={'p' + i}
                    x1={s.from.x}
                    y1={H - s.from.y}
                    x2={s.x}
                    y2={H - s.y}
                    stroke={col}
                    strokeWidth={sw * 1.5}
                  />
                )
              }
              return null
            })}
          </g>
        ))}

      {box && (
        <rect
          x={box.x0}
          y={H - box.y1}
          width={Math.max(0, box.x1 - box.x0)}
          height={Math.max(0, box.y1 - box.y0)}
          fill="var(--accent-soft)"
          stroke="var(--accent)"
          strokeWidth={0.12}
          strokeDasharray="0.6 0.4"
          pointerEvents="none"
        />
      )}

      {/* 可编辑线 + 两端手柄 */}
      {lines.map((l, i) => {
        const isSel = sel.has(i)
        return (
          <g key={'l' + i}>
            <line
              x1={l.x1}
              y1={H - l.y1}
              x2={l.x2}
              y2={H - l.y2}
              stroke={isSel ? 'var(--cp-sel)' : 'var(--cp-ease)'}
              strokeWidth={isSel ? 0.46 : 0.34}
              strokeLinecap="round"
              pointerEvents="none"
            />
            {(['a', 'b'] as const).map((k) => {
              const x = k === 'a' ? l.x1 : l.x2
              const y = k === 'a' ? l.y1 : l.y2
              return (
                <circle
                  key={k}
                  className={moveMode ? `${p.node} ${p.nodeMove}` : p.node}
                  cx={x}
                  cy={H - y}
                  r={isSel ? 0.55 : 0.36}
                  fill={isSel ? 'var(--cp-sel)' : 'var(--surface-solid)'}
                  stroke={isSel ? 'var(--cp-sel)' : 'var(--cp-ease)'}
                  strokeWidth={0.1}
                  data-i={i}
                  data-end={k}
                />
              )
            })}
            {isSel && sel.size <= 3 && (
              <text
                x={(l.x1 + l.x2) / 2}
                y={H - (l.y1 + l.y2) / 2 - 0.5}
                fill="var(--cp-sel)"
                fontSize={0.85}
                textAnchor="middle"
                pointerEvents="none"
              >
                {'#' + (i + 1)} ({l.x1.toFixed(2)},{l.y1.toFixed(2)})→({l.x2.toFixed(2)},
                {l.y2.toFixed(2)}) 长{lineLen(l).toFixed(2)}
              </text>
            )}
          </g>
        )
      })}

      {playHead && (
        <circle
          cx={playHead.x}
          cy={H - playHead.y}
          r={1.1}
          fill="var(--cp-ease)"
          stroke="#fff"
          strokeWidth={0.25}
          pointerEvents="none"
        />
      )}
    </svg>
  )
}
