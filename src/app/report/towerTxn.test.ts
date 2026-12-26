import { describe, expect, it } from 'vitest'
import type { CompactTowerRecord, TowerTxnRecord } from '../../api'
import {
  adaptReportDetail,
  compactRecordOfTxn,
  compactRelocatePairOf,
  profileFamilyOfFacts,
  shiftedCompactFacts,
  txnFromCompactRecord,
  txnFromLegacy,
  towerTxnViewOf,
} from './towerTxn'

const compactFacts = {
  towerBbox: { xMin: 10, xMax: 30, yMin: 10, yMax: 30 },
  towerHull: [],
  nozzleRing: [],
  bodyRing: [],
  rodBand: { xMin: 0, xMax: 256, yMin: 0, yMax: 10 },
  headLayers: [{ id: 'range', part: 'toolhead', fromZ: 20, sweep: { xMin: 0, xMax: 256, yMin: 0, yMax: 256 } }],
  profileFamily: 'p',
  printable: { xMin: 0, xMax: 256, yMin: 0, yMax: 256 },
  clearance: {
    nozzleConeRadius: 4,
    bodyRadius: 73,
    rodHeight: 20,
    rodDistance: 56.5,
    lidHeight: 256,
    nozzleHeight: 4.76,
    spiralReach: 2,
    zHop: 0.4,
    frontExtra: 0,
  },
  worst: {
    part: 'toolhead',
    layerIndex: 120,
    layerZ: 24,
    towerZ: 1,
    allowedRise: 20,
    maxRise: 22.8,
    excess:2.8,
    cellCount: 1,
  },
  offenders: [],
  modelPolygons: [],
  conflictPoints: [],
  totalLayers: 150,
  modelMaxZ: 30,
  compactedTopZ: 1.2,
  layers: [],
}

const oldRecord: CompactTowerRecord = {
  enabled: true,
  applied: true,
  layersTotal: 150,
  layersRetained: 2,
  layersSkipped: 148,
  firstLayerZ: 0.2,
  compactedTopZ: 1.2,
  layers: [],
  collision: compactFacts as never,
  relocation: null,
}

describe('towerTxn 统一适配', () => {
  it('旧 noSparseTower 可折叠为统一记录，并识别 P 系列', () => {
    const txn = txnFromCompactRecord(oldRecord)
    expect(txn.compression).toBe(true)
    expect(txn.collision?.mode).toBe('compact')
    expect(compactRecordOfTxn(txn)?.collision).toEqual(compactFacts)
    expect(profileFamilyOfFacts(compactFacts as never)).toBe('p')
  })

  it('旧 collision + relocation 可折叠为统一记录', () => {
    const txn = txnFromLegacy({ conflictCount: 3 } as never, {
      choice: 'relocate',
      from: [10, 10],
      to: [20, 20],
      movedMm: 14.1,
      beforeConflictCount: 3,
      verified: true,
      towerHeightMm: 12,
    })
    expect(txn?.compression).toBe(false)
    expect(txn?.collision?.mode).toBe('legacy')
    expect(txn?.relocation?.to).toEqual([20, 20])
  })

  it('成功挪塔用 finalFacts 干净图且不再当旧位碰撞', () => {
    const before = txnFromCompactRecord(oldRecord)
    const finalFacts = { ...compactFacts, offenders: [], conflictPoints: [], worst: { ...compactFacts.worst, excess: 0 } }
    const txn: TowerTxnRecord = {
      ...before,
      applied: true,
      compression: true,
      finalFacts: finalFacts as never,
      finalCollision: null,
      verified: true,
      relocation: {
        choice: 'auto',
        from: [15, 15],
        to: [15, 115],
        movedMm: 100,
        verified: true,
        before: null,
      },
    }
    const view = towerTxnViewOf({ towerTxn: txn })
    expect(view?.collisionFree).toBe(true)
    expect(view?.compactFacts?.offenders).toEqual([])
    expect(view?.compactRecord?.collision).toEqual(finalFacts)
    expect(view?.compactRecord?.relocation?.to).toEqual([15, 115])
    expect(view?.relocationRecord?.to).toEqual([15, 115])
    expect(view?.record.relocation?.to).toEqual([15, 115])
  })

  it('新记录优先于旧字段，报告适配只暴露一套', () => {
    const txn: TowerTxnRecord = {
      ...txnFromCompactRecord(oldRecord),
      applied: true,
      compression: true,
    }
    const view = towerTxnViewOf({ towerTxn: txn })
    expect(view?.compactFacts).toEqual(compactFacts)
    expect(view?.profileFamily).toBe('p')
    const adapted = adaptReportDetail({
      towerTxn: txn,
      noSparseTower: null,
      collision: { conflictCount: 99 } as never,
      relocation: null,
    } as never)
    expect(adapted.collision).toBeNull()
    expect(adapted.noSparseTower).not.toBeNull()
  })

  it('挪塔双图事实：有 finalFacts 直接用，没有时按位移派生干净挪后图', () => {
    const before = txnFromCompactRecord(oldRecord)
    const finalFacts = {
      ...compactFacts,
      towerBbox: { xMin: 110, xMax: 130, yMin: 10, yMax: 30 },
      offenders: [],
      conflictPoints: [],
    }
    const withFinal: TowerTxnRecord = {
      ...before,
      compression: true,
      finalFacts: finalFacts as never,
      relocation: {
        choice: 'auto',
        from: [10, 10],
        to: [110, 10],
        movedMm: 100,
        verified: true,
        before: null,
      },
    }
    const pairFinal = compactRelocatePairOf(towerTxnViewOf({ towerTxn: withFinal })!)
    expect(pairFinal?.before).toEqual(compactFacts)
    expect(pairFinal?.after?.towerBbox).toEqual(finalFacts.towerBbox)

    const withoutFinal: TowerTxnRecord = {
      ...before,
      compression: true,
      finalFacts: null,
      relocation: {
        choice: 'auto',
        from: [10, 10],
        to: [110, 40],
        movedMm: 103.1,
        verified: true,
        before: null,
      },
    }
    const pairDerived = compactRelocatePairOf(towerTxnViewOf({ towerTxn: withoutFinal })!)
    expect(pairDerived?.before).toEqual(compactFacts)
    expect(pairDerived?.after?.towerBbox).toEqual({ xMin: 110, xMax: 130, yMin: 40, yMax: 60 })
    expect(pairDerived?.after?.headLayers?.[0]?.sweep).toEqual({
      xMin: 100,
      xMax: 356,
      yMin: 30,
      yMax: 286,
    })
    expect(pairDerived?.after?.offenders).toEqual([])
  })

  it('超时未选的旧压缩记录也保留候选与当前塔位，不退回 [0,0]', () => {
    const old: CompactTowerRecord = {
      ...oldRecord,
      relocation: {
        choice: 'timeout',
        from: [68, 27],
        to: null,
        movedMm: 0,
        verified: null,
        before: compactFacts as never,
        candidate: [25.5, 48.6],
      },
    }
    const view = towerTxnViewOf({ noSparseTower: old })
    expect(view?.candidate).toEqual([25.5, 48.6])
    expect(view?.current).toEqual([68, 27])
    expect(view?.record.collision?.candidate).toEqual([25.5, 48.6])
    expect(view?.record.collision?.current).toEqual([68, 27])
    expect(view?.relocationRecord?.choice).toBe('timeout')
  })

  it('平移压缩塔事实：塔与净空轮廓跟着走，模型不动，旧碰撞红区清空', () => {
    const src = {
      ...compactFacts,
      offenders: [{ part: 'toolhead', outline: [[1, 2]] }],
      conflictPoints: [[3, 4]],
      modelPolygons: [[[5, 6], [7, 8]]],
      modelOutlines: [[[5, 6], [8, 6], [8, 9]]],
      modelBoxes: [{ xMin: 5, xMax: 8, yMin: 6, yMax: 9 }],
      collisionMargin: 5,
      clearance: { ...compactFacts.clearance, collisionMargin: 5 },
    } as unknown as Parameters<typeof shiftedCompactFacts>[0]
    const moved = shiftedCompactFacts(src, 20, -10)
    expect(moved.towerBbox).toEqual({ xMin: 30, xMax: 50, yMin: 0, yMax: 20 })
    expect(moved.offenders).toEqual([])
    expect(moved.conflictPoints).toEqual([])
    expect(moved.modelPolygons).toEqual([[[5, 6], [7, 8]]])
    expect(moved.modelOutlines).toEqual([[[5, 6], [8, 6], [8, 9]]])
    expect(moved.modelBoxes).toEqual([{ xMin: 5, xMax: 8, yMin: 6, yMax: 9 }])
    expect(moved.collisionMargin).toBe(5)
    const rec = txnFromCompactRecord({ ...oldRecord, collision: src as never })
    expect(compactRecordOfTxn(rec)?.collision?.modelOutlines).toEqual([[[5, 6], [8, 6], [8, 9]]])
  })
})
