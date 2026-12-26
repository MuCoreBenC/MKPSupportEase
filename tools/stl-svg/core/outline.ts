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

/* ---------- 重叠三角面并集的干净轮廓 ---------- */

/** 闭环 Douglas-Peucker：去掉三角化留下的细碎折点，同时保住字的尖角与弧线 */
function rdpOpen(pts: Pt[], tol: number): Pt[] {
  const n = pts.length
  if (n < 3) return pts.slice()
  const keep = new Array<boolean>(n).fill(false)
  keep[0] = true
  keep[n - 1] = true
  const stack: [number, number][] = [[0, n - 1]]
  while (stack.length > 0) {
    const [a, b] = stack.pop() as [number, number]
    if (b <= a + 1) continue
    const [ax, ay] = pts[a]
    const [bx, by] = pts[b]
    const vx = bx - ax
    const vy = by - ay
    const len = Math.hypot(vx, vy)
    let best = -1
    let bestD = tol
    for (let i = a + 1; i < b; i += 1) {
      const [x, y] = pts[i]
      const d =
        len < 1e-12
          ? Math.hypot(x - ax, y - ay)
          : Math.abs((x - ax) * vy - (y - ay) * vx) / len
      if (d > bestD) {
        bestD = d
        best = i
      }
    }
    if (best >= 0) {
      keep[best] = true
      stack.push([a, best], [best, b])
    }
  }
  return pts.filter((_, i) => keep[i])
}

function simplifyLoop(loop: Pt[], tol: number): Pt[] {
  if (tol <= 0 || loop.length < 5) return loop
  const n = loop.length
  let far = 1
  let best = -1
  for (let i = 1; i < n; i += 1) {
    const dx = loop[i][0] - loop[0][0]
    const dy = loop[i][1] - loop[0][1]
    const d = dx * dx + dy * dy
    if (d > best) {
      best = d
      far = i
    }
  }
  const a = rdpOpen(loop.slice(0, far + 1), tol)
  const b = rdpOpen([...loop.slice(far), loop[0]], tol)
  const out = [...a.slice(0, -1), ...b.slice(0, -1)]
  return out.length >= 3 ? out : loop
}

/**
 * 重叠三角面并集的**干净外轮廓**（不导出原始三角面）。
 *
 * 有些 STL 的字形/图形由互相重叠的小三角面拼成（SVG 拉伸常见）：它们之间
 * 不共享顶点，甚至边与边交叉，靠 `loopsOf` 的「只留一次性边」会丢面积、
 * 而直接把每个三角面用 nonzero 画出来虽然准，但输出的是上千条三角边，
 * 放大/描边看会有锯齿与杂乱折线。
 *
 * 做法：把所有朝上三角面的边按交点拆成子段 → 取左右两侧「一侧被盖住、
 * 一侧没盖住」的子段作为并集边界（统一朝内左侧）→ 串成闭环 → RDP 简化。
 * 返回的环互不重叠，走普通 evenodd 填充即可（孔洞是反向环）。
 */
export function unionOutline(tris: Tri[], geom: GeomOptions): Outline {
  interface Tri2 {
    a: Pt
    b: Pt
    c: Pt
  }
  const T: Tri2[] = []
  for (const t of tris) {
    if (up(t, geom) <= geom.nzMin) continue
    for (let k = 1; k + 1 < t.v.length; k += 1) {
      const a: Pt = [t.v[0][0], t.v[0][1]]
      const b: Pt = [t.v[k][0], t.v[k][1]]
      const c: Pt = [t.v[k + 1][0], t.v[k + 1][1]]
      const cr = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
      if (Math.abs(cr) < 1e-12) continue
      if (cr > 0) T.push({ a, b, c })
      else T.push({ a, b: c, c: b })
    }
  }
  if (T.length === 0) return { loops: [], open: false, rawPoints: 0 }

  const QK = 1e5
  const vkey = (x: number, y: number) => `${Math.round(x * QK)},${Math.round(y * QK)}`
  const cross = (ax: number, ay: number, bx: number, by: number) => ax * by - ay * bx

  // 1) 全部三角边，两两求交点/共线端点，记录每条边的拆分参数
  const edges: [Pt, Pt][] = []
  for (const t of T) edges.push([t.a, t.b], [t.b, t.c], [t.c, t.a])
  const nE = edges.length
  const ts: number[][] = Array.from({ length: nE }, () => [0, 1])
  const bbox = edges.map(([a, b]) => [
    Math.min(a[0], b[0]),
    Math.min(a[1], b[1]),
    Math.max(a[0], b[0]),
    Math.max(a[1], b[1]),
  ])
  const addT = (i: number, t: number) => {
    if (t > 1e-9 && t < 1 - 1e-9) ts[i].push(t)
  }
  for (let i = 0; i < nE; i += 1) {
    const [p, p2] = edges[i]
    const rx = p2[0] - p[0]
    const ry = p2[1] - p[1]
    const rl = Math.hypot(rx, ry)
    if (rl < 1e-12) continue
    for (let j = i + 1; j < nE; j += 1) {
      if (
        bbox[i][2] < bbox[j][0] - 1e-6 ||
        bbox[j][2] < bbox[i][0] - 1e-6 ||
        bbox[i][3] < bbox[j][1] - 1e-6 ||
        bbox[j][3] < bbox[i][1] - 1e-6
      ) {
        continue
      }
      const [q, q2] = edges[j]
      const sx = q2[0] - q[0]
      const sy = q2[1] - q[1]
      const sl = Math.hypot(sx, sy)
      if (sl < 1e-12) continue
      const den = cross(rx, ry, sx, sy)
      const qpx = q[0] - p[0]
      const qpy = q[1] - p[1]
      // 近共线：按投影拆端点（避免近似平行时交点公式病态）
      if (Math.abs(den) <= 1e-4 * rl * sl) {
        if (
          Math.abs(cross(qpx, qpy, rx, ry)) <= 2e-4 * rl &&
          Math.abs(cross(p[0] - q[0], p[1] - q[1], sx, sy)) <= 2e-4 * sl
        ) {
          const r2 = rx * rx + ry * ry
          const s2 = sx * sx + sy * sy
          for (const pt of [q, q2]) addT(i, ((pt[0] - p[0]) * rx + (pt[1] - p[1]) * ry) / r2)
          for (const pt of [p, p2]) addT(j, ((pt[0] - q[0]) * sx + (pt[1] - q[1]) * sy) / s2)
        }
        continue
      }
      const t = cross(qpx, qpy, sx, sy) / den
      const u = cross(qpx, qpy, rx, ry) / den
      if (t >= -1e-7 && t <= 1 + 1e-7 && u >= -1e-7 && u <= 1 + 1e-7) {
        addT(i, t)
        addT(j, u)
      }
    }
  }

  // 2) 拆出的唯一子段（两个方向只留一份）
  const seen = new Set<string>()
  const segs: [number, number, number, number][] = []
  for (let i = 0; i < nE; i += 1) {
    const [p, p2] = edges[i]
    const list = [...new Set(ts[i].map((t) => Math.round(t * 1e9) / 1e9))].sort((a, b) => a - b)
    for (let k = 0; k + 1 < list.length; k += 1) {
      const t0 = list[k]
      const t1 = list[k + 1]
      if (t1 - t0 < 1e-9) continue
      const ax = p[0] + (p2[0] - p[0]) * t0
      const ay = p[1] + (p2[1] - p[1]) * t0
      const bx = p[0] + (p2[0] - p[0]) * t1
      const by = p[1] + (p2[1] - p[1]) * t1
      const ka = vkey(ax, ay)
      const kb = vkey(bx, by)
      if (ka === kb) continue
      const key = ka < kb ? `${ka}|${kb}` : `${kb}|${ka}`
      if (seen.has(key)) continue
      seen.add(key)
      segs.push([ax, ay, bx, by])
    }
  }

  const inTri = (x: number, y: number, t: Tri2) => {
    const d1 = cross(t.b[0] - t.a[0], t.b[1] - t.a[1], x - t.a[0], y - t.a[1])
    const d2 = cross(t.c[0] - t.b[0], t.c[1] - t.b[1], x - t.b[0], y - t.b[1])
    const d3 = cross(t.a[0] - t.c[0], t.a[1] - t.c[1], x - t.c[0], y - t.c[1])
    return d1 >= 0 && d2 >= 0 && d3 >= 0
  }
  const inside = (x: number, y: number) => {
    for (const t of T) {
      if (
        x < Math.min(t.a[0], t.b[0], t.c[0]) ||
        x > Math.max(t.a[0], t.b[0], t.c[0]) ||
        y < Math.min(t.a[1], t.b[1], t.c[1]) ||
        y > Math.max(t.a[1], t.b[1], t.c[1])
      ) {
        continue
      }
      if (inTri(x, y, t)) return true
    }
    return false
  }

  // 3) 只留并集边界，并统一成「内部在左侧」
  const oriented: [number, number, number, number][] = []
  for (const [ax, ay, bx, by] of segs) {
    const dx = bx - ax
    const dy = by - ay
    const len = Math.hypot(dx, dy)
    if (len < 1e-9) continue
    const nx = -dy / len
    const ny = dx / len
    const mx = (ax + bx) / 2
    const my = (ay + by) / 2
    const eps = Math.min(len * 0.1, 1e-6)
    const L = inside(mx + nx * eps, my + ny * eps)
    const R = inside(mx - nx * eps, my - ny * eps)
    if (L && !R) oriented.push([ax, ay, bx, by])
    else if (!L && R) oriented.push([bx, by, ax, ay])
  }
  if (oriented.length === 0) return { loops: [], open: false, rawPoints: 0 }

  // 4) 串环：每点配出边表；岔口取从入射方向逆时针转得最少的一条（面始终在左）
  const out = new Map<string, number[]>()
  const nodes: { ax: number; ay: number; bx: number; by: number; used: boolean }[] = []
  oriented.forEach(([ax, ay, bx, by], i) => {
    const ka = vkey(ax, ay)
    const kb = vkey(bx, by)
    nodes.push({ ax, ay, bx, by, used: false })
    const list = out.get(ka)
    if (list) list.push(i)
    else out.set(ka, [i])
  })
  const loops: Pt[][] = []
  let open = false
  let rawPoints = 0
  for (let i = 0; i < nodes.length; i += 1) {
    if (nodes[i].used) continue
    const loop: Pt[] = []
    const startKey = vkey(nodes[i].ax, nodes[i].ay)
    let cur = i
    let last: (typeof nodes)[number] | null = null
    while (cur !== undefined && !nodes[cur].used) {
      const s = nodes[cur]
      s.used = true
      loop.push([s.ax, s.ay])
      last = s
      const cands = (out.get(vkey(s.bx, s.by)) ?? []).filter((k) => !nodes[k].used)
      if (cands.length === 0) {
        cur = undefined
        break
      }
      if (cands.length === 1) {
        cur = cands[0]
        continue
      }
      const inx = s.bx - s.ax
      const iny = s.by - s.ay
      let best = cands[0]
      let bestA = Infinity
      for (const k of cands) {
        const t = nodes[k]
        const ox = t.bx - t.ax
        const oy = t.by - t.ay
        let a = Math.atan2(cross(inx, iny, ox, oy), inx * ox + iny * oy)
        if (a <= 0) a += Math.PI * 2
        if (a < bestA) {
          bestA = a
          best = k
        }
      }
      cur = best
    }
    if (!last || vkey(last.bx, last.by) !== startKey || loop.length < 3) {
      open = true
      continue
    }
    rawPoints += loop.length
    const simple = simplifyLoop(loop, geom.tol)
    if (simple.length < 3) continue
    if (geom.minLoopArea > 0 && shoelace(simple) < geom.minLoopArea) continue
    loops.push(simple)
  }
  return { loops, open, rawPoints }
}

export { shoelace }
