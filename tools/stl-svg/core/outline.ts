/** 顶视轮廓：朝上面 → 一次性边 → 闭环 → 共线简化 */
import type { Tri } from './stl.ts'
import type { GeomOptions, Pt } from './types.ts'

export interface Outline {
  loops: Pt[][]
  /** 有环没闭合：模型有洞或法线翻转，标出来别静默吞掉 */
  open: boolean
  rawPoints: number
}

interface Edge {
  id: number
  from: string
  to: string
}

/**
 * 「这个面算不算朝上」。
 * 平板件（Blender 里压成一层面的那种）没有上下之分，法线朝哪都得算，
 * 否则翻了面的那几个面会被丢掉，图上就缺一块 —— 所以 absNormals 打开时取绝对值。
 */
const up = (t: Tri, geom: GeomOptions) => (geom.absNormals ? Math.abs(t.nz) : t.nz)

const shoelace = (loop: Pt[]) => {
  let s = 0
  for (let i = 0; i < loop.length; i += 1) {
    const a = loop[i]
    const b = loop[(i + 1) % loop.length]
    s += a[0] * b[1] - b[0] * a[1]
  }
  return Math.abs(s) / 2
}

/**
 * 丢掉共线点：垂距 < tol 就删。
 * 但**方向反转的点必须留**（dot ≤ 0）：字形的孔（0、o、星号）在网格里是靠
 * 一条来回折返的「桥」把内圈接到外圈的，桥尖一被当共线点删掉，孔就填实成一坨。
 */
function simplify(loop: Pt[], tol: number): Pt[] {
  if (tol <= 0 || loop.length < 4) return loop
  const out: Pt[] = []
  const n = loop.length
  for (let i = 0; i < n; i += 1) {
    const a = out.length ? out[out.length - 1] : loop[(i - 1 + n) % n]
    const b = loop[i]
    const c = loop[(i + 1) % n]
    const ux = c[0] - a[0]
    const uy = c[1] - a[1]
    const len = Math.hypot(ux, uy)
    const d = len === 0 ? 0 : Math.abs((b[0] - a[0]) * uy - (b[1] - a[1]) * ux) / len
    const dot = (b[0] - a[0]) * (c[0] - b[0]) + (b[1] - a[1]) * (c[1] - b[1])
    if (d >= tol || dot <= 0) out.push(b)
  }
  return out.length >= 3 ? out : loop
}

function loopsOf(tris: Tri[], geom: GeomOptions) {
  const q = 1 / Math.max(geom.weld, 1e-6)
  const key = (p: number[]) => `${Math.round(p[0] * q)},${Math.round(p[1] * q)}`

  const pt = new Map<string, Pt>()
  const count = new Map<string, number>()
  const raw: [string, string, string][] = []

  const push = (a: number[], b: number[]) => {
    const ka = key(a)
    const kb = key(b)
    if (ka === kb) return
    pt.set(ka, [a[0], a[1]])
    pt.set(kb, [b[0], b[1]])
    const c = ka < kb ? `${ka}|${kb}` : `${kb}|${ka}`
    count.set(c, (count.get(c) ?? 0) + 1)
    raw.push([ka, kb, c])
  }

  for (const t of tris) {
    if (up(t, geom) <= geom.nzMin) continue
    for (let i = 0; i < t.v.length; i += 1) {
      push(t.v[i], t.v[(i + 1) % t.v.length])
    }
  }

  // 内部共享边成对出现，只留一次性边
  const edges: Edge[] = []
  const out = new Map<string, number[]>()
  for (const [ka, kb, c] of raw) {
    if (count.get(c) !== 1) continue
    const id = edges.length
    edges.push({ id, from: ka, to: kb })
    const list = out.get(ka)
    if (list) list.push(id)
    else out.set(ka, [id])
  }

  const vecOf = (e: Edge): Pt => {
    const a = pt.get(e.from) as Pt
    const b = pt.get(e.to) as Pt
    return [b[0] - a[0], b[1] - a[1]]
  }

  /**
   * 按边（不是按点）标记走过，岔口取「最顺时针」的一条。
   * 平面三角化会产生 T 型顶点，多个环共用一个点；按点标记会把外轮廓
   * 和孔洞串成一条锯齿状的假多边形 —— 第一版就是这么错的。
   */
  const used = new Set<number>()
  const loops: Pt[][] = []
  let open = false
  let rawPoints = 0

  for (const seed of edges) {
    if (used.has(seed.id)) continue
    let cur: Edge | undefined = seed
    const loop: Pt[] = [pt.get(seed.from) as Pt]
    let closed = false
    while (cur && !used.has(cur.id)) {
      used.add(cur.id)
      loop.push(pt.get(cur.to) as Pt)
      if (cur.to === seed.from) {
        closed = true
        break
      }
      const cands: Edge[] = (out.get(cur.to) ?? []).map((i) => edges[i]).filter((e) => !used.has(e.id))
      if (cands.length === 0) break
      if (cands.length === 1) {
        cur = cands[0]
        continue
      }
      const [ix, iy] = vecOf(cur)
      /**
       * 岔口选边的两种转法。平面三角化在 T 型顶点会让多个环共用一个点，
       * 选错转法会把外轮廓和孔洞串成一条锯齿状的假多边形。
       * cw：相对来向取最顺时针；ccw：相对来向的反向取最逆时针（经典面遍历）。
       */
      const turn = (v: Pt) => {
        const rx = geom.walk === 'ccw' ? -ix : ix
        const ry = geom.walk === 'ccw' ? -iy : iy
        const cross = rx * v[1] - ry * v[0]
        const dot = rx * v[0] + ry * v[1]
        const a = Math.atan2(cross, dot)
        if (geom.walk === 'ccw') return a < 0 ? a + Math.PI * 2 : a
        return a <= 0 ? -a : Math.PI * 2 - a
      }
      cur = cands.reduce((best: Edge, e: Edge) => (turn(vecOf(e)) < turn(vecOf(best)) ? e : best))
    }
    if (loop.length < 4) continue
    rawPoints += loop.length
    if (!closed) open = true
    const body = closed ? loop.slice(0, -1) : loop
    const simple = simplify(body, geom.tol)
    if (geom.minLoopArea > 0 && shoelace(simple) < geom.minLoopArea) continue
    loops.push(simple)
  }

  return { loops, open, rawPoints }
}

/**
 * 兜底画法：把每个朝上的三角面各自当一个环，用 nonzero 填充 —— 这就是投影的精确并集。
 * 用于「同一个壳体里朝上面分布在多个高度」的情况（比如带斜面的件）：
 * 那时不同高度的面在 2D 上互相重叠，一次性边判据会互相抵消，
 * 走出来是一条对角锯齿的假多边形（精调板内框第一版就是这么坏的）。
 * 代价是点数多、不能描边，好处是绝不出错。
 */
export function triangleFill(tris: Tri[], geom: GeomOptions): Outline {
  const loops: Pt[][] = []
  for (const t of tris) {
    if (up(t, geom) <= geom.nzMin) continue
    // n 边形按扇形拆开，与三角面一视同仁
    for (let k = 1; k + 1 < t.v.length; k += 1) {
      const a: Pt = [t.v[0][0], t.v[0][1]]
      const b: Pt = [t.v[k][0], t.v[k][1]]
      const c: Pt = [t.v[k + 1][0], t.v[k + 1][1]]
      const cross = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
      if (Math.abs(cross) < 1e-9) continue
      loops.push(cross > 0 ? [a, b, c] : [a, c, b]) // 统一逆时针，nonzero 才不打洞
    }
  }
  return { loops, open: false, rawPoints: loops.length * 3 }
}

/** 朝上面的高度跨度：超过容差说明这个壳体有斜面 / 多层面 */
export function upSpan(tris: Tri[], nzMin: number, absNormals = false): number {
  let lo = Infinity
  let hi = -Infinity
  for (const t of tris) {
    if ((absNormals ? Math.abs(t.nz) : t.nz) <= nzMin) continue
    for (const v of t.v) {
      if (v[2] < lo) lo = v[2]
      if (v[2] > hi) hi = v[2]
    }
  }
  return hi < lo ? 0 : hi - lo
}

/**
 * 面模式：一个面 = 一个形状，不做边抵消。
 * Blender 里压成一层面的平板件，每个 n 边形本身就是我们要的那条轮廓；
 * 若还按「一次性边」判据走，相邻共边的底板与刻度块会互相抵消，
 * 轮廓就断成一条条开口线（第一版导出的 OBJ 就是这么变成红线的）。
 */
export function faceOutline(tris: Tri[], geom: GeomOptions): Outline {
  const loops: Pt[][] = []
  let rawPoints = 0
  for (const t of tris) {
    if (up(t, geom) <= geom.nzMin) continue
    const loop: Pt[] = t.v.map((v) => [v[0], v[1]] as Pt)
    rawPoints += loop.length
    const simple = simplify(loop, geom.tol)
    if (simple.length < 3) continue
    if (geom.minLoopArea > 0 && shoelace(simple) < geom.minLoopArea) continue
    loops.push(simple)
  }
  return { loops, open: false, rawPoints }
}

/** 按顶面高度分桶各求一遍：共面的不同零件不会互相污染 */
export function outlineOf(tris: Tri[], geom: GeomOptions): Outline {
  if (!geom.byZ) return loopsOf(tris, geom)

  const buckets = new Map<number, Tri[]>()
  for (const t of tris) {
    const zTop = Math.max(...t.v.map((v) => v[2]))
    const b = Math.round(zTop / Math.max(geom.zBucket, 1e-4))
    const list = buckets.get(b)
    if (list) list.push(t)
    else buckets.set(b, [t])
  }

  const merged: Outline = { loops: [], open: false, rawPoints: 0 }
  for (const list of buckets.values()) {
    const r = loopsOf(list, geom)
    merged.loops.push(...r.loops)
    merged.open = merged.open || r.open
    merged.rawPoints += r.rawPoints
  }
  return merged
}

export { shoelace }
