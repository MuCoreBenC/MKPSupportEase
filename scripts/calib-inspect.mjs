/**
 * 校准模型接入只读检查（SOP 工具）。
 *
 *   node scripts/calib-inspect.mjs --3mf <path> [--stl <path>] [--gcode <path>] [--json]
 *
 * - 3MF：列出各盘 plateId / 对象名 / 网格包围盒（W×H×zMax）与 MKPSE:Calibration 身份；
 * - STL：全局包围盒、Z 层、连通部件，并识别独立水平矩形面片（如「带涂胶」的涂胶范围）；
 * - G-code：层/Z、各 FEATURE 挤出范围、排除 Support* 的模型挤出盒、长轴直线段统计；
 * - 全部只读：不写盘、不联网。多个 --3mf/--stl/--gcode 可同时传，输出按输入顺序。
 */
import { readFileSync } from 'node:fs'
import { resolve as resolvePath } from 'node:path'
import { unzipSync } from 'fflate'

const fmt = (v, n = 3) => (Number.isFinite(v) ? v.toFixed(n) : '—')
const fmtBox = (b, n = 3) => `X[${fmt(b.minX, n)}, ${fmt(b.maxX, n)}] Y[${fmt(b.minY, n)}, ${fmt(b.maxY, n)}] = W ${fmt(b.maxX - b.minX, n)} × H ${fmt(b.maxY - b.minY, n)}`

/* ---------------- 3MF ---------------- */

function parseAttrs(s) {
  const out = {}
  const re = /([A-Za-z_][\w:.-]*)\s*=\s*"([^"]*)"/g
  let m
  while ((m = re.exec(s))) out[m[1]] = m[2]
  return out
}

function findElements(xml, tag) {
  const out = []
  const re = new RegExp('<' + tag + '\\b([^>]*?)(/?)>', 'g')
  let m
  while ((m = re.exec(xml))) {
    const attrs = parseAttrs(m[1])
    if (m[2] === '/') {
      out.push({ attrs, inner: '' })
      continue
    }
    const close = '</' + tag + '>'
    const end = xml.indexOf(close, re.lastIndex)
    if (end < 0) break
    out.push({ attrs, inner: xml.slice(re.lastIndex, end) })
    re.lastIndex = end + close.length
  }
  return out
}

function parseMeshXml(xml, objectId) {
  let scope = xml
  const objs = findElements(xml, 'object')
  if (objs.length) {
    const target =
      (objectId ? objs.find((o) => o.attrs.id === objectId) : undefined) ??
      objs.find((o) => o.inner.includes('<mesh'))
    if (!target) return null
    scope = target.inner
  }
  const meshes = findElements(scope, 'mesh')
  const mesh = meshes.length ? meshes[0].inner : scope
  const verts = []
  const vRe = /<vertex\b([^>]*?)\/?>/g
  let m
  while ((m = vRe.exec(mesh))) {
    const a = parseAttrs(m[1])
    const x = Number(a.x)
    const y = Number(a.y)
    const z = Number(a.z)
    if (Number.isFinite(x) && Number.isFinite(y) && Number.isFinite(z)) verts.push([x, y, z])
  }
  const tris = []
  const tRe = /<triangle\b([^>]*?)\/?>/g
  while ((m = tRe.exec(mesh))) {
    const a = parseAttrs(m[1])
    const v1 = Number(a.v1)
    const v2 = Number(a.v2)
    const v3 = Number(a.v3)
    if (Number.isFinite(v1) && Number.isFinite(v2) && Number.isFinite(v3)) tris.push([v1, v2, v3])
  }
  return tris.length ? { verts, tris } : null
}

export function inspect3mf(file) {
  const bytes = new Uint8Array(readFileSync(file))
  const files = unzipSync(bytes)
  const lower = new Map(Object.keys(files).map((k) => [k.toLowerCase(), k]))
  const readText = (p) => {
    const clean = p.replace(/^\/+/, '')
    const key = Object.prototype.hasOwnProperty.call(files, clean) ? clean : lower.get(clean.toLowerCase())
    if (!key) return null
    return new TextDecoder('utf-8').decode(files[key])
  }
  const modelXml = readText('3D/3dmodel.model')
  if (!modelXml) throw new Error('3MF 里没有 3D/3dmodel.model')

  const metaRe = /<metadata\s+name="([^"]+)"[^>]*>([\s\S]*?)<\/metadata>/g
  let metaM
  let calibration = null
  while ((metaM = metaRe.exec(modelXml))) {
    if (metaM[1] === 'MKPSE:Calibration') calibration = metaM[2].trim()
  }

  const topObjs = new Map()
  for (const obj of findElements(modelXml, 'object')) {
    const id = obj.attrs.id
    if (!id) continue
    const comps = findElements(obj.inner, 'component').map((c) => ({
      path: (c.attrs['p:path'] ?? c.attrs.path ?? '').replace(/^\/+/, ''),
      objectid: c.attrs.objectid ?? null,
    }))
    topObjs.set(id, { id, comps, inner: obj.inner })
  }

  const cfgText = readText('Metadata/model_settings.config')
  const nameByObject = new Map()
  const plateOfObject = new Map()
  if (cfgText) {
    for (const obj of findElements(cfgText, 'object')) {
      for (const md of findElements(obj.inner, 'metadata')) {
        if (md.attrs.key === 'name' && md.attrs.value) nameByObject.set(obj.attrs.id, md.attrs.value)
      }
    }
    for (const pl of findElements(cfgText, 'plate')) {
      let pid = null
      let oid = null
      for (const md of findElements(pl.inner, 'metadata')) {
        if (md.attrs.key === 'plater_id') pid = Number(md.attrs.value)
        if (md.attrs.key === 'object_id') oid = md.attrs.value
      }
      if (oid && Number.isFinite(pid)) plateOfObject.set(oid, pid)
    }
  }
  const nameByPlate = new Map()
  for (const key of Object.keys(files)) {
    const m = key.match(/^metadata\/plate_(\d+)\.json$/i)
    if (!m) continue
    try {
      const j = JSON.parse(readText(key) ?? '{}')
      const nm = j.bbox_objects?.find((b) => typeof b.name === 'string')?.name
      if (nm) nameByPlate.set(Number(m[1]), nm)
    } catch {
      /* 单张盘缩略配置解析失败不影响整体检查 */
    }
  }

  const targets = plateOfObject.size
    ? [...topObjs.values()].filter((o) => plateOfObject.has(o.id))
    : [...topObjs.values()]
  const plates = []
  for (const obj of targets) {
    const verts = []
    for (const comp of obj.comps) {
      if (!comp.path) continue
      const xml = readText(comp.path)
      if (!xml) continue
      const mesh = parseMeshXml(xml, comp.objectid)
      if (mesh) verts.push(...mesh.verts)
    }
    if (!obj.comps.length && obj.inner.includes('<mesh')) {
      const mesh = parseMeshXml(obj.inner, obj.id)
      if (mesh) verts.push(...mesh.verts)
    }
    if (!verts.length) continue
    let minX = Infinity
    let maxX = -Infinity
    let minY = Infinity
    let maxY = -Infinity
    let minZ = Infinity
    let maxZ = -Infinity
    for (const [x, y, z] of verts) {
      if (x < minX) minX = x
      if (x > maxX) maxX = x
      if (y < minY) minY = y
      if (y > maxY) maxY = y
      if (z < minZ) minZ = z
      if (z > maxZ) maxZ = z
    }
    const plateId = plateOfObject.get(obj.id) ?? null
    const name =
      nameByObject.get(obj.id) ?? (plateId !== null ? nameByPlate.get(plateId) : undefined) ?? `盘 ${plateId ?? '?'}`
    plates.push({
      plateId,
      objectId: obj.id,
      name,
      vertices: verts.length,
      bbox: { minX, maxX, minY, maxY, minZ, maxZ },
      W: maxX - minX,
      H: maxY - minY,
      zMax: maxZ - minZ,
    })
  }
  plates.sort((a, b) => (a.plateId ?? 1e9) - (b.plateId ?? 1e9))
  const byName = new Map()
  for (const p of plates) {
    const arr = byName.get(p.name) ?? []
    arr.push(p.plateId)
    byName.set(p.name, arr)
  }
  const duplicateNames = [...byName.entries()].filter(([, ids]) => ids.length > 1).map(([name, ids]) => ({ name, plateIds: ids }))
  return { file: resolvePath(file), calibration, plates, duplicateNames }
}

/* ---------------- STL ---------------- */

export function inspectStl(file) {
  const data = readFileSync(file)
  if (data.length < 84) throw new Error('STL 太短（不足 84 字节头）')
  const n = data.readUInt32LE(80)
  if (data.length < 84 + 50 * n) throw new Error(`STL 长度不符：声明 ${n} 个三角面，需要 ${84 + 50 * n} 字节，实际 ${data.length}`)
  const tris = []
  let off = 84
  for (let i = 0; i < n; i++) {
    const v = []
    for (let k = 0; k < 3; k++) {
      const b = off + 12 + k * 12
      v.push([data.readFloatLE(b), data.readFloatLE(b + 4), data.readFloatLE(b + 8)])
    }
    tris.push(v)
    off += 50
  }
  let minX = Infinity
  let maxX = -Infinity
  let minY = Infinity
  let maxY = -Infinity
  let minZ = Infinity
  let maxZ = -Infinity
  for (const t of tris) {
    for (const [x, y, z] of t) {
      if (x < minX) minX = x
      if (x > maxX) maxX = x
      if (y < minY) minY = y
      if (y > maxY) maxY = y
      if (z < minZ) minZ = z
      if (z > maxZ) maxZ = z
    }
  }
  const zCounts = new Map()
  const keyOf = (p) => `${Math.round(p[0] * 1000)}_${Math.round(p[1] * 1000)}_${Math.round(p[2] * 1000)}`
  const parent = new Map()
  const find = (a) => {
    let r = a
    while (parent.get(r) !== r) r = parent.get(r)
    let c = a
    while (parent.get(c) !== r) {
      const nx = parent.get(c)
      parent.set(c, r)
      c = nx
    }
    return r
  }
  const union = (a, b) => {
    const ra = find(a)
    const rb = find(b)
    if (ra !== rb) parent.set(ra, rb)
  }
  for (const t of tris) {
    for (const p of t) {
      const k = keyOf(p)
      if (!parent.has(k)) parent.set(k, k)
      zCounts.set(Math.round(p[2] * 1000) / 1000, (zCounts.get(Math.round(p[2] * 1000) / 1000) ?? 0) + 1)
    }
    union(keyOf(t[0]), keyOf(t[1]))
    union(keyOf(t[1]), keyOf(t[2]))
  }
  const compMap = new Map()
  for (const t of tris) {
    const root = find(keyOf(t[0]))
    let c = compMap.get(root)
    if (!c) {
      c = { triangles: 0, minX: Infinity, maxX: -Infinity, minY: Infinity, maxY: -Infinity, minZ: Infinity, maxZ: -Infinity }
      compMap.set(root, c)
    }
    c.triangles++
    for (const [x, y, z] of t) {
      if (x < c.minX) c.minX = x
      if (x > c.maxX) c.maxX = x
      if (y < c.minY) c.minY = y
      if (y > c.maxY) c.maxY = y
      if (z < c.minZ) c.minZ = z
      if (z > c.maxZ) c.maxZ = z
    }
  }
  const components = [...compMap.values()].map((c) => ({
    ...c,
    W: c.maxX - c.minX,
    H: c.maxY - c.minY,
    zSpan: c.maxZ - c.minZ,
    cx: (c.minX + c.maxX) / 2,
    cy: (c.minY + c.maxY) / 2,
  }))
  components.sort((a, b) => a.minX - b.minX || a.minZ - b.minZ)
  const flatRects = components
    .filter((c) => c.triangles <= 4 && c.zSpan < 1e-4 && c.W > 0 && c.H > 0)
    .map((c) => ({ minX: c.minX, maxX: c.maxX, minY: c.minY, maxY: c.maxY, z: c.minZ, W: c.W, H: c.H, cx: c.cx, cy: c.cy }))
  const groupsByZ = new Map()
  for (const r of flatRects) {
    const key = r.z.toFixed(3)
    const arr = groupsByZ.get(key) ?? []
    arr.push(r)
    groupsByZ.set(key, arr)
  }
  const rectGroups = [...groupsByZ.entries()].map(([z, rects]) => {
    const xs = rects.map((r) => r.cx).sort((a, b) => a - b)
    const gaps = xs.slice(1).map((x, i) => Math.round((x - xs[i]) * 1000) / 1000)
    const uniqGaps = [...new Set(gaps)]
    return {
      z: Number(z),
      count: rects.length,
      W: [Math.min(...rects.map((r) => r.W)), Math.max(...rects.map((r) => r.W))],
      H: [Math.min(...rects.map((r) => r.H)), Math.max(...rects.map((r) => r.H))],
      bounds: {
        minX: Math.min(...rects.map((r) => r.minX)),
        maxX: Math.max(...rects.map((r) => r.maxX)),
        minY: Math.min(...rects.map((r) => r.minY)),
        maxY: Math.max(...rects.map((r) => r.maxY)),
      },
      spacings: uniqGaps,
      rects,
    }
  })
  return {
    file: resolvePath(file),
    triangles: n,
    bbox: { minX, maxX, minY, maxY, minZ, maxZ },
    W: maxX - minX,
    H: maxY - minY,
    Z: maxZ - minZ,
    zLevels: [...zCounts.entries()].sort((a, b) => a[0] - b[0]).map(([z, n]) => ({ z, vertices: n })),
    components: components.map((c) => ({
      triangles: c.triangles,
      minX: c.minX,
      maxX: c.maxX,
      minY: c.minY,
      maxY: c.maxY,
      minZ: c.minZ,
      maxZ: c.maxZ,
      W: c.W,
      H: c.H,
      zSpan: c.zSpan,
    })),
    flatRects: rectGroups,
  }
}

/* ---------------- G-code ---------------- */

export function inspectGcode(file) {
  const lines = readFileSync(file, 'utf8').split(/\r?\n/)
  let x = null
  let y = null
  let z = null
  let feature = ''
  let layer = 0
  let pendingZ = null
  const layers = []
  const features = new Map()
  const allBox = { minX: Infinity, maxX: -Infinity, minY: Infinity, maxY: -Infinity }
  const modelBox = { minX: Infinity, maxX: -Infinity, minY: Infinity, maxY: -Infinity }
  let moves = 0
  let modelMoves = 0
  let longH = 0
  let longV = 0
  const expand = (box, ax, ay, bx, by) => {
    box.minX = Math.min(box.minX, ax, bx)
    box.maxX = Math.max(box.maxX, ax, bx)
    box.minY = Math.min(box.minY, ay, by)
    box.maxY = Math.max(box.maxY, ay, by)
  }
  for (const raw of lines) {
    const t = raw.trim()
    if (t.startsWith('; FEATURE:')) {
      feature = t.slice('; FEATURE:'.length).trim()
      continue
    }
    if (t.includes('CHANGE_LAYER')) {
      layer++
      layers.push({ layer, z: pendingZ, modelBox: null, allBox: null })
      pendingZ = null
      continue
    }
    if (t.startsWith('; Z_HEIGHT:')) {
      const v = Number(t.slice('; Z_HEIGHT:'.length).trim())
      const cur = layers[layers.length - 1]
      if (cur && cur.z === null && Number.isFinite(v)) cur.z = v
      else pendingZ = Number.isFinite(v) ? v : null
      continue
    }
    const m = /^G1\s+(.*?)\s*(?:;.*)?$/.exec(t)
    if (!m) continue
    const vals = {}
    for (const tok of m[1].split(/\s+/)) {
      const mm = /^([XYZEF])(-?[\d.]+)$/.exec(tok)
      if (mm) vals[mm[1]] = Number(mm[2])
    }
    const nx = 'X' in vals ? vals.X : x
    const ny = 'Y' in vals ? vals.Y : y
    const nz = 'Z' in vals ? vals.Z : z
    if ('X' in vals || 'Y' in vals) {
      if (x !== null && y !== null && nx !== null && ny !== null) {
        if ('E' in vals && vals.E > 0) {
          moves++
          expand(allBox, x, y, nx, ny)
          const isSupport = feature.startsWith('Support')
          if (!isSupport) {
            modelMoves++
            expand(modelBox, x, y, nx, ny)
            const cur = layers[layers.length - 1]
            if (cur) {
              cur.modelBox = cur.modelBox ?? { minX: Infinity, maxX: -Infinity, minY: Infinity, maxY: -Infinity }
              expand(cur.modelBox, x, y, nx, ny)
            }
          }
          const fb = features.get(feature) ?? { moves: 0, bbox: { minX: Infinity, maxX: -Infinity, minY: Infinity, maxY: -Infinity } }
          fb.moves++
          expand(fb.bbox, x, y, nx, ny)
          features.set(feature, fb)
          const dx = Math.abs(nx - x)
          const dy = Math.abs(ny - y)
          if (dx > 5 && dy < 1e-6) longH++
          if (dy > 5 && dx < 1e-6) longV++
        }
      }
      x = nx
      y = ny
    }
    if ('Z' in vals) z = nz
  }
  const validBox = (b) => Number.isFinite(b.minX)
  return {
    file: resolvePath(file),
    layers: layers.map((l) => ({
      layer: l.layer,
      z: l.z,
      modelBox: l.modelBox && validBox(l.modelBox) ? l.modelBox : null,
    })),
    features: [...features.entries()].map(([name, f]) => ({ name, moves: f.moves, bbox: f.bbox })),
    extrusionMoves: moves,
    modelExtrusionMoves: modelMoves,
    allBox: validBox(allBox) ? allBox : null,
    modelBox: validBox(modelBox) ? modelBox : null,
    longAxisAligned: { horizontal: longH, vertical: longV },
  }
}

/* ---------------- 输出 ---------------- */

function print3mf(r) {
  console.log(`\n=== 3MF · ${r.file}`)
  console.log(`  MKPSE:Calibration = ${r.calibration ?? '（无标记/普通模型）'}`)
  console.log(`  盘数 = ${r.plates.length}`)
  for (const p of r.plates) {
    console.log(
      `  · 盘 ${p.plateId ?? '?'} · 对象 ${p.objectId} · ${p.name} · 网格 ${fmt(p.W)} × ${fmt(p.H)} × ${fmt(p.zMax)} mm · 顶点 ${p.vertices}`,
    )
  }
  for (const d of r.duplicateNames) {
    console.log(`  ⚠ 同名盘：${d.name} → 盘 ${d.plateIds.join(', ')}（需按尺寸/盘号区分草稿键与板型）`)
  }
}

function printStl(r) {
  console.log(`\n=== STL · ${r.file}`)
  console.log(`  包围盒 ${fmtBox({ minX: r.bbox.minX, maxX: r.bbox.maxX, minY: r.bbox.minY, maxY: r.bbox.maxY })} · Z ${fmt(r.bbox.minZ)}..${fmt(r.bbox.maxZ)}（厚 ${fmt(r.Z)}） · 三角面 ${r.triangles}`)
  console.log(`  Z 层：${r.zLevels.map((l) => `${l.z}(${l.vertices})`).join('  ')}`)
  console.log(`  连通部件：${r.components.length}`)
  const top = [...r.components].sort((a, b) => b.triangles - a.triangles).slice(0, 12)
  for (const c of top) {
    console.log(
      `  · ${c.triangles} 面 · X[${fmt(c.minX)}, ${fmt(c.maxX)}] Y[${fmt(c.minY)}, ${fmt(c.maxY)}] Z[${fmt(c.minZ)}, ${fmt(c.maxZ)}] · ${fmt(c.W)} × ${fmt(c.H)} × ${fmt(c.zSpan)} mm`,
    )
  }
  for (const g of r.flatRects) {
    console.log(
      `  水平矩形面片组 z=${fmt(g.z)}：${g.count} 个 · 单个 ${fmt(g.W[0])}×${fmt(g.H[0])}${g.W[0] === g.W[1] && g.H[0] === g.H[1] ? '' : '..'} · ${fmtBox(g.bounds)} · X 间距 [${g.spacings.join(', ')}] mm`,
    )
  }
}

function printGcode(r) {
  console.log(`\n=== G-code · ${r.file}`)
  console.log(`  层数 ${r.layers.length} · Z：${r.layers.map((l) => (l.z === null ? '?' : fmt(l.z, 2))).join(' / ')}`)
  if (r.allBox) console.log(`  全部挤出 ${fmtBox(r.allBox)}`)
  if (r.modelBox) console.log(`  模型挤出（排除 Support*） ${fmtBox(r.modelBox)}`)
  console.log(`  挤出移动：全部 ${r.extrusionMoves} / 模型 ${r.modelExtrusionMoves} · 长直线（>5mm）：横 ${r.longAxisAligned.horizontal} / 竖 ${r.longAxisAligned.vertical}`)
  for (const f of r.features) {
    console.log(`  · FEATURE: ${f.name || '（无/首层前）'} · ${f.moves} 段 · ${fmtBox(f.bbox)}`)
  }
  for (const l of r.layers) {
    if (l.modelBox) console.log(`  层 ${l.layer}${l.z === null ? '' : ` z=${fmt(l.z, 2)}`} 模型挤出 ${fmtBox(l.modelBox)}`)
  }
}

function usage() {
  console.error('用法：node scripts/calib-inspect.mjs [--3mf <path>]... [--stl <path>]... [--gcode <path>]... [--json]')
}

function main() {
  const args = process.argv.slice(2)
  const inputs = { '3mf': [], stl: [], gcode: [] }
  let json = false
  for (let i = 0; i < args.length; i++) {
    const a = args[i]
    if (a === '--json') {
      json = true
      continue
    }
    if (a === '--3mf' || a === '--stl' || a === '--gcode') {
      const val = args[++i]
      if (!val || val.startsWith('--')) {
        console.error(`缺少 ${a} 的路径`)
        usage()
        process.exit(2)
      }
      inputs[a === '--3mf' ? '3mf' : a.slice(2)].push(val)
      continue
    }
    if (a === '--help' || a === '-h') {
      usage()
      return
    }
    console.error(`不认识的参数：${a}`)
    usage()
    process.exit(2)
  }
  if (!inputs['3mf'].length && !inputs.stl.length && !inputs.gcode.length) {
    usage()
    process.exit(2)
  }
  try {
    const out = { '3mf': inputs['3mf'].map(inspect3mf), stl: inputs.stl.map(inspectStl), gcode: inputs.gcode.map(inspectGcode) }
    if (json) {
      console.log(JSON.stringify(out, null, 2))
      return
    }
    for (const r of out['3mf']) print3mf(r)
    for (const r of out.stl) printStl(r)
    for (const r of out.gcode) printGcode(r)
  } catch (e) {
    console.error(`✗ ${e instanceof Error ? e.message : String(e)}`)
    process.exit(1)
  }
}

main()
