/**
 * 校准路径的纯逻辑：走法展开、线序、微调/镜像/吸附、导出（G-code / TOML / JSON）与导入解析。
 *
 * 与旧独立 HTML 编辑器（tools/calib-path-editor/index.html）的输出口径逐字一致：
 *   · G-code：空驶 / 抬笔 / 落笔按走法展开，同一进给速度只在变化时写一次 `G1 F…`
 *   · TOML：`strokes = [ { x1 = …, y1 = …, x2 = …, y2 = … }, … ]` 草稿
 *   · JSON：`{ origin, model, size, opt, lines }`
 * 坐标一律是 3MF 网格归零后的 STL 原始 mm（x 向右、y 向上）。
 */
import { round1, type RectGlueSpec, type RingGridSpec, type SlotSet } from './modelSpec'

export interface Stroke {
  x1: number
  y1: number
  x2: number
  y2: number
}

export type WalkKind = 'ease' | 'legacy'
export type WalkMode = 'ease' | 'legacy' | 'both'
export type OrderMode = 'seq' | 'hfirst' | 'vfirst'

export interface WalkOpt {
  roundTrip: boolean
  rightAngle: boolean
  noDwell: boolean
  showPath: boolean
  strokeSpeed: number
  travelSpeed: number
  firstLayer: number
  strokeZ: number
  liftZ: number
  dwell: number
  order: OrderMode
  /** 相对每条标准线的垂直偏移列表（mm），有序；空 = 回退 roundTrip 单线来回。 */
  strokeOffsets: number[]
}

/** 默认 4 条平行胶线：间距 0.05mm，关于原线对称，原线本身留空。 */
export const DEFAULT_STROKE_OFFSETS = [-0.075, -0.025, 0.025, 0.075]
export const MAX_STROKE_OFFSETS = 16

export const DEFAULT_OPT: WalkOpt = {
  roundTrip: true,
  rightAngle: true,
  noDwell: true,
  showPath: true,
  strokeSpeed: 0,
  travelSpeed: 150,
  firstLayer: 0.2,
  strokeZ: 0,
  liftZ: 3,
  dwell: 3,
  order: 'seq',
  strokeOffsets: [...DEFAULT_STROKE_OFFSETS],
}

export type StepKind = 'travel' | 'up' | 'down' | 'glue' | 'slant' | 'dwell'

export interface WalkPoint {
  x: number
  y: number
  z?: number
}

export interface Step extends WalkPoint {
  k: StepKind
  from?: WalkPoint
}

export interface WalkSize {
  W: number
  H: number
}

export const lineLen = (l: Stroke): number => Math.hypot(l.x2 - l.x1, l.y2 - l.y1)
export const isHLine = (l: Stroke): boolean => Math.abs(l.y2 - l.y1) <= Math.abs(l.x2 - l.x1)

export function cloneStrokes(lines: Stroke[]): Stroke[] {
  return lines.map((l) => ({ x1: l.x1, y1: l.y1, x2: l.x2, y2: l.y2 }))
}

export function orderedLines(lines: Stroke[], order: OrderMode): Stroke[] {
  const L = lines.slice()
  if (order === 'hfirst') L.sort((a, b) => (isHLine(b) ? 1 : 0) - (isHLine(a) ? 1 : 0))
  if (order === 'vfirst') L.sort((a, b) => (isHLine(a) ? 1 : 0) - (isHLine(b) ? 1 : 0))
  return L
}

const round3 = (v: number): number => Math.round(v * 1000) / 1000

interface PassSeg {
  sx: number
  sy: number
  ex: number
  ey: number
}

/** 把一条标准线按偏移列表展开成有序趟次：偶数下标沿原线方向，奇数反向。 */
function offsetPasses(l: Stroke, offsets: number[]): PassSeg[] {
  const len = lineLen(l)
  const nx = len > 1e-9 ? (l.y2 - l.y1) / len : 0
  const ny = len > 1e-9 ? -(l.x2 - l.x1) / len : 0
  return offsets.map((o, i) => {
    const ax = round3(l.x1 + o * nx)
    const ay = round3(l.y1 + o * ny)
    const bx = round3(l.x2 + o * nx)
    const by = round3(l.y2 + o * ny)
    return i % 2 === 0
      ? { sx: ax, sy: ay, ex: bx, ey: by }
      : { sx: bx, sy: by, ex: ax, ey: ay }
  })
}

export function expandLine(
  l: Stroke,
  prevEnd: { x: number; y: number } | null,
  kind: WalkKind,
  opt: WalkOpt,
  size: WalkSize,
): Step[] {
  const gz = opt.firstLayer + opt.strokeZ
  const lz = opt.firstLayer + opt.liftZ
  const startFrom = prevEnd
    ? { x: prevEnd.x, y: prevEnd.y, z: lz }
    : { x: size.W + 2, y: size.H + 2, z: lz }
  if (kind === 'legacy') {
    const steps: Step[] = [{ k: 'travel', x: l.x1, y: l.y1, z: lz, from: startFrom }]
    steps.push({ k: 'up', x: l.x1, y: l.y1, z: lz, from: { x: l.x1, y: l.y1, z: startFrom.z } })
    steps.push({ k: 'slant', x: l.x2, y: l.y2, z: gz, from: { x: l.x1, y: l.y1, z: lz } })
    steps.push({ k: 'dwell', x: l.x2, y: l.y2, z: gz })
    steps.push({ k: 'up', x: l.x2, y: l.y2, z: lz, from: { x: l.x2, y: l.y2, z: gz } })
    return steps
  }
  const segs = opt.strokeOffsets.length ? offsetPasses(l, opt.strokeOffsets) : null
  if (segs) {
    const first = segs[0]
    const steps: Step[] = [{ k: 'travel', x: first.sx, y: first.sy, z: lz, from: startFrom }]
    if (opt.rightAngle) {
      steps.push({
        k: 'down',
        x: first.sx,
        y: first.sy,
        z: gz,
        from: { x: first.sx, y: first.sy, z: lz },
      })
      steps.push({
        k: 'glue',
        x: first.ex,
        y: first.ey,
        z: gz,
        from: { x: first.sx, y: first.sy, z: gz },
      })
    } else {
      steps.push({
        k: 'slant',
        x: first.ex,
        y: first.ey,
        z: gz,
        from: { x: first.sx, y: first.sy, z: lz },
      })
    }
    for (let i = 1; i < segs.length; i++) {
      const prev = segs[i - 1]
      const seg = segs[i]
      steps.push({
        k: 'glue',
        x: seg.sx,
        y: seg.sy,
        z: gz,
        from: { x: prev.ex, y: prev.ey, z: gz },
      })
      steps.push({
        k: 'glue',
        x: seg.ex,
        y: seg.ey,
        z: gz,
        from: { x: seg.sx, y: seg.sy, z: gz },
      })
    }
    const last = segs[segs.length - 1]
    steps.push({ k: 'up', x: last.ex, y: last.ey, z: lz, from: { x: last.ex, y: last.ey, z: gz } })
    return steps
  }
  const steps: Step[] = [{ k: 'travel', x: l.x1, y: l.y1, z: lz, from: startFrom }]
  if (opt.rightAngle) {
    steps.push({ k: 'down', x: l.x1, y: l.y1, z: gz, from: { x: l.x1, y: l.y1, z: lz } })
  }
  steps.push({ k: 'glue', x: l.x2, y: l.y2, z: gz, from: { x: l.x1, y: l.y1, z: gz } })
  if (opt.roundTrip) {
    steps.push({ k: 'glue', x: l.x1, y: l.y1, z: gz, from: { x: l.x2, y: l.y2, z: gz } })
  }
  const ex = opt.roundTrip ? l.x1 : l.x2
  const ey = opt.roundTrip ? l.y1 : l.y2
  steps.push({ k: 'up', x: ex, y: ey, z: lz, from: { x: ex, y: ey, z: gz } })
  return steps
}

function endOfLine(l: Stroke, opt: WalkOpt, kind: WalkKind): { x: number; y: number } {
  if (kind !== 'legacy' && opt.strokeOffsets.length) {
    const segs = offsetPasses(l, opt.strokeOffsets)
    const last = segs[segs.length - 1]
    return { x: last.ex, y: last.ey }
  }
  return kind !== 'legacy' && opt.roundTrip ? { x: l.x1, y: l.y1 } : { x: l.x2, y: l.y2 }
}

export function allSteps(
  lines: Stroke[],
  opt: WalkOpt,
  kind: WalkKind,
  size: WalkSize,
): Step[] {
  const L = orderedLines(lines, opt.order)
  const out: Step[] = []
  let prev: { x: number; y: number } | null = null
  for (const l of L) {
    out.push(...expandLine(l, prev, kind, opt, size))
    prev = endOfLine(l, opt, kind)
  }
  return out
}

export function activeKinds(mode: WalkMode): WalkKind[] {
  return mode === 'both' ? ['legacy', 'ease'] : [mode === 'legacy' ? 'legacy' : 'ease']
}

/* ---------------- 吸附 ---------------- */

export function nearestSlot(
  slots: Pick<SlotSet, 'slotY' | 'slotX'>,
  x: number,
  y: number,
  isH: boolean,
  thr = 1.2,
): { x: number; y: number } {
  const arr = isH ? slots.slotY : slots.slotX
  const cur = isH ? y : x
  if (!arr.length) return { x, y }
  let best = arr[0]
  for (const a of arr) if (Math.abs(a - cur) < Math.abs(best - cur)) best = a
  if (Math.abs(best - cur) > thr) return { x, y }
  return isH ? { x, y: best } : { x: best, y }
}

/** 把一条线的中线吸到最近槽（没有槽返回原样）。 */
export function snapStrokeToSlot(l: Stroke, slots: Pick<SlotSet, 'slotY' | 'slotX'>): Stroke {
  const isH = isHLine(l)
  const arr = isH ? slots.slotY : slots.slotX
  if (!arr.length) return l
  const cur = isH ? (l.y1 + l.y2) / 2 : (l.x1 + l.x2) / 2
  let best = arr[0]
  for (const a of arr) if (Math.abs(a - cur) < Math.abs(best - cur)) best = a
  const d = best - cur
  return isH
    ? { ...l, y1: round1(l.y1 + d), y2: round1(l.y2 + d) }
    : { ...l, x1: round1(l.x1 + d), x2: round1(l.x2 + d) }
}

/* ---------------- 导出 ---------------- */

const num3 = (v: number): string => {
  const s = v.toFixed(3).replace(/\.?0+$/, '')
  return s === '' || s === '-0' ? '0' : s
}

export function genGcode(
  lines: Stroke[],
  opt: WalkOpt,
  kind: WalkKind,
  board: string,
  size: WalkSize,
): string {
  const gz = opt.firstLayer + opt.strokeZ
  const lz = opt.firstLayer + opt.liftZ
  const fs = opt.strokeSpeed > 0 ? `G1 F${num3(opt.strokeSpeed * 60)}` : 'G1 F300'
  const ft = `G1 F${num3(opt.travelSpeed * 60)}`
  const out: string[] = [
    '; XY 偏移校准 · 可视化编辑器导出',
    `; 板=${board} · 坐标相对 STL 左下角 (mm)`,
    `; 走法=${kind === 'legacy' ? '原 XY（斜降·单程·等待）' : opt.strokeOffsets.length ? `新路径（直落·${opt.strokeOffsets.length} 趟偏移·无等待）` : '新路径（直落·来回·无等待）'} · ${lines.length} 条线`,
  ]
  let lastF: string | null = null
  const putF = (want: string): void => {
    if (want !== lastF) {
      out.push(want)
      lastF = want
    }
  }
  for (const s of allSteps(lines, opt, kind, size)) {
    if (s.k === 'travel') {
      putF(ft)
      out.push(`G1 X${num3(s.x)} Y${num3(s.y)}`)
    } else if (s.k === 'up') out.push(`G1 Z${num3(lz)}`)
    else if (s.k === 'down') {
      putF(fs)
      out.push(`G1 Z${num3(gz)}`)
    } else if (s.k === 'slant') {
      putF(fs)
      out.push(`G1 X${num3(s.x)} Y${num3(s.y)} Z${num3(gz)}`)
    } else if (s.k === 'glue') {
      putF(fs)
      out.push(`G1 X${num3(s.x)} Y${num3(s.y)}`)
    } else if (s.k === 'dwell') out.push(`G4 P${num3(opt.dwell * 1000)}`)
  }
  return out.join('\n')
}

export function genToml(lines: Stroke[], opt: WalkOpt, board: string): string {
  const L = orderedLines(lines, opt.order)
    .map(
      (l) =>
        `  { x1 = ${l.x1.toFixed(2)}, y1 = ${l.y1.toFixed(2)}, x2 = ${l.x2.toFixed(2)}, y2 = ${l.y2.toFixed(2)} },`,
    )
    .join('\n')
  return `# 线路清单草稿 · 板=${board} · 坐标 STL 原始 mm（相对模型左下角）
roundTrip = ${opt.roundTrip}
plungeRightAngle = ${opt.rightAngle}
strokeSpeedMmS = ${opt.strokeSpeed}
strokeZOffset = ${opt.strokeZ}
noDwell = ${opt.noDwell}
strokeOffsets = [${opt.strokeOffsets.map(num3).join(', ')}]
strokes = [
${L}
]`
}

export function genJson(lines: Stroke[], opt: WalkOpt, board: string, size: WalkSize): string {
  return JSON.stringify(
    { origin: 'STL 左下角', model: board, size: [size.W, size.H], opt, lines: orderedLines(lines, opt.order) },
    null,
    2,
  )
}

/* ---------------- 导入 ---------------- */

export function normStroke(o: unknown): Stroke | null {
  const a = (Array.isArray(o)
    ? { x1: o[0], y1: o[1], x2: o[2], y2: o[3] }
    : (o as Record<string, unknown>)) as Record<string, unknown> | null
  if (!a) return null
  const n = [a.x1, a.y1, a.x2, a.y2].map(Number)
  if (!n.every((v) => Number.isFinite(v))) return null
  return { x1: round1(n[0]), y1: round1(n[1]), x2: round1(n[2]), y2: round1(n[3]) }
}

export function parseGcodeStrokes(text: string): Stroke[] {
  const out: Stroke[] = []
  let x: number | null = null
  let y: number | null = null
  let z = 1e9
  let plunging = false
  let drawn = false
  let xs: number | null = null
  let ys: number | null = null
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.split(';')[0].trim()
    if (!/^G1\b/i.test(line)) continue
    const num = (k: string): number | null => {
      const m = line.match(new RegExp('\\b' + k + '(-?[\\d.]+)'))
      return m ? parseFloat(m[1]) : null
    }
    const nx = num('X')
    const ny = num('Y')
    const nz = num('Z')
    if (nx !== null) x = nx
    if (ny !== null) y = ny
    if (nz !== null) {
      if (nz < z - 1e-6) {
        plunging = true
        drawn = false
        xs = x
        ys = y
      } else if (nz > z + 1e-6) {
        plunging = false
        drawn = false
      }
      z = nz
    }
    if (
      plunging &&
      !drawn &&
      xs !== null &&
      ys !== null &&
      (nx !== null || ny !== null) &&
      x !== null &&
      y !== null &&
      (x !== xs || y !== ys)
    ) {
      out.push({ x1: round1(xs), y1: round1(ys), x2: round1(x), y2: round1(y) })
      drawn = true
    }
  }
  return out
}

export interface ImportResult {
  model?: string | null
  lines: Stroke[]
}

export function parseImportText(text: string): ImportResult {
  const t = (text || '').trim()
  if (!t) throw new Error('导入内容为空')
  const boardMatch = t.match(/板\s*=\s*([A-Za-z0-9_-]+)/)
  const boardKey = boardMatch ? boardMatch[1] : null
  if (t[0] === '{' || t[0] === '[') {
    let j: unknown
    try {
      j = JSON.parse(t)
    } catch (e) {
      throw new Error('JSON 解析失败：' + (e instanceof Error ? e.message : String(e)))
    }
    const rec = !Array.isArray(j) && j && typeof j === 'object' ? (j as Record<string, unknown>) : null
    const arr = Array.isArray(j)
      ? j
      : Array.isArray(rec?.lines)
        ? (rec.lines as unknown[])
        : Array.isArray(rec?.strokes)
          ? (rec.strokes as unknown[])
          : null
    if (arr) {
      const lines = arr.map(normStroke).filter((v): v is Stroke => v !== null)
      if (lines.length) {
        const model = typeof rec?.model === 'string' ? rec.model : boardKey
        return { model, lines }
      }
    }
    throw new Error('JSON 里没找到 lines / strokes')
  }
  if (/x1\s*=\s*-?[\d.]/.test(t)) {
    const L: Stroke[] = []
    for (const b of t.match(/\{[^{}]*\}/g) || []) {
      const g = (k: string): number => {
        const m = b.match(new RegExp('\\b' + k + '\\s*=\\s*(-?[\\d.]+)'))
        return m ? parseFloat(m[1]) : NaN
      }
      const l = normStroke({ x1: g('x1'), y1: g('y1'), x2: g('x2'), y2: g('y2') })
      if (l) L.push(l)
    }
    if (L.length) return { model: boardKey, lines: L }
  }
  const G = parseGcodeStrokes(t)
  if (G.length) return { model: boardKey, lines: G }
  throw new Error('识别不出：支持 JSON、TOML strokes 或本工具导出的 G-code')
}

/* ---------------- 圆环阵列（wPlane.005 9×9） ---------------- */

export type RingGrid = RingGridSpec

export interface PlannedRing {
  col: number
  row: number
  baseX: number
  baseY: number
  offsetX: number
  offsetY: number
  /** 胶圈圆心 = 基中心 + 偏移 */
  cx: number
  cy: number
  /** 圆上起点（朝向前后相邻环中心中点） */
  sx: number
  sy: number
}

const dist2 = (a: PlannedRing, b: PlannedRing): number => {
  const dx = a.cx - b.cx
  const dy = a.cy - b.cy
  return dx * dx + dy * dy
}

const distRing = (a: PlannedRing, b: PlannedRing): number => Math.sqrt(dist2(a, b))

function ringOrderIndices(rings: PlannedRing[], grid: RingGrid): number[] {
  const cols = grid.columns
  const rows = grid.rows
  const n = rings.length
  if (grid.order === 'row') return Array.from({ length: n }, (_, i) => i)
  if (grid.order === 'col') {
    const out: number[] = []
    for (let col = 0; col < cols; col++) {
      for (let row = 0; row < rows; row++) out.push(row * cols + col)
    }
    return out
  }
  const startIdx = grid.start === 'center' ? Math.floor(rows / 2) * cols + Math.floor(cols / 2) : 0
  const visited = new Array<boolean>(n).fill(false)
  const order: number[] = []
  let cur = Math.min(startIdx, Math.max(0, n - 1))
  visited[cur] = true
  order.push(cur)
  while (order.length < n) {
    let best: number | null = null
    let bestD = Infinity
    for (let i = 0; i < n; i++) {
      if (visited[i]) continue
      const d = dist2(rings[cur], rings[i])
      if (d < bestD) {
        bestD = d
        best = i
      }
    }
    if (best === null) break
    visited[best] = true
    order.push(best)
    cur = best
  }
  let improved = true
  let guard = 0
  while (improved && guard < 200) {
    improved = false
    guard++
    for (let i = 1; i < Math.max(1, n - 1); i++) {
      for (let j = i + 1; j < n; j++) {
        const a = order[i - 1]
        const b = order[i]
        const c = order[j]
        const next = j + 1 < n ? order[j + 1] : null
        const old = distRing(rings[a], rings[b]) + (next === null ? 0 : distRing(rings[c], rings[next]))
        const nw = distRing(rings[a], rings[c]) + (next === null ? 0 : distRing(rings[b], rings[next]))
        if (nw + 1e-9 < old) {
          const seg = order.slice(i, j + 1).reverse()
          order.splice(i, seg.length, ...seg)
          improved = true
        }
      }
    }
  }
  return order
}

/** 与后处理 `plan_ring_grid` 同一套算法：基中心、偏移、顺序、圆上起点。 */
export function planRingGrid(grid: RingGrid): PlannedRing[] {
  const cols = grid.columns
  const rows = grid.rows
  const midC = (cols - 1) / 2
  const midR = (rows - 1) / 2
  const rings: PlannedRing[] = []
  for (let row = 0; row < rows; row++) {
    for (let col = 0; col < cols; col++) {
      const baseX = grid.centerX + (col - midC) * grid.spacing
      const baseY = grid.centerY + (row - midR) * grid.spacing
      const offsetX = (col - midC) * grid.offsetStepX
      const offsetY = (row - midR) * grid.offsetStepY
      rings.push({
        col,
        row,
        baseX,
        baseY,
        offsetX,
        offsetY,
        cx: baseX + offsetX,
        cy: baseY + offsetY,
        sx: 0,
        sy: 0,
      })
    }
  }
  const order = ringOrderIndices(rings, grid)
  const n = order.length
  const planned: PlannedRing[] = []
  for (let pos = 0; pos < n; pos++) {
    const idx = order[pos]
    const ring = { ...rings[idx] }
    const prev = pos > 0 ? order[pos - 1] : null
    const next = pos + 1 < n ? order[pos + 1] : null
    let tx = 0
    let ty = 0
    let hasTarget = false
    if (prev !== null && next !== null) {
      tx = (rings[prev].cx + rings[next].cx) / 2
      ty = (rings[prev].cy + rings[next].cy) / 2
      hasTarget = true
    } else if (next !== null) {
      tx = rings[next].cx
      ty = rings[next].cy
      hasTarget = true
    } else if (prev !== null) {
      tx = rings[prev].cx
      ty = rings[prev].cy
      hasTarget = true
    }
    let dx = hasTarget ? tx - ring.cx : 1
    let dy = hasTarget ? ty - ring.cy : 0
    let len = Math.sqrt(dx * dx + dy * dy)
    if (len < 1e-9) {
      const fb = next ?? prev
      if (fb !== null) {
        dx = rings[fb].cx - ring.cx
        dy = rings[fb].cy - ring.cy
        len = Math.sqrt(dx * dx + dy * dy)
      }
    }
    if (len < 1e-9) {
      dx = 1
      dy = 0
      len = 1
    }
    ring.sx = ring.cx + (grid.radius * dx) / len
    ring.sy = ring.cy + (grid.radius * dy) / len
    planned.push(ring)
  }
  return planned
}

/** 圆环外圈闭合折线点：起点 + `segments` 段（最后一点回到起点）。 */
export function ringCirclePoints(ring: PlannedRing, radius: number, segments: number): Array<[number, number]> {
  const startAngle = Math.atan2(ring.sy - ring.cy, ring.sx - ring.cx)
  const pts: Array<[number, number]> = [[ring.sx, ring.sy]]
  for (let k = 1; k < segments; k++) {
    const a = startAngle + (Math.PI * 2 * k) / segments
    pts.push([ring.cx + radius * Math.cos(a), ring.cy + radius * Math.sin(a)])
  }
  pts.push([ring.sx, ring.sy])
  return pts
}

/**
 * 单环涂胶轨迹点（与 Rust `ring_glue_points` 逐位同算法）：
 * - `fillGap <= 0` 或 `fillGap >= radius`：只画闭合外圈（回到起点）；
 * - 其余：先画一圈精确 `radius` 的闭合外圈，再从 `radius - fillGap` 向内连续螺线收进圆心，
 *   相邻圈径向间距 = `fillGap`，最后一点为圆心 `(cx, cy)`。
 */
export function ringGluePoints(
  ring: PlannedRing,
  radius: number,
  segments: number,
  fillGap: number,
): Array<[number, number]> {
  const startAngle = Math.atan2(ring.sy - ring.cy, ring.sx - ring.cx)
  const pts = ringCirclePoints(ring, radius, segments)
  const rInner = radius - fillGap
  if (fillGap > 0 && rInner > 1e-9) {
    const turnsInner = rInner / fillGap
    const nSteps = Math.max(1, Math.ceil(turnsInner * segments))
    for (let k = 1; k < nSteps; k++) {
      const t = k / nSteps
      const rK = rInner * (1 - t)
      const a = startAngle + Math.PI * 2 * turnsInner * t
      pts.push([ring.cx + rK * Math.cos(a), ring.cy + rK * Math.sin(a)])
    }
    pts.push([ring.cx, ring.cy])
  }
  return pts
}

/** 最短顺序下相邻环之间的空驶总长（mm，预览/测试用）。 */
export function ringTravelDistance(rings: PlannedRing[]): number {
  let total = 0
  for (let i = 1; i < rings.length; i++) {
    total += Math.hypot(rings[i].sx - rings[i - 1].sx, rings[i].sy - rings[i - 1].sy)
  }
  return total
}

/** 把圆环阵列展开成与线条同一套 Step（travel/down/glue/up），供 SVG / 3D / 播放使用。 */
export function expandRingSteps(rings: PlannedRing[], grid: RingGrid, opt: WalkOpt, size: WalkSize): Step[] {
  const gz = opt.firstLayer + opt.strokeZ
  const lz = opt.firstLayer + opt.liftZ
  const out: Step[] = []
  let prev: { x: number; y: number } | null = null
  for (const ring of rings) {
    const startFrom = prev
      ? { x: prev.x, y: prev.y, z: lz }
      : { x: size.W + 2, y: size.H + 2, z: lz }
    out.push({ k: 'travel', x: ring.sx, y: ring.sy, z: lz, from: startFrom })
    const pts = ringGluePoints(ring, grid.radius, grid.segments, grid.fillGap)
    if (opt.rightAngle) {
      out.push({ k: 'down', x: ring.sx, y: ring.sy, z: gz, from: { x: ring.sx, y: ring.sy, z: lz } })
      let from: WalkPoint = { x: ring.sx, y: ring.sy, z: gz }
      for (const [px, py] of pts.slice(1)) {
        out.push({ k: 'glue', x: px, y: py, z: gz, from })
        from = { x: px, y: py, z: gz }
      }
    } else {
      let from: WalkPoint = { x: ring.sx, y: ring.sy, z: lz }
      pts.slice(1).forEach(([px, py], i) => {
        out.push({ k: i === 0 ? 'slant' : 'glue', x: px, y: py, z: gz, from })
        from = { x: px, y: py, z: gz }
      })
    }
    const lastPt = pts[pts.length - 1]
    if (!opt.noDwell) out.push({ k: 'dwell', x: lastPt[0], y: lastPt[1], z: gz })
    out.push({
      k: 'up',
      x: lastPt[0],
      y: lastPt[1],
      z: lz,
      from: { x: lastPt[0], y: lastPt[1], z: gz },
    })
    prev = { x: lastPt[0], y: lastPt[1] }
  }
  return out
}

export function genRingGcode(
  rings: PlannedRing[],
  grid: RingGrid,
  opt: WalkOpt,
  board: string,
  size: WalkSize,
): string {
  const fs = opt.strokeSpeed > 0 ? `G1 F${num3(opt.strokeSpeed * 60)}` : 'G1 F300'
  const ft = `G1 F${num3(opt.travelSpeed * 60)}`
  const out: string[] = [
    '; XY 偏移校准 · 圆环阵列导出',
    `; 板=${board} · 坐标相对 STL 左下角 (mm)`,
    `; 圆环 ${grid.columns}×${grid.rows} · 间距 ${num3(grid.spacing)} · 半径 ${num3(grid.radius)} · 填充间距 ${num3(grid.fillGap)} · 偏移步距 (${num3(grid.offsetStepX)}, ${num3(grid.offsetStepY)}) · ${rings.length} 环`,
  ]
  let lastF: string | null = null
  const putF = (want: string): void => {
    if (want !== lastF) {
      out.push(want)
      lastF = want
    }
  }
  for (const s of expandRingSteps(rings, grid, opt, size)) {
    if (s.k === 'travel') {
      putF(ft)
      out.push(`G1 X${num3(s.x)} Y${num3(s.y)}`)
    } else if (s.k === 'up') out.push(`G1 Z${num3(s.z ?? 0)}`)
    else if (s.k === 'down') {
      putF(fs)
      out.push(`G1 Z${num3(s.z ?? 0)}`)
    } else if (s.k === 'slant') {
      putF(fs)
      out.push(`G1 X${num3(s.x)} Y${num3(s.y)} Z${num3(s.z ?? 0)}`)
    } else if (s.k === 'glue') {
      putF(fs)
      out.push(`G1 X${num3(s.x)} Y${num3(s.y)}`)
    } else if (s.k === 'dwell') out.push(`G4 P${num3(opt.dwell * 1000)}`)
  }
  return out.join('\n')
}

export function genRingToml(grid: RingGrid, board: string): string {
  return `# 圆环阵列草稿 · 板=${board} · 坐标 STL 原始 mm（相对模型左下角）
roundTrip = true
plungeRightAngle = true
noDwell = true
[boards.ringGrid]
centerX = ${grid.centerX}
centerY = ${grid.centerY}
columns = ${grid.columns}
rows = ${grid.rows}
spacing = ${grid.spacing}
radius = ${grid.radius}
fillGap = ${grid.fillGap}
offsetStepX = ${grid.offsetStepX}
offsetStepY = ${grid.offsetStepY}
segments = ${grid.segments}
order = "${grid.order}"
start = "${grid.start}"`
}

export function genRingJson(rings: PlannedRing[], grid: RingGrid, opt: WalkOpt, board: string, size: WalkSize): string {
  return JSON.stringify(
    { origin: 'STL 左下角', model: board, size: [size.W, size.H], opt, ringGrid: grid, rings },
    null,
    2,
  )
}

/* ---------------- 矩形涂胶（第 7 盘 xrect） ---------------- */

/**
 * 单个矩形的局部轨迹模板（相对矩形左下角 0,0）：内圈 → 外圈 → 45° 之字填充。
 * 只生成一份，按各矩形位置平移复用；不在每个矩形上重复生成。
 */
export interface RectGlueTemplate {
  /** 模板外框宽高（= 路径外框，给定尺寸本身） */
  w: number
  h: number
  /** 内圈闭环（右上 → 左上 → 左下 → 右下 → 右上，局部坐标） */
  inner: Array<[number, number]>
  /** 外圈闭环（同起点顺序，局部坐标） */
  outer: Array<[number, number]>
  /** 45° 之字填充连续折线（局部坐标） */
  fill: Array<[number, number]>
  /** 单个模板的轨迹总长 */
  pathLen: number
}

/** 一个矩形在板上的摆放（仅位置/外框，轨迹共用同一份模板）。 */
export interface PlannedRect {
  index: number
  x0: number
  y0: number
  x1: number
  y1: number
  cx: number
  cy: number
  /** 最右预留槽位：占位显示但不生成涂胶路径（0.2 精度的最右一格）。 */
  reserved: boolean
}

export interface RectGluePlan {
  /** 只生成一份的矩形模板 */
  template: RectGlueTemplate
  /** 按起点/间距复用的全部摆放 */
  rects: PlannedRect[]
}

/** 矩形内 45° 之字填充：斜线 y−x=c 逐条交替方向，边界处短接成连续蛇形。 */
function rectZigzagPoints(
  x0: number,
  y0: number,
  x1: number,
  y1: number,
  step: number,
): Array<[number, number]> {
  if (!(x1 - x0 > 1e-6 && y1 - y0 > 1e-6 && step > 1e-6)) return []
  const cMin = y0 - x1
  const cMax = y1 - x0
  const eps = 1e-9
  const cs: number[] = []
  for (let c = cMin + step * 0.5; c < cMax - eps; c += step) cs.push(c)
  const pts: Array<[number, number]> = []
  for (let k = 0; k < cs.length; k++) {
    const c = cs[k]
    const ax = Math.max(x0, y0 - c)
    const ay = ax + c
    const bx = Math.min(x1, y1 - c)
    const by = bx + c
    if (bx - ax <= 1e-6) continue
    const a: [number, number] = [round3(ax), round3(ay)]
    const b: [number, number] = [round3(bx), round3(by)]
    const s = k % 2 === 0 ? a : b
    const e = k % 2 === 0 ? b : a
    const last = pts[pts.length - 1]
    if (!last || Math.hypot(last[0] - s[0], last[1] - s[1]) > 1e-6) pts.push(s)
    pts.push(e)
  }
  return pts
}

const round4 = (v: number): number => Math.round(v * 10000) / 10000

/** 生成唯一一份矩形轨迹模板（相对左下角 0,0；内圈/填充相对外框内缩）。 */
export function buildRectGlueTemplate(spec: RectGlueSpec): RectGlueTemplate {
  const w = round4(spec.rectW)
  const h = round4(spec.rectH)
  const li = round4(spec.loopInset)
  const ix1 = round4(w - li)
  const iy1 = round4(h - li)
  const inner: Array<[number, number]> =
    ix1 - li > 1e-6 && iy1 - li > 1e-6
      ? [
          [ix1, iy1],
          [li, iy1],
          [li, li],
          [ix1, li],
          [ix1, iy1],
        ]
      : []
  const outer: Array<[number, number]> = [
    [w, h],
    [0, h],
    [0, 0],
    [w, 0],
    [w, h],
  ]
  const fi = round4(spec.fillInset)
  const fill = rectZigzagPoints(
    fi,
    fi,
    round4(w - fi),
    round4(h - fi),
    spec.fillStep,
  )
  let pathLen = 0
  for (const pts of [inner, outer, fill]) {
    for (let i = 1; i < pts.length; i++) {
      pathLen += Math.hypot(pts[i][0] - pts[i - 1][0], pts[i][1] - pts[i - 1][1])
    }
  }
  return { w, h, inner, outer, fill, pathLen }
}

/** 模板下全部非空子路径（内圈 → 外圈 → 填充，局部坐标）。 */
export function rectGlueSubpaths(template: RectGlueTemplate): Array<Array<[number, number]>> {
  return [template.inner, template.outer, template.fill].filter((p) => p.length >= 2)
}

/**
 * 按参数生成模板一次 + 各矩形摆放位置（后续绘制/导出都只平移模板）。
 * `centerX` 是**中位锚点 / 中间矩形左缘**（对齐中间垫块中心，按参照 STL：
 * 左缘落在中位上）；`centerY` 是矩形中心 Y。左右按 `(i - centerIdx) × (pitch + offsetStep)`
 * 展开左缘，因此改变 `offsetStep` 不会挪动中间那颗锚点，左右对称依次错开。
 */
export function planRectGlue(spec: RectGlueSpec): RectGluePlan {
  const template = buildRectGlueTemplate(spec)
  const count = Math.max(0, Math.floor(spec.count))
  const rects: PlannedRect[] = []
  const centerIdx = (count - 1) / 2
  const spacing = spec.pitch + spec.offsetStep
  for (let i = 0; i < count; i++) {
    const x0 = round4(spec.centerX + (i - centerIdx) * spacing)
    const y0 = round4(spec.centerY - template.h / 2)
    const x1 = round4(x0 + template.w)
    const y1 = round4(y0 + template.h)
    const cx = round4(x0 + template.w / 2)
    const cy = round4(y0 + template.h / 2)
    rects.push({
      index: i,
      x0,
      y0,
      x1,
      y1,
      cx,
      cy,
      reserved: spec.reserveRight && i === count - 1,
    })
  }
  return { template, rects }
}

export function rectGlueActiveRects(rects: PlannedRect[]): PlannedRect[] {
  return rects.filter((r) => !r.reserved)
}

export function rectGlueLength(plan: RectGluePlan): number {
  return plan.template.pathLen * rectGlueActiveRects(plan.rects).length
}

export interface RectGlueBounds {
  minX: number
  minY: number
  maxX: number
  maxY: number
}

/** 各矩形外框总范围（空表返回 0）。 */
export function rectGlueBounds(rects: PlannedRect[]): RectGlueBounds {
  if (!rects.length) return { minX: 0, minY: 0, maxX: 0, maxY: 0 }
  return {
    minX: Math.min(...rects.map((r) => r.x0)),
    minY: Math.min(...rects.map((r) => r.y0)),
    maxX: Math.max(...rects.map((r) => r.x1)),
    maxY: Math.max(...rects.map((r) => r.y1)),
  }
}

/** 把矩形涂胶轨迹展开成与线条/圆环同一套 Step（travel/down/glue/up）；每个矩形复用同一份模板并平移。 */
export function expandRectGlueSteps(
  plan: RectGluePlan,
  opt: WalkOpt,
  size: WalkSize,
): Step[] {
  const gz = opt.firstLayer + opt.strokeZ
  const lz = opt.firstLayer + opt.liftZ
  const lanes = rectGlueSubpaths(plan.template)
  const out: Step[] = []
  let prev: { x: number; y: number } | null = null
  for (const rect of plan.rects) {
    if (rect.reserved) continue
    const dx = rect.x0
    const dy = rect.y0
    for (const localPts of lanes) {
      if (localPts.length < 2) continue
      const at = (i: number): [number, number] => [
        dx + localPts[i][0],
        dy + localPts[i][1],
      ]
      const start = at(0)
      const startFrom = prev
        ? { x: prev.x, y: prev.y, z: lz }
        : { x: size.W + 2, y: size.H + 2, z: lz }
      out.push({ k: 'travel', x: start[0], y: start[1], z: lz, from: startFrom })
      if (opt.rightAngle) {
        out.push({
          k: 'down',
          x: start[0],
          y: start[1],
          z: gz,
          from: { x: start[0], y: start[1], z: lz },
        })
        let from: WalkPoint = { x: start[0], y: start[1], z: gz }
        for (let i = 1; i < localPts.length; i++) {
          const [px, py] = at(i)
          out.push({ k: 'glue', x: px, y: py, z: gz, from })
          from = { x: px, y: py, z: gz }
        }
      } else {
        let from: WalkPoint = { x: start[0], y: start[1], z: lz }
        for (let i = 1; i < localPts.length; i++) {
          const [px, py] = at(i)
          out.push({ k: i === 1 ? 'slant' : 'glue', x: px, y: py, z: gz, from })
          from = { x: px, y: py, z: gz }
        }
      }
      const lastPt = at(localPts.length - 1)
      if (!opt.noDwell) out.push({ k: 'dwell', x: lastPt[0], y: lastPt[1], z: gz })
      out.push({
        k: 'up',
        x: lastPt[0],
        y: lastPt[1],
        z: lz,
        from: { x: lastPt[0], y: lastPt[1], z: gz },
      })
      prev = { x: lastPt[0], y: lastPt[1] }
    }
  }
  return out
}

export function genRectGlueGcode(
  plan: RectGluePlan,
  spec: RectGlueSpec,
  opt: WalkOpt,
  board: string,
  size: WalkSize,
): string {
  const fs = opt.strokeSpeed > 0 ? `G1 F${num3(opt.strokeSpeed * 60)}` : 'G1 F300'
  const ft = `G1 F${num3(opt.travelSpeed * 60)}`
  const active = rectGlueActiveRects(plan.rects)
  const b = rectGlueBounds(active)
  const reserved = plan.rects.length - active.length
  const out: string[] = [
    '; 矩形涂胶 · 双周圈 + 45° 之字填充导出',
    `; 板=${board} · 坐标相对 STL 左下角 (mm)`,
    `; 槽位 ${plan.rects.length} 格（预留 ${reserved} 格）· 实际涂胶 ${active.length} 个 · 精度 ${num3(spec.offsetStep)} mm · 路径外框 ${num3(spec.rectW)} × ${num3(spec.rectH)} · 中间对齐 (${num3(spec.centerX)}, ${num3(spec.centerY)}) · 中心距 ${num3(spec.pitch + spec.offsetStep)} · 范围 X[${num3(b.minX)}, ${num3(b.maxX)}] Y[${num3(b.minY)}, ${num3(b.maxY)}]`,
  ]
  let lastF: string | null = null
  const putF = (want: string): void => {
    if (want !== lastF) {
      out.push(want)
      lastF = want
    }
  }
  for (const s of expandRectGlueSteps(plan, opt, size)) {
    if (s.k === 'travel') {
      putF(ft)
      out.push(`G1 X${num3(s.x)} Y${num3(s.y)}`)
    } else if (s.k === 'up') out.push(`G1 Z${num3(s.z ?? 0)}`)
    else if (s.k === 'down') {
      putF(fs)
      out.push(`G1 Z${num3(s.z ?? 0)}`)
    } else if (s.k === 'slant') {
      putF(fs)
      out.push(`G1 X${num3(s.x)} Y${num3(s.y)} Z${num3(s.z ?? 0)}`)
    } else if (s.k === 'glue') {
      putF(fs)
      out.push(`G1 X${num3(s.x)} Y${num3(s.y)}`)
    } else if (s.k === 'dwell') out.push(`G4 P${num3(opt.dwell * 1000)}`)
  }
  return out.join('\n')
}

export function genRectGlueToml(spec: RectGlueSpec, board: string): string {
  return `# 矩形涂胶草稿 · 板=${board} · 坐标 STL 原始 mm（相对模型左下角）
[boards.rectGlue]
rectW = ${spec.rectW}
rectH = ${spec.rectH}
count = ${spec.count}
centerX = ${spec.centerX}
centerY = ${spec.centerY}
pitch = ${spec.pitch}
offsetStep = ${spec.offsetStep}
reserveRight = ${spec.reserveRight ? 'true' : 'false'}
loopInset = ${spec.loopInset}
fillInset = ${spec.fillInset}
fillStep = ${spec.fillStep}`
}

export function genRectGlueJson(
  plan: RectGluePlan,
  spec: RectGlueSpec,
  opt: WalkOpt,
  board: string,
  size: WalkSize,
): string {
  return JSON.stringify(
    {
      origin: 'STL 左下角',
      model: board,
      size: [size.W, size.H],
      opt,
      rectGlue: spec,
      activeCount: rectGlueActiveRects(plan.rects).length,
      rects: plan.rects.map((r) => ({
        index: r.index + 1,
        x0: r.x0,
        y0: r.y0,
        x1: r.x1,
        y1: r.y1,
        cx: r.cx,
        cy: r.cy,
        reserved: r.reserved,
        fillPoints: plan.template.fill.length,
      })),
    },
    null,
    2,
  )
}
