import { describe, expect, it } from 'vitest'

import { diagForMoveLine, movesByOutputLine, parseDiag } from './diag'

const SAMPLE = {
  schemaVersion: 1,
  status: 'ok',
  recordId: 'r1',
  kernel: { version: '0.0.20-preview.7', commit: 'abc', snapshotId: 'snap' },
  inputSha256: 'sha',
  paramSnapshotId: 'param',
  error: null,
  totals: { blocks: 1, moves: 1, splitMoves: 0, middleMoves: 1 },
  blocks: [
    {
      blockId: 1,
      ev: 34,
      layerZ: 53.4,
      supportZ: 53.2,
      landZ: 57.3,
      middleZ: 59.3,
      travelZ: 62.5,
      moves: [
        {
          moveId: '1.1',
          origLine: 328706,
          source: 'SupportInterface',
          curve: 'line',
          from: [75.079, 81.139],
          to: [74.239, 81.139],
          lengthMm: 0.84,
          target: 'Middle',
          reason: 'model_same_height_overlap',
          split: false,
          localRuns: [
            {
              t0: 0,
              t1: 1,
              target: 'Middle',
              reason: 'model_same_height_overlap',
              sampleCount: 9,
              supportSame: true,
              modelSame: true,
              modelBelow: false,
              supportBelow: false,
              modelAbove: true,
              nearModelInflated: false,
              nearestModel: {
                layerZ: 53.2,
                feature: 'Outer wall',
                sourceLine: 329058,
                distanceMm: 0.03,
                halfWidthMm: 0.21,
              },
              nearestSupport: {
                layerZ: 53.2,
                feature: 'Support interface',
                sourceLine: 328706,
                distanceMm: 0,
                halfWidthMm: 0.21,
              },
            },
          ],
          outputLines: [375549],
        },
      ],
    },
  ],
}

describe('diagnostic JSON', () => {
  it('解析完整文档并按输出行号索引', () => {
    const doc = parseDiag(JSON.stringify(SAMPLE))
    const map = movesByOutputLine(doc)
    const move = diagForMoveLine(map, 375548)
    expect(move?.moveId).toBe('1.1')
    expect(move?.origLine).toBe(328706)
    expect(move?.localRuns[0]?.nearestModel?.feature).toBe('Outer wall')
    expect(doc.recordId).toBe('r1')
  })

  it('缺 schemaVersion 或不认识版本就报错，不猜默认值', () => {
    expect(() => parseDiag(JSON.stringify({ ...SAMPLE, schemaVersion: 2 }))).toThrow()
    expect(() => parseDiag('{"schemaVersion":1}')).toThrow()
    expect(() => parseDiag('not json')).toThrow()
  })
})
