/*
 * 一次性校准板（ease2-zoffset / ease1-precise）离线生成器。
 *
 * 几何走 tools/stl-svg 的 clean core（重叠三角面并集 → 干净轮廓，字不发糊），
 * 可点热区按 scripts/calib/*.spec.json 的 20 格 / 11 横 + 9 竖注入，
 * 这样在工作台与主软件里都能「点一小格只亮一小格」，模拟真实校准使用。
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
  },
  {
    name: 'ease1-precise',
    stl: `${SRC}/校准模型-Precise EASE1svg.stl`,
    spec: join(ROOT, 'scripts/calib/ease1-precise.spec.json'),
    out: join(ROOT, 'src/calib/ease1-precise.generated.ts'),
    hitRole: 'mark',
  },
]

/** 展开 spec 的 grid / lines 热区阵列（坐标还是 STL 原始 mm） */
function expandHotspots(spec) {
  const out = []
  for (const g of spec.hotspotGroups ?? []) {
    if (g.kind === 'grid') {
      for (let i = 0; i < g.count; i += 1) {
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

const round = (v, d = 3) => Number(v.toFixed(d))

for (const j of jobs) {
  const spec = JSON.parse(readFileSync(j.spec, 'utf8'))
  const buf = readFileSync(j.stl)
  const ab = buf.buffer.slice(buf.byteOffset, buf.byteOffset + buf.byteLength)

  // clean core 的几何坐标基准：x_svg = x - minX，y_svg = maxY - y（reorient 就地改 parsed）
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

  // 原梳齿/底板的 mark 不参与点击（clickableRoles 只放 pad 或注入的 mark 热区）
  const hotspots = expandHotspots(spec)
    .map((h) => {
      const x0 = round(h.bbox[0] - minX)
      const x1 = round(h.bbox[2] - minX)
      const y0 = round(maxY - h.bbox[3])
      const y1 = round(maxY - h.bbox[1])
      return { ...h, svgBbox: [x0, y0, x1, y1] }
    })
    // 左上 → 右下编号，供归约使用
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
    })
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
