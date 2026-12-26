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
    cellMode: 'lines',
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

/**
 * 从 s111 梳齿的真实轮廓裁出上下各 10 个齿（pad）：
 * 扫描线量出每个齿的真实 x 区间与横杠的真实 y 上下沿，
 * 窗口只包住齿本身、不碰横杠，于是位置、宽窄、圆角 100% 来自 STL，
 * 值按从左到右配 spec 的 values。
 */
function teethFromComb(comb, spec) {
  const loop = comb.loops[0]
  const [bx0, by0, bx1, by1] = comb.bbox
  const barY = (by0 + by1) / 2
  // 上排与下排各找一条穿过齿的扫描线
  const yTop = by0 + (barY - by0) * 0.45
  const yBot = barY + (by1 - barY) * 0.55
  const topIntervals = intervalsAt(loop, yTop, 'x').filter(([a, b]) => b - a > 2)
  const gapX = (topIntervals[0][1] + topIntervals[1][0]) / 2
  const [barTop, barBottom] = intervalsAt(loop, gapX, 'y').find(([a, b]) => b - a > 1) ?? [barY - 3, barY + 3]
  const groups = (spec.hotspotGroups ?? []).filter((g) => g.kind === 'grid')
  const out = []
  for (const g of groups) {
    // spec 的 y0 是 STL 坐标（翻转后上排 y0 更大），决定这一组对应上排还是下排
    const top = g.y0 > 15
    const ySample = top ? yTop : yBot
    const ymin = top ? by0 - 0.5 : barBottom
    const ymax = top ? barTop : by1 + 0.5
    const intervals = intervalsAt(loop, ySample, 'x').filter(([a, b]) => b - a > 2)
    intervals.forEach(([xa, xb], i) => {
      const value = g.values[i]
      if (value === undefined) return
      const pts = clipRect(loop, xa - 0.5, ymin, xb + 0.5, ymax)
      const xs = pts.map((p) => p[0])
      const ys = pts.map((p) => p[1])
      const bbox = [
        round(Math.min(...xs)),
        round(Math.min(...ys)),
        round(Math.max(...xs)),
        round(Math.max(...ys)),
      ]
      out.push({
        id: `${g.prefix}${i}`,
        role: 'pad',
        axis: g.axis,
        value,
        label: g.labels?.[i] ?? (value > 0 ? `+${value.toFixed(1)}` : value.toFixed(1)),
        loops: [pts],
        bbox,
        w: round(bbox[2] - bbox[0]),
        h: round(bbox[3] - bbox[1]),
        area: round(shoelace(pts)),
        z: comb.z,
        points: pts.length,
        locked: true,
        calibrated: true,
      })
    })
  }
  return out
}

/** 展开 spec 的 lines 热区阵列（XY 板，坐标还是 STL 原始 mm） */
function lineHotspots(spec) {
  const out = []
  for (const g of spec.hotspotGroups ?? []) {
    for (let i = 0; i < g.count; i += 1) {
      const pos = g.start + g.step * i
      const end = g.ends[i]
      const fixed = Array.isArray(g.fixed) ? g.fixed[i] : g.fixed
      const value = g.deltas[i]
      const hw = g.thickness / 2
      const label = `${g.axis.toUpperCase()} ${value > 0 ? '+' : ''}${value.toFixed(1)}`
      const bbox = g.horizontal
        ? [fixed, pos - hw, end, pos + hw]
        : [pos - hw, fixed, pos + hw, end]
      out.push({ id: `${g.prefix}${i}`, role: g.role ?? 'mark', axis: g.axis, value, label, bbox })
    }
  }
  return out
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
    // 从 s111 的真实梳齿轮廓裁出 20 个 pad：原 s111/s112 保持 mark，作为不可点的连线/底板
    const comb = doc.shapes.find((s) => s.id === 's111')
    const cells = teethFromComb(comb, spec)
    cells.sort((a, b) => a.bbox[1] - b.bbox[1] || a.bbox[0] - b.bbox[0])
    cells.forEach((c, i) => { c.index = i })
    hotspots = cells
    // 插在刻字之前，pad 盖在 s111 齿上、又被数字盖住
    const firstGlyph = doc.shapes.findIndex((s) => s.role === 'glyph')
    doc.shapes.splice(firstGlyph < 0 ? doc.shapes.length : firstGlyph, 0, ...cells)
  } else {
    hotspots = lineHotspots(spec)
      .map((h) => {
        const x0 = round(h.bbox[0] - minX)
        const x1 = round(h.bbox[2] - minX)
        const y0 = round(maxY - h.bbox[3])
        const y1 = round(maxY - h.bbox[1])
        return { ...h, svgBbox: [x0, y0, x1, y1] }
      })
      .sort((a, b) => a.svgBbox[1] - b.svgBbox[1] || a.svgBbox[0] - b.svgBbox[0])
      .map((h, i) => ({ ...h, index: i }))
    for (const h of hotspots) {
      const [x0, y0, x1, y1] = h.svgBbox
      doc.shapes.push({
        id: h.id,
        role: h.role,
        loops: [[[x0, y0], [x1, y0], [x1, y1], [x0, y1]]],
        open: false,
        bbox: [x0, y0, x1, y1],
        w: round(x1 - x0),
        h: round(y1 - y0),
        area: round((x1 - x0) * (y1 - y0)),
        z: 0,
        points: 4,
        value: h.value,
        label: h.label,
        index: h.index,
        axis: h.axis,
        locked: true,
        calibrated: true,
      })
    }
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
