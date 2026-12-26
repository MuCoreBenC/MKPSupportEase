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
