/*
 * 高度分档：low/raised/high 与隐藏抬高后的统计。
 * 合成 fixture：normal=1.0、raised=1.5（EdgeLift 0.5）、up=3.0。
 */

import { describe, expect, it } from 'vitest'

import { parseBlocks } from './parse'
import { heightClassOf, heightPieces, heightStats } from './height'

const SAMPLE = [
  ';MKP_BEGIN paint ev=1 z=1',
  'G1 Z1',
  'G1 X0 Y0',
  'G1 X1 Y0',
  'G1 Z1.5',
  'G1 X2 Y0',
  'G1 Z3',
  'G1 X5 Y0',
  'G1 Z1',
  'G1 X6 Y0',
  'G4 P100 ; 小面积低位停留 0.10s',
  ';MKP_END paint',
].join('\n')

describe('heightStats / heightPieces', () => {
  it('三档长度与低位占比', () => {
    const blocks = parseBlocks(SAMPLE)
    expect(blocks).toHaveLength(1)
    const block = blocks[0]!
    expect(block.normalZ).toBe(1)
    expect(block.raisedZ).toBe(1.5)
    const st = heightStats(block)
    expect(st.lowMm).toBeCloseTo(2, 6)
    expect(st.raisedMm).toBeCloseTo(1, 6)
    expect(st.highMm).toBeCloseTo(3, 6)
    expect(st.lowRatio).toBeCloseTo(2 / 3, 6)
    expect(st.smallLowRuns).toBe(2)
    expect(st.dwellCount).toBe(1)
  })

  it('隐藏抬高只留 low 档', () => {
    const block = parseBlocks(SAMPLE)[0]!
    const all = heightPieces(block)
    expect(all.length).toBeGreaterThan(2)
    const lowOnly = heightPieces(block, true)
    expect(lowOnly.length).toBe(2)
    expect(lowOnly.every((p) => p.cls === 'low')).toBe(true)
    expect(lowOnly.reduce((s, p) => s + p.lengthMm, 0)).toBeCloseTo(2, 6)
    expect(heightClassOf('normal')).toBe('low')
    expect(heightClassOf('raised')).toBe('raised')
    expect(heightClassOf('up')).toBe('high')
  })
})
