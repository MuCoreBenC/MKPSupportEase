/*
 * 擦料塔统一事务视图适配（新旧归档共用）：
 * - 新记录读 `towerTxn`；
 * - 旧记录依次回退 `noSparseTower`、`collision` + `relocation`；
 * - 输出统一视图与旧组件可直接消费的记录，不在组件里各判一套。
 */
import type {
  CompactTowerCollisionFacts,
  CompactTowerRecord,
  CompactTowerRelocation,
  RelocateGeo,
  RelocationRecord,
  ReportCollision,
  ReportDetail,
  TowerTxnCollision,
  TowerTxnRecord,
  TowerTxnRelocation,
} from '../../api/contract'

export interface TowerTxnView {
  record: TowerTxnRecord
  compactRecord: CompactTowerRecord | null
  relocationRecord: RelocationRecord | null
  geo: RelocateGeo | null
  compactFacts: CompactTowerCollisionFacts | null
  candidate: [number, number] | null
  current: [number, number] | null
  profileFamily: string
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
    before: r.before != null
      ? {
          mode: 'compact',
          compact: r.before,
          legacy: null,
          candidate: null,
          current: r.from,
          towerHeight: r.before.compactedTopZ,
          conflictCount: 0,
        }
      : null,
  }
}

/** 旧 `noSparseTower` → 统一记录（旧归档没有跳过层统计，按 0 处理）。 */
export function txnFromCompactRecord(r: CompactTowerRecord): TowerTxnRecord {
  const collision: TowerTxnCollision | null =
    r.collision != null
      ? {
          mode: 'compact',
          compact: r.collision,
          legacy: null,
          candidate: null,
          current: [r.collision.towerBbox.xMin ?? 0, r.collision.towerBbox.yMin ?? 0],
          towerHeight: r.compactedTopZ,
          conflictCount: 0,
        }
      : null
  return {
    enabled: r.enabled,
    applied: r.applied,
    compression: r.enabled && r.applied,
    skipReason: r.skipReason ?? null,
    layersTotal: r.layersTotal,
    layersRetained: r.layersRetained,
    layersSkipped: r.layersSkipped,
    skippedTowerLayers: 0,
    firstLayerZ: r.firstLayerZ,
    compactedTopZ: r.compactedTopZ,
    layers: r.layers,
    collision,
    relocation: legacyRelocationToTxn(r.relocation),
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
                  conflictCount: before.conflictCount ?? 0,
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
  }
}

export function compactRecordOfTxn(r: TowerTxnRecord): CompactTowerRecord | null {
  if (!r.compression && !r.applied && r.collision?.mode !== 'compact') return null
  const rel = r.relocation
  return {
    enabled: r.enabled,
    applied: r.applied,
    skipReason: r.skipReason ?? null,
    layersTotal: r.layersTotal,
    layersRetained: r.layersRetained,
    layersSkipped: r.layersSkipped,
    firstLayerZ: r.firstLayerZ,
    compactedTopZ: r.compactedTopZ,
    layers: r.layers,
    collision: r.collision?.compact ?? null,
    relocation: rel
      ? {
          choice: rel.choice,
          from: rel.from,
          to: rel.to ?? null,
          movedMm: rel.movedMm,
          verified: rel.verified ?? null,
          before: rel.before?.compact ?? null,
        }
      : null,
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
      : txnFromLegacy(src.collision ?? src.geo?.collision ?? null, src.relocation ?? src.geo?.relocation ?? null))
  if (record == null) return null
  const compactFacts =
    record.collision?.compact ??
    (record.collision?.mode === 'compact' ? null : null)
  const candidate =
    src.geo?.candidate ?? record.collision?.candidate ?? record.relocation?.to ?? null
  const current =
    src.geo?.current ?? record.collision?.current ?? record.relocation?.from ?? null
  return {
    record,
    compactRecord: compactRecordOfTxn(record),
    relocationRecord: relocationRecordOfTxn(record),
    geo: src.geo ?? relocateGeoOfTxn(record, candidate),
    compactFacts,
    candidate,
    current,
    profileFamily: compactFacts != null ? profileFamilyOfFacts(compactFacts) : '',
  }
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
