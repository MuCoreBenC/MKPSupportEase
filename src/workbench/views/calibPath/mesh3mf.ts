/**
 * 3MF 模型解析（工作台资产库里的 `.3mf` 就是校准件的模型源）。
 *
 * 3MF 是 zip：`3D/3dmodel.model` 里列着对象/组件，组件用 `p:path` 指向
 * `3D/Objects/object_N.model`（每个文件里含 `<vertices>` 与 `<triangles>`，即 STL
 * 等价的三角网格）；`Metadata/model_settings.config` 给出盘（plate）↔ 对象 id ↔ 原始
 * 模型名（`校准模型-Precise EASE1.stl` 等）；盘缩略图旁边的 `Metadata/plate_N.json`
 * 兜底带一份 `bbox_objects[].name`。
 *
 * 输出把每个网格归零到自己的最小角（x∈[0,W]、y∈[0,H]、z∈[0,zMax]）——
 * 与旧校准 STL 的坐标口径一致，网页里的刻度槽坐标表直接可用。
 */
import { unzipSync } from 'fflate'

export interface PlateModel {
  /** 盘号（model_settings.config 的 plater_id）；读不到为 null */
  plateId: number | null
  /** 3dmodel.model 里的顶层对象 id（字符串） */
  objectId: string
  /** 原始模型名（如 `校准模型-Precise EASE1.stl`） */
  name: string
  /** 归零后的顶点（x、y、z 交错，单位 mm） */
  positions: Float32Array
  /** 三角面索引 */
  indices: Uint32Array
  /** 归零后包围盒尺寸与最高点 */
  W: number
  H: number
  zMax: number
}

interface FoundEl {
  attrs: Record<string, string>
  inner: string
}

interface ModelObject {
  id: string
  comps: { path: string; objectid: string | null }[]
  inner: string
}

function parseAttrs(s: string): Record<string, string> {
  const out: Record<string, string> = {}
  const re = /([A-Za-z_][\w:.-]*)\s*=\s*"([^"]*)"/g
  let m: RegExpExecArray | null
  while ((m = re.exec(s))) out[m[1]] = m[2]
  return out
}

function findElements(xml: string, tag: string): FoundEl[] {
  const out: FoundEl[] = []
  const re = new RegExp('<' + tag + '\\b([^>]*?)(/?)>', 'g')
  let m: RegExpExecArray | null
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

function parseMeshScope(scope: string): { verts: number[]; tris: number[] } {
  const verts: number[] = []
  const vRe = /<vertex\b([^>]*?)\/?>/g
  let m: RegExpExecArray | null
  while ((m = vRe.exec(scope))) {
    const a = parseAttrs(m[1])
    const x = Number(a.x)
    const y = Number(a.y)
    const z = Number(a.z)
    if (Number.isFinite(x) && Number.isFinite(y) && Number.isFinite(z)) verts.push(x, y, z)
  }
  const tris: number[] = []
  const tRe = /<triangle\b([^>]*?)\/?>/g
  while ((m = tRe.exec(scope))) {
    const a = parseAttrs(m[1])
    const v1 = Number(a.v1)
    const v2 = Number(a.v2)
    const v3 = Number(a.v3)
    if (Number.isFinite(v1) && Number.isFinite(v2) && Number.isFinite(v3)) tris.push(v1, v2, v3)
  }
  return { verts, tris }
}

/** 从一个模型 xml（对象文件或内联 model）里取指定 objectid 的 mesh。 */
function parseMeshFromXml(xml: string, objectId: string | null): { verts: number[]; tris: number[] } | null {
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
  const parsed = parseMeshScope(mesh)
  if (!parsed.tris.length) return null
  return parsed
}

export function parse3mfPlates(bytes: Uint8Array): PlateModel[] {
  const files = unzipSync(bytes) as Record<string, Uint8Array>
  const lower = new Map<string, string>()
  for (const key of Object.keys(files)) lower.set(key.toLowerCase(), key)
  const readText = (p: string): string | null => {
    const clean = p.replace(/^\/+/, '')
    const key = Object.prototype.hasOwnProperty.call(files, clean) ? clean : lower.get(clean.toLowerCase())
    if (!key) return null
    const data = files[key]
    if (!data) return null
    return new TextDecoder('utf-8').decode(data)
  }

  const modelXml = readText('3D/3dmodel.model') ?? readText('3dmodel.model')
  if (!modelXml) throw new Error('3MF 里没有 3D/3dmodel.model')

  /* 1) 顶层对象：components 指向的网格文件；或内联 mesh */
  const modelObjs = new Map<string, ModelObject>()
  for (const obj of findElements(modelXml, 'object')) {
    const id = obj.attrs.id
    if (!id) continue
    const comps = findElements(obj.inner, 'component').map((c) => {
      const raw = c.attrs['p:path'] ?? c.attrs.path ?? ''
      return { path: raw.replace(/^\/+/, ''), objectid: c.attrs.objectid ?? null }
    })
    modelObjs.set(id, { id, comps, inner: obj.inner })
  }

  /* 2) 盘 ↔ 对象 ↔ 名字 */
  const cfgText = readText('Metadata/model_settings.config')
  const nameByObject = new Map<string, string>()
  const plateOfObject = new Map<string, number>()
  if (cfgText) {
    for (const obj of findElements(cfgText, 'object')) {
      const id = obj.attrs.id
      if (!id) continue
      for (const md of findElements(obj.inner, 'metadata')) {
        if (md.attrs.key === 'name' && md.attrs.value) nameByObject.set(id, md.attrs.value)
      }
    }
    for (const pl of findElements(cfgText, 'plate')) {
      let pid: number | null = null
      let oid: string | null = null
      for (const md of findElements(pl.inner, 'metadata')) {
        if (md.attrs.key === 'plater_id') pid = Number(md.attrs.value)
        if (md.attrs.key === 'object_id') oid = md.attrs.value
      }
      if (oid && pid !== null && Number.isFinite(pid)) plateOfObject.set(oid, pid)
    }
  }
  /* plate_N.json 兜底名字（没有 model_settings 的 3MF 也能拿到名字） */
  const nameByPlate = new Map<number, string>()
  for (const key of Object.keys(files)) {
    const m = key.match(/^metadata\/plate_(\d+)\.json$/i)
    if (!m) continue
    const text = readText(key)
    if (!text) continue
    try {
      const j = JSON.parse(text) as { bbox_objects?: { name?: unknown }[] }
      const nm = j.bbox_objects?.find((b) => typeof b.name === 'string')?.name
      if (typeof nm === 'string') nameByPlate.set(Number(m[1]), nm)
    } catch {
      /* 单张盘缩略配置读不了不该挡住整份模型 */
    }
  }

  /* 3) 取每个顶层对象的网格 */
  const allTop = [...modelObjs.values()]
  const targets = plateOfObject.size
    ? allTop.filter((o) => plateOfObject.has(o.id))
    : allTop.filter((o) => o.comps.some((c) => c.path) || o.inner.includes('<mesh'))

  const plates: PlateModel[] = []
  for (const obj of targets) {
    const verts: number[] = []
    const tris: number[] = []
    for (const comp of obj.comps) {
      if (!comp.path) continue
      const xml = readText(comp.path)
      if (!xml) continue
      const mesh = parseMeshFromXml(xml, comp.objectid)
      if (!mesh) continue
      const base = verts.length / 3
      verts.push(...mesh.verts)
      for (const t of mesh.tris) tris.push(t + base)
    }
    if (!obj.comps.length && obj.inner.includes('<mesh')) {
      const mesh = parseMeshFromXml(obj.inner, obj.id)
      if (mesh) {
        verts.push(...mesh.verts)
        for (const t of mesh.tris) tris.push(t)
      }
    }
    if (!tris.length || !verts.length) continue

    let minX = Infinity
    let minY = Infinity
    let minZ = Infinity
    let maxX = -Infinity
    let maxY = -Infinity
    let maxZ = -Infinity
    for (let k = 0; k < verts.length; k += 3) {
      const x = verts[k]
      const y = verts[k + 1]
      const z = verts[k + 2]
      if (x < minX) minX = x
      if (x > maxX) maxX = x
      if (y < minY) minY = y
      if (y > maxY) maxY = y
      if (z < minZ) minZ = z
      if (z > maxZ) maxZ = z
    }
    const positions = new Float32Array(verts.length)
    for (let k = 0; k < verts.length; k += 3) {
      positions[k] = verts[k] - minX
      positions[k + 1] = verts[k + 1] - minY
      positions[k + 2] = verts[k + 2] - minZ
    }
    const plateId = plateOfObject.get(obj.id) ?? null
    const name =
      nameByObject.get(obj.id) ?? (plateId !== null ? nameByPlate.get(plateId) : undefined) ?? `盘 ${plateId ?? '?'}`
    plates.push({
      plateId,
      objectId: obj.id,
      name,
      positions,
      indices: Uint32Array.from(tris),
      W: maxX - minX,
      H: maxY - minY,
      zMax: maxZ - minZ,
    })
  }
  if (!plates.length) throw new Error('3MF 里没有可用的网格')
  plates.sort((a, b) => (a.plateId ?? 1e9) - (b.plateId ?? 1e9) || a.name.localeCompare(b.name))
  return plates
}
