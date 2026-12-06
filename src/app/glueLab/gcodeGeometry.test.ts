import { describe, expect, it } from 'vitest'
import { boundsOfGlobalMoves, buildGlobalMoveIndex, findGlobalMovesBySegment } from './gcodeGeometry'

function fixture(): string[] {
  const lines: string[] = ['; start printing object, unique label id: 321']
  for (let i = 1; i <= 61; i += 1) {
    lines.push(`G1 Z${(i / 10).toFixed(2)}`, 'G1 X0.000 Y0.000 E0.1')
  }
  lines.push('; FEATURE: Support ironing', 'G1 Z6.12', 'G1 X102.707 Y98.820')
  lines.push('G1 X102.707 Y103.694 E0.02363')
  lines.push('; stop printing object')
  return lines
}

describe('buildGlobalMoveIndex', () => {
  it('把产物里的打印移动解析成带对象、层、类别的全局 move', () => {
    const lines = fixture()
    const index = buildGlobalMoveIndex(lines)
    const line = lines.findIndex((l) => l.includes('Y103.694 E0.02363'))
    const move = index.byLine.get(line)

    expect(move).toMatchObject({
      line,
      objectId: 321,
      kind: 'ironing',
      layerIndex: 61,
      domain: 'print',
      extrusion: true,
      from: { x: 102.707, y: 98.82, z: 6.12 },
      to: { x: 102.707, y: 103.694, z: 6.12 },
    })
    expect(index.layers[61]).toBeCloseTo(6.12, 2)
  })

  it('坐标反查支持正反方向，并能算出目标 bounds', () => {
    const lines = fixture()
    const index = buildGlobalMoveIndex(lines)
    const from = { x: 102.707, y: 98.82 }
    const to = { x: 102.707, y: 103.694 }

    const forward = findGlobalMovesBySegment(index, from, to)
    const reverse = findGlobalMovesBySegment(index, to, from)
    expect(forward).toHaveLength(1)
    expect(reverse.map((m) => m.line)).toEqual(forward.map((m) => m.line))
    expect(boundsOfGlobalMoves(forward)).toEqual({
      minX: 102.707,
      minY: 98.82,
      maxX: 102.707,
      maxY: 103.694,
    })
  })

  it('同一 XY 路径出现在不同层时返回多个候选，不静默选一个', () => {
    const lines = fixture()
    lines.push(
      '; start printing object, unique label id: 376',
      '; FEATURE: Support ironing',
      'G1 Z7.00',
      'G1 X200.000 Y200.000',
      'G1 X102.707 Y98.820',
      'G1 X102.707 Y103.694 E0.02',
    )
    const index = buildGlobalMoveIndex(lines)
    const hits = findGlobalMovesBySegment(
      index,
      { x: 102.707, y: 98.82 },
      { x: 102.707, y: 103.694 },
    )

    expect(hits.map((m) => [m.objectId, m.layerIndex])).toEqual([
      [321, 61],
      [376, 62],
    ])
  })

  it('涂胶块里的移动保留 paint 身份，不混进打印层', () => {
    const lines = [
      ';MKP_BEGIN paint ev=1 z=0.20',
      'G1 Z1.00',
      'G1 X1.000 Y0.000',
      'G1 X2.000 Y0.000 E0.1',
      ';MKP_END paint',
    ]
    const index = buildGlobalMoveIndex(lines)
    const move = index.moves.find((m) => m.kind === 'inner' || m.extrusion)

    expect(move).toMatchObject({ domain: 'paint', blockIndex: 0, layerIndex: -1 })
    expect(index.layers).toEqual([])
  })
})
