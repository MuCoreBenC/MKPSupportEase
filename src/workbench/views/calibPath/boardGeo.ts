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
