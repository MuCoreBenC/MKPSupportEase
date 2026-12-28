/*
 * 支撑面面片（lab）：并排支撑线连成一面；远处面片分开；点查询归面。
 */

import { describe, expect, it } from 'vitest'

import { parsePrint } from './parse'
import { buildLayerFaces, faceOfPoint } from './faces'

const SAMPLE = [
  '; FEATURE: Support interface',
  'G1 Z0.2',
  'G1 X0 Y0',
  'G1 X0 Y10 E0.1',
  'G1 X0.377 Y10 E0.1',
  'G1 X0.377 Y0 E0.1',
  'G1 X50 Y0',
  'G1 X50 Y10 E0.1',
].join('\n')

describe('buildLayerFaces', () => {
  it('并排支撑线归同一面片，远处各自成片', () => {
    const print = parsePrint(SAMPLE)
    expect(print.layers).toEqual([0.2])
    const faces = buildLayerFaces(print, 0)
    expect(faces).not.toBeNull()
    if (faces === null) return
    expect(faces.patches).toHaveLength(2)
    const first = faceOfPoint(faces, 0.2, 5)
    const far = faceOfPoint(faces, 50, 5)
    expect(first).not.toBeNull()
    expect(far).not.toBeNull()
    expect(first).not.toBe(far)
    expect(faceOfPoint(faces, 25, 5)).toBeNull()
    expect(faces.patches[0]?.strokeCount).toBe(3)
    expect(faces.patches[1]?.strokeCount).toBe(1)
  })

  it('没有支撑路径的层返回 null', () => {
    const print = parsePrint('; FEATURE: Outer wall\nG1 Z0.2\nG1 X0 Y0\nG1 X10 Y0 E0.1')
    expect(buildLayerFaces(print, 0)).toBeNull()
  })
})
