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

    const ease = plates.find((p) => /EASE1/i.test(p.name))
    expect(ease).toBeTruthy()
    expect(ease!.name).toContain('Precise EASE1')
    expect(ease!.W).toBeCloseTo(58.545, 2)
    expect(ease!.H).toBeCloseTo(59.18, 2)
    expect(ease!.zMax).toBeCloseTo(0.8, 2)
    expect(ease!.indices.length % 3).toBe(0)
    expect(ease!.positions.length % 3).toBe(0)
    // 归零后坐标非负
    let minX = Infinity
    let minY = Infinity
    let minZ = Infinity
    for (let k = 0; k < ease!.positions.length; k += 3) {
      minX = Math.min(minX, ease!.positions[k])
      minY = Math.min(minY, ease!.positions[k + 1])
      minZ = Math.min(minZ, ease!.positions[k + 2])
    }
    expect(minX).toBeCloseTo(0, 5)
    expect(minY).toBeCloseTo(0, 5)
    expect(minZ).toBeCloseTo(0, 5)
    // 索引不越界
    const vertexCount = ease!.positions.length / 3
    let maxIdx = 0
    for (const i of ease!.indices) maxIdx = Math.max(maxIdx, i)
    expect(maxIdx).toBeLessThan(vertexCount)

    // 盘 2 是 Precise Calibration（旧 XY 板）
    const oldA = plates.find((p) => /Precise Calibration(?!\.001)/.test(p.name))
    expect(oldA).toBeTruthy()
    expect(matchBoardKey(oldA!.name)).toBe('oldA')
    expect(ease && matchBoardKey(ease.name)).toBe('ease1')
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
