import { describe, expect, it } from 'vitest'

import type { CompactTowerCollisionFacts, CompactTowerShape, ReportSnapshot } from '../../api'
import type { StringKey } from '../../i18n'
import { en } from '../../i18n/en'
import { ja } from '../../i18n/ja'
import { zhCN } from '../../i18n/zh-CN'
import { zhTW } from '../../i18n/zh-TW'
import {
  TOWER_BODY_MM,
  beamLayerOf,
  expandRect,
  headLayersOf,
  layerLabelKey,
  marginOf,
  modelPolysOf,
  partKey,
  primaryToolheadLayer,
  resolveTowerLook,
  shiftOf,
  sweepRectOf,
  towerLookFromShape,
  towerLookOf,
} from './compactTower'
import {
  fallbackModelBlocks,
  fitLabelX,
  frontFrameOf,
  leftFrameOf,
  modelProfileOf,
  nozzleConeOf,
  offenderBlocks,
  penOffsetsOf,
  penShapeOf,
  printableBoxOf,
  projectionRectOf,
  profileOf,
  rodGeometryOf,
  toolheadBlockOf,
  toolheadBoxesOf,
  topViewFrameOf,
  towerBlock,
  touchPointsOf,
} from './orthoView'

describe('无稀疏层图示 · 碰撞部件到文案键', () => {
  it('四个部件各有一句，未知/空值不硬套', () => {
    expect(partKey('nozzle')).toBe('compact.part.nozzle')
    expect(partKey('toolhead')).toBe('compact.part.toolhead')
    expect(partKey('rod')).toBe('compact.part.rod')
    expect(partKey('lid')).toBe('compact.part.lid')
    expect(partKey('unknown')).toBeNull()
    expect(partKey(null)).toBeNull()
    expect(partKey(undefined)).toBeNull()
  })
})

describe('无稀疏层图示 · 挪塔/建议塔位位移', () => {
  it('位置没动或没给目标 ⇒ 不画虚框和箭头', () => {
    expect(shiftOf([20, 20], null)).toBeNull()
    expect(shiftOf([20, 20], undefined)).toBeNull()
    expect(shiftOf([20, 20], [20, 20])).toBeNull()
  })

  it('双轴/单轴位移各自保留方向', () => {
    expect(shiftOf([20, 20], [180, 180])).toEqual([160, 160])
    expect(shiftOf([10, 10], [10, 4.5])).toEqual([0, -5.5])
    expect(shiftOf([10, 10], [31.5, 10])).toEqual([21.5, 0])
  })
})

describe('无稀疏层图示 · 塔形解析（复用 TowerCoreSvg）', () => {
  it('事实里带 towerShape 时按真实外形解析', () => {
    const shape: CompactTowerShape = {
      outerStructure: 'rib',
      bodyMm: 19.58,
      ribWidth: 8,
      ribExtraLength: 1.2,
      ribFilletWall: true,
    }
    expect(towerLookFromShape(shape)).toEqual({
      outer: 'rib',
      bodyMm: 19.58,
      ribWidth: 8,
      ribExtraLength: 1.2,
      ribFilletWall: true,
    })
    expect(towerLookFromShape({ outerStructure: 'unknown' })).toBeNull()
    expect(towerLookFromShape(null)).toBeNull()
    expect(towerLookFromShape({ outerStructure: 'brim' })?.bodyMm).toBe(TOWER_BODY_MM)
  })

  it('快照 IR 读 PascalCase；IR 缺字段时用 params 兜底', () => {
    const snap = {
      params: {},
      ir: {
        Wiping: { OuterStructure: 'rib' },
        Rib: { Width: 8, ExtraLength: 0, FilletWall: true },
      },
    } as unknown as ReportSnapshot
    expect(towerLookOf(snap)).toEqual({
      outer: 'rib',
      bodyMm: TOWER_BODY_MM,
      ribWidth: 8,
      ribExtraLength: 0,
      ribFilletWall: true,
    })

    const fromParams = {
      params: {
        'wiping.outer_structure': 'sheath',
        'wiping.rib_width': '3',
        'wiping.rib_extra_length': '1.5',
        'wiping.rib_fillet_wall': 'true',
      },
      ir: {},
    } as unknown as ReportSnapshot
    expect(towerLookOf(fromParams)).toEqual({
      outer: 'sheath',
      bodyMm: TOWER_BODY_MM,
      ribWidth: 3,
      ribExtraLength: 1.5,
      ribFilletWall: true,
    })
    expect(towerLookOf({ params: {}, ir: {} } as unknown as ReportSnapshot)).toBeNull()
    expect(towerLookOf(null)).toBeNull()
  })

  it('事实优先于快照；都没有 ⇒ 无塔形（退回矩形兜底）', () => {
    const snap = {
      params: {},
      ir: { Wiping: { OuterStructure: 'rib' }, Rib: { Width: 8 } },
    } as unknown as ReportSnapshot
    expect(resolveTowerLook({ outerStructure: 'brim' }, snap)?.outer).toBe('brim')
    expect(resolveTowerLook(null, snap)?.outer).toBe('rib')
    expect(resolveTowerLook(null, null)).toBeNull()
  })
})

describe('无稀疏层图示 · 分层工具头轮廓解析', () => {
  const layers = [
    { id: 'hotend', part: 'nozzle', fromZ: 1.9, sweep: { xMin: 13, xMax: 61, yMin: 13, yMax: 66 } },
    { id: 'shroud', part: 'toolhead', fromZ: 4.0, sweep: { xMin: -11, xMax: 84, yMin: -23, yMax: 128 } },
    { id: 'body', part: 'toolhead', fromZ: 23.6, sweep: { xMin: -10, xMax: 82, yMin: -21, yMax: 121 } },
    { id: 'beam', part: 'rod', fromZ: 25, sweep: { xMin: 0, xMax: 256, yMin: 53, yMax: 114 } },
  ]

  it('旧归档缺 headLayers / sweep 不合法 ⇒ 返回空，交给旧净空圈回退', () => {
    expect(headLayersOf({})).toEqual([])
    expect(headLayersOf(null)).toEqual([])
    expect(headLayersOf({ headLayers: [] })).toEqual([])
    expect(
      headLayersOf({
        headLayers: [
          { id: 'shroud', part: 'toolhead', fromZ: 4, sweep: { xMin: 10, xMax: 10, yMin: 0, yMax: 5 } },
          { id: 'beam', part: 'rod', fromZ: 25, sweep: { xMin: 0, xMax: 10, yMin: 0, yMax: 5 } },
        ],
      }),
    ).toHaveLength(1)
    expect(sweepRectOf(null)).toBeNull()
    expect(sweepRectOf(layers[0])).toEqual({ xMin: 13, xMax: 61, yMin: 13, yMax: 66 })
  })

  it('主工具头档取面积最大的 toolhead 档（导风罩），X 横梁按 id 命中', () => {
    expect(primaryToolheadLayer(layers)?.id).toBe('shroud')
    expect(primaryToolheadLayer(layers.filter((l) => l.part !== 'toolhead'))).toBeNull()
    expect(beamLayerOf(layers)?.id).toBe('beam')
    expect(beamLayerOf(layers.filter((l) => l.id !== 'beam'))).toBeNull()
  })

  it('分层档位各有一句文案键，未知 id 不硬套', () => {
    expect(layerLabelKey('hotend')).toBe('compact.tier.hotend')
    expect(layerLabelKey('shroud')).toBe('compact.tier.shroud')
    expect(layerLabelKey('body')).toBe('compact.tier.body')
    expect(layerLabelKey('beam')).toBe('compact.tier.beam')
    expect(layerLabelKey('lid')).toBeNull()
  })
})

describe('无稀疏层图示 · 正交视图与机身轮廓', () => {
  it('剪影点过滤非法值并排序；空/缺字段返回空', () => {
    expect(profileOf(undefined)).toEqual([])
    expect(profileOf([[1, 2]])).toEqual([])
    expect(
      profileOf([
        [10, 5],
        [2, 3],
        [NaN, 1],
        [4, 2],
      ]),
    ).toEqual([
      { h: 2, z: 3 },
      { h: 4, z: 2 },
      { h: 10, z: 5 },
    ])
  })

  const facts = {
    printable: { xMin: 0, xMax: 256, yMin: 0, yMax: 256 },
    towerBbox: { xMin: 20, xMax: 54.08, yMin: 20, yMax: 54.08 },
    towerHull: [
      [17.57, 17.57],
      [56.51, 17.57],
      [56.51, 56.51],
      [17.57, 56.51],
    ],
    compactedTopZ: 36.1,
    modelMaxZ: 141,
    clearance: { nozzleConeRadius: 4, bodyRadius: 73, rodHeight: 20, rodDistance: 56.5, lidHeight: 256, nozzleHeight: 4.76, spiralReach: 2.4, zHop: 0.4, frontExtra: 23 },
    worst: { part: 'toolhead', layerIndex: 653, layerZ: 139.4, towerZ: 36.1, allowedRise: 4, maxRise: 103.3, excess: 99.3, cellCount: 14 },
    headLayers: [
      { id: 'shroud', part: 'toolhead', fromZ: 4, sweep: { xMin: -11.43, xMax: 84.01, yMin: -22.93, yMax: 127.51 } },
      { id: 'beam', part: 'rod', fromZ: 20, sweep: { xMin: 0, xMax: 256, yMin: 52.77, yMax: 113.61 } },
    ],
    modelPolygons: [
      [
        [36, 34],
        [100, 30],
        [108, 70],
      ],
    ],
    offenders: [
      {
        part: 'toolhead',
        layerIndex: 653,
        layerZ: 139.4,
        towerZ: 36.1,
        allowedRise: 4,
        maxRise: 103.3,
        excess: 99.3,
        cellCount: 14,
        outline: [
          [59, 39],
          [73, 38],
          [74, 56],
        ],
      },
    ],
  } as unknown as Parameters<typeof modelProfileOf>[0]

  it('剪影优先事实折线，缺字段退回 modelPolygons + modelMaxZ 等高块', () => {
    expect(modelProfileOf(facts, 'x')).toBeNull()
    const blocks = fallbackModelBlocks(facts, 'x')
    expect(blocks).toHaveLength(1)
    expect(blocks[0]).toEqual({ h0: 36, h1: 108, z0: 0, z1: 141 })
    expect(fallbackModelBlocks(facts, 'y')[0]).toEqual({ h0: 30, h1: 70, z0: 0, z1: 141 })
    const withProfile = { ...facts, frontProfile: [[0, 0], [60, 80], [256, 0]] } as typeof facts
    expect(modelProfileOf(withProfile, 'x')).toHaveLength(3)
  })

  it('碰撞红块、塔块与工具头分层偏移', () => {
    const hit = offenderBlocks(facts, 'x')
    expect(hit).toHaveLength(1)
    expect(hit[0]).toEqual({ h0: 59, h1: 74, z0: 40.1, z1: 139.4 })
    expect(offenderBlocks(facts, 'y')[0]).toEqual({ h0: 38, h1: 56, z0: 40.1, z1: 139.4 })
    expect(towerBlock(facts, 'x')).toEqual({ h0: 20, h1: 54.08, z0: 0, z1: 36.1 })
    const boxes = toolheadBoxesOf(facts)
    // 只留 toolhead 档，减去 hull 外框（17.57..56.51）
    expect(boxes).toHaveLength(1)
    expect(boxes[0].id).toBe('shroud')
    expect(boxes[0].fromZ).toBe(4)
    expect(boxes[0].rx0).toBeCloseTo(-29.0, 5)
    expect(boxes[0].rx1).toBeCloseTo(27.5, 5)
    expect(boxes[0].ry0).toBeCloseTo(-40.5, 5)
    expect(boxes[0].ry1).toBeCloseTo(71.0, 5)
  })

  it('打印区缺字段时兜底 0..256', () => {
    const p = printableBoxOf({ printable: {} } as unknown as typeof facts)
    expect(p).toEqual({ xMin: 0, xMax: 256, yMin: 0, yMax: 256 })
  })

  it('正/左视外框包含模型、塔、工具头与 X 横杆，且留出足够空白', () => {
    const front = frontFrameOf(facts)
    const left = leftFrameOf(facts)
    // 9% 行程留白（256 * 0.09 ≈ 23mm），避免文字贴边截断
    expect(front.a0).toBeLessThanOrEqual(-23)
    expect(front.a1).toBeGreaterThanOrEqual(279)
    expect(left.a0).toBeLessThanOrEqual(-23)
    expect(left.a1).toBeGreaterThanOrEqual(279)
    expect(front.z0).toBeLessThan(0)
    // 塔高 36.1 + 工具头 23.6+62 = 121.7 / 实际高出 103.3+36.1=139.4 / 模型 141 + 14 留白
    expect(front.z1).toBeGreaterThan(150)
    expect(left.z0).toBe(front.z0)
    expect(left.z1).toBe(front.z1)
  })

  it('标签按估算宽度夹在图框内，左/右/居中都不会越界', () => {
    expect(fitLabelX(-5, '工具头范围 +4.0 mm', 6, 'start', 0, 100)).toBe(0)
    expect(fitLabelX(99, '工具头范围 +4.0 mm', 6, 'start', 0, 100)).toBeLessThan(0 + 100)
    expect(fitLabelX(110, '工具头范围 +4.0 mm', 6, 'end', 0, 100)).toBe(100)
    expect(fitLabelX(-5, '工具头范围 +4.0 mm', 6, 'end', 0, 100)).toBeGreaterThan(40)
    expect(fitLabelX(50, '工具头', 6, 'middle', 0, 100)).toBe(50)
    expect(fitLabelX(-99, '工具头', 6, 'middle', 0, 100)).toBeGreaterThanOrEqual(9)
  })

  it('工具头合并成单个长方形块（相对喷嘴），X 横杆用实测厚度与移动范围', () => {
    const head = toolheadBlockOf(facts)
    expect(head).not.toBeNull()
    expect(head?.rx0).toBeCloseTo(-29, 5)
    expect(head?.rx1).toBeCloseTo(27.5, 5)
    expect(head?.ry0).toBeCloseTo(-40.5, 5)
    expect(head?.ry1).toBeCloseTo(71, 5)
    expect(head?.fromZ).toBe(4)
    expect(head?.topZ).toBe(4 + 62)

    const rodFront = rodGeometryOf(facts, 'x')
    expect(rodFront.barH).toEqual([0, 256])
    expect(rodFront.sweepH).toEqual([0, 256])
    const cy = (20 + 54.08) / 2
    expect(rodFront.topBarY[0]).toBeCloseTo(cy + 35.2, 5)
    expect(rodFront.topBarY[1]).toBeCloseTo(cy + 57.1, 5)
    expect(rodFront.topSweepY[0]).toBeCloseTo(17.57 + 35.2, 5)
    expect(rodFront.topSweepY[1]).toBeCloseTo(56.51 + 57.1, 5)
    expect(rodFront.currentZ).toEqual([36.1 + 26, 36.1 + 52])
    expect(rodFront.sweepZ).toEqual([26, 36.1 + 52])
    const rodLeft = rodGeometryOf(facts, 'y')
    expect(rodLeft.barH[0]).toBeCloseTo(cy + 35.2, 5)
    expect(rodLeft.barH[1]).toBeCloseTo(cy + 57.1, 5)
    expect(rodLeft.sweepH).toEqual(rodFront.topSweepY)
    expect(rodLeft.topBarY).toEqual(rodLeft.barH)
    expect(rodLeft.sweepZ).toEqual(rodFront.sweepZ)
  })

  it('喷嘴点与笔尖点相差 frontExtra 偏移', () => {
    const pts = touchPointsOf(facts)
    const cx = (20 + 54.08) / 2
    const cy = (20 + 54.08) / 2
    expect(pts.nozzle).toEqual([cx, cy])
    expect(pts.pen).toEqual([cx, cy - 23])
    expect(pts.offset).toBe(23)
    const noExtra = touchPointsOf({ ...facts, clearance: { ...facts.clearance, frontExtra: 0 } } as typeof facts)
    expect(noExtra.offset).toBe(0)
    expect(noExtra.pen).toEqual(noExtra.nozzle)
  })

  it('顶视视口包住板外工具头范围、建议塔位并留出空白', () => {
    const view = topViewFrameOf(facts, null, [250, 250], null)
    /* 工具头范围左边伸到 -11.43（板外），视口还要再往左留白 */
    expect(view.x).toBeLessThan(-11.43)
    expect(view.y).toBeLessThan(0)
    /* 建议塔位 [250,250] 平移后塔框右缘 = 54.08 + 230 = 284.08，超出 256 板宽 */
    expect(view.x + view.w).toBeGreaterThan(284.08)
    expect(view.h).toBeGreaterThan(256)
    /* 视口把板面完整包含在内 */
    expect(view.x).toBeLessThanOrEqual(0)
    expect(view.y).toBeLessThanOrEqual(0)
    expect(view.x + view.w).toBeGreaterThanOrEqual(256)
    expect(view.y + view.h).toBeGreaterThanOrEqual(256)
  })

  it('模型轮廓优先真实 modelOutlines，旧归档缺省回退 modelPolygons', () => {
    const outline = [
      [40, 40],
      [60, 40],
      [60, 55],
      [80, 55],
      [80, 70],
    ]
    const newer = {
      ...facts,
      modelOutlines: [outline],
      modelPolygons: [[[0, 0], [1, 1], [2, 2]]],
    } as unknown as typeof facts
    expect(modelPolysOf(newer)).toEqual([outline])
    expect(modelPolysOf(facts)).toEqual([
      [
        [36, 34],
        [100, 30],
        [108, 70],
      ],
    ])
    expect(modelPolysOf({ modelOutlines: [], modelPolygons: [] })).toEqual([])
    expect(modelPolysOf(null)).toEqual([])
  })

  it('安全余量读取 collisionMargin / clearance.collisionMargin，缺省为 0', () => {
    expect(marginOf(facts)).toBe(0)
    expect(marginOf({ ...facts, collisionMargin: 5 } as typeof facts)).toBe(5)
    expect(
      marginOf({
        ...facts,
        clearance: { ...facts.clearance, collisionMargin: 8 },
      } as typeof facts),
    ).toBe(8)
    expect(marginOf({ ...facts, collisionMargin: 0 } as typeof facts)).toBe(0)
    expect(marginOf({ ...facts, collisionMargin: Number.NaN } as typeof facts)).toBe(0)
    expect(expandRect({ xMin: 10, xMax: 20, yMin: 30, yMax: 40 }, 5)).toEqual({
      xMin: 5,
      xMax: 25,
      yMin: 25,
      yMax: 45,
    })
    const view = topViewFrameOf({ ...facts, collisionMargin: 20 } as typeof facts, null, null, null)
    expect(view.x).toBeLessThan(-11.43 - 20)
  })

  it('正视/左视外框也把工具头扫掠与横杆纳入（靠边时不裁）', () => {
    const edge = {
      ...facts,
      towerBbox: { xMin: 2, xMax: 36.08, yMin: 2, yMax: 36.08 },
      towerHull: [
        [-0.43, -0.43],
        [38.51, -0.43],
        [38.51, 38.51],
        [-0.43, 38.51],
      ],
      headLayers: [
        { id: 'shroud', part: 'toolhead', fromZ: 4, sweep: { xMin: -31, xMax: 66, yMin: -48, yMax: 106 } },
        { id: 'beam', part: 'rod', fromZ: 20, sweep: { xMin: 0, xMax: 256, yMin: 37, yMax: 98 } },
      ],
    } as unknown as typeof facts
    const front = frontFrameOf(edge)
    const left = leftFrameOf(edge)
    expect(front.a0).toBeLessThan(-31)
    expect(front.a1).toBeGreaterThan(256)
    expect(left.a0).toBeLessThan(-48)
    expect(left.a1).toBeGreaterThan(256)
  })
})

describe('无稀疏层图示 · 三视角与净空文案四语齐全', () => {
  const keys: StringKey[] = [
    'compact.view.zoomAria',
    'compact.zoom.close',
    'compact.top.title',
    'compact.top.tower',
    'compact.top.rodBand',
    'compact.top.model',
    'compact.top.offender',
    'compact.top.nozzleRing',
    'compact.top.bodyRing',
    'compact.top.points',
    'compact.top.legendOld',
    'compact.top.legendNew',
    'compact.top.legendCandidate',
    'compact.top.xAxis',
    'compact.top.toolheadRange',
    'compact.top.hotendRange',
    'compact.top.marginLabel',
    'compact.top.legendMargin',
    'compact.legend.nozzle',
    'compact.legend.pen',
    'compact.top.legendBeam',
    'compact.top.legendHead',
    'compact.top.legendHotend',
    'compact.front.title',
    'compact.left.title',
    'compact.legend.frame',
    'compact.legend.head',
    'compact.legend.rod',
    'compact.legend.tower',
    'compact.legend.model',
    'compact.legend.hit',
    'compact.ortho.frontHit',
    'compact.ortho.leftHit',
    'compact.ortho.xAxisHint',
    'compact.ortho.leftAxisHint',
    'compact.ortho.headLabel',
    'compact.ortho.rodLabel',
    'compact.top.nozzlePoint',
    'compact.top.penPoint',
    'compact.top.offsetValue',
    'compact.side.title',
    'compact.side.bed',
    'compact.side.lidLine',
    'compact.side.lidAbove',
    'compact.side.rodLine',
    'compact.side.towerBlock',
    'compact.side.modelBlock',
    'compact.side.nozzle',
    'compact.side.allowedRise',
    'compact.side.actualRise',
    'compact.side.collision',
    'compact.side.legendTower',
    'compact.side.legendModel',
    'compact.side.legendNozzle',
    'compact.side.legendRod',
    'compact.side.legendLid',
    'compact.side.legendHit',
    'compact.compare.title',
    'compact.compare.allowed',
    'compact.compare.actual',
    'compact.compare.conclusion',
    'compact.compare.layer',
    'compact.compare.clearanceTitle',
    'compact.compare.tierTitle',
    'compact.compare.legendAllowed',
    'compact.compare.legendActual',
    'compact.clearance.lid',
    'compact.clearance.rod',
    'compact.clearance.bodyRadius',
    'compact.clearance.nozzleHeight',
    'compact.clearance.enclosedNote',
    'compact.clearance.layerNote',
    'compact.clearance.shortLid',
    'compact.clearance.shortRod',
    'compact.clearance.shortBody',
    'compact.clearance.shortNozzle',
    'compact.clearance.tipLid',
    'compact.clearance.tipRod',
    'compact.clearance.tipBody',
    'compact.clearance.tipNozzle',
    'compact.note.worstShort',
    'compact.note.failTimeout',
    'compact.note.failUnavailable',
    'compact.note.failStill',
    'compact.note.failModel',
    'compact.note.failStopped',
    'compact.relocate.before',
    'compact.relocate.after',
    'compact.tier.hotend',
    'compact.tier.shroud',
    'compact.tier.body',
    'compact.tier.beam',
    'compact.tier.lid',
  ]

  it('每句在四种语言里都不为空，且占位符集合一致', () => {
    const placeholders = (s: string) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort()
    const dicts: Record<string, Record<string, string>> = { 'zh-CN': zhCN, 'zh-TW': zhTW, ja, en }
    for (const key of keys) {
      const base = dicts['zh-CN'][key]
      expect(base, `缺键 ${key}`).toBeTruthy()
      expect(base.trim()).not.toBe('')
      for (const [name, dict] of Object.entries(dicts)) {
        const text = dict[key]
        expect(text, `${name} 缺 ${key}`).toBeTruthy()
        expect(text.trim(), `${name} ${key} 为空`).not.toBe('')
        expect(placeholders(text), `${name} ${key} 占位符不一致`).toEqual(placeholders(base))
      }
    }
  })
})

describe('无稀疏层图示 · 喷嘴锥、笔轮廓与模型纹理辅助', () => {
  const makeFacts = (clearance: Record<string, unknown> = {}) =>
    ({
      printable: { xMin: 0, xMax: 256, yMin: 0, yMax: 256 },
      towerBbox: { xMin: 20, xMax: 54.08, yMin: 20, yMax: 54.08 },
      towerHull: [
        [17.57, 17.57],
        [56.51, 17.57],
        [56.51, 56.51],
        [17.57, 56.51],
      ],
      nozzleRing: [],
      bodyRing: [],
      rodBand: { xMin: 0, xMax: 256, yMin: 52.77, yMax: 113.61 },
      compactedTopZ: 36.1,
      modelMaxZ: 141,
      clearance: {
        nozzleConeRadius: 4,
        bodyRadius: 73,
        rodHeight: 20,
        rodDistance: 56.5,
        lidHeight: 256,
        nozzleHeight: 4.76,
        spiralReach: 2.4,
        zHop: 0.4,
        frontExtra: 18.6,
        ...clearance,
      },
      headLayers: [
        { id: 'shroud', part: 'toolhead', fromZ: 4, sweep: { xMin: -11.43, xMax: 84.01, yMin: -22.93, yMax: 127.51 } },
      ],
      worst: { part: 'toolhead', layerIndex: 653, layerZ: 139.4, towerZ: 36.1, allowedRise: 4, maxRise: 103.3, excess: 99.3, cellCount: 14 },
      offenders: [],
      modelPolygons: [],
      conflictPoints: [],
      layers: [],
    }) as unknown as CompactTowerCollisionFacts

  it('笔偏移优先取事实，旧记录从快照 IR / 参数回退，缺 Z 不画', () => {
    const newer = makeFacts({ penOffsetX: -1, penOffsetY: 18.6, penOffsetZ: 4 })
    expect(penOffsetsOf(newer)).toEqual({ x: -1, y: 18.6, z: 4 })
    const legacy = makeFacts()
    expect(penOffsetsOf(legacy)).toBeNull()
    const snapshot = {
      params: { 'toolhead.offset.x': '-0.5', 'toolhead.offset.y': '2', 'toolhead.offset.z': '3.5' },
      ir: { Toolhead: { XOffset: -1, YOffset: 18.6, ZOffset: 4 } },
    } as unknown as ReportSnapshot
    expect(penOffsetsOf(legacy, snapshot)).toEqual({ x: -1, y: 18.6, z: 4 })
    const paramsOnly = {
      params: { 'toolhead.offset.x': '-0.5', 'toolhead.offset.y': '2', 'toolhead.offset.z': '3.5' },
      ir: {},
    } as unknown as ReportSnapshot
    expect(penOffsetsOf(legacy, paramsOnly)).toEqual({ x: -0.5, y: 2, z: 3.5 })
  })

  it('尖喷嘴从工具头底面收向喷嘴尖，宽度受工具头限制', () => {
    const cone = nozzleConeOf(makeFacts(), 'x')
    expect(cone).not.toBeNull()
    if (cone === null) return
    expect(cone.tipH).toBeCloseTo((20 + 54.08) / 2, 5)
    expect(cone.baseH1 - cone.baseH0).toBeCloseTo(8, 5)
    expect(cone.tipZ).toBeCloseTo(36.1, 5)
    expect(cone.baseZ).toBeCloseTo(40.1, 5)
    expect(nozzleConeOf(makeFacts(), 'y')?.tipZ).toBeCloseTo(36.1, 5)
  })

  it('笔轮廓落到喷嘴下 offsetZ、下段约 10mm 行程、上端到工具头顶', () => {
    const pen = penShapeOf(makeFacts({ penOffsetX: -1, penOffsetY: 18.6, penOffsetZ: 4 }))
    expect(pen).not.toBeNull()
    if (pen === null) return
    expect(pen.lowTipZ).toBeCloseTo(36.1 - 4, 5)
    expect(pen.travelTopZ).toBeCloseTo(36.1 - 4 + 10, 5)
    expect(pen.highTipZ).toBeCloseTo(36.1 + 66, 5)
    expect(pen.tipX).toBeCloseTo((20 + 54.08) / 2 + 1, 5)
    expect(pen.tipY).toBeCloseTo((20 + 54.08) / 2 - 18.6, 5)
    expect(penShapeOf(makeFacts())).toBeNull()
  })

  it('正/侧投影矩形按横轴与高度换算，侧视标记镜像', () => {
    const raster = { xMin: 34, yMin: 0, cellMm: 0.5, width: 153, height: 283, pngBase64: '' }
    const front = projectionRectOf(raster, 'x')
    expect(front).not.toBeNull()
    if (front === null) return
    expect(front.hMin).toBeCloseTo(34, 5)
    expect(front.hMax).toBeCloseTo(110.5, 5)
    expect(front.zMin).toBeCloseTo(0, 5)
    expect(front.zMax).toBeCloseTo(141.5, 5)
    expect(front.mirrorX).toBe(false)
    const side = projectionRectOf(raster, 'y')
    expect(side?.mirrorX).toBe(true)
    expect(projectionRectOf(null, 'x')).toBeNull()
    expect(projectionRectOf({ ...raster, cellMm: 0 }, 'x')).toBeNull()
  })
})
