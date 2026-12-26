import { describe, expect, it } from 'vitest'
import { matchRing, ringHitLabel } from './calibAxes'
import { patternsFor, patternById } from './calibPatterns'
import { RING_DELTA } from './plateLadder'
import { HOTSPOTS, PATHS, VIEW_BOX } from '../../calib/xy-ring.generated'

describe('XY 圆环阵列图案（第三个 XY 图案）', () => {
  it('patternsFor(xy) 顺序为 新型、EASE、圆环；默认仍是新型', () => {
    const list = patternsFor('xy')
    expect(list.map((p) => p.id)).toEqual(['xy-new', 'xy-once', 'xy-ring'])
    expect(list[0].id).toBe('xy-new')
    const ring = patternById('xy-ring', 'xy')
    expect(ring.step).toBe('xy')
    expect(ring.pickMode).toBe('single')
    expect(ring.model).toBe('xy-ring')
    expect(ring.mm).toEqual({ w: 55, h: 55 })
    expect(typeof ring.delta2DOf).toBe('function')
  })

  it('板面数据：55×55、1 块底板 + 81 个圆片 path、81 个不重叠热区', () => {
    expect(VIEW_BOX).toEqual([0, 0, 55, 55])
    expect(PATHS).toHaveLength(82)
    expect(PATHS[0].role).toBe('plate')
    expect(PATHS.slice(1).every((p) => p.role === 'pad' && p.hit)).toBe(true)
    expect(HOTSPOTS).toHaveLength(81)
  })

  it('81 环偏移：中心环 0，极值 ±0.8，(dx,dy) 两两不同，反查能找回同一环', () => {
    expect(Object.keys(RING_DELTA)).toHaveLength(81)
    const seen = new Set<string>()
    for (const [id, d] of Object.entries(RING_DELTA)) {
      const key = `${d.x.toFixed(2)},${d.y.toFixed(2)}`
      expect(seen.has(key)).toBe(false)
      seen.add(key)
      expect(matchRing(d.x, d.y)).toBe(id)
    }
    expect(RING_DELTA.r4c4).toEqual({ x: 0, y: 0 })
    expect(RING_DELTA.r0c0).toEqual({ x: -0.8, y: -0.8 })
    expect(RING_DELTA.r8c8).toEqual({ x: 0.8, y: 0.8 })
    expect(RING_DELTA.r4c5).toEqual({ x: 0.2, y: 0 })
    expect(RING_DELTA.r3c4).toEqual({ x: 0, y: -0.2 })
  })

  it('热区中心与偏移方向一致：X 正的环在右（center x 更大），Y 正的环在上（svg center y 更小）', () => {
    const spot = (id: string) => HOTSPOTS.find((h) => h.id === id)!
    expect(spot('r4c8').center[0]).toBeGreaterThan(spot('r4c4').center[0])
    expect(spot('r8c4').center[1]).toBeLessThan(spot('r4c4').center[1])
    // 热区 bbox 互不重叠（5mm 间距、4mm bbox、HIT_GROW 0.4 ⇒ 4.8 < 5）
    for (let i = 0; i < HOTSPOTS.length; i++) {
      for (let j = i + 1; j < HOTSPOTS.length; j++) {
        const a = HOTSPOTS[i].bbox
        const b = HOTSPOTS[j].bbox
        const overlapX = Math.min(a[2], b[2]) - Math.max(a[0], b[0])
        const overlapY = Math.min(a[3], b[3]) - Math.max(a[1], b[1])
        expect(overlapX < 0 || overlapY < 0).toBe(true)
      }
    }
  })

  it('hitLabel 与 delta2DOf 查询可用', () => {
    const ring = patternById('xy-ring', 'xy')
    expect(ring.delta2DOf?.('r2c5')).toEqual({ x: 0.2, y: -0.4 })
    expect(ring.delta2DOf?.('nope')).toBeUndefined()
    expect(ringHitLabel('r2c5')).toContain('+0.20')
    expect(ringHitLabel('r2c5')).toContain('-0.40')
  })
})
