import { describe, expect, it } from 'vitest'

import { buildPageFanItems, fanOverlayBox, layoutPageFan } from './pageFanLayout'

describe('pageFanLayout', () => {
  it('returns empty layout for zero or invalid counts', () => {
    expect(layoutPageFan(0).items).toEqual([])
    expect(layoutPageFan(-3).items).toEqual([])
  })

  it('keeps every bubble in the upper-right quadrant', () => {
    for (const count of [2, 3, 4, 7, 10, 16]) {
      const layout = layoutPageFan(count)
      expect(layout.items).toHaveLength(count)
      for (const item of layout.items) {
        expect(item.x).toBeGreaterThan(0)
        expect(item.y).toBeGreaterThan(0)
        expect(item.angleDeg).toBeGreaterThanOrEqual(0)
        expect(item.angleDeg).toBeLessThanOrEqual(90)
      }
    }
  })

  it('uses more arcs as pages grow and never overlaps bubbles', () => {
    const small = layoutPageFan(3)
    const large = layoutPageFan(10)
    expect(Math.max(...small.items.map((i) => i.ring))).toBeLessThan(
      Math.max(...large.items.map((i) => i.ring)),
    )
    for (const count of [3, 4, 7, 10, 16]) {
      const layout = layoutPageFan(count)
      let minDistance = Number.POSITIVE_INFINITY
      for (let a = 0; a < layout.items.length; a += 1) {
        for (let b = a + 1; b < layout.items.length; b += 1) {
          const p = layout.items[a]
          const q = layout.items[b]
          minDistance = Math.min(minDistance, Math.hypot(p.x - q.x, p.y - q.y))
        }
      }
      expect(minDistance).toBeGreaterThanOrEqual(78)
    }
  })

  it('builds items for all pages including dynamic question history', () => {
    const tabs = ['facts', 'note', 'question-0', 'question-1', 'question-2'] as const
    const labels: Record<string, string> = {
      facts: '信息',
      note: '说明',
      'question-0': '提问 1',
      'question-1': '提问 2',
      'question-2': '提问 3',
    }
    const items = buildPageFanItems(tabs, (tab) => labels[tab])
    expect(items).toEqual([
      { id: 'facts', label: '信息' },
      { id: 'note', label: '说明' },
      { id: 'question-0', label: '提问 1' },
      { id: 'question-1', label: '提问 2' },
      { id: 'question-2', label: '提问 3' },
    ])
  })

  it('large counts stay finite and inside overlay bounds', () => {
    const layout = layoutPageFan(20)
    const box = fanOverlayBox(layout)
    expect(box.width).toBeGreaterThan(0)
    expect(box.height).toBeGreaterThan(0)
    for (const item of layout.items) {
      expect(item.x).toBeLessThanOrEqual(layout.maxX + 0.001)
      expect(item.y).toBeLessThanOrEqual(layout.maxY + 0.001)
      expect(Number.isFinite(item.x)).toBe(true)
      expect(Number.isFinite(item.y)).toBe(true)
    }
  })
})
