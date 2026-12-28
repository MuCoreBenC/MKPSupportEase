/*
 * 印刷 Z 校准板 v2（校准模型-ZOffset Calibration.stl）离线生成器。
 *
 * 几何走 tools/stl-svg 的 clean core；可点格子直接从 STL 真实梳齿轮廓切出：
 * - 梳齿 mark 是「下方横杠 + 上方 11 个圆角方齿」（中间 0 处横杠带半圆缺口），
 *   从真实轮廓按扫描线量出 11 个齿与横杠上下沿，把 11 个齿裁成 pad（+0.5…−0.5），
 *   横杠裁成 bar（不可点，与底板不同色），底板 plate 与刻字 glyph 原样保留。
 *
 * 输出 src/calib/zoffset-calibration-v2.generated.ts；
 * 原 zoffset-calibration.generated.ts 不动、不删、不改，软件界面改指向新文件。
 *
 * 用法：node scripts/gen-zcal-v2.mjs
 */
import { readFileSync, writeFileSync } from 'node:fs'
import { dirname, resolve, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { buildDoc } from '../tools/stl-svg/core/build.ts'
import { DEFAULTS } from '../tools/stl-svg/core/types.ts'
import { emitTs, mergeConfig } from '../tools/stl-svg/core/emit.ts'
import { appPaletteOf } from '../tools/stl-svg/appPalette.ts'

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const STL = 'F:/工程文件/3D打印/[v2.0]A1MINI新型MKP组件全盘1026/校准模型-ZOffset Calibration.stl'
const OUT = join(ROOT, 'src/calib/zoffset-calibration-v2.generated.ts')
const legacy = JSON.parse(readFileSync('G:/project/mkp-adaptive-console/dist/calib/zoffset-calibration/zoffset-calibration.config.json', 'utf8'))

const round = (v, d = 3) => Number(v.toFixed(d))

/** Sutherland-Hodgman：任意多边形 ∩ 凸矩形窗口（保留 STL 原有圆角） */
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

/** 旧板的 11 格 id / value / label（保持与 calibAxes / calibPatterns 的查表一致） */
const SLOTS = [
  ['s322', 0.5], ['s113', 0.4], ['s10', 0.3], ['s105', 0.2], ['s4', 0.1], ['s323', 0],
  ['s9', -0.1], ['s35', -0.2], ['s2', -0.3], ['s25', -0.4], ['s302', -0.5],
]
const fmt = (v) => (v > 0 ? `+${v.toFixed(1)}` : v.toFixed(1))

const buf = readFileSync(STL)
const ab = buf.buffer.slice(buf.byteOffset, buf.byteOffset + buf.byteLength)
const cfg = mergeConfig(DEFAULTS, {
  geom: legacy.geom,
  group: legacy.group,
  hit: {
    ...DEFAULTS.hit,
    hitGrow: 0.5,
    hitShape: 'rect',
    selectMode: 'single',
    clickableRoles: ['pad'],
  },
  text: legacy.text,
  palette: '浅色',
})
const doc = buildDoc(ab, 'zoffset-calibration-v2', cfg)

// 认出梳齿 mark（下方横杠 + 上方 11 齿）
const comb = doc.shapes.find((s) => s.role === 'mark' && s.bbox[2] - s.bbox[0] > 100)
if (!comb) throw new Error('找不到梳齿')
const loop = comb.loops[0]
const [bx0, by0, bx1, by1] = comb.bbox

// 齿间空隙量出横杠上沿（0 处有半圆缺口，取第一个齿间空隙）
const yTeeth = by0 + 3
const teethIv = intervalsAt(loop, yTeeth, 'x').filter(([a, b]) => b - a > 5)
if (teethIv.length !== SLOTS.length) throw new Error(`齿数对不上：${teethIv.length}`)
const gapX = (teethIv[0][1] + teethIv[1][0]) / 2
const [barTop] = intervalsAt(loop, gapX, 'y').find(([a, b]) => b - a > 1) ?? [by1 - 5]

// 11 个齿 → pad：x 严格用扫描线量出的真实齿宽，不向两侧外扩
// （外扩会让底边多出两小段搭在横杠上，选中描边时就露出红框里那种突出）
const pads = teethIv.map(([xa, xb], i) => {
  const pts = clipRect(loop, xa, by0 - 0.5, xb, barTop)
  if (pts.length < 3) throw new Error(`齿 ${i} 裁切失败`)
  const [id, value] = SLOTS[i]
  return shapeOfPts(id, 'pad', pts, comb.z, { axis: 'z', value, label: fmt(value) })
})
// 横杠 → bar（不可点，与底板不同色）
const barPts = clipRect(loop, bx0, barTop, bx1, by1 + 0.5)
const bar = barPts.length >= 3 ? shapeOfPts('bar_mid', 'bar', barPts, comb.z) : null

// 用 pad + bar 替换原整块 mark
const at = doc.shapes.indexOf(comb)
doc.shapes.splice(at, 1, ...(bar ? [bar, ...pads] : pads))
for (const c of pads) c.index = pads.indexOf(c)

// 刻字 glyph 的原始 id（s0..s257）会与 11 个 pad 沿用的旧板 id（s113/s35/…）撞车，
// React 按 id 当 key 会丢节点 → 点不了对应格子。给刻字统一加前缀避开。
for (const s of doc.shapes) {
  if (s.role === 'glyph') s.id = `g_${s.id}`
}

const themes = {
  浅色: appPaletteOf('zoffset-calibration-v2', false),
  深色: appPaletteOf('zoffset-calibration-v2', true),
}
const ts = emitTs(doc, cfg, themes)
writeFileSync(OUT, ts, 'utf8')
const roles = {}
for (const s of doc.shapes) roles[s.role] = (roles[s.role] ?? 0) + 1
console.log('zoffset-calibration-v2', 'roles', JSON.stringify(roles), 'hotspots', pads.length,
  'barTop', round(barTop), 'viewBox', JSON.stringify(doc.viewBox), 'bytes', ts.length)
