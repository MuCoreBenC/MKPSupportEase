/*
 * 一次性校准板（ease2-zoffset / ease1-precise）离线生成器。
 *
 * 几何走 tools/stl-svg 的 clean core（重叠三角面并集 → 干净轮廓，字不发糊）。
 * 可点格子**直接从 STL 真实轮廓切出**，不自造矩形：
 * - ease2-zoffset：s111 是「横杠 + 上下各 10 个圆角矩形齿」的梳齿板，
 *   横杠和 s112 底板是连好线、不可点的骨架；从 s111 真实轮廓把 20 个齿
 *   各自裁成 pad，位置/圆角/宽窄全跟 STL 一致，点一格只亮一格。
 * - ease1-precise：按 spec 的 11 横 + 9 竖线热区注入 mark（与刻线重合）。
 *
 * 用法：node scripts/gen-once-boards.mjs
 */
import { readFileSync, writeFileSync } from 'node:fs'
import { dirname, resolve, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { buildDoc } from '../tools/stl-svg/core/build.ts'
import { DEFAULTS } from '../tools/stl-svg/core/types.ts'
import { emitTs, mergeConfig } from '../tools/stl-svg/core/emit.ts'
import { parseStl, reorient } from '../tools/stl-svg/core/stl.ts'
import { appPaletteOf } from '../tools/stl-svg/appPalette.ts'

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const SRC = 'F:/工程文件/3D打印/[v2.0]A1MINI新型MKP组件全盘1026'
const legacy = JSON.parse(readFileSync('G:/project/mkp-adaptive-console/dist/calib/zoffset-calibration/zoffset-calibration.config.json', 'utf8'))

const jobs = [
  {
    name: 'ease2-zoffset',
    stl: `${SRC}/校准模型-ZOffset EASE2svg.stl`,
    spec: join(ROOT, 'scripts/calib/ease2-zoffset.spec.json'),
    out: join(ROOT, 'src/calib/ease2-zoffset.generated.ts'),
    hitRole: 'pad',
    cellMode: 'teeth',
  },
  {
    name: 'ease1-precise',
    stl: `${SRC}/校准模型-Precise EASE1svg.stl`,
    spec: join(ROOT, 'scripts/calib/ease1-precise.spec.json'),
    out: join(ROOT, 'src/calib/ease1-precise.generated.ts'),
    hitRole: 'mark',
    cellMode: 'xy-comb',
  },
]

const round = (v, d = 3) => Number(v.toFixed(d))

/** Sutherland-Hodgman：任意多边形 ∩ 凸矩形窗口（保留 STL 原有的圆角） */
function clipRect(poly, xmin, ymin, xmax, ymax) {
  const edges = [
    [([x]) => x >= xmin, ([ax, ay], [bx, by]) => [xmin, ay + (by - ay) * (xmin - ax) / (bx - ax)]],
    [([x]) => x <= xmax, ([ax, ay], [bx, by]) => [xmax, ay + (by - ay) * (xmax - ax) / (bx - ax)]],
    [([, y]) => y >= ymin, ([ax, ay], [bx, by]) => [ax + (bx - ax) * (ymin - ay) / (by - ay), ymin]],
    [([, y]) => y <= ymax, ([ax, ay], [bx, by]) => [ax + (bx - ax) * (ymax - ay) / (by - ay), ymax]],
  ]
  let cur = poly
  for (const [inside, intersect] of edges) {
    const out = []
    for (let i = 0; i < cur.length; i += 1) {
      const a = cur[i]
      const b = cur[(i + 1) % cur.length]
      const ia = inside(a)
      const ib = inside(b)
      if (ia && ib) out.push(b)
      else if (ia && !ib) out.push(intersect(a, b))
      else if (!ia && ib) {
        out.push(intersect(a, b))
        out.push(b)
      }
    }
    cur = out
    if (cur.length === 0) break
  }
  return cur
}

const shoelace = (l) =>
  Math.abs(l.reduce((s, p, k) => {
    const n = l[(k + 1) % l.length]
    return s + p[0] * n[1] - n[0] * p[1]
  }, 0) / 2)

/** 扫描线求多边形与水平/竖直线的相交区间 */
function intervalsAt(loop, fixed, axis) {
  const pts = []
  for (let i = 0; i < loop.length; i += 1) {
    const j = (i - 1 + loop.length) % loop.length
    const [xi, yi] = loop[i]
    const [xj, yj] = loop[j]
    const a = axis === 'x' ? yi : xi
    const b = axis === 'x' ? yj : xj
    if ((a > fixed) !== (b > fixed)) {
      const p = axis === 'x' ? xi : yi
      const q = axis === 'x' ? xj : yj
      pts.push(p + ((q - p) * (fixed - a)) / (b - a))
    }
  }
  pts.sort((a, b) => a - b)
  const out = []
  for (let i = 0; i + 1 < pts.length; i += 2) out.push([pts[i], pts[i + 1]])
  return out
}

/** 用裁出的顶点组一个 shape */
function shapeOfPts(id, role, pts, z, extra = {}) {
  const xs = pts.map((p) => p[0])
  const ys = pts.map((p) => p[1])
  const bbox = [
    round(Math.min(...xs)),
    round(Math.min(...ys)),
    round(Math.max(...xs)),
    round(Math.max(...ys)),
  ]
  return {
    id,
    role,
    loops: [pts],
    open: false,
    bbox,
    w: round(bbox[2] - bbox[0]),
    h: round(bbox[3] - bbox[1]),
    area: round(shoelace(pts)),
    z,
    points: pts.length,
    locked: true,
    calibrated: true,
    ...extra,
  }
}

/**
 * 把梳齿（横杠 + 上下各 10 个齿）拆成：
 * - 20 个 pad 齿（可点，位置/宽窄/圆角 100% 来自 STL，值按左右配 spec）
 * - 1 条中横杠（role 'bar'，不可点、与底板不同色，纯一条横线不含任何齿）
 */
function splitComb(comb, spec) {
  const loop = comb.loops[0]
  const [bx0, by0, bx1, by1] = comb.bbox
  const barY = (by0 + by1) / 2
  const yTop = by0 + (barY - by0) * 0.45
  const yBot = barY + (by1 - barY) * 0.55
  const topIntervals = intervalsAt(loop, yTop, 'x').filter(([a, b]) => b - a > 2)
  const gapX = (topIntervals[0][1] + topIntervals[1][0]) / 2
  const [barTop, barBottom] = intervalsAt(loop, gapX, 'y').find(([a, b]) => b - a > 1) ?? [barY - 3, barY + 3]

  const cells = []
  for (const g of (spec.hotspotGroups ?? []).filter((x) => x.kind === 'grid')) {
    const top = g.y0 > 15 // spec 的 y0 是 STL 坐标（翻转后上排 y0 更大）
    const ySample = top ? yTop : yBot
    const ymin = top ? by0 - 0.5 : barBottom
    const ymax = top ? barTop : by1 + 0.5
    const intervals = intervalsAt(loop, ySample, 'x').filter(([a, b]) => b - a > 2)
    intervals.forEach(([xa, xb], i) => {
      const value = g.values[i]
      if (value === undefined) return
      const pts = clipRect(loop, xa - 0.5, ymin, xb + 0.5, ymax)
      if (pts.length < 3) return
      cells.push(shapeOfPts(`${g.prefix}${i}`, 'pad', pts, comb.z, {
        axis: g.axis,
        value,
        label: g.labels?.[i] ?? (value > 0 ? `+${value.toFixed(1)}` : value.toFixed(1)),
      }))
    })
  }
  // 中横杠：扫描线量出的真实上下沿，x 覆盖整个梳齿（不含任何齿）
  const barPts = clipRect(loop, bx0 - 0.5, barTop, bx1 + 0.5, barBottom)
  const bar = barPts.length >= 3 ? shapeOfPts('bar_mid', 'bar', barPts, comb.z) : null
  return { cells, bar }
}

/**
 * 从 XY 板 s36 / s37 的真实 E 形梳齿轮廓切出 11 横 + 9 竖共 20 条可点线
 * 以及两条不可点的连接条（s36 左侧竖梁 bar_left、s37 底部横梁 bar_bottom）：
 * 每条齿的 delta 按中心坐标匹配 spec 的 lines 标定值。
 */
function linesFromXYComb(doc, spec, minX, maxY) {
  const s36 = doc.shapes.find((s) => s.id === 's36')
  const s37 = doc.shapes.find((s) => s.id === 's37')
  const specs = (spec.hotspotGroups ?? []).filter((g) => g.kind === 'lines')
  const out = []
  const bars = []
  const fmt = (v) => (v > 0 ? `+${v.toFixed(1)}` : v.toFixed(1))

  const matchSpec = (g, center, axis) => {
    let best = null
    let bestD = Infinity
    for (let i = 0; i < g.count; i += 1) {
      const stlPos = g.start + g.step * i
      const svgPos = axis === 'y' ? maxY - stlPos : stlPos - minX
      const d = Math.abs(svgPos - center)
      if (d < bestD) {
        bestD = d
        best = { id: `${g.prefix}${i}`, value: g.deltas[i], label: `${g.axis.toUpperCase()} ${fmt(g.deltas[i])}`, axis: g.axis }
      }
    }
    return bestD < 0.6 ? best : null
  }

  // s36：竖梁右侧 x=10.54，横齿从 10.54 伸到各自末端；在 x=12 扫出 11 条齿的 y 区间
  if (s36) {
    const loop = s36.loops[0]
    const barRight = 10.54
    const yIv = intervalsAt(loop, 12, 'y').filter(([a, b]) => b - a > 1)
    const g = specs.find((x) => x.horizontal)
    if (g) {
      yIv.forEach(([ya, yb], i) => {
        const pts = clipRect(loop, barRight, ya, s36.bbox[2] + 0.5, yb)
        if (pts.length < 3) return
        const xs = pts.map((p) => p[0])
        const ys = pts.map((p) => p[1])
        const bbox = [round(Math.min(...xs)), round(Math.min(...ys)), round(Math.max(...xs)), round(Math.max(...ys))]
        const m = matchSpec(g, (bbox[1] + bbox[3]) / 2, 'y')
        if (!m) return
        out.push({
          ...m,
          role: 'mark',
          loops: [pts],
          bbox,
          w: round(bbox[2] - bbox[0]),
          h: round(bbox[3] - bbox[1]),
          area: round(shoelace(pts)),
          z: s36.z,
          points: pts.length,
          locked: true,
          calibrated: true,
        })
      })
    }
    // 左侧竖梁：x=7.54..10.54 的纯竖梁，role 'bar'（不可点、与底板不同色）
    const spinePts = clipRect(loop, s36.bbox[0] - 0.5, s36.bbox[1] - 0.5, barRight, s36.bbox[3] + 0.5)
    if (spinePts.length >= 3) bars.push(shapeOfPts('bar_left', 'bar', spinePts, s36.z))
  }

  // s37：底梁上沿 y=48，竖齿从各自顶端伸到 48；在 y=44 扫出 9 条齿的 x 区间
  if (s37) {
    const loop = s37.loops[0]
    const barTop = 48
    const xIv = intervalsAt(loop, 44, 'x').filter(([a, b]) => b - a > 1)
    const g = specs.find((x) => !x.horizontal)
    if (g) {
      xIv.forEach(([xa, xb], i) => {
        const pts = clipRect(loop, xa, s37.bbox[1] - 0.5, xb, barTop)
        if (pts.length < 3) return
        const xs = pts.map((p) => p[0])
        const ys = pts.map((p) => p[1])
        const bbox = [round(Math.min(...xs)), round(Math.min(...ys)), round(Math.max(...xs)), round(Math.max(...ys))]
        const m = matchSpec(g, (bbox[0] + bbox[2]) / 2, 'x')
        if (!m) return
        out.push({
          ...m,
          role: 'mark',
          loops: [pts],
          bbox,
          w: round(bbox[2] - bbox[0]),
          h: round(bbox[3] - bbox[1]),
          area: round(shoelace(pts)),
          z: s37.z,
          points: pts.length,
          locked: true,
          calibrated: true,
        })
      })
    }
    // 底梁：y=48..51 的纯横梁，role 'bar'（不可点、与底板不同色）
    const beamPts = clipRect(loop, s37.bbox[0] - 0.5, barTop, s37.bbox[2] + 0.5, s37.bbox[3] + 0.5)
    if (beamPts.length >= 3) bars.push(shapeOfPts('bar_bottom', 'bar', beamPts, s37.z))
  }
  return { cells: out, bars }
}

for (const j of jobs) {
  const spec = JSON.parse(readFileSync(j.spec, 'utf8'))
  const buf = readFileSync(j.stl)
  const ab = buf.buffer.slice(buf.byteOffset, buf.byteOffset + buf.byteLength)

  // clean core 几何坐标基准：x_svg = x - minX，y_svg = maxY - y
  const parsed = parseStl(ab)
  reorient(parsed)
  const minX = parsed.bbox[0]
  const maxY = parsed.bbox[4]

  const cfg = mergeConfig(DEFAULTS, {
    geom: legacy.geom,
    group: legacy.group,
    hit: {
      ...DEFAULTS.hit,
      hitGrow: spec.hitGrow,
      hitShape: 'rect',
      selectMode: 'single',
      clickableRoles: [j.hitRole],
    },
    text: legacy.text,
    palette: '浅色',
  })
  const doc = buildDoc(ab, j.name, cfg)

  let hotspots = []
  if (j.cellMode === 'teeth') {
    // 按几何找凸起的梳齿（新 STL 里 id 从 s111 变成 s191，不能认死 id）
    const comb = doc.shapes.find(
      (s) => s.z > 0.1 && s.w > 80 && s.w < 130 && s.h > 15 && s.h < 25,
    )
    if (!comb) throw new Error(`${j.name}: 找不到梳齿底板`)
    const { cells, bar } = splitComb(comb, spec)
    cells.sort((a, b) => a.bbox[1] - b.bbox[1] || a.bbox[0] - b.bbox[0])
    cells.forEach((c, i) => { c.index = i })
    hotspots = cells
    // 去掉原来的整块梳齿，换成 20 个 pad + 1 条中横杠，避免悬停整块描边
    const at = doc.shapes.indexOf(comb)
    const added = bar ? [bar, ...cells] : [...cells]
    doc.shapes.splice(at < 0 ? doc.shapes.length : at, 1, ...added)
    // 外框 s0 默认隐藏（保留在列表里可再切显隐）
    const frame = doc.shapes.find((s) => s.id === 's0')
    if (frame) frame.hidden = true
  } else {
    const { cells, bars } = linesFromXYComb(doc, spec, minX, maxY)
    cells.sort((a, b) => a.bbox[1] - b.bbox[1] || a.bbox[0] - b.bbox[0])
    cells.forEach((c, i) => { c.index = i })
    hotspots = cells
    const added = [...cells, ...bars]
    const firstGlyph = doc.shapes.findIndex((s) => s.role === 'glyph')
    doc.shapes.splice(firstGlyph < 0 ? doc.shapes.length : firstGlyph, 0, ...added)
  }

  const themes = {
    浅色: appPaletteOf(j.name, false),
    深色: appPaletteOf(j.name, true),
  }
  const ts = emitTs(doc, cfg, themes)
  writeFileSync(j.out, ts, 'utf8')
  const roles = {}
  for (const s of doc.shapes) roles[s.role] = (roles[s.role] ?? 0) + 1
  console.log(
    j.name,
    'roles', JSON.stringify(roles),
    'hotspots', hotspots.length,
    'viewBox', JSON.stringify(doc.viewBox),
    'bytes', ts.length,
  )
}
