import { describe, expect, it } from 'vitest'

import type { ActivePreset, Machine } from '../../api/contract'
import {
  activeIdentityOf,
  EMPTY_SELECTION,
  selectionForActive,
  selectionFromActive,
  withCurrentOption,
} from './activeSelection'

const machines: Machine[] = [
  {
    id: 'A1_MINI',
    brand: 'bambu',
    display: 'A1 mini',
    versions: [{ id: 'FAST260326', name: '快拆版260326' }],
  },
] as Machine[]

const active = (machineId: string, versionId: string): ActivePreset => ({
  origin: 'local',
  fileName: 'A1_MINI-fast260326.toml',
  path: 'presets-local/A1_MINI-fast260326.toml',
  sha256: '0',
  machineId,
  versionId,
  intact: false,
})

describe('当前生效身份', () => {
  it('目录里有的用目录显示名', () => {
    const identity = activeIdentityOf(machines, active('A1_MINI', 'FAST260326'))
    expect(identity.phase).toBe('catalog')
    expect(identity.machineName).toBe('A1 mini')
    expect(identity.versionName).toBe('快拆版260326')
  })

  it('用户自己写的机型与版本照原值显示，不退回旧 combo', () => {
    const identity = activeIdentityOf(machines, active('my-machine', 'test'))
    expect(identity.phase).toBe('custom')
    expect(identity.machineName).toBe('my-machine')
    expect(identity.versionName).toBe('test')
    expect(selectionFromActive(machines, active('my-machine', 'test'))).toEqual({
      brand: 'my-machine',
      model: 'my-machine',
      variant: 'test',
    })
  })

  it('自定义值补进选择器，已存在的选项不重复', () => {
    expect(withCurrentOption([{ id: 'a', label: 'A' }], 'test', 'test')).toEqual([
      { id: 'a', label: 'A' },
      { id: 'test', label: 'test' },
    ])
    expect(withCurrentOption([{ id: 'test', label: 'test' }], 'test', 'test')).toEqual([
      { id: 'test', label: 'test' },
    ])
  })

  it('没有使用中的预设时选择为空（删了就没有使用了）', () => {
    expect(selectionForActive(machines, null)).toEqual(EMPTY_SELECTION)
    expect(selectionForActive(machines, active('A1_MINI', 'FAST260326'))).toEqual({
      brand: 'bambu',
      model: 'A1_MINI',
      variant: 'FAST260326',
    })
  })
})
