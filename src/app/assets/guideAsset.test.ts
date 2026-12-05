import { describe, expect, it } from 'vitest'

import type { CatalogAsset, RuntimeCatalogFile } from '../../api/contract'
import { buildGuideIndex, guideImageSourceOf } from './guideAsset'

const asset = (over: Partial<CatalogAsset> = {}): CatalogAsset => ({
  id: 'guide-a',
  type: 'guide',
  name: '引导图 A',
  path: 'guides/a.webp',
  delivery: 'download',
  ...over,
})

const file = (over: Partial<RuntimeCatalogFile> = {}): RuntimeCatalogFile => ({
  kind: 'guide',
  fileName: 'a.webp',
  path: 'assets/guides/a.webp',
  machineId: '',
  versionId: '',
  sha256: 'a'.repeat(64),
  size: 1024,
  ...over,
})

describe('guideImageSourceOf', () => {
  it('id 查不到就不出图', () => {
    const index = buildGuideIndex([asset()], [file()], {})
    expect(guideImageSourceOf(index, 'missing')).toBeNull()
  })

  it('云端图只带 id / sha / lqip，不拼远端地址', () => {
    const index = buildGuideIndex([asset()], [file()], { 'guide-a': 'data:image/webp;base64,x' })
    expect(guideImageSourceOf(index, 'guide-a')).toEqual({
      cloud: true,
      assetId: 'guide-a',
      sha256: 'a'.repeat(64),
      fileName: 'a.webp',
      lqip: 'data:image/webp;base64,x',
    })
  })

  it('文件条目缺失 / 哈希缺失都不出图', () => {
    expect(guideImageSourceOf(buildGuideIndex([asset()], [], {}), 'guide-a')).toBeNull()
    expect(
      guideImageSourceOf(buildGuideIndex([asset()], [file({ sha256: '' })], {}), 'guide-a'),
    ).toBeNull()
  })

  it('LQIP 缺失只是没有铺底，图照旧可取', () => {
    const got = guideImageSourceOf(buildGuideIndex([asset()], [file()], {}), 'guide-a')
    expect(got).not.toBeNull()
    expect(got && typeof got === 'object' && got.lqip).toBeNull()
  })

  it('bundled 老资产走本地直链', () => {
    const got = guideImageSourceOf(
      buildGuideIndex([asset({ delivery: 'bundled' })], [], {}),
      'guide-a',
    )
    expect(got).toBe('/assets/guides/a.webp')
  })
})
