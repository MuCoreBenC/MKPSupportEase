/**
 * 顶视 SVG 画布：分层实体底图、刻度槽参考、走法叠加、可编辑线条与端点手柄。
 * 坐标 = 网格归零后的 mm（x 向右、y 向上），SVG 的 y 轴翻转为 `H - y`。
 */
import { useMemo, type PointerEvent as ReactPointerEvent, type RefObject } from 'react'
import type { PlateModel } from './mesh3mf'
import type { BoardLayers, StlDiscOutline } from './boardGeo'
import {
  lineLen,
  rectGlueSubpaths,
  ringGluePoints,
  type RectGluePlan,
  type PlannedRing,
  type RingGrid,
  type Step,
  type Stroke,
  type WalkKind,
} from './strokes'
import p from '../CalibPathPage.module.css'

export interface WalkRunView {
  kind: WalkKind
  steps: Step[]
}

export interface SlotView {
  slotY: number[]
  slotX: number[]
  h: { y: number; x1: number; x2: number }[]
  v: { x: number; y1: number; y2: number }[]
}

export interface CalibTopSvgProps {
  plate: PlateModel
  layers: BoardLayers
  lines: Stroke[]
  /** 圆环板：规划后的圆环（顺序即访问顺序）与圆环参数 */
  rings?: PlannedRing[]
  ringGrid?: RingGrid | null
  /** 圆环板：从 3MF 网格提取的真实 STL 圆片轮廓与圆心（对照用） */
  stlDiscs?: StlDiscOutline[]
  /** 矩形涂胶板：一份轨迹模板 + 各矩形摆放（范围框与轨迹全按模板平移复用） */
  rectPlan?: RectGluePlan | null
  showRectRange?: boolean
  showStlDiscs?: boolean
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
  rings,
  ringGrid,
  stlDiscs,
  rectPlan,
  showRectRange = true,
  showStlDiscs = true,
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
  const ringPathDs = useMemo(() => {
    if (!rings || !ringGrid) return []
    return rings.map((r) => {
      const pts = ringGluePoints(r, ringGrid.radius, ringGrid.segments, ringGrid.fillGap)
      return (
        pts.map((p, i) => `${i === 0 ? 'M' : 'L'}${p[0].toFixed(3)} ${(H - p[1]).toFixed(3)}`).join('') +
        'Z'
      )
    })
  }, [rings, ringGrid, H])
  const rectRects = rectPlan?.rects ?? []
  const rectLanes = useMemo(
    () => (rectPlan ? rectGlueSubpaths(rectPlan.template) : []),
    [rectPlan],
  )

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
            {slots.h.map((l, i) => (
              <line key={'sy' + i} x1={l.x1} y1={H - l.y} x2={l.x2} y2={H - l.y} />
            ))}
            {slots.v.map((l, i) => (
              <line key={'sx' + i} x1={l.x} y1={H - l.y1} x2={l.x} y2={H - l.y2} />
            ))}
          </g>
          <g fill="var(--cp-slot)" fontSize={0.9} pointerEvents="none">
            {slots.h.map((l, i) => (
              <text key={'st' + i} x={l.x1 - 0.4} y={H - l.y + 0.3} textAnchor="end">
                S{i + 1}
              </text>
            ))}
            {slots.v.map((l, i) => (
              <text key={'tt' + i} x={l.x} y={H - l.y1 - 0.4} textAnchor="middle">
                T{i + 1}
              </text>
            ))}
          </g>
        </>
      )}

      {/* STL 圆片真实位置（从 3MF 网格提的外轮廓 + 圆心点），叠在涂胶路径下面做对照 */}
      {stlDiscs && stlDiscs.length > 0 && showStlDiscs && (
        <g pointerEvents="none">
          {stlDiscs.map((d) => (
            <path
              key={d.id}
              d={d.d}
              fill="var(--cp-stl-fill)"
              stroke="var(--cp-stl-disc)"
              strokeWidth={0.22}
              strokeLinejoin="round"
            />
          ))}
          {stlDiscs.map((d) => (
            <circle key={`c-${d.id}`} cx={d.cx} cy={H - d.cy} r={0.2} fill="var(--cp-stl-disc)" />
          ))}
        </g>
      )}

      {/* 矩形涂胶：半透明涂胶范围 + 参考轮廓（= 路径外框本身，不按线宽放大/内缩） */}
      {rectPlan && rectRects.length > 0 && (
        <g pointerEvents="none">
          {rectRects.map((r) => {
            const rx = r.x0
            const ry = r.y0
            const rw = r.x1 - r.x0
            const rh = r.y1 - r.y0
            return (
              <g key={`rect-range-${r.index}`}>
                {showRectRange && (
                  <rect
                    x={rx}
                    y={H - (ry + rh)}
                    width={rw}
                    height={rh}
                    fill={r.reserved ? 'none' : 'var(--cp-stl-fill)'}
                    stroke="var(--cp-stl-disc)"
                    strokeOpacity={r.reserved ? 0.55 : 0.45}
                    strokeWidth={0.08}
                    strokeDasharray={r.reserved ? '0.55 0.4' : undefined}
                  />
                )}
                {showStlDiscs && (
                  <rect
                    x={rx}
                    y={H - (ry + rh)}
                    width={rw}
                    height={rh}
                    fill="none"
                    stroke="var(--cp-stl-disc)"
                    strokeWidth={0.14}
                    strokeDasharray={r.reserved ? '0.35 0.3' : '0.7 0.45'}
                    opacity={0.9}
                  />
                )}
              </g>
            )
          })}
        </g>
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
              if (!rings && !rectPlan && (s.k === 'glue' || s.k === 'slant')) {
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

      {/* 矩形涂胶完整轨迹：唯一一份模板（内圈 → 外圈 → 45° 之字填充）按各矩形左下角平移复用 */}
      {rectPlan && rectRects.length > 0 && (
        <g pointerEvents="none" fill="none">
          {rectRects
            .filter((r) => !r.reserved)
            .map((r) => (
              <g
                key={`rect-path-${r.index}`}
                transform={`translate(${r.x0.toFixed(4)} ${(H - r.y0).toFixed(4)}) scale(1 -1)`}
              >
                {rectLanes.map((pts, k) => {
                  const d =
                    pts.map((pt, i) => `${i === 0 ? 'M' : 'L'}${pt[0].toFixed(3)} ${pt[1].toFixed(3)}`).join('')
                  return (
                    <path
                      key={k}
                      d={d}
                      stroke="var(--cp-ease)"
                      strokeWidth={k === 0 ? 0.16 : 0.2}
                      strokeLinejoin="round"
                      strokeLinecap="round"
                      opacity={0.95}
                    />
                  )
                })}
              </g>
            ))}
          {rectRects.length <= 40 &&
            rectRects.map((r) => (
              <text
                key={`rect-label-${r.index}`}
                x={r.cx}
                y={H - r.y1 - 0.75}
                fill={r.reserved ? 'var(--cp-stl-disc)' : 'var(--cp-sel)'}
                fontSize={1.6}
                fontWeight={600}
                textAnchor="middle"
              >
                {r.reserved ? `${r.index + 1}预` : r.index + 1}
              </text>
            ))}
        </g>
      )}

      {rings && ringGrid && (
        <g pointerEvents="none">
          {rings.map((r, i) => (
            <g key={`ring-${r.col}-${r.row}`}>
              {/* 完整涂胶轨迹（外圈 + 内部螺线填充）画成一条 path，不画 down/up 的垂直段 */}
              <path
                d={ringPathDs[i]}
                fill="none"
                stroke="var(--cp-ease)"
                strokeWidth={0.2}
                strokeLinejoin="round"
                strokeLinecap="round"
                opacity={0.95}
              />
              {rings.length <= 100 && (
                <text
                  x={r.cx}
                  y={H - r.cy - ringGrid.radius - 0.75}
                  fill="var(--cp-sel)"
                  fontSize={0.65}
                  textAnchor="middle"
                >
                  {i + 1}
                </text>
              )}
            </g>
          ))}
        </g>
      )}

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
