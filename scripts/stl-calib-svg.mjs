/*
 * 校准板 STL → 板面数据（src/calib/*.generated.ts 同构）离线生成器。
 *
 * 用户提供的「一次性」校准板是 SVG 拉伸出的薄片 STL（Z 厚度 0.02~0.03mm），
 * 每层是独立 2D 三角化：底板层 + 印刷文字层。本脚本：
 *   1. 读 binary STL，按 Z 层分组三角形；
 *   2. 对指定底板层与文字层提取闭合轮廓环（边界边游走）；
 *   3. Douglas-Peucker 简化、Y 轴翻转到 SVG 坐标（viewBox 归零 [0,0,W,H]）；
 *   4. 按面积分派 plate / glyph；
 *   5. 由旁挂规格 JSON 注入可点热区（pad / mark 可见 path + HOTSPOTS 的 value/label/index），
 *      避免从网格文字猜数值 —— 偏移值按 presets/calibration_models.toml 定标；
 *   6. 输出与现有 *.generated.ts 完全同结构的 TS 模块。
 *
 * 生成是离线构建期动作，运行期只 import 静态 TS，不解析 STL。
 *
 * 用法：
 *   node scripts/stl-calib-svg.mjs --spec scripts/calib/ease2-zoffset.spec.json \
 *       --stl "<路径>/校准模型-ZOffset EASE2svg.stl" --out src/calib/ease2-zoffset.generated.ts
 */
import fs from 'node:fs'
import path from 'node:path'

function parseArgs(argv) {
  const out = {}
  for (let i = 0; i < argv.length; i++) {
    if (argv[i].startsWith('--')) {
      const k = argv[i].slice(2)
      out[k] = argv[++i]
    }
  }
  return out
}

/** 读 binary STL：80 字节头 + uint32 面数 + 每面 50 字节（法向 12 + 三顶点 36 + 属性 2） */
function readStlTriangles(file) {
  const buf = fs.readFileSync(file)
  if (buf.length < 84) throw new Error(`STL 过短：${file}`)
  const count = buf.readUInt32LE(80)
  if (buf.length !== 84 + count * 50) {
    throw new Error(`STL 字节数与面数不符：${file} (${buf.length} vs ${84 + count * 50})`)
  }
  const tris = []
  for (let i = 0; i < count; i++) {
    const o = 84 + i * 50
    const v = []
    for (let j = 0; j < 3; j++) {
      const p = o + 12 + j * 12
      v.push([buf.readFloatLE(p), buf.readFloatLE(p + 4), buf.readFloatLE(p + 8)])
    }
    tris.push({ z: Math.round(v[0][2] * 10000) / 10000, v })
  }
  return tris
}

const ptKey = (p) => `${p[0].toFixed(4)},${p[1].toFixed(4)}`

/**
 * 从共面三角形集合提取闭合轮廓环：只出现一个方向的边是边界边，沿边界边游走成环。
 * 返回 [{ area, bbox, loop }]，loop 为 [[x,y], ...]。
 */
function extractLoops(tris) {
  const edgeCount = new Map()
  for (const t of tris) {
    for (let i = 0; i < 3; i++) {
      const a = ptKey(t.v[i])
      const b = ptKey(t.v[(i + 1) % 3])
      const k = `${a}|${b}`
      edgeCount.set(k, (edgeCount.get(k) ?? 0) + 1)
    }
  }
  const next = new Map()
  for (const t of tris) {
    for (let i = 0; i < 3; i++) {
      const p = t.v[i]
      const q = t.v[(i + 1) % 3]
      const a = ptKey(p)
      const b = ptKey(q)
      if ((edgeCount.get(`${b}|${a}`) ?? 0) === 0) {
        if (!next.has(a)) next.set(a, [])
        next.get(a).push({ b, p: [p[0], p[1]], q: [q[0], q[1]] })
      }
    }
  }
  const used = new Set()
  const out = []
  for (const [start, edges] of next) {
    for (const e of edges) {
      const first = `${start}|${e.b}`
      if (used.has(first)) continue
      used.add(first)
      const loop = [e.p]
      let cur = e.b
      let guard = 0
      while (cur !== start && guard++ < 200000) {
        const cand = (next.get(cur) ?? []).find((x) => !used.has(`${cur}|${x.b}`))
        if (!cand) break
        used.add(`${cur}|${cand.b}`)
        loop.push(cand.p)
        cur = cand.b
      }
      if (cur !== start || loop.length < 3) continue
      let area = 0
      let x0 = Infinity; let y0 = Infinity; let x1 = -Infinity; let y1 = -Infinity
      for (let i = 0; i < loop.length; i++) {
        const [x, y] = loop[i]
        const [nx, ny] = loop[(i + 1) % loop.length]
        area += x * ny - nx * y
        if (x < x0) x0 = x
        if (x > x1) x1 = x
        if (y < y0) y0 = y
        if (y > y1) y1 = y
      }
      out.push({ area: Math.abs(area) / 2, bbox: [x0, y0, x1, y1], loop })
    }
  }
  return out
}

/** Douglas-Peucker 简化闭合折线 */
function simplify(loop, tol) {
  if (loop.length <= 4) return loop
  const tol2 = tol * tol
  const keep = new Uint8Array(loop.length)
  keep[0] = 1
  const stack = [[0, loop.length - 1]]
  while (stack.length) {
    const [a, b] = stack.pop()
    const [ax, ay] = loop[a]
    const [bx, by] = loop[b]
    const dx = bx - ax; const dy = by - ay
    const len2 = dx * dx + dy * dy
    let max = 0; let idx = -1
    for (let i = a + 1; i < b; i++) {
      const [px, py] = loop[i]
      let t = len2 > 0 ? ((px - ax) * dx + (py - ay) * dy) / len2 : 0
      t = Math.max(0, Math.min(1, t))
      const ex = px - (ax + t * dx); const ey = py - (ay + t * dy)
      const d2 = ex * ex + ey * ey
      if (d2 > max) { max = d2; idx = i }
    }
    if (max > tol2 && idx >= 0) {
      keep[idx] = 1
      stack.push([a, idx], [idx, b])
    }
  }
  const out = []
  for (let i = 0; i < loop.length; i++) if (keep[i]) out.push(loop[i])
  return out.length >= 3 ? out : loop
}

const f = (n) => {
  const r = Number(n.toFixed(3))
  return Object.is(r, -0) ? '0' : String(r)
}

function pathD(loop, tx) {
  return loop.map((p, i) => `${i === 0 ? 'M' : 'L'}${f(tx(p)[0])} ${f(tx(p)[1])}`).join('') + 'Z'
}

function rectD(bbox, tx) {
  const [x0, y0] = tx([bbox[0], bbox[1]])
  const [x1, y1] = tx([bbox[2], bbox[3]])
  return `M${f(x0)} ${f(y0)}L${f(x1)} ${f(y0)}L${f(x1)} ${f(y1)}L${f(x0)} ${f(y1)}Z`
}

/**
 * 展开声明式热区阵列。支持两种：
 *   - grid：矩形阵列（一次性 Z 板的方块），每项 { x0, y0, w, h, dx, dy, count, values }
 *   - lines：线段阵列（一次性 XY 板的校准条），每项 { axis, horizontal, start, step, count,
 *       fixed, w, ends, deltas }（horizontal 时 start/step 沿 y，fixed 为 x 起点，ends 为每条右端 x；
 *       否则 start/step 沿 x，fixed 为 y 起点，ends 为每条上端 y）
 * 坐标为 STL 原始 mm；脚本统一翻转到 SVG 坐标。
 */
function expandHotspots(spec) {
  const out = []
  for (const g of spec.hotspotGroups ?? []) {
    if (g.kind === 'grid') {
      for (let i = 0; i < g.count; i++) {
        const x0 = g.x0 + g.dx * i
        const y0 = g.y0 + g.dy * i
        const value = g.values[i]
        out.push({
          id: `${g.prefix}${i}`,
          role: g.role ?? 'pad',
          axis: g.axis,
          value,
          label: g.labels?.[i] ?? (value > 0 ? `+${value.toFixed(1)}` : value.toFixed(1)),
          bbox: [x0, y0, x0 + g.w, y0 + g.h],
        })
      }
    } else if (g.kind === 'lines') {
      for (let i = 0; i < g.count; i++) {
        const pos = g.start + g.step * i
        const end = g.ends[i]
        const fixed = Array.isArray(g.fixed) ? g.fixed[i] : g.fixed
        const value = g.deltas[i]
        const hw = g.thickness / 2
        const label = `${g.axis.toUpperCase()} ${value > 0 ? '+' : ''}${value.toFixed(1)}`
        const bbox = g.horizontal
          ? [fixed, pos - hw, end, pos + hw]
          : [pos - hw, fixed, pos + hw, end]
        out.push({
          id: `${g.prefix}${i}`,
          role: g.role ?? 'mark',
          axis: g.axis,
          value,
          label,
          bbox,
        })
      }
    }
  }
  return out
}

function main() {
  const { spec: specPath, stl: stlPath, out: outPath } = parseArgs(process.argv.slice(2))
  if (!specPath || !stlPath || !outPath) {
    console.error('用法：node scripts/stl-calib-svg.mjs --spec <spec.json> --stl <file.stl> --out <generated.ts>')
    process.exit(2)
  }
  const spec = JSON.parse(fs.readFileSync(specPath, 'utf8'))
  const tris = readStlTriangles(stlPath)
  const byZ = new Map()
  for (const t of tris) {
    if (!byZ.has(t.z)) byZ.set(t.z, [])
    byZ.get(t.z).push(t)
  }
  const layers = [...byZ.keys()].sort((a, b) => a - b)
  const plateZ = spec.plateLayerZ
  if (typeof plateZ !== 'number') throw new Error('规格缺少 plateLayerZ')

  // 全板 2D bbox（跨所有层）
  let minX = Infinity; let minY = Infinity; let maxX = -Infinity; let maxY = -Infinity
  for (const t of tris) {
    for (const p of t.v) {
      if (p[0] < minX) minX = p[0]
      if (p[0] > maxX) maxX = p[0]
      if (p[1] < minY) minY = p[1]
      if (p[1] > maxY) maxY = p[1]
    }
  }
  const W = Number((maxX - minX).toFixed(3))
  const H = Number((maxY - minY).toFixed(3))
  // STL Y 向上；SVG Y 向下。归零到 [0,0,W,H]
  const tx = (p) => [p[0] - minX, maxY - p[1]]

  const plateLoops = extractLoops(byZ.get(plateZ) ?? [])
    .filter((l) => l.area >= spec.plateMinArea)
  const glyphLoops = []
  for (const z of layers) {
    for (const l of extractLoops(byZ.get(z))) {
      if (l.area <= spec.glyphMaxArea) {
        glyphLoops.push(l)
      } else if (z !== plateZ && l.area < spec.plateMinArea) {
        // 中间层的大图形（如凹口装饰）归 plate，避免漏画
        plateLoops.push(l)
      }
    }
  }

  // 与现有产物一致：每个轮廓环一个 path（fillRule=evenodd 逐环独立，避免嵌套环互相挖空）
  const paths = []
  plateLoops.forEach((l, i) => {
    paths.push({ role: 'plate', id: `plate${i}`, hit: false, d: pathD(simplify(l.loop, spec.simplifyTol), tx) })
  })
  glyphLoops.forEach((l, i) => {
    paths.push({ role: 'glyph', id: `glyph${i}`, hit: false, d: pathD(simplify(l.loop, spec.simplifyTol), tx) })
  })

  const hotspots = expandHotspots(spec).map((h) => {
    const x0 = h.bbox[0] - minX
    const x1 = h.bbox[2] - minX
    const y0 = maxY - h.bbox[3]
    const y1 = maxY - h.bbox[1]
    return { ...h, svgBbox: [x0, y0, x1, y1] }
  })
  // 按左上 → 右下（SVG y 升序、x 升序）编号 index，供归约使用
  hotspots.sort((a, b) => a.svgBbox[1] - b.svgBbox[1] || a.svgBbox[0] - b.svgBbox[0])
  hotspots.forEach((h, i) => { h.index = i })

  for (const h of hotspots) {
    paths.push({
      role: h.role,
      id: h.id,
      hit: true,
      value: h.value,
      label: h.label,
      d: rectD(h.svgBbox, (p) => p),
    })
  }

  const toPathLine = (p) =>
    `  { role: '${p.role}', id: '${p.id}', hit: ${p.hit}` +
    (p.value === undefined ? '' : `, value: ${p.value}`) +
    (p.label === undefined ? '' : `, label: '${p.label}'`) +
    `, d: '${p.d}' },`

  const toHotspot = (h) =>
    JSON.stringify({
      id: h.id, role: h.role, axis: h.axis, value: h.value, label: h.label,
      index: h.index, bbox: h.svgBbox.map((v) => Number(v.toFixed(3))),
      center: [Number(((h.svgBbox[0] + h.svgBbox[2]) / 2).toFixed(3)), Number(((h.svgBbox[1] + h.svgBbox[3]) / 2).toFixed(3))],
    })

  const themes = spec.themes
  const lines = [
    '/* 由 scripts/stl-calib-svg.mjs 生成，勿手改。改规格 JSON 后重跑脚本覆盖。 */',
    'export interface CalibPath {',
    "  role: 'plate' | 'pad' | 'mark' | 'glyph'",
    '  id: string',
    '  value?: number',
    '  label?: string',
    '  hit: boolean',
    '  d: string',
    '}',
    '',
    'export interface CalibText {',
    '  id: string',
    '  text: string',
    '  x: number',
    '  y: number',
    '  fontSize: number',
    "  anchor: 'start' | 'middle' | 'end'",
    '  rotate?: number',
    '  textLength?: number',
    '  hit: boolean',
    '}',
    '',
    `export const MODEL = '${spec.name}'`,
    `export const VIEW_BOX: [number, number, number, number] = [0,0,${W},${H}]`,
    "export const UNIT = 'mm'",
    'export const FONT_FAMILY = "system-ui, \\"Microsoft YaHei\\", sans-serif"',
    'export const FONT_WEIGHT = 400',
    '',
    'export const PATHS: CalibPath[] = [',
    ...paths.map(toPathLine),
    ']',
    '',
    'export const TEXTS: CalibText[] = [',
    '',
    ']',
    '',
    `export const HOTSPOTS = [${hotspots.map(toHotspot).join(',')}] as const`,
    '',
    `/** 命中层：矩形 = 热区 bbox 四边各外扩 HIT_GROW（与导出的 SVG 里那层 .hit 同一口径） */`,
    `export const HIT_GROW = ${spec.hitGrow}`,
    'export const HIT_SHAPE = "rect"',
    'export const SELECT_MODE = "multi"',
    '',
    '/** 全部配色套：套名 → CSS 变量表。换配色把某一套灌进 style 即可 */',
    'export const THEMES: Record<string, Record<string, string>> = {',
    ...Object.entries(themes).map(([name, vars]) => `  ${JSON.stringify(name)}: {${Object.entries(vars).map(([k, v]) => `${JSON.stringify(k)}: ${JSON.stringify(v)}`).join(', ')}},`),
    '}',
    '',
    `export const ACTIVE_THEME = ${JSON.stringify(spec.activeTheme ?? '浅色')}`,
    '',
    `/** 当前那一套，等于 THEMES[ACTIVE_THEME]；保留这个导出，老代码不用改 */`,
    `export const THEME: Record<string, string> = {`,
    ...Object.entries(themes[spec.activeTheme ?? '浅色']).map(([k, v]) => `  ${JSON.stringify(k)}: ${JSON.stringify(v)},`),
    '}',
    '',
  ]
  fs.mkdirSync(path.dirname(outPath), { recursive: true })
  fs.writeFileSync(outPath, lines.join('\n'), 'utf8')
  console.log(`已生成 ${outPath}：plate ${plateLoops.length} 环 / glyph ${glyphLoops.length} 环 / 热区 ${hotspots.length} 个 / viewBox [0,0,${W},${H}]`)
}

main()
