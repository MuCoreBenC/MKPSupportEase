/**
 * 左下角页面扇形菜单的极坐标排布（纯函数，无 DOM 依赖）。
 *
 * 坐标系：原点在左下角触发钮，x 向右、y 向上，所有气泡都落在第一象限的
 * 1/4 扇形里。
 *
 * 排布算法：
 * - 3–6 项：单弧等角排开。半径随数量增长，保证相邻气泡间距 ≈ 80px 以上；
 * - 7–9 项：内外双弧，内圈 3–4 个、外圈 4–5 个，按数量对半拆；
 * - 10 项以上：按容量 3 / 4 / 5 / 6… 从内圈往外圈续铺，避免任何一圈挤在一起。
 * 每圈统一在 10°–80° 之间均匀展开（以 45° 为中轴），角度随页面下标单调递增。
 */

export const FAN_BUBBLE_HALF_W = 46
export const FAN_BUBBLE_HALF_H = 18

/** 页面超过 2 个才展开扇形菜单；两页维持点击直接翻页 */
export const FAN_MENU_MIN_PAGES = 3

/** 把结果页的 pages 数组原样转成菜单项（不筛掉提问页，后续新增页自动进入） */
export function buildPageFanItems<T extends string>(
  tabs: readonly T[],
  labelOf: (tab: T) => string,
): Array<{ id: string; label: string }> {
  return tabs.map((tab) => ({ id: tab, label: labelOf(tab) }))
}

export interface PageFanItem {
  /** 与传入的页面数组下标一一对应 */
  index: number
  /** 第几圈（0 开始，越大越靠外） */
  ring: number
  /** 相对原点的角度：0=右，90=正上 */
  angleDeg: number
  /** 相对原点的像素中心：x 向右、y 向上 */
  x: number
  y: number
}

export interface PageFanLayout {
  items: PageFanItem[]
  /** 最右/最上气泡中心相对原点的距离，供容器量尺寸 */
  maxX: number
  maxY: number
  /** 最远气泡中心的极径（决定扇面磨砂范围） */
  maxRadius: number
}

const ARC_START_DEG = 10
const ARC_END_DEG = 80

function ringAngles(k: number): number[] {
  if (k <= 1) return [45]
  const step = (ARC_END_DEG - ARC_START_DEG) / (k - 1)
  return Array.from({ length: k }, (_, i) => ARC_START_DEG + i * step)
}

function buildItems(counts: number[], radii: number[]): PageFanItem[] {
  const items: PageFanItem[] = []
  let index = 0
  counts.forEach((k, ring) => {
    const radius = radii[ring] ?? radii[radii.length - 1]
    for (const angleDeg of ringAngles(k)) {
      const rad = (angleDeg * Math.PI) / 180
      items.push({
        index,
        ring,
        angleDeg,
        x: Math.cos(rad) * radius,
        y: Math.sin(rad) * radius,
      })
      index += 1
    }
  })
  return items
}

export function layoutPageFan(count: number): PageFanLayout {
  if (!Number.isFinite(count) || count <= 0) {
    return { items: [], maxX: 0, maxY: 0, maxRadius: 0 }
  }

  const total = Math.floor(count)
  let counts: number[]
  let radii: number[]

  if (total <= 6) {
    /* 单弧：半径随数量增长，让气泡间距保持在约 80px 以上 */
    const radius = 150 + total * 26
    counts = [total]
    radii = [radius]
  } else if (total <= 9) {
    /* 双弧：内圈少、外圈多，径向间距约 95px */
    const inner = Math.min(4, Math.floor(total / 2))
    counts = [inner, total - inner]
    radii = [200, 295]
  } else {
    /* 多圈：内圈容量从 3 起逐圈 +1，半径每圈 +80px */
    const capacities = [3, 4, 5, 6, 7, 8]
    counts = []
    let remaining = total
    for (let ring = 0; remaining > 0; ring += 1) {
      const cap = capacities[ring] ?? 8
      const take = Math.min(cap, remaining)
      counts.push(take)
      remaining -= take
    }
    radii = counts.map((_, ring) => 135 + ring * 80)
  }

  const items = buildItems(counts, radii)
  let maxX = 0
  let maxY = 0
  let maxRadius = 0
  for (const item of items) {
    maxX = Math.max(maxX, item.x)
    maxY = Math.max(maxY, item.y)
    maxRadius = Math.max(maxRadius, Math.hypot(item.x, item.y))
  }
  return { items, maxX, maxY, maxRadius }
}

/** 给定布局，返回容器宽高与原点在容器内的像素位置（供定位/测试）。 */
export function fanOverlayBox(layout: PageFanLayout): {
  width: number
  height: number
  originX: number
  originY: number
} {
  const padLeft = FAN_BUBBLE_HALF_W + 12
  const padRight = 20
  const padBottom = FAN_BUBBLE_HALF_H + 12
  const padTop = 16
  return {
    originX: padLeft,
    originY: padBottom,
    width: padLeft + layout.maxX + FAN_BUBBLE_HALF_W + padRight,
    height: padBottom + layout.maxY + FAN_BUBBLE_HALF_H + padTop,
  }
}
