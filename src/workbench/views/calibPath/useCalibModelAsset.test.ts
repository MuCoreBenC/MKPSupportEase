import { describe, expect, it } from 'vitest'
import type { AssetView } from '../../api'
import type { PlateModel } from './mesh3mf'
import { pickPreferredPlate, type PlateIdentity } from './useCalibModelAsset'

const plate = (plateId: number, objectId: string, name: string, W: number, H: number): PlateModel => ({
  plateId,
  objectId,
  name,
  positions: new Float32Array(),
  indices: new Uint32Array(),
  W,
  H,
  zMax: 1,
})

const asset = {
  id: 'calibration-combined',
  path: 'models/Calibration_Combined.3mf',
} as AssetView

const name = '校准模型-wPlane.005.stl'

describe('pickPreferredPlate（同名盘保持选中）', () => {
  const plates = [
    plate(4, '10', '校准模型-Precise EASE.stl', 50, 130),
    plate(5, '11', name, 55, 55),
    plate(7, '14', name, 143.5, 27.062),
  ]

  it('首开走默认盘（EASE1），不按同名盘名乱选', () => {
    expect(pickPreferredPlate(plates, asset, null, asset.id)).toBe(0)
  })

  it('从盘 7 重拉时仍保持盘 7，不会因同名回退到盘 5', () => {
    const prev: PlateIdentity = {
      assetId: 'calibration-combined',
      plateId: 7,
      objectId: '14',
      name,
    }
    expect(pickPreferredPlate(plates, asset, prev, asset.id)).toBe(2)
  })

  it('从盘 5 重拉时保持盘 5', () => {
    const prev: PlateIdentity = {
      assetId: 'calibration-combined',
      plateId: 5,
      objectId: '11',
      name,
    }
    expect(pickPreferredPlate(plates, asset, prev, asset.id)).toBe(1)
  })

  it('plateId 缺失时按 objectId 区分同名盘；只有唯一同名盘才按名字回退', () => {
    const noIds = [
      plate(5, '11', name, 55, 55),
      plate(7, '14', name, 143.5, 27.062),
    ].map((p) => ({ ...p, plateId: null }))
    const prevById: PlateIdentity = {
      assetId: 'calibration-combined',
      plateId: null,
      objectId: '14',
      name,
    }
    expect(pickPreferredPlate(noIds, asset, prevById, asset.id)).toBe(1)
    const unique = [plate(5, '11', 'other.stl', 55, 55), plate(7, '14', name, 143.5, 27.062)]
    const prevByName: PlateIdentity = {
      assetId: 'calibration-combined',
      plateId: null,
      objectId: 'missing',
      name,
    }
    expect(pickPreferredPlate(unique, asset, prevByName, asset.id)).toBe(1)
  })
})
