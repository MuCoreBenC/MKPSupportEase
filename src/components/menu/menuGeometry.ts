/*
 * 二级菜单的安全悬停几何（纯函数，便于单测）。
 *
 * 目标：指针从一级项移向子菜单时，只要还在「通往子菜单的走廊」里，子菜单就不关；
 * 离开走廊或进入别的区域才关闭。不依赖固定关闭延迟。
 *
 * 子菜单向内压 `overlap` 时与触发项的矩形相交，走廊按两者边界的并集算。
 */

export interface MenuPoint {
  x: number
  y: number
}

export interface MenuRect {
  left: number
  top: number
  right: number
  bottom: number
  width: number
  height: number
}

export function rectOf(el: {
  getBoundingClientRect(): {
    left: number
    top: number
    right: number
    bottom: number
    width: number
    height: number
  }
}): MenuRect {
  const r = el.getBoundingClientRect()
  return { left: r.left, top: r.top, right: r.right, bottom: r.bottom, width: r.width, height: r.height }
}

export function pointInRect(p: MenuPoint, r: MenuRect): boolean {
  return p.x >= r.left && p.x <= r.right && p.y >= r.top && p.y <= r.bottom
}

function sign(a: MenuPoint, b: MenuPoint, c: MenuPoint): number {
  return (a.x - c.x) * (b.y - c.y) - (b.x - c.x) * (a.y - c.y)
}

/** 三角形包含（含边界），容差 pad 让擦着边而过也算在内 */
export function pointInTriangle(p: MenuPoint, a: MenuPoint, b: MenuPoint, c: MenuPoint, pad = 4): boolean {
  const d1 = sign(p, a, b)
  const d2 = sign(p, b, c)
  const d3 = sign(p, c, a)
  const hasNeg = d1 < -pad * pad || d2 < -pad * pad || d3 < -pad * pad
  const hasPos = d1 > pad * pad || d2 > pad * pad || d3 > pad * pad
  return !(hasNeg && hasPos)
}

export type SubmenuSide = 'right' | 'left'

export interface SubmenuPlacement {
  side: SubmenuSide
  /** 相对一级菜单（`.pop`）左上角的坐标 */
  left: number
  top: number
}

/**
 * 计算子菜单落点：优先向右展开，右侧放不下就向左；上下越出层边界时夹回层内。
 * 坐标相对一级菜单容器左上角，便于 `position:absolute` 嵌在一级菜单里。
 */
export function placeSubmenu(input: {
  trigger: MenuRect
  pop: MenuRect
  container: MenuRect
  submenu: { width: number; height: number }
  edge?: number
  gap?: number
  /** 子菜单压住父菜单的宽度：向右展开时左缘从触发项右缘往回退这么多 */
  overlap?: number
}): SubmenuPlacement {
  const edge = input.edge ?? 6
  const gap = input.gap ?? 2
  const overlap = input.overlap ?? 0
  const { trigger, pop, container, submenu } = input
  const need = submenu.width + gap - overlap
  const roomRight = container.right - edge - trigger.right
  const roomLeft = trigger.left - (container.left + edge)
  const rightFits = roomRight >= need
  const leftFits = roomLeft >= need
  const side: SubmenuSide = rightFits || !leftFits ? 'right' : 'left'
  const layerLeft =
    side === 'right'
      ? trigger.right + gap - overlap
      : trigger.left - gap - submenu.width + overlap
  const minTop = container.top + edge
  const maxTop = Math.max(minTop, container.bottom - edge - submenu.height)
  const layerTop = Math.max(minTop, Math.min(trigger.top, maxTop))
  return {
    side,
    left: layerLeft - pop.left,
    top: layerTop - pop.top,
  }
}

/**
 * 指针是否仍在通往子菜单的安全走廊内。
 * 走廊 = 一级触发项 + 子菜单本身 + 两项之间的缝隙 + 由「离开触发项时指针位置」到子菜单近侧两角的三角形。
 */
export function inSafeCorridor(input: {
  pointer: MenuPoint
  /** 指针最后一次停在触发项上的位置；键盘打开时为 null（不按几何关闭） */
  anchor: MenuPoint | null
  trigger: MenuRect
  submenu: MenuRect
  side: SubmenuSide
  gap?: number
}): boolean {
  const { pointer, anchor, trigger, submenu, side } = input
  if (pointInRect(pointer, trigger) || pointInRect(pointer, submenu)) return true
  const gap = input.gap ?? 8
  const near = side === 'right' ? Math.min(trigger.right, submenu.left) : Math.min(submenu.right, trigger.left)
  const far = side === 'right' ? Math.max(trigger.right, submenu.left) : Math.max(submenu.right, trigger.left)
  const bridge: MenuRect = {
    left: near - gap,
    right: far + gap,
    top: Math.min(trigger.top, submenu.top),
    bottom: Math.max(trigger.bottom, submenu.bottom),
    width: 0,
    height: 0,
  }
  if (pointInRect(pointer, { ...bridge, width: bridge.right - bridge.left, height: bridge.bottom - bridge.top })) {
    return true
  }
  if (anchor === null) return false
  const nearTop: MenuPoint =
    side === 'right'
      ? { x: submenu.left, y: submenu.top }
      : { x: submenu.right, y: submenu.top }
  const nearBottom: MenuPoint =
    side === 'right'
      ? { x: submenu.left, y: submenu.bottom }
      : { x: submenu.right, y: submenu.bottom }
  return pointInTriangle(pointer, anchor, nearTop, nearBottom)
}
