/** STL / OBJ 解析：输出面（可以是 n 边形）、顶点焊接结果与连通体 */

export interface Tri {
  /** 法线 z 分量（用来判「朝上面」） */
  nz: number
  /** 面的顶点，可能多于 3 个（OBJ 的 n 边形直接保留，不三角化） */
  v: [number, number, number][]
}

export interface Parsed {
  tris: Tri[]
  ascii: boolean
  vertices: number
  bbox: [number, number, number, number, number, number]
}

const EMPTY_BB: [number, number, number, number, number, number] = [
  Infinity,
  Infinity,
  Infinity,
  -Infinity,
  -Infinity,
  -Infinity,
]

function growBox(bb: number[], p: number[]) {
  for (let d = 0; d < 3; d += 1) {
    if (p[d] < bb[d]) bb[d] = p[d]
    if (p[d] > bb[d + 3]) bb[d + 3] = p[d]
  }
}

/**
 * 面法线的 z 分量，用 Newell 法从整个多边形算。
 * 不能只取前三个顶点做叉乘：字形轮廓的 n 边形常常头三个点就是共线的，
 * 叉乘出来是 0，那个面会被「朝上面」判据整片丢掉 —— 表现就是笔画随机缺一块。
 */
function normalZ(v: [number, number, number][]) {
  let nx = 0
  let ny = 0
  let nz = 0
  for (let i = 0; i < v.length; i += 1) {
    const a = v[i]
    const b = v[(i + 1) % v.length]
    nx += (a[1] - b[1]) * (a[2] + b[2])
    ny += (a[2] - b[2]) * (a[0] + b[0])
    nz += (a[0] - b[0]) * (a[1] + b[1])
  }
  const len = Math.hypot(nx, ny, nz)
  return len === 0 ? 0 : nz / len
}

function parseBinary(buf: ArrayBuffer): Parsed {
  const view = new DataView(buf)
  const n = view.getUint32(80, true)
  const tris: Tri[] = new Array(n)
  const bbox = [...EMPTY_BB]
  for (let i = 0; i < n; i += 1) {
    const o = 84 + i * 50
    const v: [number, number, number][] = []
    for (let k = 0; k < 3; k += 1) {
      const p = o + 12 + k * 12
      const pt: [number, number, number] = [
        view.getFloat32(p, true),
        view.getFloat32(p + 4, true),
        view.getFloat32(p + 8, true),
      ]
      v.push(pt)
      growBox(bbox, pt)
    }
    tris[i] = { nz: normalZ(v), v }
  }
  return { tris, ascii: false, vertices: n * 3, bbox: bbox as Parsed['bbox'] }
}

function parseAscii(text: string): Parsed {
  const tris: Tri[] = []
  const bbox = [...EMPTY_BB]
  const re = /vertex\s+(-?[\d.eE+]+)\s+(-?[\d.eE+]+)\s+(-?[\d.eE+]+)/g
  let v: [number, number, number][] = []
  let m = re.exec(text)
  while (m !== null) {
    const pt: [number, number, number] = [Number(m[1]), Number(m[2]), Number(m[3])]
    growBox(bbox, pt)
    v.push(pt)
    if (v.length === 3) {
      tris.push({ nz: normalZ(v), v })
      v = []
    }
    m = re.exec(text)
  }
  return { tris, ascii: true, vertices: tris.length * 3, bbox: bbox as Parsed['bbox'] }
}

/** OBJ：只吃 v 与 f，n 边形原样保留（Blender 平面件导出后每个轮廓就是一个 n 边形） */
function parseObj(text: string): Parsed {
  const verts: [number, number, number][] = []
  const tris: Tri[] = []
  const bbox = [...EMPTY_BB]
  for (const raw of text.split('\n')) {
    const line = raw.trim()
    if (line.startsWith('v ')) {
      const p = line.slice(2).trim().split(/\s+/)
      const pt: [number, number, number] = [Number(p[0]), Number(p[1]), Number(p[2])]
      verts.push(pt)
      growBox(bbox, pt)
    } else if (line.startsWith('f ')) {
      const ids = line
        .slice(2)
        .trim()
        .split(/\s+/)
        .map((tok) => {
          const i = Number(tok.split('/')[0])
          return i > 0 ? i - 1 : verts.length + i
        })
      if (ids.length < 3) continue
      const v = ids.map((i) => verts[i]).filter(Boolean)
      if (v.length < 3) continue
      tris.push({ nz: normalZ(v), v })
    }
  }
  return { tris, ascii: true, vertices: verts.length, bbox: bbox as Parsed['bbox'] }
}

export function parseStl(buf: ArrayBuffer): Parsed {
  const n = buf.byteLength >= 84 ? new DataView(buf).getUint32(80, true) : 0
  if (buf.byteLength >= 84 && 84 + n * 50 === buf.byteLength) return parseBinary(buf)
  const text = new TextDecoder().decode(buf)
  if (/^\s*solid/i.test(text.slice(0, 512)) && /facet\s+normal/i.test(text.slice(0, 4096))) {
    return parseAscii(text)
  }
  if (/^\s*(v|o|#|g|usemtl|mtllib)\s/m.test(text.slice(0, 2048))) return parseObj(text)
  throw new Error('无法识别的文件：不是二进制/ASCII STL，也不像 OBJ')
}

/**
 * 自动摆正：平板件不管从哪个轴向导出，都把「最薄的那个轴」转成 Z。
 * Blender 的 OBJ 导出默认 Forward -Z / Up Y，模型会躺在 XZ 平面上；
 * 顶视投影如果死认 Z 轴，那种文件就什么都看不到 —— 所以按实测厚度找轴。
 */
export function reorient(parsed: Parsed): { axis: 'x' | 'y' | 'z'; plane: string } {
  const ex = parsed.bbox[3] - parsed.bbox[0]
  const ey = parsed.bbox[4] - parsed.bbox[1]
  const ez = parsed.bbox[5] - parsed.bbox[2]
  const thin = ez <= ex && ez <= ey ? 2 : ey <= ex ? 1 : 0
  if (thin === 2) return { axis: 'z', plane: 'XY' }

  // 必须用真旋转，不能只交换两个轴：交换是镜像（行列式 -1），图会左右/上下翻过来。
  // thin=1（Up=Y）：绕 X 转 90°，(x, y, z) → (x, -z, y)
  // thin=0（Up=X）：轴循环一次，(x, y, z) → (y, z, x)
  const map = (p: [number, number, number]): [number, number, number] =>
    thin === 1 ? [p[0], -p[2], p[1]] : [p[1], p[2], p[0]]

  const bb = [...EMPTY_BB]
  for (const t of parsed.tris) {
    t.v = t.v.map(map)
    t.nz = normalZ(t.v)
    for (const p of t.v) growBox(bb, p)
  }
  parsed.bbox = bb as Parsed['bbox']
  return { axis: thin === 1 ? 'y' : 'x', plane: thin === 1 ? 'XZ' : 'YZ' }
}

/**
 * 按焊接后的顶点连通性切分壳体。
 * weld 精度决定「多近算同一个点」—— 太小会把本该相连的面切开，太大会把相邻件粘一起。
 */
export function splitComponents(tris: Tri[], weld: number): { groups: Tri[][]; vertices: number } {
  const q = 1 / Math.max(weld, 1e-6)
  const key = (p: number[]) =>
    `${Math.round(p[0] * q)},${Math.round(p[1] * q)},${Math.round(p[2] * q)}`

  const idx = new Map<string, number>()
  const parent: number[] = []
  const find = (a: number): number => {
    let r = a
    while (parent[r] !== r) r = parent[r]
    while (parent[a] !== r) {
      const next = parent[a]
      parent[a] = r
      a = next
    }
    return r
  }
  const vid = (p: number[]) => {
    const k = key(p)
    let i = idx.get(k)
    if (i === undefined) {
      i = parent.length
      idx.set(k, i)
      parent.push(i)
    }
    return i
  }

  const ids = new Array<number>(tris.length)
  for (let i = 0; i < tris.length; i += 1) {
    const t = tris[i]
    const first = vid(t.v[0])
    for (let k = 1; k < t.v.length; k += 1) {
      const r = find(first)
      parent[find(vid(t.v[k]))] = r
    }
    ids[i] = first
  }

  const groups = new Map<number, Tri[]>()
  for (let i = 0; i < tris.length; i += 1) {
    const r = find(ids[i])
    let g = groups.get(r)
    if (!g) {
      g = []
      groups.set(r, g)
    }
    g.push(tris[i])
  }
  return { groups: [...groups.values()], vertices: idx.size }
}
