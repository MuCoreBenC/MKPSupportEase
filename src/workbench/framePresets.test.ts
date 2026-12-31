/*
 * 加投影预设的纯函数：跨尺寸还原、三路匹配、清单解析。
 *
 * 不测 localStorage 那一层（测试环境是 node，没有 window）；store 只是把这些纯函数
 * 套上读写，行为已经在真机上调过。
 */
import { describe, expect, it } from 'vitest'

import {
  comboAt,
  matchCombo,
  matchShape,
  matchShadow,
  normalizeShape,
  normalizeShadow,
  parseBook,
  pruneBook,
  shadowAt,
  shadowFromParams,
  shapeAt,
  shapeFromParams,
} from './framePresets'
import type { ComboPreset, FrameShadow, FrameShape, PresetBook } from './framePresets'
import type { FrameParams } from './api'

const SHAPE: FrameShape = {
  insetX: 0.076,
  insetRight: 0.076,
  insetTop: 0.062,
  insetBottom: 0.121,
  radius: 48.3,
  smooth: 0.297,
  freeCanvas: true,
}

const SHADOW: FrameShadow = {
  blur: 26,
  offsetY: 34,
  alpha: 0.384,
  blurAmbient: 44,
  offsetAmbientY: 38,
  alphaAmbient: 0.383,
}

const PARAMS: FrameParams = { ...SHAPE, ...SHADOW }

const COMBO: ComboPreset = {
  name: '桌面全套',
  shape: SHAPE,
  shadow: SHADOW,
  shapeRef: '桌面形状',
  shadowRef: '桌面阴影',
  refShort: 1000,
}

function book(over: Partial<PresetBook> = {}): PresetBook {
  return { shapes: [], shadows: [], combos: [], ...over }
}

describe('参数拆成两组', () => {
  it('形状只拿形状那七个，阴影只拿阴影那六个', () => {
    expect(shapeFromParams(PARAMS)).toEqual(SHAPE)
    expect(shadowFromParams(PARAMS)).toEqual(SHADOW)
    expect(Object.keys({ ...shapeFromParams(PARAMS), ...shadowFromParams(PARAMS) })).toHaveLength(13)
  })
})

describe('跨尺寸还原', () => {
  it('圆角按内容短边等比，留白与平滑原样', () => {
    const at = shapeAt(SHAPE, 1000, 500)
    expect(at.radius).toBe(24.2)
    expect(at.insetX).toBe(SHAPE.insetX)
    expect(at.smooth).toBe(SHAPE.smooth)
  })

  it('缩放比夹在 0.2~3：差太远时按边界给', () => {
    expect(shapeAt(SHAPE, 1000, 100).radius).toBe(9.7)
    expect(shapeAt(SHAPE, 100, 100000).radius).toBe(144.9)
  })

  it('任一边尺寸未知就 1:1', () => {
    expect(shapeAt(SHAPE, 0, 800).radius).toBe(SHAPE.radius)
    expect(shapeAt(SHAPE, 800, 0).radius).toBe(SHAPE.radius)
  })

  it('阴影的模糊与偏移等比取整，浓度原样', () => {
    const at = shadowAt(SHADOW, 2000, 1000)
    expect(at).toEqual({
      blur: 13,
      offsetY: 17,
      alpha: SHADOW.alpha,
      blurAmbient: 22,
      offsetAmbientY: 19,
      alphaAmbient: SHADOW.alphaAmbient,
    })
  })
})

describe('勾选反推', () => {
  it('当前参数正好是某条（换算到当前尺寸后）就勾上', () => {
    const b = book({ shapes: [{ name: 'S', shape: SHAPE, refShort: 1000 }] })
    expect(matchShape(b, PARAMS, 1000)?.name).toBe('S')
    /* 圆角差 0.6px 以内仍算同一条 */
    expect(matchShape(b, { ...PARAMS, radius: 48.8 }, 1000)?.name).toBe('S')
    expect(matchShape(b, { ...PARAMS, radius: 50 }, 1000)).toBeNull()
  })

  it('自由画布不一致就不算同一条形状', () => {
    const b = book({ shapes: [{ name: 'S', shape: SHAPE, refShort: 1000 }] })
    expect(matchShape(b, { ...PARAMS, freeCanvas: false }, 1000)).toBeNull()
  })

  it('阴影用像素 ±1、浓度 0.01 的容差', () => {
    const b = book({ shadows: [{ name: 'X', shadow: SHADOW, refShort: 1000 }] })
    expect(matchShadow(b, { ...PARAMS, blur: 27, alpha: 0.39 }, 1000)?.name).toBe('X')
    expect(matchShadow(b, { ...PARAMS, blur: 40 }, 1000)).toBeNull()
  })

  it('组合要两侧都对上；单独改一侧就落空', () => {
    const b = book({ combos: [COMBO] })
    expect(matchCombo(b, PARAMS, 1000)?.name).toBe('桌面全套')
    expect(matchCombo(b, { ...PARAMS, insetTop: 0.2 }, 1000)).toBeNull()
    expect(matchCombo(b, { ...PARAMS, offsetAmbientY: -100 }, 1000)).toBeNull()
  })

  it('组合按当前尺寸还原后再比，换尺寸仍勾得上', () => {
    const b = book({ combos: [COMBO] })
    const at = comboAt(COMBO, 500)
    const params = { ...PARAMS, ...at.shape, ...at.shadow }
    expect(matchCombo(b, params, 500)?.name).toBe('桌面全套')
  })
})

describe('清单解析', () => {
  it('缺数值的条目按默认补齐，缺名字的跳过并计数', () => {
    const { book: parsed, dropped } = parseBook({
      shapes: [{ name: '半条', shape: { insetX: 0.1 } }, { name: '' }, { shape: SHAPE }],
      shadows: [{ name: 'X', shadow: { blur: 10 } }],
      combos: [],
    })
    expect(dropped).toBe(2)
    expect(parsed.shapes).toHaveLength(1)
    expect(parsed.shapes[0].shape.insetX).toBe(0.1)
    expect(parsed.shapes[0].shape.smooth).toBe(normalizeShape({}).smooth)
    expect(parsed.shadows[0].shadow.blur).toBe(10)
    expect(parsed.shadows[0].shadow.alpha).toBe(normalizeShadow({}).alpha)
    expect(parsed.shadows[0].refShort).toBe(0)
  })

  it('三个清单不齐就整份作废（宁可报错也不按半份用）', () => {
    expect(() => parseBook({ shapes: [] })).toThrow('三个清单不齐')
    expect(() => parseBook(null)).toThrow('三个清单不齐')
  })

  it('清理迁移：删掉「Bambu 截图」预设，保留其它', () => {
    const before = book({
      shapes: [
        { name: '桌面 2x', shape: SHAPE, refShort: 0 },
        { name: 'Bambu 截图', shape: SHAPE, refShort: 0 },
      ],
      shadows: [
        { name: 'X', shadow: SHADOW, refShort: 0 },
        { name: ' Bambu 截图 ', shadow: SHADOW, refShort: 0 },
      ],
      combos: [
        { ...COMBO, name: 'Bambu 截图' },
        { ...COMBO, name: '全套' },
      ],
    })
    const { book: after, changed } = pruneBook(before)
    expect(changed).toBe(true)
    expect(after.shapes.map((p) => p.name)).toEqual(['桌面 2x'])
    expect(after.shadows.map((p) => p.name)).toEqual(['X'])
    expect(after.combos.map((p) => p.name)).toEqual(['全套'])
    expect(pruneBook(after).changed).toBe(false)
  })
})
