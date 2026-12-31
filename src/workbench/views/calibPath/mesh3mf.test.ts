import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { describe, expect, it } from 'vitest'
import { parse3mfPlates } from './mesh3mf'
import { matchBoardKey } from './modelSpec'

const readAsset = (rel: string): Uint8Array =>
  new Uint8Array(readFileSync(resolve(process.cwd(), 'presets/assets', rel)))

describe('parse3mfPlates', () => {
  it('多合一 3MF：解出 4 盘、盘名、盘号与归零网格', () => {
    const plates = parse3mfPlates(readAsset('models/Calibration_Combined.3mf'))
    expect(plates).toHaveLength(4)
    expect(plates.map((p) => p.plateId)).toEqual([1, 2, 3, 4])

    // 盘 1：Z 偏移校准板
    const z = plates.find((p) => p.plateId === 1)!
    expect(z.name).toContain('ZOffset Calibration')
    expect(z.W).toBeCloseTo(136.219, 1)
    expect(z.H).toBeCloseTo(40.019, 1)
    expect(z.zMax).toBeCloseTo(0.4, 1)
    expect(matchBoardKey(z.name, { W: z.W, H: z.H, zMax: z.zMax })).toBe('zglue')

    // 盘 2：Precise Calibration（旧 XY 板）
    const oldA = plates.find((p) => p.plateId === 2)!
    expect(oldA.name).toContain('Precise Calibration')
    expect(oldA.W).toBeCloseTo(58.545, 1)
    expect(oldA.H).toBeCloseTo(59.18, 1)
    expect(matchBoardKey(oldA.name, { W: oldA.W, H: oldA.H, zMax: oldA.zMax })).toBe('oldA')

    // 盘 3：Z EASE2 涂胶板
    const ease2 = plates.find((p) => p.plateId === 3)!
    expect(ease2.name).toContain('ZOffset EASE2')
    expect(ease2.zMax).toBeCloseTo(0.8, 1)
    expect(matchBoardKey(ease2.name, { W: ease2.W, H: ease2.H, zMax: ease2.zMax })).toBe('zglue')

    // 盘 4：粗略校准板
    const rough = plates.find((p) => p.plateId === 4)!
    expect(rough.name).toContain('粗略校准')
    expect(rough.W).toBeCloseTo(115.8, 1)
    expect(matchBoardKey(rough.name, { W: rough.W, H: rough.H, zMax: rough.zMax })).toBe('zglue')

    // 归零后坐标非负、索引不越界
    for (const p of plates) {
      let minX = Infinity
      let minY = Infinity
      let minZ = Infinity
      for (let k = 0; k < p.positions.length; k += 3) {
        minX = Math.min(minX, p.positions[k])
        minY = Math.min(minY, p.positions[k + 1])
        minZ = Math.min(minZ, p.positions[k + 2])
      }
      expect(minX).toBeCloseTo(0, 5)
      expect(minY).toBeCloseTo(0, 5)
      expect(minZ).toBeCloseTo(0, 5)
      expect(p.positions.length % 3).toBe(0)
      expect(p.indices.length % 3).toBe(0)
      let maxIdx = 0
      const vertexCount = p.positions.length / 3
      for (const i of p.indices) maxIdx = Math.max(maxIdx, i)
      expect(maxIdx).toBeLessThan(vertexCount)
    }
  })

  it('单盘 3MF 也能解析（Precise_Calibration.3mf；盘名只是 XY.stl，靠资产名/外形认板）', () => {
    const plates = parse3mfPlates(readAsset('models/Precise_Calibration.3mf'))
    expect(plates.length).toBe(1)
    expect(plates[0].plateId).toBe(1)
    expect(plates[0].W).toBeCloseTo(53.545, 1)
    expect(plates[0].H).toBeCloseTo(54.18, 1)
    const p = plates[0]
    expect(matchBoardKey(p.name, { W: p.W, H: p.H, zMax: p.zMax })).toBe('oldB')
    expect(matchBoardKey(p.name, { assetKey: 'precise-calibration' })).toBe('oldB')
    expect(matchBoardKey(p.name, { assetKey: 'precise-calibration-ext' })).toBe('oldA')
    expect(matchBoardKey(p.name)).toBeNull() // 只给名字认不出
  })

  it('坏字节：报错而不是静默返回空', () => {
    expect(() => parse3mfPlates(new Uint8Array([1, 2, 3, 4]))).toThrow()
  })
})
