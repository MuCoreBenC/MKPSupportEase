import { describe, expect, it } from 'vitest'
import { clientLockFor, clientVersionAtLeast } from './paramCapability'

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
})
