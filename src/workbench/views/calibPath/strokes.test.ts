import { describe, expect, it } from 'vitest'
import {
  DEFAULT_OPT,
  activeKinds,
  allSteps,
  genGcode,
  genJson,
  genToml,
  lineLen,
  orderedLines,
  parseGcodeStrokes,
  parseImportText,
  snapStrokeToSlot,
  type Stroke,
  type WalkOpt,
} from './strokes'
import { BOARD_SPECS, defaultLinesFor, matchBoardKey, slotsFor } from './modelSpec'

const SIZE = { W: 58.545, H: 59.18 }

describe('modelSpec', () => {
  it('ease1 默认 11 横 + 9 竖，槽中心与当前 3MF 一致（扇形端点）', () => {
    const lines = defaultLinesFor('ease1')
    expect(lines).toHaveLength(20)
    // 横线：11 根，中心 y=13.93+4i，左端 7.55、右端扇形变化，中间第 6 条零偏移
    expect(lines[0]).toEqual({ x1: 7.55, y1: 12.93, x2: 18.25, y2: 12.93 })
    expect(lines[5]).toEqual({ x1: 7.55, y1: 33.93, x2: 20.33, y2: 33.93 })
    expect(lines[10]).toEqual({ x1: 7.55, y1: 54.93, x2: 18.25, y2: 54.93 })
    // 竖线：9 根，中心 x=21.3+4i，下端 8.18、上端扇形变化，中间 37.3 零偏移
    expect(lines[11]).toEqual({ x1: 20.5, y1: 8.18, x2: 20.5, y2: 19.41 })
    expect(lines[15]).toEqual({ x1: 37.3, y1: 8.18, x2: 37.3, y2: 20.24 })
    expect(lines[19]).toEqual({ x1: 54.1, y1: 8.18, x2: 54.1, y2: 18.58 })
    // 与槽位基准对照
    const slots = slotsFor('ease1')
    expect(slots.slotY).toHaveLength(11)
    expect(slots.slotY[0]).toBe(13.93)
    expect(slots.slotX).toHaveLength(9)
    expect(slots.slotX[4]).toBe(37.3)
    expect(slots.h[5]).toEqual({ y: 33.93, x1: 7.55, x2: 20.33 })
    expect(slots.v[8]).toEqual({ x: 53.3, y1: 8.18, y2: 18.58 })
  })

  it('按盘名认板', () => {
    expect(matchBoardKey('校准模型-Precise EASE1.stl')).toBe('ease1')
    expect(matchBoardKey('校准模型-Precise Calibration.stl')).toBe('oldA')
    expect(matchBoardKey('校准模型-Precise Calibration.001.stl')).toBe('oldB')
    expect(matchBoardKey('校准模型-ZOffset EASE2.stl')).toBeNull()
  })

  it('旧版 oldA 默认线仍是 11 横 + 11 竖，中心 33.31 / 33.93', () => {
    const lines = defaultLinesFor('oldA')
    expect(lines).toHaveLength(22)
    expect(lines[5].y1).toBe(33.93)
    expect(lines[16].x1).toBe(33.31)
    expect(BOARD_SPECS.oldA.h[0]).toEqual({ y: 13.93, x1: 3.31, x2: 13.31 })
    expect(BOARD_SPECS.oldA.v[0]).toEqual({ x: 13.31, y1: 3.93, y2: 13.93 })
  })
})

describe('走法展开与导出', () => {
  const line: Stroke = { x1: 0, y1: 0, x2: 10, y2: 0 }

  it('新路径：空驶 → 直落 → 画过去 → 画回 → 抬笔（无等待）', () => {
    const steps = allSteps([line], DEFAULT_OPT, 'ease', SIZE)
    expect(steps.map((s) => s.k)).toEqual(['travel', 'down', 'glue', 'glue', 'up'])
    expect(steps[1].z).toBeCloseTo(0.2, 6)
    expect(steps[4].z).toBeCloseTo(3.2, 6)
  })

  it('原 XY：空驶 → 抬 / 斜降 → 等待 → 抬笔（单程）', () => {
    const opt: WalkOpt = { ...DEFAULT_OPT }
    const steps = allSteps([line], opt, 'legacy', SIZE)
    expect(steps.map((s) => s.k)).toEqual(['travel', 'up', 'slant', 'dwell', 'up'])
    expect(steps[2].x).toBe(10)
    expect(steps[2].y).toBe(0)
    expect(steps[2].z).toBeCloseTo(0.2, 6)
  })

  it('无来回时只画去程', () => {
    const opt: WalkOpt = { ...DEFAULT_OPT, roundTrip: false }
    const steps = allSteps([line], opt, 'ease', SIZE)
    expect(steps.map((s) => s.k)).toEqual(['travel', 'down', 'glue', 'up'])
    expect(steps[3].x).toBe(10)
  })

  it('G-code：同一进给只在变化时写一次，落笔单独一行 Z', () => {
    const g = genGcode([line], DEFAULT_OPT, 'ease', 'ease1', SIZE)
    const lines = g.split('\n')
    expect(lines[0]).toContain('XY 偏移校准')
    expect(lines[1]).toContain('板=ease1')
    const body = lines.slice(3)
    expect(body).toEqual([
      'G1 F9000',
      'G1 X0 Y0',
      'G1 F300',
      'G1 Z0.2',
      'G1 X10 Y0',
      'G1 X0 Y0',
      'G1 Z3.2',
    ])
    expect(g).not.toContain('G4')
  })

  it('G-code（原 XY）：斜降同一行带 X Y Z，并带 G4 停留', () => {
    const g = genGcode([line], DEFAULT_OPT, 'legacy', 'oldA', SIZE)
    expect(g).toContain('G1 X10 Y0 Z0.2')
    expect(g).toContain('G4 P3000')
    expect(g).toContain('G1 F9000')
    expect(g).toContain('G1 F300')
    expect(g).not.toContain('G1 F300\nG1 F300')
  })

  it('多条线时每条线都重新写一次 G1 F300', () => {
    const lines: Stroke[] = [line, { ...line, y1: 4, y2: 4 }]
    const g = genGcode(lines, DEFAULT_OPT, 'ease', 'ease1', SIZE)
    expect(g.split('G1 F300').length - 1).toBe(2)
    expect(g.split('G1 F9000').length - 1).toBe(2)
  })

  it('导出再导入（G-code / TOML / JSON）都能还原线条', () => {
    const lines = defaultLinesFor('ease1').slice(0, 3)
    const fromG = parseImportText(genGcode(lines, DEFAULT_OPT, 'ease', 'ease1', SIZE))
    expect(fromG.model).toBe('ease1')
    expect(fromG.lines).toEqual(lines)
    const fromT = parseImportText(genToml(lines, DEFAULT_OPT, 'ease1'))
    expect(fromT.model).toBe('ease1')
    expect(fromT.lines).toEqual(lines)
    const fromJ = parseImportText(genJson(lines, DEFAULT_OPT, 'ease1', SIZE))
    expect(fromJ.model).toBe('ease1')
    expect(fromJ.lines).toEqual(lines)
  })

  it('导入解析支持纯 strokes G-code 段（没有抬笔指令的片段）', () => {
    const g = ['G1 X7.55 Y12.93', 'G1 Z0.2', 'G1 X18.25 Y12.93', 'G1 X7.55 Y12.93', 'G1 Z3.2'].join('\n')
    const st = parseGcodeStrokes(g)
    expect(st).toEqual([{ x1: 7.55, y1: 12.93, x2: 18.25, y2: 12.93 }])
  })

  it('认不出的导入内容会报错', () => {
    expect(() => parseImportText('')).toThrow(/为空/)
    expect(() => parseImportText('hello')).toThrow(/识别不出/)
  })
})

describe('线序、长度、吸附', () => {
  it('线序：先横后竖 / 先竖后横', () => {
    const lines: Stroke[] = [
      { x1: 0, y1: 0, x2: 0, y2: 10 },
      { x1: 0, y1: 0, x2: 10, y2: 0 },
    ]
    expect(orderedLines(lines, 'hfirst')[0].y2).toBe(0)
    expect(orderedLines(lines, 'vfirst')[0].x2).toBe(0)
    expect(orderedLines(lines, 'seq')).toEqual(lines)
  })

  it('长度与吸附槽', () => {
    expect(lineLen({ x1: 0, y1: 0, x2: 3, y2: 4 })).toBe(5)
    const slots = slotsFor('ease1')
    const snapped = snapStrokeToSlot({ x1: 7.55, y1: 13.9, x2: 18.25, y2: 13.9 }, slots)
    expect(snapped.y1).toBe(13.93)
    expect(snapStrokeToSlot({ x1: 0, y1: 0, x2: 0, y2: 5 }, slots).x1).toBe(21.3)
  })

  it('activeKinds：both 两套都画，其它各一种', () => {
    expect(activeKinds('both')).toEqual(['legacy', 'ease'])
    expect(activeKinds('ease')).toEqual(['ease'])
    expect(activeKinds('legacy')).toEqual(['legacy'])
  })
})
