/*
 * 擦料塔统一事务视图适配（新旧归档共用）：
 * - 新记录读 `towerTxn`（含最终落位事实 `finalFacts` / 复检仍撞 `finalCollision` / `verified`）；
 * - 旧记录依次回退 `noSparseTower`、`collision` + `relocation`；
 * - 输出统一视图与旧组件可直接消费的记录，不在组件里各判一套。
 */
import type {
  CompactTowerCollisionFacts,
  CompactTowerRecord,
  CompactTowerRelocation,
  RelocateGeo,
  RelocationRecord,
  ReportBox4,
  ReportCollision,
  ReportDetail,
  TowerTxnCollision,
  TowerTxnRecord,
  TowerTxnRelocation,
} from '../../api/contract'

export interface TowerTxnView {
  record: TowerTxnRecord
  /** 最终落位图示事实：优先 finalFacts（挪后/原地的完整事实），旧归档回退碰撞事实。 */
  compactFacts: CompactTowerCollisionFacts | null
  /** 挪前/触发碰撞事实。 */
  beforeCompactFacts: CompactTowerCollisionFacts | null
  /** 候选均被拒绝时最后一次复检仍撞的事实。 */
  afterCompactFacts: CompactTowerCollisionFacts | null
  compactRecord: CompactTowerRecord | null
  relocationRecord: RelocationRecord | null
  geo: RelocateGeo | null
  candidate: [number, number] | null
  current: [number, number] | null
  profileFamily: string
  /** 最终落位复检干净（显示成功图时不再画旧碰撞红区）。 */
  collisionFree: boolean
}

function legacyRelocationToTxn(
  r: CompactTowerRelocation | null | undefined,
): TowerTxnRelocation | null {
  if (r == null) return null
  return {
    choice: r.choice,
    from: r.from,
    to: r.to ?? null,
    movedMm: r.movedMm,
    verified: r.verified ?? null,
    before:
      r.before != null
        ? {
            mode: 'compact',
            compact: r.before,
            legacy: null,
            candidate: r.candidate ?? null,
            current: r.from,
            towerHeight: r.before.compactedTopZ,
            conflictCount: 0,
          }
        : null,
  }
}

/** 旧 `noSparseTower` → 统一记录（旧归档没有跳过层统计，按 0 处理）。 */
export function txnFromCompactRecord(r: CompactTowerRecord): TowerTxnRecord {
  const rel = legacyRelocationToTxn(r.relocation)
  const collision: TowerTxnCollision | null =
    r.collision != null
      ? {
          mode: 'compact',
          compact: r.collision,
          legacy: null,
          candidate: rel?.before?.candidate ?? r.relocation?.candidate ?? null,
          current: rel?.from ?? [r.collision.towerBbox?.xMin ?? 0, r.collision.towerBbox?.yMin ?? 0],
          towerHeight: r.compactedTopZ,
          conflictCount: 0,
        }
      : null
  return {
    enabled: r.enabled,
    applied: r.applied,
    compression: r.compression ?? (r.enabled && r.applied),
    skipReason: r.skipReason ?? null,
    layersTotal: r.layersTotal,
    layersRetained: r.layersRetained,
    layersSkipped: r.layersSkipped,
    skippedTowerLayers: r.skippedTowerLayers ?? 0,
    firstLayerZ: r.firstLayerZ,
    compactedTopZ: r.compactedTopZ,
    layers: r.layers,
    collision,
    relocation: rel,
    finalFacts: r.finalFacts ?? null,
    finalCollision:
      r.finalCollision != null
        ? {
            mode: 'compact',
            compact: r.finalCollision,
            legacy: null,
            candidate: null,
            current: [r.finalCollision.towerBbox?.xMin ?? 0, r.finalCollision.towerBbox?.yMin ?? 0],
            towerHeight: r.compactedTopZ,
            conflictCount: r.finalCollision.worst?.cellCount ?? 0,
          }
        : null,
    verified: r.verified ?? null,
  }
}

/** 旧 `collision` + `relocation` → 统一记录。 */
export function txnFromLegacy(
  collision: ReportCollision | null | undefined,
  relocation: RelocationRecord | null | undefined,
): TowerTxnRecord | null {
  if (collision == null && relocation == null) return null
  const before = relocation?.before ?? collision ?? null
  const col: TowerTxnCollision | null =
    collision != null
      ? {
          mode: 'legacy',
          compact: null,
          legacy: collision,
          candidate: relocation?.to ?? null,
          current: relocation?.from ?? [collision.towerBbox?.xMin ?? 0, collision.towerBbox?.yMin ?? 0],
          towerHeight: 0,
          conflictCount: collision.conflictCount ?? 0,
        }
      : null
  const rel: TowerTxnRelocation | null =
    relocation != null
      ? {
          choice: relocation.choice,
          from: relocation.from,
          to: relocation.to ?? null,
          movedMm: relocation.movedMm ?? 0,
          verified: relocation.verified ?? null,
          before:
            before != null
              ? {
                  mode: 'legacy',
                  compact: null,
                  legacy: before,
                  candidate: relocation.to ?? null,
                  current: relocation.from,
                  towerHeight: 0,
                  conflictCount: (before as ReportCollision | null)?.conflictCount ?? 0,
                }
              : null,
        }
      : null
  return {
    enabled: false,
    applied: false,
    compression: false,
    skipReason: null,
    layersTotal: 0,
    layersRetained: 0,
    layersSkipped: 0,
    skippedTowerLayers: 0,
    firstLayerZ: 0,
    compactedTopZ: 0,
    layers: [],
    collision: col,
    relocation: rel,
    finalFacts: null,
    finalCollision: null,
    verified: null,
  }
}

/** 给旧组件消费的压缩记录：有 `finalFacts` 时表示最终落位干净图（不再叠旧位箭头）。 */
export function compactRecordOfTxn(r: TowerTxnRecord): CompactTowerRecord | null {
  if (!r.compression && !r.applied && r.collision?.mode !== 'compact' && r.finalFacts == null) {
    return null
  }
  const rel = r.relocation
  const displayCollision =
    r.finalFacts ?? r.collision?.compact ?? r.finalCollision?.compact ?? null
  return {
    enabled: r.enabled,
    applied: r.applied,
    compression: r.compression,
    skipReason: r.skipReason ?? null,
    layersTotal: r.layersTotal,
    layersRetained: r.layersRetained,
    layersSkipped: r.layersSkipped,
    skippedTowerLayers: r.skippedTowerLayers ?? 0,
    firstLayerZ: r.firstLayerZ,
    compactedTopZ: r.compactedTopZ,
    layers: r.layers,
    collision: displayCollision,
    relocation:
      rel == null
        ? null
        : {
            choice: rel.choice,
            from: rel.from,
            to: rel.to ?? null,
            movedMm: rel.movedMm,
            verified: rel.verified ?? null,
            before: rel.before?.compact ?? null,
            candidate: r.collision?.candidate ?? rel.before?.candidate ?? null,
          },
    finalFacts: r.finalFacts ?? null,
    finalCollision: r.finalCollision?.compact ?? null,
    verified: r.verified ?? null,
  }
}

export function relocationRecordOfTxn(r: TowerTxnRecord): RelocationRecord | null {
  const rel = r.relocation
  if (rel == null) return null
  const before = rel.before?.legacy ?? rel.before?.compact ?? null
  return {
    choice: rel.choice as RelocationRecord['choice'],
    from: rel.from,
    to: rel.to ?? null,
    movedMm: rel.movedMm,
    beforeConflictCount: (before as ReportCollision | null)?.conflictCount ?? 0,
    afterConflictCount: rel.verified === true ? 0 : null,
    verified: rel.verified ?? null,
    towerHeightMm: rel.before?.towerHeight ?? 0,
    before,
  }
}

export function relocateGeoOfTxn(
  r: TowerTxnRecord,
  candidateOverride?: [number, number] | null,
): RelocateGeo | null {
  const c = r.collision
  if (c == null && r.relocation == null) return null
  const legacy = c?.legacy ?? null
  const candidate = candidateOverride ?? c?.candidate ?? r.relocation?.to ?? null
  const current = c?.current ?? r.relocation?.from ?? [0, 0]
  return {
    collision: legacy,
    relocation: relocationRecordOfTxn(r),
    candidate,
    current,
    txn: r,
  }
}

export function profileFamilyOfFacts(facts: CompactTowerCollisionFacts): 'a' | 'p' | '' {
  const raw = (facts.profileFamily ?? '').toLowerCase()
  if (raw === 'p' || raw === 'a') return raw
  const layers = facts.headLayers ?? []
  if (layers.some((l) => l.id === 'range' || l.id === 'p-range')) return 'p'
  if (layers.length > 0) return 'a'
  return ''
}

/** 从归档/问句/结果记录提取统一视图（只返回一份）。 */
export function towerTxnViewOf(src: {
  towerTxn?: TowerTxnRecord | null
  noSparseTower?: CompactTowerRecord | null
  collision?: ReportCollision | null
  relocation?: RelocationRecord | null
  geo?: RelocateGeo | null
}): TowerTxnView | null {
  const record =
    src.geo?.txn ??
    src.towerTxn ??
    (src.noSparseTower != null
      ? txnFromCompactRecord(src.noSparseTower)
      : txnFromLegacy(
          src.collision ?? src.geo?.collision ?? null,
          src.relocation ?? src.geo?.relocation ?? null,
        ))
  if (record == null) return null
  const beforeFacts = record.collision?.compact ?? record.relocation?.before?.compact ?? null
  const afterFacts = record.finalCollision?.compact ?? null
  const compactFacts = record.finalFacts ?? beforeFacts ?? afterFacts
  const clean = record.verified === true && record.finalCollision == null
  const candidate =
    src.geo?.candidate ?? record.collision?.candidate ?? record.relocation?.to ?? null
  const current = src.geo?.current ?? record.collision?.current ?? record.relocation?.from ?? null
  return {
    record,
    compactFacts,
    beforeCompactFacts: beforeFacts,
    afterCompactFacts: afterFacts,
    compactRecord: compactRecordOfTxn(record),
    relocationRecord: relocationRecordOfTxn(record),
    geo: src.geo ?? relocateGeoOfTxn(record, candidate),
    candidate,
    current,
    profileFamily: compactFacts != null ? profileFamilyOfFacts(compactFacts) : '',
    collisionFree: clean && compactFacts != null,
  }
}

function finiteNum(v: unknown): v is number {
  return typeof v === 'number' && Number.isFinite(v)
}

function shiftBox4(b: ReportBox4 | null | undefined, dx: number, dy: number): ReportBox4 | null | undefined {
  if (b == null) return b
  const { xMin, xMax, yMin, yMax } = b
  if (!finiteNum(xMin) || !finiteNum(xMax) || !finiteNum(yMin) || !finiteNum(yMax)) return b
  return { ...b, xMin: xMin + dx, xMax: xMax + dx, yMin: yMin + dy, yMax: yMax + dy }
}

/**
 * 把压缩塔事实整体平移到挪后位置（旧归档没有 `finalFacts` 时用来派生「挪后」那幅图）：
 * 塔框 / 塔足迹 / 净空轮廓跟着塔走，模型留在原地；旧位的碰撞红区清空（挪后复检干净）。
 */
export function shiftedCompactFacts(
  facts: CompactTowerCollisionFacts,
  dx: number,
  dy: number,
): CompactTowerCollisionFacts {
  const shiftPt = (p: [number, number]): [number, number] => [p[0] + dx, p[1] + dy]
  const headLayers = Array.isArray(facts.headLayers)
    ? facts.headLayers.map((l) => {
        const sw = l.sweep
        if (
          sw == null ||
          !finiteNum(sw.xMin) ||
          !finiteNum(sw.xMax) ||
          !finiteNum(sw.yMin) ||
          !finiteNum(sw.yMax)
        ) {
          return l
        }
        return {
          ...l,
          sweep: {
            ...sw,
            xMin: sw.xMin + dx,
            xMax: sw.xMax + dx,
            yMin: sw.yMin + dy,
            yMax: sw.yMax + dy,
          },
        }
      })
    : facts.headLayers
  return {
    ...facts,
    towerBbox: shiftBox4(facts.towerBbox, dx, dy) ?? facts.towerBbox,
    towerHull: (facts.towerHull ?? []).map(shiftPt),
    nozzleRing: (facts.nozzleRing ?? []).map(shiftPt),
    bodyRing: (facts.bodyRing ?? []).map(shiftPt),
    rodBand: shiftBox4(facts.rodBand, dx, dy) ?? facts.rodBand,
    headLayers,
    offenders: [],
    conflictPoints: [],
  }
}

/** 「已自动挪塔」左右两张图要的挪前 / 挪后事实；拿不到挪前事实时返回 null。 */
export function compactRelocatePairOf(view: TowerTxnView): {
  before: CompactTowerCollisionFacts
  after: CompactTowerCollisionFacts | null
} | null {
  const rec = view.record
  const rel = rec.relocation
  const before = view.beforeCompactFacts ?? view.compactFacts
  if (before == null) return null
  if (rec.finalFacts != null) return { before, after: rec.finalFacts }
  if (rel != null && rel.to != null) {
    const dx = rel.to[0] - rel.from[0]
    const dy = rel.to[1] - rel.from[1]
    if (dx !== 0 || dy !== 0) return { before, after: shiftedCompactFacts(before, dx, dy) }
    return { before, after: before }
  }
  return { before, after: view.afterCompactFacts }
}

/** 旧报告分组/渲染只认旧字段：新记录在进入它们前先折叠成旧字段视图。 */
export function adaptReportDetail(detail: ReportDetail): ReportDetail {
  if (detail.towerTxn == null) return detail
  const view = towerTxnViewOf({
    towerTxn: detail.towerTxn,
    noSparseTower: detail.noSparseTower ?? null,
    collision: detail.collision ?? null,
    relocation: detail.relocation ?? null,
    geo: null,
  })
  if (view == null) return detail
  const rec = view.record
  const compactMode = rec.compression || rec.collision?.mode === 'compact'
  if (compactMode) {
    return {
      ...detail,
      noSparseTower: view.compactRecord ?? detail.noSparseTower ?? null,
      collision: null,
      relocation: null,
    }
  }
  return {
    ...detail,
    noSparseTower: null,
    collision: rec.collision?.legacy ?? detail.collision ?? null,
    relocation: view.relocationRecord ?? detail.relocation ?? null,
  }
}
