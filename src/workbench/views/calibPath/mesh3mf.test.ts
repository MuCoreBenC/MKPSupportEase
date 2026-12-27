import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { describe, expect, it } from 'vitest'
import { parse3mfPlates } from './mesh3mf'
import { matchBoardKey } from './modelSpec'
import { buildBoardLayers, stlDiscOutlines } from './boardGeo'

const readAsset = (rel: string): Uint8Array =>
  new Uint8Array(readFileSync(resolve(process.cwd(), 'presets/assets', rel)))

describe('parse3mfPlates', () => {
  it('新多合一 3MF：解出 7 盘、盘名、盘号与归零网格（含同名 wPlane.005 第 5/7 盘与 wRing）', () => {
    const plates = parse3mfPlates(readAsset('models/Calibration_Combined.3mf'))
    expect(plates).toHaveLength(7)
    expect(plates.map((p) => p.plateId)).toEqual([1, 2, 3, 4, 5, 6, 7])

    const ease = plates.find((p) => p.name.includes('Precise EASE'))
    expect(ease).toBeTruthy()
    expect(ease!.name).toContain('Precise EASE')
    expect(ease && matchBoardKey(ease.name)).toBe('ease1')

    // 盘 2 是 Precise Calibration（旧 XY 板）
    const oldA = plates.find((p) => /Precise Calibration(?!\.001)/.test(p.name))
    expect(oldA).toBeTruthy()
    expect(matchBoardKey(oldA!.name)).toBe('oldA')

    // 盘 5：wPlane.005（55×55 底板 + 9×9 圆片）
    const wp = plates.find((p) => p.name.includes('wPlane'))
    expect(wp).toBeTruthy()
    expect(wp!.name).toContain('wPlane.005')
    expect(wp!.W).toBeCloseTo(55, 2)
    expect(wp!.H).toBeCloseTo(55, 2)
    expect(wp!.zMax).toBeCloseTo(0.8, 1)
    expect(wp!.indices.length % 3).toBe(0)
    expect(wp!.positions.length % 3).toBe(0)
    expect(matchBoardKey(wp!.name, { W: wp!.W, H: wp!.H, zMax: wp!.zMax })).toBe('ring')
    // 归零后坐标非负、索引不越界
    let minX = Infinity
    let minY = Infinity
    let minZ = Infinity
    for (let k = 0; k < wp!.positions.length; k += 3) {
      minX = Math.min(minX, wp!.positions[k])
      minY = Math.min(minY, wp!.positions[k + 1])
      minZ = Math.min(minZ, wp!.positions[k + 2])
    }
    expect(minX).toBeCloseTo(0, 5)
    expect(minY).toBeCloseTo(0, 5)
    expect(minZ).toBeCloseTo(0, 5)
    let maxIdx = 0
    const vertexCount = wp!.positions.length / 3
    for (const i of wp!.indices) maxIdx = Math.max(maxIdx, i)
    expect(maxIdx).toBeLessThan(vertexCount)

    // 盘 6：wRing（圆片层）
    const wr = plates.find((p) => p.name.includes('wRing'))
    expect(wr).toBeTruthy()
    expect(wr!.W).toBeCloseTo(44, 1)
    expect(wr!.H).toBeCloseTo(44, 1)
    expect(matchBoardKey(wr!.name, { W: wr!.W, H: wr!.H, zMax: wr!.zMax })).toBe('ring')

    // 盘 7：新增独立 X 矩形涂胶盘（与盘 5 同名 wPlane.005，靠外形 143.5×27.062 区分）
    const xr = plates.find((p) => p.plateId === 7)!
    expect(xr).toBeTruthy()
    expect(xr.name).toContain('wPlane.005')
    expect(xr.W).toBeCloseTo(143.5, 2)
    expect(xr.H).toBeCloseTo(27.062, 2)
    expect(xr.zMax).toBeCloseTo(0.996, 2)
    expect(matchBoardKey(xr.name, { W: xr.W, H: xr.H, zMax: xr.zMax })).toBe('xrect')
    expect(matchBoardKey(wp!.name, { W: wp!.W, H: wp!.H, zMax: wp!.zMax })).toBe('ring')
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

  it('wPlane 盘 STL 圆片轮廓提取：81 个圆，圆心在 (7.5 + 5c, 7.5 + 5r)，与默认阵列中心一致', () => {
    const plates = parse3mfPlates(readAsset('models/Calibration_Combined.3mf'))
    const wp = plates.find((p) => p.name.includes('wPlane'))!
    const discs = stlDiscOutlines(buildBoardLayers(wp), wp.H)
    expect(discs).toHaveLength(81)
    // 每个理论网格点 (7.5+5c, 7.5+5r) 都恰有一个真实网格圆片圆心与之重合（< 0.02mm）
    for (let r = 0; r < 9; r++) {
      for (let c = 0; c < 9; c++) {
        const tx = 7.5 + c * 5
        const ty = 7.5 + r * 5
        const hit = discs.find((d) => Math.hypot(d.cx - tx, d.cy - ty) < 0.02)
        expect(hit, `缺少网格圆片 (${tx}, ${ty})`).toBeTruthy()
      }
    }
    const centerDisc = discs.find((d) => Math.hypot(d.cx - 27.5, d.cy - 27.5) < 0.02)!
    expect(centerDisc.r).toBeGreaterThan(1.8)
    expect(centerDisc.r).toBeLessThan(2.1)
  })

  it('坏字节：报错而不是静默返回空', () => {
    expect(() => parse3mfPlates(new Uint8Array([1, 2, 3, 4]))).toThrow()
  })
})
