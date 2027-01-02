/*
 * 报告页（后处理执行报告与历史）的**演示夹具**。
 *
 * 产品里这棵账是钩子落在 `<用户根>/gcode_history/<日期>/` 下的 `_meta.json` 树，
 * 纯前端探索仓里没有文件系统 —— 按作者 2026-10-10 裁决，**照真机 2026-10-10 的
 * 真实记录原样做成静态夹具**：报告页很少有人看，先原原本本搬进预览里，以后再改。
 *
 * 三条规矩：
 * 1. 记录顺序、文件名、时间、耗时、成功/失败文案逐字照截图，不自己编一套；
 * 2. 首条（`.42952.1.gcode`）的详情逐字段照真机（统计 / 打印时间 / 管线计时 / 文件）；
 *    涂胶 / 擦料塔 / 切片工艺三组与 `estimatedPrintSeconds` 是一套自洽样本
 *    （真机那一刻的记录里还没有这几组，形状照 `docs/REPORT-DETAIL-FIELDS.md`）；
 * 3. 其余记录给同形状的详情（按本行字段合成），展开任何一行都不是空的。
 */
import { t } from '../../i18n'
import type {
  CompactTowerCollisionFacts,
  CompactTowerRecord,
  CompactTowerRelocation,
  ReportDetail,
  ReportExportKind,
  ReportExportPlan,
  ReportPipelineStep,
  ReportSummary,
  TowerTxnCollision,
  TowerTxnRecord,
} from '../contract'

/** 真机上的用户数据根（路径也照真机写，排查时才像真的） */
const USER_ROOT = '/Users/wzy/Library/Application Support/SupportEase/user'
/** 桌面（导出默认落点的父目录在这儿，见 `reportExportPlan`） */
const HOME = '/Users/wzy'
const TEMP_ROOT =
  '/var/folders/xq/p1zkn4ms2klgwpvrh2nwhsh40000gq/T/bamboo_model'
const DAY = '2026-10-10'
/** DAY 去掉分隔符的形式（记录 id 与输出文件名里用它） */
const DAY_COMPACT = DAY.replace(/-/g, '')

/**
 * 失败 / 取消那一行的话（`_meta.json` 的 `error` 字段）。
 *
 * ★ 2026-10-11 起：这句话由 Rust 侧的文案表（`crates/postprocess/messages.toml`）渲染后
 * 写进记录，前端**不再自己拼**。形态是「结论：原因」——
 * 「已取消」这一档**不带错误码**（用户自己按的停止不是错误，看门狗那种系统叫停才带）。
 *
 * ★ 2026-10-31：假后端也不许写死中文。这里没有 Rust 文案表可问，句子住前端字典
 * `mock.report.stopped`；每次读记录时按**当前语言**取（`t` 读的是全局 locale），
 * 切语言后 `read()` 重来一遍就是新语言 —— 原来那个模块级中文常量会让日语/英语
 * 的浏览器预览里也显示中文。
 */
function cancelledError(): string {
  return t('mock.report.stopped')
}

/** 一行记录的输入（顺序就是列表顺序：最新在前） */
interface FixtureRow {
  startedAt: string
  gcode: string
  preset: string
  machine: string
  elapsedMs: number
  ok: boolean
  /** 顺序号（真机 temp 目录里的 #456 那种），用来拼假路径 */
  seq: number
  /**
   * 3MF 模型名（`_meta.json` 顶层 `modelName`；钩子在切片器临时目录里从
   * `origin.txt` / 同名 zip / `_temp_1.config` 三级兜底取的）。
   *
   * 缺省 = 这一行**取不到**（老记录，或 G-code 已被搬出临时目录）——
   * 页面那时只显示 G-code 名，不编名字。夹具里两态都留着，预览里能一眼看出区别。
   */
  modelName?: string
  /**
   * **无稀疏层碰撞演示**（2026-12-23）：给这几行挂上我们最近做的压缩塔事务记录，
   * 报告页就能直接翻到「无稀疏层」分组、三视角图与挪塔失败原因，不依赖真机夹具。
   */
  compact?: 'timeout' | 'moved' | 'unavailable' | 'still'
  /** 失败原因（不填就用 `cancelledError()`） */
  error?: string
}

/** A1 256² 板上一份压缩塔碰撞事实（与后处理弹窗 `?pp=compact-*` 同一套几何） */
const COMPACT_FACTS: CompactTowerCollisionFacts = {
  towerBbox: { xMin: 20, xMax: 54.08, yMin: 20, yMax: 54.08 },
  towerHull: [[17.57, 17.57], [56.51, 17.57], [56.51, 56.51], [17.57, 56.51]],
  nozzleRing: [[15.67, 15.67], [58.41, 15.67], [58.41, 58.41], [15.67, 58.41]],
  bodyRing: [[-11.43, -22.93], [84.01, -22.93], [84.01, 127.51], [-11.43, 127.51]],
  rodBand: { xMin: 0, xMax: 256, yMin: 52.77, yMax: 113.61 },
  headLayers: [
    { id: 'hotend', part: 'nozzle', fromZ: 1.9, sweep: { xMin: 13.07, xMax: 61.01, yMin: 13.07, yMax: 66.01 } },
    { id: 'shroud', part: 'toolhead', fromZ: 4.0, sweep: { xMin: -11.43, xMax: 84.01, yMin: -22.93, yMax: 127.51 } },
    { id: 'body', part: 'toolhead', fromZ: 23.6, sweep: { xMin: -10.33, xMax: 82.21, yMin: -21.03, yMax: 121.21 } },
    { id: 'beam', part: 'rod', fromZ: 20, sweep: { xMin: 0, xMax: 256, yMin: 52.77, yMax: 113.61 } },
  ],
  frontProfile: [[0, 0], [34, 0], [40, 74], [52, 104], [64, 141], [80, 141], [92, 122], [104, 100], [110, 0], [256, 0]],
  sideProfile: [[0, 0], [26, 0], [32, 58], [44, 96], [58, 141], [74, 141], [88, 112], [100, 82], [108, 0], [256, 0]],
  towerShape: { outerStructure: 'rib', bodyMm: 19.58, ribWidth: 8, ribExtraLength: 0, ribFilletWall: true, sheathBaseExpand: 5 },
  printable: { xMin: 0, xMax: 256, yMin: 0, yMax: 256 },
  clearance: {
    nozzleConeRadius: 4, bodyRadius: 73, rodHeight: 20, rodDistance: 56.5, lidHeight: 256,
    nozzleHeight: 4.76, spiralReach: 2.434, zHop: 0.4, frontExtra: 23, collisionMargin: 5,
    penOffsetX: -1, penOffsetY: 23, penOffsetZ: 4,
  },
  collisionMargin: 5,
  modelRaster: {
    xMin: 26, yMin: 24, cellMm: 1, width: 84, height: 78,
    pngBase64:
      'iVBORw0KGgoAAAANSUhEUgAAAFQAAABOCAYAAAC+JjE8AAAA3klEQVR42u3auw2DMABFUTZlA2rEVEzDPEDhBoFkvjb2uZJLIuUkL0WgaSRJkiSFhnFqw6Hxni3j/xsvr92tp7a9P2Uc/LbHdzHu2iO/Uj2/ME7tGfuZ3jin3uvONXeuLdHzDaez15bqmYWxvdu7vdu7vdu7vdu7vdu7vdu7vdu7vdu7vdv7lb1/9P94sXtPdL+hy/Bc/l1MfS86U88oY3fbPR/h+R6pit30qQ5Pnjx58uTJkydPnjx58uTJkydPnjx58uTJkydPnjx58uTJkydPnjzr9pQkSZIkSc81A8W7V+83vaR9AAAAAElFTkSuQmCC',
  },
  frontRaster: {
    xMin: 34, yMin: 0, cellMm: 0.5, width: 153, height: 283,
    pngBase64:
      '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',
  },
  sideRaster: {
    xMin: 26, yMin: 0, cellMm: 0.5, width: 165, height: 283,
    pngBase64:
      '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',
  },
  modelOutlines: [
    [[36, 34], [70, 34], [70, 50], [100, 30], [108, 70], [84, 100], [40, 96]],
    [[59, 39], [73, 38], [74, 56], [60, 57]],
  ],
  modelBoxes: [
    { xMin: 36, xMax: 108, yMin: 30, yMax: 100 },
    { xMin: 59, xMax: 74, yMin: 38, yMax: 57 },
  ],
  worst: { part: 'toolhead', layerIndex: 653, layerZ: 139.4, towerZ: 36.1, allowedRise: 4.0, maxRise: 103.3, excess: 99.3, cellCount: 14 },
  offenders: [{ part: 'toolhead', layerIndex: 653, layerZ: 139.4, towerZ: 36.1, allowedRise: 4.0, maxRise: 103.3, excess: 99.3, cellCount: 14, outline: [[59, 39], [73, 38], [74, 56], [60, 57]] }],
  modelPolygons: [[[36, 34], [100, 30], [108, 70], [84, 100], [40, 96]], [[59, 39], [73, 38], [74, 56], [60, 57]]],
  conflictPoints: [[60.5, 40.5], [62.5, 45.5], [64.5, 50.5], [60.5, 52.5]],
  totalLayers: 705, modelMaxZ: 141, compactedTopZ: 36.1,
  layers: [
    { layerIndex: 300, layerZ: 60, towerZ: 18.2, towerTopZ: 18.4, modelTopZ: 60, collided: false, maxRise: 41.6 },
    { layerIndex: 653, layerZ: 139.4, towerZ: 36.1, towerTopZ: 36.3, modelTopZ: 139.4, collided: true, part: 'toolhead', allowedRise: 4.0, maxRise: 103.3 },
  ],
}

function shiftFacts(f: CompactTowerCollisionFacts, dx: number, dy: number): CompactTowerCollisionFacts {
  const pt = (p: [number, number]): [number, number] => [p[0] + dx, p[1] + dy]
  const box = (b: { xMin?: number; xMax?: number; yMin?: number; yMax?: number }) => ({
    ...b,
    xMin: (b.xMin ?? 0) + dx,
    xMax: (b.xMax ?? 0) + dx,
    yMin: (b.yMin ?? 0) + dy,
    yMax: (b.yMax ?? 0) + dy,
  })
  return {
    ...f,
    towerBbox: box(f.towerBbox),
    towerHull: f.towerHull.map(pt),
    nozzleRing: f.nozzleRing.map(pt),
    bodyRing: f.bodyRing.map(pt),
    rodBand: box(f.rodBand),
    headLayers: (f.headLayers ?? []).map((l) => ({ ...l, sweep: l.sweep ? box(l.sweep) : l.sweep })),
    offenders: [],
    conflictPoints: [],
  }
}

/** 按场景给一行拼出 `noSparseTower` + `towerTxn`（与弹窗 `?pp=compact-*` 同一套数据） */
function compactOf(kind: NonNullable<FixtureRow['compact']>): {
  noSparseTower: CompactTowerRecord
  towerTxn: TowerTxnRecord
} {
  const before: TowerTxnCollision = {
    mode: 'compact', compact: COMPACT_FACTS, legacy: null,
    candidate: [180, 180], current: [20, 20], towerHeight: 36.1, conflictCount: 14,
  }
  const choice: Record<NonNullable<FixtureRow['compact']>, CompactTowerRelocation['choice']> = {
    timeout: 'timeout', moved: 'auto', unavailable: 'unavailable', still: 'auto',
  }
  const to: [number, number] | null = kind === 'moved' || kind === 'still' ? [180, 180] : null
  const verified = kind === 'moved' ? true : kind === 'still' ? false : null
  const rel: CompactTowerRelocation = {
    choice: choice[kind], from: [20, 20], to,
    movedMm: to !== null ? Math.hypot(160, 160) : 0,
    verified, before: COMPACT_FACTS,
    candidate: kind === 'unavailable' ? null : [180, 180],
  }
  const finalFacts =
    kind === 'moved' ? shiftFacts(COMPACT_FACTS, 160, 160) : null
  const noSparseTower: CompactTowerRecord = {
    enabled: true, applied: true, compression: true, skipReason: null,
    layersTotal: 705, layersRetained: 180, layersSkipped: 524, firstLayerZ: 0.2, compactedTopZ: 36.1,
    layers: COMPACT_FACTS.layers,
    collision: finalFacts ?? COMPACT_FACTS,
    relocation: rel,
    finalFacts,
    verified,
  }
  const towerTxn: TowerTxnRecord = {
    enabled: true, applied: true, compression: true, skipReason: null,
    layersTotal: 705, layersRetained: 180, layersSkipped: 524, skippedTowerLayers: 0,
    firstLayerZ: 0.2, compactedTopZ: 36.1, layers: COMPACT_FACTS.layers,
    collision: before,
    relocation: { ...rel, before },
    finalFacts,
    finalCollision: null,
    verified,
  }
  return { noSparseTower, towerTxn }
}

const rows: FixtureRow[] = [
  { startedAt: '11:17:11', gcode: '.37392.1.gcode', preset: 'A1_MINI-fastv3.3.toml', machine: 'A1_MINI', elapsedMs: 19000, ok: true, seq: 456, modelName: 'Calibration_Combined' },
  { startedAt: '12:28:14', gcode: '.51968.14-LVXW.gcode', preset: 'A1-fast.toml', machine: 'A1', elapsedMs: 71000, ok: true, seq: 520, compact: 'moved' },
  { startedAt: '12:21:03', gcode: '.51967.8-QKML.gcode', preset: 'A1-fast.toml', machine: 'A1', elapsedMs: 118000, ok: false, seq: 519, compact: 'timeout', error: '等待选择塔位超时，未调整擦料塔位置：已停止本趟处理（详见报告页图示）' },
  { startedAt: '12:14:52', gcode: '.51966.3-RJPD.gcode', preset: 'A1-fast.toml', machine: 'A1', elapsedMs: 42000, ok: false, seq: 518, compact: 'unavailable', error: '无稀疏层压缩后的擦料塔撞了模型，且板上找不到安全的新塔位：已停止（详见报告页图示）' },
  { startedAt: '12:08:40', gcode: '.51965.2-TYZA.gcode', preset: 'A1-fast.toml', machine: 'A1', elapsedMs: 64000, ok: false, seq: 517, compact: 'still', error: '挪到建议塔位后复检仍有碰撞：已停止本趟处理（详见报告页图示）' },
  { startedAt: '11:04:48', gcode: '.42952.0.gcode', preset: 'A1_MINI-fastv3.3.toml', machine: 'A1_MINI', elapsedMs: 238, ok: true, seq: 448, modelName: '帕姆' },
  { startedAt: '11:02:33', gcode: '.26212.1.gcode', preset: 'A1_MINI-fastv3.3.toml', machine: 'A1_MINI', elapsedMs: 524, ok: true, seq: 441, modelName: 'deepfish' },
  { startedAt: '11:02:12', gcode: '.26212.0.gcode', preset: 'A1_MINI-fastv3.3.toml', machine: 'A1_MINI', elapsedMs: 244, ok: true, seq: 439 },
  { startedAt: '10:51:19', gcode: 'ref.gcode', preset: 'A1_MINI-fast.toml', machine: 'A1_MINI', elapsedMs: 891, ok: true, seq: 423 },
  { startedAt: '10:51:19', gcode: 'a.gcode', preset: 'A1-fast.toml', machine: 'A1', elapsedMs: 63, ok: false, seq: 421 },
  { startedAt: '10:51:19', gcode: 'a1mini.gcode', preset: 'A1-fast.toml', machine: 'A1', elapsedMs: 92, ok: true, seq: 420 },
  { startedAt: '10:50:40', gcode: 'ref.gcode', preset: 'A1_MINI-fast.toml', machine: 'A1_MINI', elapsedMs: 836, ok: true, seq: 418 },
  { startedAt: '10:50:40', gcode: 'a.gcode', preset: 'A1-fast.toml', machine: 'A1', elapsedMs: 75, ok: false, seq: 417 },
  { startedAt: '10:50:40', gcode: 'a1mini.gcode', preset: 'A1-fast.toml', machine: 'A1', elapsedMs: 109, ok: true, seq: 416 },
]

/** `.42952.1.gcode` → `42952.1`（真机记录 id 的基名部分） */
function baseName(gcode: string): string {
  return gcode.replace(/^\./, '').replace(/\.gcode$/i, '')
}

function compactStamp(hm: string): string {
  return hm.replace(/:/g, '')
}

function idOf(r: FixtureRow): string {
  return `${baseName(r.gcode)}_${DAY.replace(/-/g, '')}_${compactStamp(r.startedAt)}`
}

/** 确定性假 SHA：同一行永远同值，看起来像真 sha（页面只截前 12 位） */
function fakeSha(seed: number, salt: string): string {
  let h = seed * 2654435761 + salt.length * 40503
  const out: string[] = []
  for (let i = 0; i < 64; i++) {
    h = (Math.imul(h ^ (h >>> 13), 1274126177)) >>> 0
    h = (h + i * 97 + salt.charCodeAt(i % salt.length)) >>> 0
    out.push('0123456789abcdef'[h % 16])
  }
  return out.join('')
}

function toSummary(r: FixtureRow): ReportSummary {
  return {
    id: idOf(r),
    day: DAY,
    startedAt: `${DAY} ${r.startedAt}`,
    finishedAt: `${DAY} ${r.startedAt}`,
    elapsedMs: r.elapsedMs,
    presetName: r.preset,
    machineType: r.machine,
    gcodeName: r.gcode,
    modelName: r.modelName ?? null,
    ok: r.ok,
    error: r.ok ? null : (r.error ?? cancelledError()),
    warningCount: 0,
  }
}

export function reportSummaries(): ReportSummary[] {
  return rows.map(toSummary)
}

/* ---------- 导出（真机上是 Rust 侧的活，见 `src-tauri/src/ipc/report.rs`） ---------- */

/**
 * 三件套的后缀 + 机器名。**与 Rust 侧 `EXPORT_PARTS` 同一份口径**（那边是权威，
 * 这里只是让预览里的文件名长得一样）。
 */
const EXPORT_SUFFIX: Record<ReportExportKind, string> = {
  original: '_original.gcode',
  processed: '.gcode',
  meta: '_meta.json',
  kernelSrc: '_kernel-src.tar.gz',
  diag: '_diag.json',
}
const EXPORT_KINDS: ReportExportKind[] = ['original', 'processed', 'meta', 'kernelSrc', 'diag']

/** 归档里那一天的目录（真机上是 `<数据根>/gcode_history/<日>/`） */
function archiveDay(): string {
  return `${USER_ROOT}/gcode_history/${DAY}`
}

/**
 * **参数快照**（2026-10-21）的形状 —— 预览里给成功那几趟都摆一份。
 *
 * ★ 从前夹具里**根本没有这一格**，于是报告页"擦料塔那一栏的俯视图"（它挂在
 *   `snapshot != null` 上）在预览里一次都没渲染过 —— 2026-10-27 作者指着那块空地说
 *   「把模型的包围盒也显示出来」，打开预览却是一片空白才发现。演示数据照着真机那份
 *   填：`params` 用点号键，`ir` 用 PascalCase（与 Rust 的 `Ir` 同名）。
 */
function mockSnapshot(): NonNullable<ReportDetail['snapshot']> {
  return {
    params: {
      'wiping.wiper_x': '70',
      'wiping.wiper_y': '84',
      'wiping.outer_structure': 'brim',
      'rib.width': '0',
      'rib.extra_length': '0',
      'sheath.base_expand': '5',
    },
    ir: {
      Wiping: { WiperX: 70, WiperY: 84, OuterStructure: 'brim' },
      Rib: { Width: 0, ExtraLength: 0, FilletWall: false },
      Sheath: { BaseExpand: 5 },
    },
    missing: [],
  }
}

/**
 * **模型俯视几何**（2026-10-27）：预览里那几趟成功记录都摆这一份形状。
 *
 * 数值不是编的 —— 它抄的是同一份夹具在碰撞那一屏撞出来的那两块模型（`mock.ts` 里
 * `geo.collision` 的 `modelBoxes` / `modelPolygons`）；A1 mini 的可打印区 180²。
 * 与真机同一个口径：一个模型一块轮廓 + 一个框（内核按占用格切）。
 */
/**
 * **校准件（二合一）在板上的俯视几何**（2026-11-23）。
 *
 * 量级抄真机那一盘（`37392.1`，A1）：实测包围盒 14.9–70.5 × 16.7–72.3。
 * `modelOutlines` 是**L 形**（内凹留着）—— 就是作者要的那条：以前用凸包画出来是梯形。
 */
const MOCK_CALIB_MAP: NonNullable<ReportDetail['modelMap']> = {
  printable: { xMin: 0, xMax: 180, yMin: 0, yMax: 180 },
  modelBoxes: [{ xMin: 14, xMax: 72, yMin: 16, yMax: 74 }],
  modelPolygons: [
    [
      [14, 16],
      [72, 16],
      [72, 28],
      [28, 28],
      [28, 74],
      [14, 74],
    ],
  ],
  modelOutlines: [
    [
      [14, 16],
      [72, 16],
      [72, 28],
      [28, 28],
      [28, 74],
      [14, 74],
    ],
  ],
  forbiddenZones: [],
}

const MOCK_MODEL_MAP: NonNullable<ReportDetail['modelMap']> = {
  printable: { xMin: 0, xMax: 180, yMin: 0, yMax: 180 },
  modelBoxes: [
    { xMin: 40, xMax: 96, yMin: 26, yMax: 58 },
    { xMin: 52, xMax: 90, yMin: 62, yMax: 88 },
  ],
  modelPolygons: [
    [
      [40, 26],
      [70, 22],
      [96, 30],
      [94, 58],
      [56, 58],
    ],
    [
      [52, 62],
      [76, 60],
      [90, 70],
      [86, 88],
      [58, 84],
    ],
  ],
  forbiddenZones: [],
}

/** `<原名>_<YYYYMMDD>_<HHMMSS>` 尾巴上那 14 位时刻 */
function stampOf(r: FixtureRow): string {
  return idOf(r)
    .slice(-16)
    .replace(/_/g, '')
}

/**
 * 「导出执行报告」的计划。口径照 Rust 侧那条：
 * 有模型名 ⇒ `<模型名>_<时刻>`，没有 ⇒ 归档自己那串；**失败的那一次没有「处理后的文件」**
 * （真机上 `<id>.gcode` 根本没落盘），照实报缺，不假装齐。
 */
export function reportExportPlan(id: string): ReportExportPlan {
  const idx = rows.findIndex((r) => idOf(r) === id)
  const r = rows[Math.max(idx, 0)]
  const base = r.modelName === undefined ? idOf(r) : `${r.modelName}_${stampOf(r)}`
  return {
    base,
    /* 默认落点：桌面的 `MKP-导出报告/`（真机上由 `ipc::report::default_export_dir` 给） */
    defaultDir: `${HOME}/Desktop/MKP-导出报告`,
    /* 与真机同一条：**恒报三份**，失败那一次「处理后的文件」也在，只是 `exists=false` */
    files: EXPORT_KINDS.map((kind) => ({
      kind,
      name: `${base}${EXPORT_SUFFIX[kind]}`,
      /* 信息页要的那一串：归档里那一份的真实位置（形状照真机写；缺的那份就是它本该在的位置） */
      path: `${archiveDay()}/${idOf(r)}${EXPORT_SUFFIX[kind]}`,
      exists: r.ok || kind !== 'processed',
    })),
  }
}

/**
 * 演示导出：假后端没有文件系统 —— 只把"会落到哪几个路径"算出来（真机上那步是真复制）。
 * `compress` 与真机同义：真 ⇒ 一个 `<基名>.zip`，假 ⇒ 逐份落在 `<基名>/` 里。
 */
export function reportExportPaths(id: string, dir: string, compress: boolean): string[] {
  const plan = reportExportPlan(id)
  if (compress) return [`${dir}/${plan.base}.zip`]
  /* 只导**真在盘上**的那几份（假后端里就是 `exists`）—— 与真机 `copy_parts` 同一条 */
  return plan.files.filter((f) => f.exists).map((f) => `${dir}/${plan.base}/${f.name}`)
}

/* ---------- 详情 ---------- */

const PIPELINE_META: { id: string; msg: string; frac: number }[] = [
  { id: 'input', msg: '正在读取文件…', frac: 0.095 },
  { id: 'config', msg: '配置已就绪（IR 由调用方给出）', frac: 0 },
  { id: 'machine-detect', msg: '识别机型…', frac: 0.014 },
  { id: 'parse', msg: '解析 G-code…', frac: 0.068 },
  { id: 'support', msg: '支撑面检测…', frac: 0 },
  { id: 'collision', msg: '碰撞检测…', frac: 0.068 },
  { id: 'pass1', msg: '第一遍扫描: 99%', frac: 0.274 },
  { id: 'pass2', msg: '第二遍扫描: 99%', frac: 0.41 },
  { id: 'write', msg: '正在写入文件…', frac: 0.049 },
]

/**
 * 各步的多行事实 —— **按字典键 + 原始参数**给（2026-10-26）。
 *
 * 真机现在也是这么存的（`archive.rs::step_detail_lines`）：记录里存事实不存句子，
 * 假后端要是继续给中文句子，浏览器预览里就永远看不到英文那一套。
 */
function stepLinesOf(
  id: string,
  r: FixtureRow,
  lines: number,
  inputMb: number,
): { key: string; args?: Record<string, string> }[] | undefined {
  const towerLayers = (r.seq % 3) * 20
  switch (id) {
    case 'input':
      return [
        { key: 'report.line.readLines', args: { lines: String(lines) } },
        { key: 'report.line.fileSize', args: { size: inputMb.toFixed(2) } },
        { key: 'report.line.sha', args: { sha: fakeSha(r.seq, r.gcode).slice(0, 8) } },
      ]
    case 'config':
      return [{ key: 'report.line.preset', args: { name: r.preset } }]
    case 'machine-detect':
      return [
        { key: 'report.line.gcodeMachine', args: { name: r.machine } },
        { key: 'report.line.presetMachine', args: { name: r.machine } },
        { key: 'report.line.bed', args: { w: '180', h: '180' } },
        { key: 'report.line.zones', args: { count: '0' } },
      ]
    case 'parse':
      return [
        { key: 'report.line.machine', args: { name: r.machine } },
        { key: 'report.line.filament', args: { name: 'PETG' } },
        { key: 'report.line.slicer', args: { name: 'BambuStudio' } },
      ]
    case 'support':
      return [
        { key: 'report.line.supportNormal' },
        { key: 'report.line.ironingAuto' },
        { key: 'report.line.ironingThreshold', args: { pct: '20.0' } },
      ]
    case 'collision':
      return [
        { key: 'report.line.collisionOk' },
        { key: 'report.line.inRange' },
        { key: 'report.line.towerType', args: { type: 'disk' } },
        { key: 'report.line.towerPos', args: { x: '20.0', y: '20.0' } },
      ]
    case 'pass1':
      return [
        { key: 'report.line.layersIndexed', args: { count: String(30 + ((r.seq * 13) % 600)) } },
        { key: 'report.line.passes', args: { count: '1' } },
        { key: 'report.line.primeOff' },
      ]
    case 'pass2':
      return [
        { key: 'report.line.towerLayers', args: { count: String(towerLayers) } },
        { key: 'report.line.towerHeight', args: { v: (r.seq % 3).toFixed(2) } },
        { key: 'report.line.towerType', args: { type: 'disk' } },
        { key: 'report.line.lift', args: { v: '0.6' } },
        { key: 'report.line.rib', args: { on: 'false' } },
        { key: 'report.line.disc', args: { on: 'true' } },
        { key: 'report.line.writeDone' },
      ]
    case 'write':
      return [
        {
          key: 'report.line.write',
          args: { how: 'inPlace', size: (inputMb * 1.02).toFixed(2) },
        },
      ]
    default:
      return undefined
  }
}

/** 按本行耗时按比例合成管线计时（config / support 真机上就是 0） */
function pipelineFor(r: FixtureRow): ReportPipelineStep[] {
  const inputMb = 0.5 + ((r.seq % 9) * 3.4)
  const lines = 1200 + ((r.seq * 137) % 26000)
  return PIPELINE_META.map((p) => ({
    id: p.id,
    message: p.msg,
    status: 'ok',
    elapsedMs: Math.round(r.elapsedMs * p.frac),
    detailLines: stepLinesOf(p.id, r, lines, inputMb),
  }))
}

/** 首条记录的详情 —— 逐字段照真机截图（不合成） */
function firstDetail(summary: ReportSummary, r: FixtureRow): ReportDetail {
  const inputPath =
    `${TEMP_ROOT}/Sat_Oct_10/11_05_12#42952#456/Metadata/${r.gcode}`
  const outputPath =
    `${USER_ROOT}/gcode_history/${DAY}/42952.1_${DAY_COMPACT}_111711.gcode`
  const presetPath = `${USER_ROOT}/presets-local/${r.preset}`

  return {
    summary,
    /* 内核三格（2026-12-06）：写记录那一刻定格 —— 报告页标题下那一行读它 */
    kernel: {
      version: '0.0.19-preview.2',
      commit: '3f9a1c2',
      builtAt: '2026-10-10 09:58:12 +08:00',
    },
    inputFile: {
      path: inputPath,
      sizeBytes: Math.round(27.3 * 1024 * 1024),
      lines: 1241690,
      sha256: `6a2398dba1db${fakeSha(r.seq, r.gcode).slice(12)}`,
    },
    outputFile: {
      path: outputPath,
      sizeBytes: Math.round(27.9 * 1024 * 1024),
      sha256: `d0c556cace79${fakeSha(r.seq + 7, r.gcode).slice(12)}`,
    },
    header: {
      machine: r.machine,
      preset: r.preset,
    },
    stats: {
      towerHeight: 6.46,
      glueLayerCount: 109,
      totalLayerNumber: 633,
      maxZHeight: 67,
      originalPrintTime: '3h 16m 52s; total estimated time: 3h 22m 55s',
    },
    /* 页面显示「3 小时 39 分」= 13140 秒；比切片器预估（3h 22m 55s）多 8% */
    printTime: {
      totalSeconds: 13140,
      segments: 893809,
      penSwitchSeconds: 214.6,
      glueSeconds: 486.3,
      waitSeconds: 62.4,
      modelSeconds: 9200,
      supportSeconds: 1500,
      towerMkpSeconds: 800,
      towerSlicerSeconds: 600,
      waitGlueSeconds: 24,
      waitFilamentSeconds: 30,
      waitOtherSeconds: 8.4,
    },
    printTimeStatus: 'ready',
    estimatedPrintSeconds: 13140,
    pipeline: [
      {
        id: 'input',
        message: '正在读取文件…',
        status: 'ok',
        elapsedMs: 1800,
        detailLines: stepLinesOf('input', r, 1241690, 27.3),
      },
      {
        id: 'config',
        message: '配置已就绪（IR 由调用方给出）',
        status: 'ok',
        elapsedMs: 0,
        detailLines: stepLinesOf('config', r, 1241690, 27.3),
      },
      {
        id: 'machine-detect',
        message: '识别机型…',
        status: 'ok',
        elapsedMs: 255,
        detailLines: stepLinesOf('machine-detect', r, 1241690, 27.3),
      },
      {
        id: 'parse',
        message: '解析 G-code…',
        status: 'ok',
        elapsedMs: 1300,
        detailLines: stepLinesOf('parse', r, 1241690, 27.3),
      },
      {
        id: 'support',
        message: '支撑面检测…',
        status: 'ok',
        elapsedMs: 0,
        detailLines: stepLinesOf('support', r, 1241690, 27.3),
      },
      {
        id: 'collision',
        message: '碰撞检测…',
        status: 'ok',
        elapsedMs: 1300,
        detailLines: stepLinesOf('collision', r, 1241690, 27.3),
      },
      {
        id: 'pass1',
        message: '第一遍扫描: 99%',
        status: 'ok',
        elapsedMs: 5200,
        detailLines: stepLinesOf('pass1', r, 1241690, 27.3),
      },
      {
        id: 'pass2',
        message: '第二遍扫描: 99%',
        status: 'ok',
        elapsedMs: 7800,
        detailLines: stepLinesOf('pass2', r, 1241690, 27.3),
      },
      {
        id: 'write',
        message: '正在写入文件…',
        status: 'ok',
        elapsedMs: 933,
        detailLines: stepLinesOf('write', r, 1241690, 27.3),
      },
    ],
    diagnostics: {
      schemaVersion: 1,
      status: 'ok',
      file: '42952.1_20261010_111711_diag.json',
      sha256: '9b2f5c1e0a7d4b3f8c6e1a9d0b7c5e2f4a8d1c3b6e9f0a2d5c7b8e1f3a4c6d8',
      blocks: 4,
      moves: 186,
    },
    ironing: {
      blocks: 4,
      removed: 0,
      maxESum: 6.42,
      layersIroning: 18,
      layersMoisture: 2,
      layersFallback: 0,
      minCoverage: 35,
    },
    glue: {
      glueTotalLength: 9350.845588078173,
      gluePenSwitches: 30,
      gluePassCount: 1,
      glueSpeed: 70,
      penOffsetX: -0.9,
      penOffsetY: 23,
      penOffsetZ: 4,
      glueZLiftHeight: 5,
      glueZLiftHeightFirstLayers: 6,
      glueInterModelLiftHeight: 2,
      glueZOffset: -0.05,
      primeMode: 'repeat',
      primeTriggerHeight: 10,
      primeTotalLength: 102.4131416821871,
    },
    /* 2026-12-24 涂胶 Z 下限保护演示：Z 被钳到 0.1mm 的几格 */
    zClamp: {
      floorMm: 0.1,
      clampedLines: 6,
      lowestBeforeMm: -0.5,
      lowestAfterMm: 0.1,
      valuesBeforeMm: [-0.5, -0.4, -0.3, -0.2, -0.1, 0.0],
    },
    /* 上一次同预设后处理的笔偏移：这次 Z 从 3.6 → 4，页面标绿 +（上一次 3.6 mm） */
    previousOffsets: { x: -0.9, y: 23, z: 3.6 },
    /* 校准档表来源演示：OTA 最新份生效 */
    calibrationTable: {
      source: 'ota',
      sha256: '9e1532177909295e7bf9b1e4760bd3dd9d23c4c009418800e429833060bdc21c',
      fallbackReason: null,
      poolCount: 3,
      matched: {
        source: 'ota-latest',
        sha256: '9e1532177909295e7bf9b1e4760bd3dd9d23c4c009418800e429833060bdc21c',
        dateLabel: '2026-12-24 08:30:00',
        isLatest: true,
      },
    },
    tower: {
      towerLayers: 38,
      towerHeight: 6.46,
      towerExtrudeRatio: 1.4,
      towerZLift: 0.7,
      towerSafeZOffset: 0.7,
      towerTravelSpeed: 200,
      fastTowerMode: 'fast',
    },
    slicer: {
      slicerVersion: 'BambuStudio 02.08.02.60',
      machinePresetName: 'Bambu Lab A1 mini 0.4 nozzle',
      processPresetName: '0.20mm Standard @BBL A1M',
      filamentType: 'PETG',
      materialFacts: {
        slots: [
          { slot: 1, materialType: 'PLA', profileName: 'Bambu PLA Matte @BBL A1M' },
          { slot: 8, materialType: 'PETG', profileName: 'Bambu PETG Basic @BBL A1M' },
        ],
        bodySlot: 1,
        interfaceSlot: 8,
        effectiveMaterial: 'PLA',
        notice: 'RaftMismatch',
      },
      nozzleDiameter: 0.4,
      slicerIroningEnabled: true,
      ironingMode: 'auto',
      ironingThreshold: 7.9,
      treeSupport: false,
      useDiskWipe: false,
    },
    /* 真机夹具里没有碰撞那一趟（那条记录是别的失败）⇒ 恒 null */
    collision: null,
    /* 校准件那一段（2026-11-23）：数值照真机那一盘 —— 结论页据此摆板子画布 */
    calibration: {
      originPath: null,
      model3mf: `${USER_ROOT}/../assets/models/Calibration_Combined.3mf`,
      exists: true,
      identity3mf: 'Combined',
      verdict: 'from_3mf',
      note: null,
      measured: [14.9, 70.5, 16.7, 72.3],
      profileId: 'xy-square-55',
      tolerance: 0.5,
      footprint: [55.5, 55.5],
      mode: 'Precise',
    },
    /* 模型俯视几何（2026-10-27）：这一行是校准件 ⇒ L 形（含真实外形） */
    modelMap: MOCK_CALIB_MAP,
    /* 参数快照 */
    snapshot: mockSnapshot(),
    warnings: [],
    invocation: {
      exe: '/Users/wzy/projects/MKPSupportEase/target/debug/mkp-support-ease',
      args: ['--Toml', presetPath, '--Gcode', inputPath],
    },
    presetPath,
    gcodePath: inputPath,
  }
}

/** 其余记录：同形状，按本行字段合成 */
function genericDetail(summary: ReportSummary, r: FixtureRow): ReportDetail {
  const stamp = compactStamp(r.startedAt)
  const inputPath =
    `${TEMP_ROOT}/Sat_Oct_10/${r.startedAt.replace(/:/g, '_')}#${r.seq}/Metadata/${r.gcode}`
  const outputPath =
    `${USER_ROOT}/gcode_history/${DAY}/${baseName(r.gcode)}_${DAY_COMPACT}_${stamp}.gcode`
  const presetPath = `${USER_ROOT}/presets-local/${r.preset}`

  /* 文件大小/行数随序号变化，纯粹为了让每行不一样 */
  const inputMb = 0.5 + ((r.seq % 9) * 3.4)
  const lines = 1200 + ((r.seq * 137) % 26000)
  /* 估算秒数（与 printTime.totalSeconds 同值 —— 现实里就是同一个数） */
  const estSeconds = 120 + ((r.seq * 211) % 12000)

  return {
    summary,
    kernel: {
      version: '0.0.19-preview.2',
      commit: '3f9a1c2',
      builtAt: '2026-10-10 09:58:12 +08:00',
    },
    inputFile: {
      path: inputPath,
      sizeBytes: Math.round(inputMb * 1024 * 1024),
      lines,
      sha256: fakeSha(r.seq, r.gcode),
    },
    outputFile: {
      path: outputPath,
      sizeBytes: Math.round(inputMb * 1.02 * 1024 * 1024),
      sha256: fakeSha(r.seq + 3, r.gcode),
    },
    header: {
      machine: r.machine,
      preset: r.preset,
    },
    stats: r.ok
      ? {
          towerHeight: r.seq % 3,
          glueLayerCount: 2 + (r.seq % 40),
          totalLayerNumber: 30 + ((r.seq * 13) % 600),
          maxZHeight: 8 + ((r.seq * 7) % 60),
        }
      : {},
    /* 成功记录给一个估算；取消的记录没有（页面显示「—」） */
    printTime: r.ok
      ? {
          totalSeconds: estSeconds,
          segments: 1000 + ((r.seq * 977) % 80000),
          penSwitchSeconds: Number((estSeconds * 0.016).toFixed(2)),
          glueSeconds: Number((estSeconds * 0.037).toFixed(2)),
          waitSeconds: Number((estSeconds * 0.005).toFixed(2)),
          modelSeconds: Number((estSeconds * 0.68).toFixed(2)),
          supportSeconds: Number((estSeconds * 0.12).toFixed(2)),
          towerMkpSeconds: Number((estSeconds * 0.05).toFixed(2)),
          towerSlicerSeconds: Number((estSeconds * 0.09).toFixed(2)),
          waitGlueSeconds: Number((estSeconds * 0.002).toFixed(2)),
          waitFilamentSeconds: Number((estSeconds * 0.0025).toFixed(2)),
          waitOtherSeconds: Number((estSeconds * 0.0005).toFixed(2)),
        }
      : null,
    printTimeStatus: r.ok ? 'ready' : null,
    estimatedPrintSeconds: r.ok ? estSeconds : null,
    pipeline: pipelineFor(r),
    glue: r.ok
      ? {
          glueTotalLength: 300 + ((r.seq * 137) % 9000),
          gluePenSwitches: r.seq % 12,
          gluePassCount: 1 + (r.seq % 3),
          glueSpeed: 70 + (r.seq % 30),
          penOffsetX: -0.9,
          penOffsetY: 23,
          penOffsetZ: 4,
          glueZLiftHeight: 5,
          glueZLiftHeightFirstLayers: 6,
          glueInterModelLiftHeight: 2,
          glueZOffset: -0.05,
          primeMode: r.seq % 2 === 0 ? 'tower' : 'repeat',
          primeTriggerHeight: 10,
          primeTotalLength: 40 + ((r.seq * 31) % 300),
        }
      : null,
    tower: r.ok
      ? {
          towerLayers: (r.seq % 3) * 20,
          towerHeight: r.seq % 3,
          towerExtrudeRatio: 1.4,
          towerZLift: 0.6,
          towerSafeZOffset: 0.6,
          towerTravelSpeed: 200,
          fastTowerMode: 'fast',
        }
      : null,
    /*
     * 切片这一组**失败也写**（2026-11-04）：耗材 / 喷嘴 / 层高 / 切片软件 / 熨烫 /
     * 支撑类型全是开跑之前就读到的 —— 失败只说明后面没走完，不说明前面没读。
     * 夹具照真机 `FailureFacts` 那一份，不再给失败记录塞 `null`（回放屏以前因此
     * 是一排横杠，作者：「像这些信息，就算是失败的，也能显示出来呀」）。
     *
     * ★ 喷嘴尤其取自"输入头自报优先"那条链（真机 0.40mm 就在头行里），不是预设 IR。
     */
    slicer: {
      slicerVersion: 'BambuStudio 02.08.02.60',
      machinePresetName:
        r.machine === 'A1' ? 'Bambu Lab A1 0.4 nozzle' : 'Bambu Lab A1 mini 0.4 nozzle',
      processPresetName: '0.20mm Standard @BBL A1M',
      filamentType: 'PETG',
      nozzleDiameter: 0.4,
      layerHeight: 0.2,
      slicerIroningEnabled: false,
      ironingMode: 'auto',
      ironingThreshold: 7.9,
      treeSupport: false,
      useDiskWipe: false,
    },
    /* 同上：夹具照真机，碰撞那一格没有就是 null（预览里那两块整组不摆） */
    collision: null,
    /* 模型俯视几何：演示里成功那几趟都有（预览要能看见"板上哪块是模型"） */
    modelMap: r.ok ? MOCK_MODEL_MAP : null,
    /* 参数快照：成功那几趟有（失败记录照真机不写这一格） */
    snapshot: r.ok ? mockSnapshot() : null,
    /* 涂胶 Z 下限保护：新记录才有（未触发也给未触发提示），旧记录缺键不摆 */
    zClamp: r.ok
      ? {
          floorMm: 0.1,
          clampedLines: 0,
          lowestBeforeMm: null,
          lowestAfterMm: null,
          valuesBeforeMm: [],
        }
      : null,
    /* 上一次同预设后处理的笔偏移：同值 ⇒ 不高亮、不给括号 */
    previousOffsets: r.ok ? { x: -0.9, y: 23, z: 4 } : null,
    calibrationTable: r.ok
      ? {
          source: 'bundled',
          sha256: '9e1532177909295e7bf9b1e4760bd3dd9d23c4c009418800e429833060bdc21c',
          fallbackReason: 'OTA 校准档表还没下载或内容库缺失',
          poolCount: 1,
          matched: {
            source: 'bundled',
            sha256: '9e1532177909295e7bf9b1e4760bd3dd9d23c4c009418800e429833060bdc21c',
            dateLabel: null,
            isLatest: false,
          },
        }
      : null,
    /* 无稀疏层演示（2026-12-23）：这几行挂上压缩塔记录，报告页能直接翻到新分组与三视角图 */
    ...(r.compact !== undefined ? compactOf(r.compact) : {}),
    warnings: [],
    invocation: {
      exe: '/Users/wzy/projects/MKPSupportEase/target/debug/mkp-support-ease',
      args: ['--Toml', presetPath, '--Gcode', inputPath],
    },
    presetPath,
    gcodePath: inputPath,
  }
}

export function reportDetail(id: string): ReportDetail {
  const idx = rows.findIndex((r) => idOf(r) === id)
  const r = rows[Math.max(idx, 0)]
  const summary = toSummary(r)
  return idx === 0
    ? firstDetail(summary, r)
    : genericDetail(summary, r)
}
