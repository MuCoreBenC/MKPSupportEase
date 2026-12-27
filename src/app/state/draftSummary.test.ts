import { describe, expect, it } from 'vitest'

import type { PresetDraftSummary } from '../../api/contract'
import {
  DRAFT_CLEAN,
  draftNeedsGuard,
  draftReadFailed,
  draftReading,
  draftShowsUnsaved,
  draftViewOf,
} from './draftSummary'

function summary(over: Partial<PresetDraftSummary> = {}): PresetDraftSummary {
  return {
    origin: 'local',
    sourceFileName: 'A1-fast.toml',
    path: 'A1-fast.toml',
    dirty: true,
    changed: 2,
    state: 'changed',
    updatedUnix: 1,
    ...over,
  }
}

describe('草稿摘要三态判定', () => {
  it('没有草稿 / clean / absent ⇒ clean（真正未修改）', () => {
    expect(draftViewOf(null)).toEqual(DRAFT_CLEAN)
    expect(draftViewOf(summary({ state: 'clean', dirty: false, changed: 0 })).kind).toBe('clean')
    expect(draftViewOf(summary({ state: 'absent', dirty: false, changed: 0 })).kind).toBe('clean')
    expect(draftNeedsGuard(DRAFT_CLEAN)).toBe(false)
    expect(draftShowsUnsaved(DRAFT_CLEAN)).toBe(false)
  })

  it('changed ⇒ dirty（存在修改），带文件名与落点', () => {
    const v = draftViewOf(summary())
    expect(v).toMatchObject({
      kind: 'dirty',
      state: 'changed',
      fileName: 'A1-fast.toml',
      path: 'A1-fast.toml',
    })
    expect(draftShowsUnsaved(v)).toBe(true)
    expect(draftNeedsGuard(v)).toBe(true)
  })

  it('unverifiable ⇒ unknown（无法确认）但仍算有一份可拦的草稿', () => {
    const v = draftViewOf(summary({ state: 'unverifiable' }))
    expect(v.kind).toBe('unknown')
    expect(v.state).toBe('unverifiable')
    expect(v.fileName).toBe('A1-fast.toml')
    expect(draftShowsUnsaved(v)).toBe(true)
    expect(draftNeedsGuard(v)).toBe(true)
  })

  it('读取失败 / 还没读到 ⇒ unknown，不是 clean；不冒充某一行的草稿', () => {
    const failed = draftReadFailed('读取超时')
    expect(failed).toEqual({
      kind: 'unknown',
      state: null,
      fileName: null,
      path: null,
      detail: '读取超时',
    })
    expect(draftNeedsGuard(failed)).toBe(true)
    expect(draftShowsUnsaved(failed)).toBe(false)

    const reading = draftReading()
    expect(reading.kind).toBe('unknown')
    expect(draftNeedsGuard(reading)).toBe(true)
    expect(draftShowsUnsaved(reading)).toBe(false)
  })
})
