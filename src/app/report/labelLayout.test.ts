import { describe, expect, it } from 'vitest'
import { labelBoxOf, layoutLabels, type LabelBox, type LabelRequest } from './labelLayout'

function overlaps(a: LabelBox, b: LabelBox): boolean {
  return a.x0 < b.x1 && a.x1 > b.x0 && a.y0 < b.y1 && a.y1 > b.y0
}

const LANGS = [
  {
    hit: '高出 76.41mm（允许 20.00mm）',
    head: '工具头',
    tower: '压缩塔 3.8mm',
    old: '原塔位',
    candidate: '建议塔位',
    range: '工具头范围 +20.0mm',
    offset: '偏移 23.0mm',
    rod: 'X 轴横杆',
  },
  {
    hit: 'Exceeds 76.41mm (allow 20.00mm)',
    head: 'Toolhead',
    tower: 'Compacted tower 3.8mm',
    old: 'Old tower',
    candidate: 'Suggested tower',
    range: 'Toolhead range +20.0mm',
    offset: 'Offset 23.0mm',
    rod: 'X gantry',
  },
  {
    hit: '76.41mm 超過（許容 20.00mm）',
    head: 'ツールヘッド',
    tower: '圧縮タワー 3.8mm',
    old: '元のタワー',
    candidate: '推奨タワー',
    range: 'ツールヘッド範囲 +20.0mm',
    offset: 'オフセット 23.0mm',
    rod: 'X ガントリー',
  },
]

describe('labelLayout 图示标签避让', () => {
  it('侧视碰撞标注与工具头/压缩塔/偏移/横杆标签不叠压且不出图框（三语）', () => {
    for (const t of LANGS) {
      const bounds = { x0: 0, x1: 320, y0: 0, y1: 230 }
      const reqs: LabelRequest[] = [
        {
          id: 'hit',
          text: t.hit,
          fontSize: 6,
          anchor: 'end',
          x: 312,
          y: 112,
          bounds,
          priority: 5,
        },
        {
          id: 'head',
          text: t.head,
          fontSize: 6,
          anchor: 'middle',
          x: 240,
          y: 114,
          bounds,
          priority: 3,
        },
        {
          id: 'tower',
          text: t.tower,
          fontSize: 6,
          anchor: 'end',
          x: 222,
          y: 212,
          bounds,
          priority: 4,
        },
        {
          id: 'offset',
          text: t.offset,
          fontSize: 6,
          anchor: 'middle',
          x: 205,
          y: 211,
          bounds,
          priority: 3,
        },
        {
          id: 'rod',
          text: t.rod,
          fontSize: 6,
          anchor: 'start',
          x: 8,
          y: 84,
          bounds,
          priority: 2,
        },
      ]
      const placed = Object.values(layoutLabels(reqs))
      expect(placed.length).toBe(reqs.length)
      for (let i = 0; i < placed.length; i += 1) {
        const a = placed[i]
        expect(a.box.x0).toBeGreaterThanOrEqual(bounds.x0)
        expect(a.box.x1).toBeLessThanOrEqual(bounds.x1)
        expect(a.box.y0).toBeGreaterThanOrEqual(bounds.y0)
        expect(a.box.y1).toBeLessThanOrEqual(bounds.y1)
        for (let j = i + 1; j < placed.length; j += 1) {
          expect(
            overlaps(a.box, placed[j].box),
            `${t.hit}: ${a.id} 与 ${placed[j].id} 叠压 ${JSON.stringify([a.box, placed[j].box])}`,
          ).toBe(false)
        }
      }
    }
  })

  it('顶视原塔位/建议塔位/工具头范围/偏移同处一区时不重叠且留在框内', () => {
    for (const t of LANGS) {
      const bounds = { x0: 4, x1: 236, y0: 4, y1: 236 }
      const reqs: LabelRequest[] = [
        {
          id: 'headRange',
          text: t.range,
          fontSize: 6,
          anchor: 'end',
          x: 170,
          y: 140,
          bounds,
          priority: 4,
        },
        { id: 'rod', text: t.rod, fontSize: 6, anchor: 'end', x: 232, y: 14, bounds, priority: 2 },
        { id: 'offset', text: t.offset, fontSize: 6, anchor: 'start', x: 104, y: 120, bounds, priority: 3 },
        { id: 'old', text: t.old, fontSize: 6, anchor: 'start', x: 70, y: 118, bounds, priority: 4 },
        { id: 'cand', text: t.candidate, fontSize: 6, anchor: 'start', x: 76, y: 112, bounds, priority: 5 },
      ]
      const placed = Object.values(layoutLabels(reqs))
      for (let i = 0; i < placed.length; i += 1) {
        const a = placed[i]
        expect(a.box.x0).toBeGreaterThanOrEqual(bounds.x0)
        expect(a.box.x1).toBeLessThanOrEqual(bounds.x1)
        expect(a.box.y0).toBeGreaterThanOrEqual(bounds.y0)
        expect(a.box.y1).toBeLessThanOrEqual(bounds.y1)
        for (let j = i + 1; j < placed.length; j += 1) {
          expect(
            overlaps(a.box, placed[j].box),
            `${t.hit}: ${a.id} 与 ${placed[j].id} 叠压`,
          ).toBe(false)
        }
      }
    }
  })

  it('labelBoxOf 与锚点一致且包含完整括号宽度', () => {
    const start = labelBoxOf('允许 20.00mm）', 6, 10, 20, 'start')
    const end = labelBoxOf('允许 20.00mm）', 6, 100, 20, 'end')
    expect(start.x0).toBe(10)
    expect(end.x1).toBe(100)
    expect(end.x1 - end.x0).toBeCloseTo(start.x1 - start.x0, 6)
    expect(start.y0).toBeLessThan(start.y1)
  })
})
