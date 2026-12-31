import { describe, expect, it } from 'vitest'

import { descriptionDataOf } from './descriptionData'

const machines = [
  {
    id: 'A1_MINI',
    versions: [
      {
        id: 'FAST261111',
        description: 'v3.3 之后的 261111，兼容 260628',
        descriptionUrl: 'https://example.com/model',
        descriptionImages: ['a1-mini-image', 'guide-a'],
      },
      {
        id: 'STD',
        description: '',
        descriptionUrl: 'javascript:alert(1)',
        descriptionImages: [],
      },
    ],
  },
]

describe('descriptionDataOf', () => {
  it('没有版本 id 或不认识的机型 / 版本都返回 null', () => {
    expect(descriptionDataOf(machines, 'A1_MINI', undefined)).toBeNull()
    expect(descriptionDataOf(machines, 'A1_MINI', [])).toBeNull()
    expect(descriptionDataOf(machines, 'UNKNOWN', ['FAST261111'])).toBeNull()
    expect(descriptionDataOf(machines, 'A1_MINI', ['NO_SUCH'])).toBeNull()
  })

  it('取出描述、只放行 http(s) 地址与 assetId 列表', () => {
    expect(descriptionDataOf(machines, 'A1_MINI', ['FAST261111'])).toEqual({
      description: 'v3.3 之后的 261111，兼容 260628',
      url: 'https://example.com/model',
      images: ['a1-mini-image', 'guide-a'],
    })
    expect(descriptionDataOf(machines, 'A1_MINI', ['STD'])).toBeNull()
  })

  it('多版本命中时按版本去重合并', () => {
    expect(descriptionDataOf(machines, 'A1_MINI', ['FAST261111', 'FAST261111', 'STD'])).toEqual({
      description: 'v3.3 之后的 261111，兼容 260628',
      url: 'https://example.com/model',
      images: ['a1-mini-image', 'guide-a'],
    })
  })
})
