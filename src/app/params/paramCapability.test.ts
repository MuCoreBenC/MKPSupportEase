import { describe, expect, it } from 'vitest'
import {
  clientLockFor,
  clientVersionAtLeast,
  fieldInRelease,
  fieldWritable,
  paramFieldCapabilityOf,
  paramRowLockedOf,
  paramRowStatusOf,
} from './paramCapability'

describe('paramCapability', () => {
  it('compares preview versions in order', () => {
    expect(clientVersionAtLeast('0.0.20-preview.3', '0.0.20-preview.2')).toBe(true)
    expect(clientVersionAtLeast('0.0.20-preview.2', '0.0.20-preview.3')).toBe(false)
    expect(clientVersionAtLeast('0.0.21', '0.0.20-preview.9')).toBe(true)
    expect(clientVersionAtLeast('0.0.21-preview.1', '0.0.21')).toBe(false)
  })

  it('locks only fields that require a newer client', () => {
    expect(clientLockFor(undefined, '0.0.20-preview.3')).toBeUndefined()
    expect(clientLockFor('0.0.20-preview.2', '0.0.20-preview.3')).toBeUndefined()
    expect(clientLockFor('0.0.21', '0.0.20-preview.3')).toBe('0.0.21')
    expect(clientLockFor('0.0.21', '')).toBeUndefined()
  })

  it('一行只取一个状态：新字段优先于旧版字段', () => {
    expect(
      paramRowStatusOf({ clientLocked: '0.0.20-preview.7', legacyField: true }),
    ).toEqual({ kind: 'clientLocked', version: '0.0.20-preview.7' })
    expect(paramRowStatusOf({ legacyField: true, valueMissing: true })).toEqual({
      kind: 'legacyField',
    })
    expect(paramRowStatusOf({ deprecated: true, clientLocked: '0.0.21' })).toEqual({
      kind: 'deprecated',
    })
    expect(
      paramRowStatusOf({ writeFailed: true, deprecated: true, clientLocked: '0.0.21' }),
    ).toEqual({ kind: 'writeFailed' })
    expect(paramRowStatusOf({})).toBeNull()
  })

  it('keeps only fields declared by the selected release manifest', () => {
    /* 入参是 TOML 真键名，不是参数路径或路径末段 */
    expect(fieldInRelease('compatProbeA', undefined)).toBe(true)
    expect(fieldInRelease('compatProbeA', null)).toBe(true)
    expect(fieldInRelease('compatProbeA', ['toolhead.compatProbeA'])).toBe(true)
    expect(fieldInRelease('compatProbeB', ['toolhead.compatProbeA'])).toBe(false)
    expect(fieldInRelease('offset_x', ['toolhead.offset_x'])).toBe(true)
    expect(fieldInRelease('x', ['toolhead.offset_x'])).toBe(false)
  })
})

describe('可写性来自草稿文件真实键表，不来自默认值', () => {
  const base = {
    key: 'wiping.glue_group_speed_mode',
    tomlKey: 'glue_group_speed_mode',
    currentVersion: '0.0.20-preview.8',
    manifestPaths: ['wiping.glue_group_speed_mode'],
    clientKnownFields: ['glue_group_speed_mode'],
  }

  it('文件里没写这个键 ⇒ 不可写，控件锁死', () => {
    expect(fieldWritable(base.key, new Set())).toBe(false)
    expect(fieldWritable(base.key, new Set([base.key]))).toBe(true)
    /* 键表未知时不锁（云端预览 / 读不出文件） */
    expect(fieldWritable(base.key, null)).toBe(true)

    const c = paramFieldCapabilityOf({ ...base, inDraft: false })
    expect(c.inDraft).toBe(false)
    expect(c.writable).toBe(false)
    expect(paramRowLockedOf({ valueMissing: !c.writable })).toBe(true)
  })

  it('发布不含该字段 ⇒ writable=false，状态单列', () => {
    const c = paramFieldCapabilityOf({ ...base, manifestPaths: ['wiping.other'] })
    expect(c.inRelease).toBe(false)
    expect(c.writable).toBe(false)
    expect(paramRowStatusOf({ notInRelease: !c.inRelease })).toEqual({ kind: 'notInRelease' })
  })

  it('客户端不认识的普通字段也锁（不再只认 compatProbe 前缀）', () => {
    const c = paramFieldCapabilityOf({ ...base, clientKnownFields: [] })
    expect(c.knownByClient).toBe(false)
    expect(c.legacyField).toBe(true)
    expect(paramRowLockedOf({ legacyField: c.legacyField })).toBe(true)
  })

  it('需要升级客户端的状态优先于发布不含与文件缺键', () => {
    const c = paramFieldCapabilityOf({ ...base, requiresClientVersion: '0.0.21' })
    expect(c.clientLocked).toBe('0.0.21')
    expect(
      paramRowStatusOf({ clientLocked: c.clientLocked, notInRelease: true, valueMissing: true }),
    ).toEqual({ kind: 'clientLocked', version: '0.0.21' })
  })

  it('locked 任一命中即禁用控件', () => {
    expect(paramRowLockedOf({ valueMissing: true })).toBe(true)
    expect(paramRowLockedOf({ notInRelease: true })).toBe(true)
    expect(paramRowLockedOf({ blocked: true })).toBe(true)
    expect(paramRowLockedOf({ legacyField: true })).toBe(true)
    expect(paramRowLockedOf({})).toBe(false)
  })
})
describe('X/Y/Z 是独立字段，不共用 offset 路径末段', () => {
  for (const [key, tomlKey] of [
    ['toolhead.offset.x', 'offset_x'],
    ['toolhead.offset.y', 'offset_y'],
    ['toolhead.offset.z', 'offset_z'],
  ] as const) {
    it(`${tomlKey} 按真键判定：认识、在发布里、可编辑`, () => {
      const c = paramFieldCapabilityOf({
        key,
        tomlKey,
        currentVersion: '0.0.20-preview.6',
        manifestPaths: [`toolhead.${tomlKey}`],
        clientKnownFields: ['offset_x', 'offset_y', 'offset_z'],
        inDraft: true,
      })
      expect(c.inRelease).toBe(true)
      expect(c.knownByClient).toBe(true)
      expect(c.legacyField).toBe(false)
      expect(c.writable).toBe(true)
      expect(paramRowLockedOf({ legacyField: c.legacyField, valueMissing: !c.writable })).toBe(false)
    })
  }

  it('A 至 G 在 preview.6 仍按更高客户端要求锁定', () => {
    const c = paramFieldCapabilityOf({
      key: 'toolhead.compatProbeA',
      tomlKey: 'compatProbeA',
      requiresClientVersion: '0.0.20-preview.7',
      currentVersion: '0.0.20-preview.6',
      manifestPaths: ['toolhead.compatProbeA'],
      clientKnownFields: ['compatProbeA'],
      inDraft: true,
    })
    expect(c.clientLocked).toBe('0.0.20-preview.7')
    expect(paramRowStatusOf({ clientLocked: c.clientLocked })).toEqual({
      kind: 'clientLocked',
      version: '0.0.20-preview.7',
    })
  })

  it('当前文件缺键仍然不可写', () => {
    const c = paramFieldCapabilityOf({
      key: 'toolhead.offset.x',
      tomlKey: 'offset_x',
      currentVersion: '0.0.20-preview.6',
      manifestPaths: ['toolhead.offset_x'],
      clientKnownFields: ['offset_x'],
      inDraft: false,
    })
    expect(c.writable).toBe(false)
    expect(paramRowLockedOf({ valueMissing: !c.writable })).toBe(true)
  })
})
