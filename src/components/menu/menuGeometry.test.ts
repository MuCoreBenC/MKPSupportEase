import { describe, expect, it } from 'vitest'
import { inSafeCorridor, placeSubmenu, pointInTriangle } from './menuGeometry'

const trigger = { left: 100, top: 100, right: 260, bottom: 130, width: 160, height: 30 }
const pop = { left: 100, top: 100, right: 260, bottom: 400, width: 160, height: 300 }
const container = { left: 0, top: 0, right: 900, bottom: 700, width: 900, height: 700 }

describe('二级菜单定位', () => {
  it('右侧有空间时向右展开，对齐触发项顶部', () => {
    const place = placeSubmenu({
      trigger,
      pop,
      container,
      submenu: { width: 160, height: 120 },
    })
    expect(place.side).toBe('right')
    expect(place.left).toBe(trigger.right - pop.left + 2)
    expect(place.top).toBe(trigger.top - pop.top)
  })

  it('压住父菜单时向左退让，右侧所需空间相应变少', () => {
    const place = placeSubmenu({
      trigger,
      pop,
      container,
      submenu: { width: 160, height: 120 },
      overlap: 12,
    })
    expect(place.side).toBe('right')
    expect(place.left).toBe(trigger.right - pop.left + 2 - 12)
  })

  it('右侧放不下时翻到左侧', () => {
    const narrow = { ...container, right: 300, width: 300 }
    const place = placeSubmenu({
      trigger,
      pop,
      container: narrow,
      submenu: { width: 80, height: 120 },
    })
    expect(place.side).toBe('left')
    expect(place.left).toBe(trigger.left - pop.left - 2 - 80)
  })

  it('底部越界时向上夹回层内', () => {
    const nearBottom = { ...container, bottom: 200 }
    const lowTrigger = { ...trigger, top: 160, bottom: 190 }
    const place = placeSubmenu({
      trigger: lowTrigger,
      pop,
      container: nearBottom,
      submenu: { width: 160, height: 120 },
    })
    expect(place.top).toBe(200 - 6 - 120 - pop.top)
  })
})

describe('安全悬停走廊', () => {
  const submenu = { left: 262, top: 100, right: 422, bottom: 220, width: 160, height: 120 }
  const anchor = { x: 240, y: 115 }

  it('从触发项移向子菜单的三角形内保持打开', () => {
    expect(
      inSafeCorridor({ pointer: { x: 300, y: 150 }, anchor, trigger, submenu, side: 'right' }),
    ).toBe(true)
  })

  it('在子菜单内保持打开', () => {
    expect(
      inSafeCorridor({ pointer: { x: 320, y: 150 }, anchor, trigger, submenu, side: 'right' }),
    ).toBe(true)
  })

  it('离开走廊且不在子菜单时关闭', () => {
    expect(
      inSafeCorridor({ pointer: { x: 180, y: 320 }, anchor, trigger, submenu, side: 'right' }),
    ).toBe(false)
  })

  it('没有鼠标锚点（键盘打开）时不算进入走廊', () => {
    expect(
      inSafeCorridor({ pointer: { x: 180, y: 320 }, anchor: null, trigger, submenu, side: 'right' }),
    ).toBe(false)
  })
})

describe('三角形包含', () => {
  it('内部点命中，外部点不命中', () => {
    const a = { x: 0, y: 0 }
    const b = { x: 10, y: 0 }
    const c = { x: 0, y: 10 }
    expect(pointInTriangle({ x: 2, y: 2 }, a, b, c)).toBe(true)
    expect(pointInTriangle({ x: 9, y: 9 }, a, b, c)).toBe(false)
  })
})
