import { describe, expect, it } from 'vitest'

import { buildImportCandidates, classifyName } from './importFiles'

const file = (name: string, lastModified = 0) => ({ name, lastModified })

describe('classifyName', () => {
  it('先按后缀分清产物与原件', () => {
    expect(classifyName('a.gcode')).toBe('product')
    expect(classifyName('a_original.gcode')).toBe('original')
  })

  it('meta 与 trace 各归各的', () => {
    expect(classifyName('a_meta.json')).toBe('meta')
    expect(classifyName('a_trace.jsonl')).toBe('trace')
  })
})

describe('buildImportCandidates', () => {
  it('四件套按主干归组并全勾', () => {
    const list = buildImportCandidates([
      file('99462.gcode'),
      file('99462_original.gcode'),
      file('99462_meta.json'),
      file('99462_trace.jsonl'),
    ])
    expect(list.map((c) => c.role)).toEqual(['product', 'original', 'meta', 'trace'])
    expect(list.every((c) => c.checked)).toBe(true)
    expect(new Set(list.map((c) => c.group)).size).toBe(1)
  })

  it('两批文件只默认勾一批，另一批留在列表里', () => {
    const list = buildImportCandidates([
      file('a.gcode'),
      file('a_meta.json'),
      file('b.gcode'),
      file('b_meta.json'),
    ])
    expect(list.map((c) => c.checked)).toEqual([true, true, false, false])
    expect(list[2]?.note).toBe('另一份产物 · 未勾选')
  })

  it('只拖 trace 时，按当前产物名勾上', () => {
    const list = buildImportCandidates([file('a_trace.jsonl')], 'a.gcode')
    expect(list[0]?.checked).toBe(true)
    expect(list[0]?.note).toBe('同名配对 · 补到当前产物')
  })

  it('无关文件不勾', () => {
    const list = buildImportCandidates([file('a.gcode'), file('notes.txt')])
    expect(list.map((c) => c.checked)).toEqual([true, false])
    expect(list[1]?.note).toBe('不属于本次产物')
  })

  it('按每组最新时间倒序排', () => {
    const list = buildImportCandidates([
      file('old.gcode', 1000),
      file('new.gcode', 2000),
    ])
    expect(list.map((c) => c.name)).toEqual(['new.gcode', 'old.gcode'])
  })
})
