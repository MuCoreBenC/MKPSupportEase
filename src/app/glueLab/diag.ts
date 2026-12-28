/*
 * 涂胶高度判定诊断记录（`<记录>_diag.json`，2026-12-20）的解析与查询。
 *
 * 与内核 `crates/postprocess/src/postproc/pass1/glue_trace.rs` 的 serde 形状一致；
 * 只负责校验与按输出行号建索引，不在这里重算任何判定。
 */

export interface DiagKernel {
  version: string
  commit: string
  snapshotId: string
}

export interface DiagTotals {
  blocks: number
  moves: number
  splitMoves: number
  middleMoves: number
}

export interface DiagMaterialHit {
  layerZ: number
  feature: string
  sourceLine: number
  distanceMm: number
  halfWidthMm: number
}

export interface DiagLocalRun {
  t0: number
  t1: number
  target: 'Land' | 'Middle'
  reason: string
  sampleCount: number
  supportSame: boolean
  modelSame: boolean
  modelBelow: boolean
  supportBelow: boolean
  modelAbove: boolean
  nearModelInflated: boolean
  nearestModel: DiagMaterialHit | null
  nearestSupport: DiagMaterialHit | null
}

export interface DiagMove {
  moveId: string
  origLine: number | null
  source: string
  curve: 'line' | 'arc'
  from: [number, number]
  to: [number, number]
  lengthMm: number
  target: 'Land' | 'Middle'
  reason: string
  split: boolean
  localRuns: DiagLocalRun[]
  outputLines: number[]
}

export interface DiagBlock {
  blockId: number
  ev: number
  layerZ: number
  supportZ: number
  landZ: number
  middleZ: number
  travelZ: number
  moves: DiagMove[]
}

export interface GlueDiagDoc {
  schemaVersion: number
  status: string
  recordId: string
  kernel: DiagKernel
  inputSha256: string
  paramSnapshotId: string | null
  error: string | null
  totals: DiagTotals
  blocks: DiagBlock[]
}

function fail(msg: string): never {
  throw new Error(`诊断 JSON 不合法：${msg}`)
}

function isObj(v: unknown): v is Record<string, unknown> {
  return typeof v === 'object' && v !== null && !Array.isArray(v)
}

function arr<T>(v: unknown, name: string): T[] {
  if (!Array.isArray(v)) fail(`${name} 必须是数组`)
  return v as T[]
}

/** 解析 `_diag.json` 文本；缺字段 / 版本不认识一律报错，不猜默认值。 */
export function parseDiag(text: string): GlueDiagDoc {
  let raw: unknown
  try {
    raw = JSON.parse(text) as unknown
  } catch (e) {
    fail(`不是合法 JSON（${String(e)}）`)
  }
  if (!isObj(raw)) fail('顶层必须是对象')
  if (raw.schemaVersion !== 1) fail(`不支持的 schemaVersion=${String(raw.schemaVersion)}`)
  if (!isObj(raw.kernel)) fail('缺少 kernel')
  const kernel = raw.kernel
  if (typeof kernel.version !== 'string' || typeof kernel.commit !== 'string' || typeof kernel.snapshotId !== 'string') {
    fail('kernel 缺 version/commit/snapshotId')
  }
  if (!isObj(raw.totals)) fail('缺少 totals')
  const totalsRaw = raw.totals
  const totals: DiagTotals = {
    blocks: Number(totalsRaw.blocks ?? 0),
    moves: Number(totalsRaw.moves ?? 0),
    splitMoves: Number(totalsRaw.splitMoves ?? 0),
    middleMoves: Number(totalsRaw.middleMoves ?? 0),
  }
  const blocks = arr<Record<string, unknown>>(raw.blocks, 'blocks').map((b, bi) => {
    if (!isObj(b)) fail(`blocks[${bi}] 不是对象`)
    const moves = arr<Record<string, unknown>>(b.moves, `blocks[${bi}].moves`).map((m, mi) => {
      if (!isObj(m)) fail(`blocks[${bi}].moves[${mi}] 不是对象`)
      const from = arr<number>(m.from, 'from')
      const to = arr<number>(m.to, 'to')
      if (from.length !== 2 || to.length !== 2) fail('from/to 必须是 [x,y]')
      const runs = arr<Record<string, unknown>>(m.localRuns, 'localRuns').map((r, ri) => {
        if (!isObj(r)) fail(`localRuns[${ri}] 不是对象`)
        return {
          t0: Number(r.t0 ?? 0),
          t1: Number(r.t1 ?? 0),
          target: (r.target === 'Middle' ? 'Middle' : 'Land') as 'Land' | 'Middle',
          reason: String(r.reason ?? ''),
          sampleCount: Number(r.sampleCount ?? 0),
          supportSame: Boolean(r.supportSame),
          modelSame: Boolean(r.modelSame),
          modelBelow: Boolean(r.modelBelow),
          supportBelow: Boolean(r.supportBelow),
          modelAbove: Boolean(r.modelAbove),
          nearModelInflated: Boolean(r.nearModelInflated),
          nearestModel: (r.nearestModel ?? null) as DiagMaterialHit | null,
          nearestSupport: (r.nearestSupport ?? null) as DiagMaterialHit | null,
        }
      })
      return {
        moveId: String(m.moveId ?? ''),
        origLine: typeof m.origLine === 'number' ? m.origLine : null,
        source: String(m.source ?? ''),
        curve: (m.curve === 'arc' ? 'arc' : 'line') as 'line' | 'arc',
        from: [Number(from[0]), Number(from[1])] as [number, number],
        to: [Number(to[0]), Number(to[1])] as [number, number],
        lengthMm: Number(m.lengthMm ?? 0),
        target: (m.target === 'Middle' ? 'Middle' : 'Land') as 'Land' | 'Middle',
        reason: String(m.reason ?? ''),
        split: Boolean(m.split),
        localRuns: runs,
        outputLines: arr<number>(m.outputLines ?? [], 'outputLines').map(Number),
      }
    })
    return {
      blockId: Number(b.blockId ?? 0),
      ev: Number(b.ev ?? 0),
      layerZ: Number(b.layerZ ?? 0),
      supportZ: Number(b.supportZ ?? 0),
      landZ: Number(b.landZ ?? 0),
      middleZ: Number(b.middleZ ?? 0),
      travelZ: Number(b.travelZ ?? 0),
      moves,
    }
  })
  return {
    schemaVersion: 1,
    status: String(raw.status ?? ''),
    recordId: String(raw.recordId ?? ''),
    kernel: {
      version: kernel.version,
      commit: kernel.commit,
      snapshotId: kernel.snapshotId,
    },
    inputSha256: String(raw.inputSha256 ?? ''),
    paramSnapshotId: typeof raw.paramSnapshotId === 'string' ? raw.paramSnapshotId : null,
    error: typeof raw.error === 'string' ? raw.error : null,
    totals,
    blocks,
  }
}

/** 输出行号（1 基）→ 诊断移动。G-code Lab 的 `move.line` 是 0 基，+1 即对得上。 */
export function movesByOutputLine(doc: GlueDiagDoc): Map<number, DiagMove> {
  const map = new Map<number, DiagMove>()
  for (const b of doc.blocks) {
    for (const m of b.moves) {
      for (const line of m.outputLines) map.set(line, m)
    }
  }
  return map
}

export function diagForMoveLine(map: Map<number, DiagMove>, lineZeroBased: number): DiagMove | undefined {
  return map.get(lineZeroBased + 1)
}
