import { describe, expect, it } from 'vitest'

import { firstLocatableItem } from './historyLocate'
import type { HistoryEntry, HistoryItem } from './useParams'

const item = (key: string, label = key): HistoryItem => ({
  key,
  label,
  from: '0',
  to: '1',
  tab: 'T',
  section: 'S',
  unit: null,
})

const entry = (items: HistoryItem[]): HistoryEntry => ({
  id: 1,
  no: 1,
  action: '改',
  items,
  state: 'saved',
  batch: 1,
})

describe('firstLocatableItem —— 历史条目点击定位的目标选择', () => {
  it('单项记录 ⇒ 定位到该项', () => {
    const got = firstLocatableItem(entry([item('a.b')]), (k) => k === 'a.b')
    expect(got?.key).toBe('a.b')
  })

  it('多项记录 ⇒ 取第一个当前组合里存在的项', () => {
    const got = firstLocatableItem(
      entry([item('a.b'), item('c.d'), item('e.f')]),
      (k) => k === 'c.d' || k === 'e.f',
    )
    expect(got?.key).toBe('c.d')
    expect(got?.label).toBe('c.d')
  })

  it('整批记录的合成条目同样取第一个存在项', () => {
    const got = firstLocatableItem(
      entry([item('x.y'), item('z.w')]),
      (k) => k === 'z.w',
    )
    expect(got?.key).toBe('z.w')
  })

  it('当前机型/版本里一项都找不到 ⇒ null（该行不可点击定位）', () => {
    expect(firstLocatableItem(entry([item('a.b')]), () => false)).toBeNull()
  })

  it('没有参数项的记录 ⇒ null', () => {
    expect(firstLocatableItem(entry([]), () => true)).toBeNull()
  })
})
