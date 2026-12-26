/** 角色判定与刻度自动编号 */
import type { GroupOptions, Role, Shape, ShapePatch } from './types.ts'

interface Cluster {
  w: number
  h: number
  items: Shape[]
}

/**
 * 尺寸聚类：尺寸相近就算同一批刻度块。
 * 第一版要求「尺寸字符串完全相同」，结果「0」号格因为多了一圈笔尖导引特征
 * 被漏掉，11 个只认出 10 个 —— 所以这里必须带容差。
 */
function clusterBySize(shapes: Shape[], tol: number, minSize: number): Cluster[] {
  const list = shapes.filter((s) => s.w >= minSize && s.h >= minSize)
  const clusters: Cluster[] = []
  for (const s of list) {
    const hit = clusters.find((c) => Math.abs(c.w - s.w) <= tol && Math.abs(c.h - s.h) <= tol)
    if (hit) {
      hit.items.push(s)
      hit.w = (hit.w * (hit.items.length - 1) + s.w) / hit.items.length
      hit.h = (hit.h * (hit.items.length - 1) + s.h) / hit.items.length
    } else {
      clusters.push({ w: s.w, h: s.h, items: [s] })
    }
  }
  return clusters
}

const fmt = (v: number, decimals: number) => {
  const s = Math.abs(v).toFixed(decimals)
  if (Number(s) === 0) return '0'
  return `${v > 0 ? '+' : '-'}${s}`
}

/** pad 按 x（或 y）排序，依次给 value / label / index */
export function renumber(shapes: Shape[], group: GroupOptions): void {
  const axis = group.order === 'x' ? 0 : 1
  // 规格定标的板（一次性 Z/XY 等）自带 value/label/index/axis，不能被公式重编号覆盖
  const pads = shapes
    .filter((s) => s.role === 'pad' && !s.calibrated)
    .sort((a, b) => a.bbox[axis] - b.bbox[axis] || a.bbox[1 - axis] - b.bbox[1 - axis])
  pads.forEach((s, i) => {
    const value = Number((group.valueFrom + group.valueStep * i).toFixed(6))
    s.index = i
    s.value = value
    s.label = fmt(value, group.valueDecimals)
  })
  // 非 pad 不带刻度值，避免导出物里出现过期的旧值（定标热区除外）
  for (const s of shapes) {
    if (s.role !== 'pad' && !s.calibrated) {
      delete s.value
      delete s.label
      delete s.index
    }
  }
}

/**
 * 把「上次手工改过的图形」认回来：按包围盒中心 + 尺寸就近匹配。
 * 手工改过的一律 locked，之后自动分类不再覆盖它。
 */
export function applyShapePatches(shapes: Shape[], patches: ShapePatch[] | undefined) {
  if (!patches?.length) return shapes
  const used = new Set<number>()
  for (const s of shapes) {
    const cx = (s.bbox[0] + s.bbox[2]) / 2
    const cy = (s.bbox[1] + s.bbox[3]) / 2
    const near = Math.max(Math.max(s.w, s.h) * 0.25, 0.2)
    let best = -1
    let bestScore = Infinity
    patches.forEach((p, i) => {
      if (used.has(i)) return
      const dc = Math.hypot(p.match.center[0] - cx, p.match.center[1] - cy)
      if (dc > near) return
      const dw = Math.abs(p.match.size[0] - s.w) / Math.max(p.match.size[0], s.w, 0.01)
      const dh = Math.abs(p.match.size[1] - s.h) / Math.max(p.match.size[1], s.h, 0.01)
      if (dw > 0.2 || dh > 0.2) return
      const score = dc + (dw + dh) * Math.max(s.w, s.h)
      if (score < bestScore) {
        bestScore = score
        best = i
      }
    })
    if (best < 0) continue
    const p = patches[best]
    used.add(best)
    if (p.role) {
      s.role = p.role
      s.locked = true
    }
    if (p.hidden !== undefined) s.hidden = p.hidden
    if (p.value !== undefined) s.value = p.value
    if (p.label !== undefined) s.label = p.label
    if (p.axis !== undefined) s.axis = p.axis
    if (p.calibrated) s.calibrated = true
  }
  return shapes
}

export function classify(shapes: Shape[], group: GroupOptions): Shape[] {
  if (shapes.length === 0) return shapes

  const clusters = clusterBySize(shapes, group.padSizeTol, group.padMinSize)
  const padSet = new Set<Shape>()
  for (const c of clusters) {
    if (c.items.length >= group.padMinCount) c.items.forEach((s) => padSet.add(s))
  }

  const maxArea = Math.max(...shapes.map((s) => s.area))

  for (const s of shapes) {
    if (s.locked) continue
    const long = Math.max(s.w, s.h)
    const short = Math.max(Math.min(s.w, s.h), 0.01)
    let role: Role
    if (padSet.has(s)) role = 'pad'
    else if (s.area === maxArea) role = 'plate'
    else if (long / short >= group.markRatio && long >= group.padMinSize) role = 'mark'
    else if (long <= group.glyphMax) role = 'glyph'
    else role = 'plate'
    s.role = role
  }

  renumber(shapes, group)
  return shapes
}
