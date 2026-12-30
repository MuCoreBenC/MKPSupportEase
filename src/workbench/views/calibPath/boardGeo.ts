/**
 * 从 3MF 网格里按高度层取「水平顶面三角形」—— 与旧独立编辑器一样的顶视底图数据。
 * 顶点已是归零后的 STL 坐标（x∈[0,W]、y∈[0,H]、z∈[0,zMax]）。
 */
import type { PlateModel } from './mesh3mf'

export type Tri2 = [[number, number], [number, number], [number, number]]

export interface BoardLayers {
  /** 由低到高的 z 标签（保留三位小数） */
  zs: string[]
  layers: Map<string, Tri2[]>
}

export function buildBoardLayers(plate: PlateModel): BoardLayers {
  const layers = new Map<string, Tri2[]>()
  const pos = plate.positions
  const idx = plate.indices
  for (let k = 0; k < idx.length; k += 3) {
    const a = idx[k] * 3
    const b = idx[k + 1] * 3
    const c = idx[k + 2] * 3
    const z1 = pos[a + 2]
    const z2 = pos[b + 2]
    const z3 = pos[c + 2]
    if (Math.abs(z1 - z2) < 0.005 && Math.abs(z2 - z3) < 0.005) {
      const z = z1.toFixed(3)
      let arr = layers.get(z)
      if (!arr) {
        arr = []
        layers.set(z, arr)
      }
      arr.push([
        [pos[a], pos[a + 1]],
        [pos[b], pos[b + 1]],
        [pos[c], pos[c + 1]],
      ])
    }
  }
  const zs = [...layers.keys()].sort((x, y) => parseFloat(x) - parseFloat(y))
  return { zs, layers }
}

export interface CoalescedLayers {
  /** 每层合并后的闭合轮廓环（mm 坐标，未翻转 Y；外环与孔环都在，SVG 用 evenodd 填充） */
  loops: Map<string, Array<Array<[number, number]>>>
}

const QUANT = 10000
const edgeKey = (u: number, v: number): string => `${Math.min(u, v)}_${Math.max(u, v)}`

/** 去掉共线 / 近共线折点，把碎边并成光滑轮廓（类似 Blender 有限溶解的显示层效果） */
function simplifyLoop(pts: Array<[number, number]>): Array<[number, number]> {
  const n = pts.length
  if (n < 3) return pts
  const out: Array<[number, number]> = []
  for (let i = 0; i < n; i++) {
    const prev = pts[(i - 1 + n) % n]
    const cur = pts[i]
    const next = pts[(i + 1) % n]
    if (Math.hypot(cur[0] - prev[0], cur[1] - prev[1]) < 0.015) continue
    const ax = cur[0] - prev[0]
    const ay = cur[1] - prev[1]
    const bx = next[0] - cur[0]
    const by = next[1] - cur[1]
    const la = Math.hypot(ax, ay)
    const lb = Math.hypot(bx, by)
    if (la < 1e-9 || lb < 1e-9) continue
    const cross = Math.abs(ax * by - ay * bx) / (la * lb)
    if (cross < 0.015) continue
    out.push(cur)
  }
  return out.length >= 3 ? out : pts
}

/**
 * 把同一高度的共面三角形合并成外轮廓环：量化焊接顶点 → 有向边抵消取真实边界 →
 * 沿有向边界追踪闭环 → 共线简化。只用于显示层描边，不改动 3MF/STL 原始三角数据。
 *
 * 与旧版「无向边奇偶」相比：内部共享边被相邻两个方向相反的三角形各用一次，
 * 净方向为 0；只有真正的外边界（含孔洞内壁）净方向非 0。这样即使齿层有
 * T 型节点、重复三角或共面重叠，也不会把内部三角对角线误当成边界描出来。
 */
export function coalesceLayerOutlines(layers: BoardLayers): CoalescedLayers {
  const loops = new Map<string, Array<Array<[number, number]>>>()
  for (const z of layers.zs) {
    const tris = layers.layers.get(z) ?? []
    const vid = new Map<string, number>()
    const coords: Array<[number, number]> = []
    const vertexIndex = (x: number, y: number): number => {
      const k = `${Math.round(x * QUANT)}_${Math.round(y * QUANT)}`
      let id = vid.get(k)
      if (id === undefined) {
        id = coords.length
        vid.set(k, id)
        coords.push([x, y])
      }
      return id
    }
    const dirCount = new Map<string, { u: number; v: number; n: number }>()
    const addDir = (u: number, v: number) => {
      const key = `${u}_${v}`
      const e = dirCount.get(key)
      if (e) e.n++
      else dirCount.set(key, { u, v, n: 1 })
    }
    for (const t of tris) {
      const ia = vertexIndex(t[0][0], t[0][1])
      const ib = vertexIndex(t[1][0], t[1][1])
      const ic = vertexIndex(t[2][0], t[2][1])
      if (ia === ib || ib === ic || ic === ia) continue
      addDir(ia, ib)
      addDir(ib, ic)
      addDir(ic, ia)
    }
    /* 净方向边：正向次数 > 反向次数（反向为孔洞/朝向不一致的抵消） */
    const adj = new Map<number, number[]>()
    for (const e of dirCount.values()) {
      const rev = dirCount.get(`${e.v}_${e.u}`)?.n ?? 0
      if (e.n <= rev) continue
      if (!adj.has(e.u)) adj.set(e.u, [])
      for (let k = 0; k < e.n - rev; k++) adj.get(e.u)!.push(e.v)
    }
    const usedEdge = new Set<string>()
    const found: Array<Array<[number, number]>> = []
    const turn = (a: number, b: number, c: number): number => {
      const p = coords[a]
      const q = coords[b]
      const r = coords[c]
      const ax = q[0] - p[0]
      const ay = q[1] - p[1]
      const bx = r[0] - q[0]
      const by = r[1] - q[1]
      const la = Math.hypot(ax, ay)
      const lb = Math.hypot(bx, by)
      if (la < 1e-9 || lb < 1e-9) return 0
      return (ax * bx + ay * by) / (la * lb)
    }
    for (const start of [...adj.keys()].sort((a, b) => a - b)) {
      for (let attempt = 0; attempt < (adj.get(start)?.length ?? 0); attempt++) {
        const loop: number[] = []
        let cur = start
        let prev = -1
        for (let guard = 0; guard < 200000; guard++) {
          loop.push(cur)
          const cands = (adj.get(cur) ?? []).filter((n) => !usedEdge.has(edgeKey(cur, n)))
          if (!cands.length) break
          /* T 型节点多出边时优先沿最直的方向走，跳过被切分的长边 */
          let next = cands[0]
          if (cands.length > 1 && prev >= 0) {
            let best = -Infinity
            for (const c of cands) {
              const score = turn(prev, cur, c)
              if (score > best) {
                best = score
                next = c
              }
            }
          }
          usedEdge.add(edgeKey(cur, next))
          prev = cur
          cur = next
          if (cur === start) break
        }
        if (loop.length >= 3 && cur === start) {
          const pts = simplifyLoop(loop.map((i) => coords[i]))
          if (pts.length >= 3) found.push(pts)
        }
      }
    }
    loops.set(z, found)
  }
  return { loops }
}

export interface StlDiscOutline {
  id: string
  cx: number
  cy: number
  r: number
  /** 闭合多边形 SVG 路径（已翻转 Y 到屏幕坐标 H - y） */
  d: string
}

/**
 * 从水平顶面三角形里提取「小圆片外轮廓」的真实网格边界与圆心（供圆环板对照 STL 位置）。
 * 找包含最多「小而近方形闭环」的那个高度层：wPlane 的 81 个圆片层会命中 81 个、底板外框只有 1 个所以被排除。
 */
export function stlDiscOutlines(layers: BoardLayers, H: number): StlDiscOutline[] {
  let best: { pts: Array<Array<[number, number]>>; score: number; z: number } | null = null

  for (const z of layers.zs) {
    const tris = layers.layers.get(z) ?? []
    const edgeCount = new Map<string, { n: number; u: number; v: number }>()
    const addEdge = (u: number, v: number) => {
      const a = Math.min(u, v)
      const b = Math.max(u, v)
      const key = `${a}_${b}`
      const e = edgeCount.get(key)
      if (e) e.n++
      else edgeCount.set(key, { n: 1, u, v })
    }
    /* 用坐标量化键合并共享顶点（不同三角形索引独立时也能连成边界） */
    const keyOf = (x: number, y: number): string => `${Math.round(x * 10000)}_${Math.round(y * 10000)}`
    const vid = new Map<string, number>()
    const coords: Array<[number, number]> = []
    const vertexIndex = (x: number, y: number): number => {
      const k = keyOf(x, y)
      let id = vid.get(k)
      if (id === undefined) {
        id = coords.length
        vid.set(k, id)
        coords.push([x, y])
      }
      return id
    }
    edgeCount.clear()
    for (const t of tris) {
      const ia = vertexIndex(t[0][0], t[0][1])
      const ib = vertexIndex(t[1][0], t[1][1])
      const ic = vertexIndex(t[2][0], t[2][1])
      addEdge(ia, ib)
      addEdge(ib, ic)
      addEdge(ic, ia)
    }
    const adj = new Map<number, number[]>()
    for (const e of edgeCount.values()) {
      if (e.n % 2 !== 1) continue
      if (!adj.has(e.u)) adj.set(e.u, [])
      if (!adj.has(e.v)) adj.set(e.v, [])
      adj.get(e.u)!.push(e.v)
      adj.get(e.v)!.push(e.u)
    }
    const used = new Set<number>()
    const smallLoops: Array<Array<[number, number]>> = []
    for (const start of [...adj.keys()].sort((a, b) => a - b)) {
      if (used.has(start)) continue
      const loop: number[] = []
      let cur = start
      let prev = -1
      for (let guard = 0; guard < 100000; guard++) {
        used.add(cur)
        loop.push(cur)
        const nb = (adj.get(cur) ?? []).filter((n) => n !== prev)
        if (nb.length === 0) break
        let next = nb.find((n) => n === start && loop.length > 2)
        if (next === undefined) next = nb.find((n) => !used.has(n))
        if (next === undefined) next = nb[0]
        prev = cur
        cur = next
        if (cur === start) break
      }
      if (loop.length < 6) continue
      const pts = loop.map((i) => coords[i])
      let minX = Infinity
      let maxX = -Infinity
      let minY = Infinity
      let maxY = -Infinity
      let area2 = 0
      for (let i = 0; i < pts.length; i++) {
        const [x1, y1] = pts[i]
        const [x2, y2] = pts[(i + 1) % pts.length]
        area2 += x1 * y2 - x2 * y1
        minX = Math.min(minX, x1)
        maxX = Math.max(maxX, x1)
        minY = Math.min(minY, y1)
        maxY = Math.max(maxY, y1)
      }
      const w = maxX - minX
      const h = maxY - minY
      const area = Math.abs(area2) / 2
      if (w > 2 && w < 8 && h > 2 && h < 8 && area > 4 && area < 30 && Math.abs(w / h - 1) < 0.25) {
        smallLoops.push(pts)
      }
    }
    const zf = parseFloat(z)
    if (
      smallLoops.length >= 4 &&
      (!best || smallLoops.length > best.score || (smallLoops.length === best.score && zf > best.z))
    ) {
      best = { pts: smallLoops, score: smallLoops.length, z: zf }
    }
  }

  if (!best) return []
  return best.pts.map((pts, i) => {
    const cx = pts.reduce((s, p) => s + p[0], 0) / pts.length
    const cy = pts.reduce((s, p) => s + p[1], 0) / pts.length
    const r = pts.reduce((s, p) => s + Math.hypot(p[0] - cx, p[1] - cy), 0) / pts.length
    const d =
      pts.map((p, k) => `${k === 0 ? 'M' : 'L'}${p[0].toFixed(3)} ${(H - p[1]).toFixed(3)}`).join('') + 'Z'
    return { id: `stldisc-${i}`, cx, cy, r, d }
  })
}
