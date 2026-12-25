/**
 * 校准路径的纯逻辑：走法展开、线序、微调/镜像/吸附、导出（G-code / TOML / JSON）与导入解析。
 *
 * 与旧独立 HTML 编辑器（tools/calib-path-editor/index.html）的输出口径逐字一致：
 *   · G-code：空驶 / 抬笔 / 落笔按走法展开，同一进给速度只在变化时写一次 `G1 F…`
 *   · TOML：`strokes = [ { x1 = …, y1 = …, x2 = …, y2 = … }, … ]` 草稿
 *   · JSON：`{ origin, model, size, opt, lines }`
 * 坐标一律是 3MF 网格归零后的 STL 原始 mm（x 向右、y 向上）。
 */
import { round1, type SlotSet } from './modelSpec'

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
