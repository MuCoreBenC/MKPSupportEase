import { describe, expect, it } from 'vitest'
import { clientPreviewRangeTextOf, clientRangeTextOf } from './versionRangeText'

describe('clientRangeTextOf', () => {
  const rules = [
    { signature: 'cb1080919d39b2bd', schemaVersion: 1, minClient: '0.0.1' },
    {
      signature: '2242174c52e8a9b6',
      schemaVersion: 2,
      minClient: '0.0.6',
      maxClientExclusive: '0.0.21',
      previewMinClient: '0.0.6-preview.2',
      previewMaxClientExclusive: '0.0.20-preview.9',
    },
  ]

  it('从当前结构签名取适用范围，不串用其他签名', () => {
    expect(
      clientRangeTextOf({ structureSignature: '2242174c52e8a9b6', compatibilityRules: rules }),
    ).toBe('0.0.6 ～ 0.0.20')
    expect(
      clientRangeTextOf({ structureSignature: 'cb1080919d39b2bd', compatibilityRules: rules }),
    ).toBe('≥ 0.0.1')
  })

  it('缺结构签名或缺规则时如实没有，不猜', () => {
    expect(clientRangeTextOf({ compatibilityRules: rules })).toBeNull()
    expect(clientRangeTextOf({ structureSignature: '', compatibilityRules: rules })).toBeNull()
    expect(clientRangeTextOf({ structureSignature: 'unknown', compatibilityRules: rules })).toBeNull()
  })

  it('测试版范围完整保留 prerelease，缺 preview 字段时如实没有', () => {
    expect(
      clientPreviewRangeTextOf({ structureSignature: '2242174c52e8a9b6', compatibilityRules: rules }),
    ).toBe('0.0.6-preview.2 ～ 0.0.20-preview.9')
    expect(
      clientPreviewRangeTextOf({
        structureSignature: 'cb1080919d39b2bd',
        compatibilityRules: rules,
      }),
    ).toBeNull()
  })
})
