#!/usr/bin/env node
/**
 * 生成 9×9 圆环 XY 校准板的静态板面数据 `src/calib/xy-ring.generated.ts`。
 *
 * 输入：仓库资产里的多合一 3MF（`presets/assets/models/Calibration_Combined.3mf`，
 * 内含 `校准模型-wPlane.005.stl` 盘）与规格 `scripts/calib/xy-ring.spec.json`。
 * 只读 3MF / spec，输出确定性的 TypeScript（重跑字节一致）。
 *
 * 坐标口径：模型物理坐标 X 右为正、Y 上为正；SVG 屏幕坐标 Y 向下（svgY = maxY - modelY）。
 * 每个热区带 `dx` / `dy`（该环相对最中间环的 X / Y 偏移 mm：中心环 0，其余 ±0.2 每格）。
 */
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { unzipSync } from 'fflate'

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const SPEC_PATH = path.join(ROOT, 'scripts/calib/xy-ring.spec.json')
const OUT_PATH = path.join(ROOT, 'src/calib/xy-ring.generated.ts')
const spec = JSON.parse(fs.readFileSync(SPEC_PATH, 'utf8'))

const decodeXml = (s) =>
  s
    .replace(/&quot;/g, '"')
    .replace(/&apos;/g, "'")
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&amp;/g, '&')

const attrsOf = (tag) => {
  const out = {}
  for (const m of tag.matchAll(/([\w:.-]+)\s*=\s*"([^"]*)"/g)) out[m[1]] = decodeXml(m[2])
  return out
}

const r3 = (v) => {
  const n = Math.round(v * 1000) / 1000
  return Object.is(n, -0) ? 0 : n
}

const fmtNum = (v) => String(r3(v))

function parseMesh(xml) {
  const verts = []
  for (const m of xml.matchAll(/<vertex\b[^>]*>/g)) {
    const a = attrsOf(m[0])
    verts.push([Number(a.x), Number(a.y), Number(a.z)])
  }
  const tris = []
  for (const m of xml.matchAll(/<triangle\b[^>]*>/g)) {
    const a = attrsOf(m[0])
    tris.push([Number(a.v1), Number(a.v2), Number(a.v3)])
  }
  return { verts, tris }
}

/** 一组同高水平三角形的边界闭环（2D，按出现顺序） */
function boundaryLoops(verts, tris) {
  const edgeCount = new Map()
  const addEdge = (u, v) => {
    const a = Math.min(u, v)
    const b = Math.max(u, v)
    const key = `${a}_${b}`
    const e = edgeCount.get(key)
    if (e) e.count++
    else edgeCount.set(key, { count: 1, u, v })
  }
  for (const [v1, v2, v3] of tris) {
    addEdge(v1, v2)
    addEdge(v2, v3)
    addEdge(v3, v1)
  }
  const adj = new Map()
  for (const e of edgeCount.values()) {
    if (e.count % 2 !== 1) continue
    if (!adj.has(e.u)) adj.set(e.u, [])
    if (!adj.has(e.v)) adj.set(e.v, [])
    adj.get(e.u).push(e.v)
    adj.get(e.v).push(e.u)
  }
  const used = new Set()
  const loops = []
  const starts = [...adj.keys()].sort((a, b) => a - b)
  for (const start of starts) {
    if (used.has(start)) continue
    const loopIdx = []
    let cur = start
    let prev = -1
    for (let guard = 0; guard < 100000; guard++) {
      used.add(cur)
      loopIdx.push(cur)
      const neighbors = (adj.get(cur) ?? []).filter((n) => n !== prev)
      if (neighbors.length === 0) break
      // 优先走还没走过的边；只有回到起点时才闭合
      let next = neighbors.find((n) => n === start && loopIdx.length > 2)
      if (next === undefined) next = neighbors.find((n) => !used.has(n))
      if (next === undefined) next = neighbors[0]
      prev = cur
      cur = next
      if (cur === start) break
    }
    if (loopIdx.length >= 3) loops.push(loopIdx.map((i) => verts[i]))
  }
  return loops
}

function loadWPlaneMesh(zip) {
  const dec = new TextDecoder('utf-8')
  const readText = (rel) => {
    const key = Object.keys(zip).find((k) => k.toLowerCase() === rel.toLowerCase())
    return key ? dec.decode(zip[key]) : null
  }
  const modelXml = readText('3D/3dmodel.model')
  const cfgXml = readText('Metadata/model_settings.config')
  if (!modelXml || !cfgXml) throw new Error('3MF 缺 3dmodel.model 或 model_settings.config')

  let modelObjId = null
  for (const m of cfgXml.matchAll(/<object\b[^>]*>([\s\S]*?)<\/object>/g)) {
    const tag = m[0].match(/<object\b[^>]*>/)[0]
    const id = attrsOf(tag).id
    const inner = m[1]
    let name = ''
    for (const mm of inner.matchAll(/<metadata\b[^>]*>/g)) {
      const a = attrsOf(mm[0])
      if (a.key === 'name') name = a.value ?? ''
    }
    if (name === spec.plateObjectName) modelObjId = id
  }
  if (!modelObjId) throw new Error(`model_settings.config 里找不到对象 ${spec.plateObjectName}`)

  let comp = null
  for (const m of modelXml.matchAll(/<object\b[^>]*>[\s\S]*?<\/object>/g)) {
    const tag = m[0].match(/<object\b[^>]*>/)[0]
    if (attrsOf(tag).id !== modelObjId) continue
    const cm = m[0].match(/<component\b[^>]*>/)
    if (cm) comp = attrsOf(cm[0])
  }
  if (!comp) throw new Error(`找不到对象 ${modelObjId} 的 component`)
  const objId = comp.objectid
  const compPath = (comp['p:path'] ?? comp.path ?? '').replace(/^\/+/, '')
  const meshXml = readText(compPath) ?? readText(`3D/Objects/object_${objId}.model`)
  if (!meshXml) throw new Error(`找不到网格文件 ${compPath || objId}`)
  return parseMesh(meshXml)
}

const assetPath = path.resolve(ROOT, spec.asset)
const zip = unzipSync(new Uint8Array(fs.readFileSync(assetPath)))
const { verts, tris } = loadWPlaneMesh(zip)

let minX = Infinity
let minY = Infinity
let maxX = -Infinity
let maxY = -Infinity
for (const [x, y] of verts) {
  minX = Math.min(minX, x)
  minY = Math.min(minY, y)
  maxX = Math.max(maxX, x)
  maxY = Math.max(maxY, y)
}
const W = maxX - minX
const H = maxY - minY

/* 水平三角形按 z 分层：0 = 底板底、1 = 底板顶、2 = 圆片底、3 = 圆片顶 */
const layers = new Map()
for (const t of tris) {
  const z1 = verts[t[0]][2]
  const z2 = verts[t[1]][2]
  const z3 = verts[t[2]][2]
  if (Math.abs(z1 - z2) < 1e-4 && Math.abs(z2 - z3) < 1e-4) {
    const key = z1.toFixed(3)
    if (!layers.has(key)) layers.set(key, { z: z1, tris: [] })
    layers.get(key).tris.push(t)
  }
}
const levels = [...layers.values()].sort((a, b) => a.z - b.z)
if (levels.length < 4) {
  throw new Error(`wPlane 水平层数不对（期望 ≥4，实得 ${levels.length}）：${levels.map((l) => l.z).join(', ')}`)
}
const plateTopTris = levels[1].tris
const discBottomTris = levels[2].tris

const plateLoops = boundaryLoops(verts, plateTopTris)
if (plateLoops.length !== 1) throw new Error(`底板外轮廓应是 1 条闭环，实得 ${plateLoops.length}`)
const discLoops = boundaryLoops(verts, discBottomTris)
const expectCount = spec.columns * spec.rows
if (discLoops.length !== expectCount) {
  throw new Error(`圆片轮廓数应是 ${expectCount}，实得 ${discLoops.length}`)
}

/* 圆片中心（物理坐标）与网格列/行：col 0 = 最左（dx 最小），row 0 = 最下（dy 最小） */
const rawDiscs = discLoops.map((loop) => {
  const cx = loop.reduce((s, p) => s + p[0], 0) / loop.length
  const cy = loop.reduce((s, p) => s + p[1], 0) / loop.length
  return { loop, cx, cy }
})
const minCx = Math.min(...rawDiscs.map((d) => d.cx))
const minCy = Math.min(...rawDiscs.map((d) => d.cy))

const discs = rawDiscs.map((d) => {
  const col = Math.round((d.cx - minCx) / spec.spacing)
  const row = Math.round((d.cy - minCy) / spec.spacing)
  const dx = Number(((col - (spec.columns - 1) / 2) * spec.offsetStepX).toFixed(2))
  const dy = Number(((row - (spec.rows - 1) / 2) * spec.offsetStepY).toFixed(2))
  return { ...d, col, row, dx, dy }
})
discs.sort((a, b) => (a.row - b.row) || (a.col - b.col))

const signed1 = (v) => (Math.abs(v) < 1e-9 ? '0.0' : `${v > 0 ? '+' : '-'}${Math.abs(v).toFixed(1)}`)

const ringPaths = discs.map((d) => {
  const id = `r${d.row}c${d.col}`
  const label = `X ${signed1(d.dx)} · Y ${signed1(d.dy)}`
  const svgPts = d.loop.map(([x, y]) => [r3(x - minX), r3(maxY - y)])
  const dStr = svgPts.map(([x, y], i) => `${i === 0 ? 'M' : 'L'}${fmtNum(x)} ${fmtNum(y)}`).join('') + 'Z'
  const xs = svgPts.map((p) => p[0])
  const ys = svgPts.map((p) => p[1])
  const bbox = [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)].map(r3)
  return {
    id,
    label,
    d: dStr,
    bbox,
    center: [r3((bbox[0] + bbox[2]) / 2), r3((bbox[1] + bbox[3]) / 2)],
    dx: d.dx,
    dy: d.dy,
    col: d.col,
    row: d.row,
  }
})

const plateSvgPts = plateLoops[0].map(([x, y]) => [r3(x - minX), r3(maxY - y)])
const plateD = plateSvgPts.map(([x, y], i) => `${i === 0 ? 'M' : 'L'}${fmtNum(x)} ${fmtNum(y)}`).join('') + 'Z'

const out = `/* 由 scripts/gen-xy-ring-board.mjs 生成，勿手改。重跑：node scripts/gen-xy-ring-board.mjs */
export interface CalibPath {
  role: 'plate' | 'pad' | 'mark' | 'bar' | 'glyph'
  id: string
  value?: number
  label?: string
  rule?: 'nonzero'
  hidden?: boolean
  axis?: 'x' | 'y'
  hit: boolean
  d: string
}

export interface CalibText {
  id: string
  text: string
  x: number
  y: number
  fontSize: number
  anchor: 'start' | 'middle' | 'end'
  rotate?: number
  textLength?: number
  hit: boolean
}

export const MODEL = ${JSON.stringify(spec.model)}
export const VIEW_BOX: [number, number, number, number] = [0, 0, ${r3(W)}, ${r3(H)}]
export const UNIT = 'mm'
export const FONT_FAMILY = 'system-ui, "Microsoft YaHei", sans-serif'
export const FONT_WEIGHT = 400

export const PATHS: CalibPath[] = [
  { role: 'plate', id: 'plate', hit: false, d: '${plateD}' },
${ringPaths.map((r) => `  { role: 'pad', id: '${r.id}', label: '${r.label}', hit: true, d: '${r.d}' },`).join('\n')}
]

export const TEXTS: CalibText[] = []

/** dx/dy = 该圆环相对最中间环的 X / Y 偏移（mm，X 右为正、Y 上为正；中心环为 0） */
export const HOTSPOTS = [
${ringPaths.map((r, i) => `  { id: '${r.id}', role: 'pad', label: '${r.label}', index: ${i}, col: ${r.col}, row: ${r.row}, dx: ${r.dx}, dy: ${r.dy}, bbox: [${r.bbox.join(', ')}], center: [${r.center.join(', ')}] },`).join('\n')}
] as const

/** 命中层：矩形 = 热区 bbox 四边各外扩 HIT_GROW（5mm 间距、4mm 圆片下 0.4 不互相覆盖） */
export const HIT_GROW = ${spec.hitGrow}
export const HIT_SHAPE = 'rect'
export const SELECT_MODE = 'single'

export const THEMES: Record<string, Record<string, string>> = {
  '浅色': {
    '--calib-bg': '#fbfcfd',
    '--calib-plate-fill': '#e6e6e6',
    '--calib-plate-stroke': '#c6c6c8',
    '--calib-plate-width': '0.2',
    '--calib-pad-fill': '#f7f7f7',
    '--calib-pad-stroke': '#c6c6c6',
    '--calib-pad-width': '0.18',
    '--calib-mark-fill': '#f7f7f7',
    '--calib-mark-stroke': '#c6c6c6',
    '--calib-mark-width': '0.18',
    '--calib-glyph-fill': '#3a3a3c',
    '--calib-glyph-stroke': '#00000000',
    '--calib-glyph-width': '0',
    '--calib-sel-fill': '#3a3a3a',
    '--calib-sel-stroke': '#3a3a3a',
    '--calib-sel-width': '0.18',
  },
  '深色': {
    '--calib-bg': '#1c1c1e',
    '--calib-plate-fill': '#262626',
    '--calib-plate-stroke': '#3a3a3c',
    '--calib-plate-width': '0.2',
    '--calib-pad-fill': '#4a4a4e',
    '--calib-pad-stroke': '#6e6e73',
    '--calib-pad-width': '0.18',
    '--calib-mark-fill': '#4a4a4e',
    '--calib-mark-stroke': '#6e6e73',
    '--calib-mark-width': '0.18',
    '--calib-glyph-fill': '#c7c7cc',
    '--calib-glyph-stroke': '#00000000',
    '--calib-glyph-width': '0',
    '--calib-sel-fill': '#5e5e5e',
    '--calib-sel-stroke': '#9c9c9c',
    '--calib-sel-width': '0.18',
  },
}

export const ACTIVE_THEME = '浅色'
export const THEME = THEMES[ACTIVE_THEME]
`

fs.writeFileSync(OUT_PATH, out, 'utf8')
console.log(`✓ 已生成 ${path.relative(ROOT, OUT_PATH)}：${W.toFixed(3)}×${H.toFixed(3)}，${ringPaths.length} 个圆环热区`)
