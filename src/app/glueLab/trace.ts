/*
 * 后处理过程 trace 的解析与校验。
 *
 * trace 是 JSONL：第一行 header、中间若干 stage、最后一行 summary。
 * 解析失败不抛到 UI 顶层，而是返回 issues —— lab 要把「这份 trace 不可用」
 * 显示出来，而不是让整个页面白屏。
 */

import { TRACE_OPERATION_TYPES, TRACE_SCHEMA_VERSION } from './traceTypes.generated'
import type { TraceOperationType } from './traceTypes.generated'

export { TRACE_SCHEMA_VERSION }

export interface TraceHunk {
  beforeStart: number
  beforeEnd: number
  afterStart: number
  afterEnd: number
  before: string[]
  after: string[]
  truncated: boolean
}

export interface TraceLayer {
  layerIndex: number
  afterStart: number
  afterEnd: number
}

export interface LineRange {
  start: number
  end: number
}

export interface TraceOperation {
  type: TraceOperationType
  sourceRange?: LineRange
  outputRange?: LineRange
}

export interface GeometryRef {
  kind: string
  id: string
}

export interface TraceRecord {
  kind: 'record'
  id: string
  name: string
  order: number
  beforeLines: number
  afterLines: number
  added: number
  removed: number
  hunks: TraceHunk[]
  layers: TraceLayer[]
  meta: Record<string, unknown>
  pass?: 1 | 2
  stage?: string
  inputRange?: LineRange
  outputRange?: LineRange
  layerIndices: number[]
  featureIds: string[]
  annotationIds: string[]
  operations: TraceOperation[]
  geometryRefs: GeometryRef[]
  reason?: string
}

export interface TraceHeader {
  schemaVersion: number
  inputName: string
  inputSha256: string
  inputLines: number
}

export interface TraceSummary {
  outputName: string
  outputSha256: string
  outputLines: number
  records: number
}

export interface TraceDocument {
  header: TraceHeader
  records: TraceRecord[]
  summary: TraceSummary
  issues: string[]
}

type Json = Record<string, unknown>

function isObject(value: unknown): value is Json {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function str(value: unknown, fallback = ''): string {
  return typeof value === 'string' ? value : fallback
}

function num(value: unknown, fallback = 0): number {
  return typeof value === 'number' && Number.isFinite(value) ? value : fallback
}

function arr<T>(value: unknown, map: (item: Json) => T): T[] {
  if (!Array.isArray(value)) return []
  return value.filter(isObject).map(map)
}

function rangeOf(value: unknown): LineRange | undefined {
  if (!isObject(value)) return undefined
  const start = num(value.start)
  const end = num(value.end)
  return start > 0 && end >= start ? { start, end } : undefined
}

function stringsOf(value: unknown): string[] {
  return Array.isArray(value) ? value.filter((x): x is string => typeof x === 'string' && x !== '') : []
}

function numbersOf(value: unknown): number[] {
  return Array.isArray(value)
    ? value.filter((x): x is number => typeof x === 'number' && Number.isFinite(x) && x >= 0)
    : []
}

function operationTypeOf(value: unknown): TraceOperationType | undefined {
  const op = str(value)
  return (TRACE_OPERATION_TYPES as readonly string[]).includes(op) ? (op as TraceOperationType) : undefined
}

function operationsOf(value: unknown): TraceOperation[] {
  return arr(value, (op) => {
    const type = operationTypeOf(op.type)
    if (type === undefined) return null
    const sourceRange = rangeOf(op.source_range)
    const outputRange = rangeOf(op.output_range)
    return {
      type,
      ...(sourceRange === undefined ? {} : { sourceRange }),
      ...(outputRange === undefined ? {} : { outputRange }),
    }
  }).filter((op): op is TraceOperation => op !== null)
}

export function traceNameOf(gcodeName: string): string {
  const base = gcodeName.split(/[\\/]/).pop() ?? gcodeName
  const stem = base.replace(/\.gcode$/i, '')
  return `${stem}_trace.jsonl`
}

export function pairsWithTrace(gcodeName: string, traceName: string): boolean {
  const want = traceNameOf(gcodeName).toLowerCase()
  const got = (traceName.split(/[\\/]/).pop() ?? traceName).toLowerCase()
  return got === want
}

export function parseTrace(text: string): TraceDocument {
  const issues: string[] = []
  const header: TraceHeader = {
    schemaVersion: 0,
    inputName: '',
    inputSha256: '',
    inputLines: 0,
  }
  const records: TraceRecord[] = []
  let summary: TraceSummary = { outputName: '', outputSha256: '', outputLines: 0, records: 0 }

  const lines = text.split(/\r?\n/)
  for (let i = 0; i < lines.length; i += 1) {
    const raw = lines[i].trim()
    if (raw === '') continue
    let value: unknown
    try {
      value = JSON.parse(raw)
    } catch {
      issues.push(`第 ${i + 1} 行不是 JSON`)
      continue
    }
    if (!isObject(value)) {
      issues.push(`第 ${i + 1} 行不是对象`)
      continue
    }
    const kind = str(value.kind)
    if (kind === 'header') {
      header.schemaVersion = num(value.schema_version)
      header.inputName = str(value.input_name)
      header.inputSha256 = str(value.input_sha256)
      header.inputLines = num(value.input_lines)
    } else if (kind === 'record') {
      records.push({
        kind: 'record',
        id: str(value.id),
        name: str(value.name),
        order: num(value.order),
        beforeLines: num(value.before_lines),
        afterLines: num(value.after_lines),
        added: num(value.added),
        removed: num(value.removed),
        hunks: arr(value.hunks, (h) => ({
          beforeStart: num(h.before_start),
          beforeEnd: num(h.before_end),
          afterStart: num(h.after_start),
          afterEnd: num(h.after_end),
          before: Array.isArray(h.before) ? h.before.filter((x) => typeof x === 'string') : [],
          after: Array.isArray(h.after) ? h.after.filter((x) => typeof x === 'string') : [],
          truncated: h.truncated === true,
        })),
        layers: arr(value.layers, (l) => ({
          layerIndex: num(l.layer_index),
          afterStart: num(l.after_start),
          afterEnd: num(l.after_end),
        })),
        meta: isObject(value.meta) ? value.meta : {},
        ...(value.pass === 1 || value.pass === 2 ? { pass: value.pass } : {}),
        ...(str(value.stage) === '' ? {} : { stage: str(value.stage) }),
        ...(() => {
          const inputRange = rangeOf(value.input_range)
          return inputRange === undefined ? {} : { inputRange }
        })(),
        ...(() => {
          const outputRange = rangeOf(value.output_range)
          return outputRange === undefined ? {} : { outputRange }
        })(),
        layerIndices: numbersOf(value.layer_indices),
        featureIds: stringsOf(value.feature_ids),
        annotationIds: stringsOf(value.annotation_ids),
        operations: operationsOf(value.operations),
        geometryRefs: arr(value.geometry_refs, (g) => ({
          kind: str(g.kind),
          id: str(g.id),
        })),
        ...(str(value.reason) === '' ? {} : { reason: str(value.reason) }),
      })
    } else if (kind === 'summary') {
      summary = {
        outputName: str(value.output_name),
        outputSha256: str(value.output_sha256),
        outputLines: num(value.output_lines),
        records: num(value.records),
      }
    }
  }

  if (header.schemaVersion === 0) issues.push('没有 header')
  else if (header.schemaVersion !== TRACE_SCHEMA_VERSION) {
    issues.push(`trace 版本 ${header.schemaVersion}，lab 只认 ${TRACE_SCHEMA_VERSION}`)
  }
  if (records.length === 0) issues.push('没有阶段记录')
  if (summary.records > 0 && summary.records !== records.length) {
    issues.push(`记录条数不符：summary ${summary.records}，实到 ${records.length}`)
  }
  records.sort((a, b) => a.order - b.order)

  return { header, records, summary, issues }
}

/** 这一阶段覆盖的层号集合（用于层过滤） */
export function traceLayersOf(record: TraceRecord): number[] {
  return [...new Set(record.layers.map((l) => l.layerIndex))].sort((a, b) => a - b)
}
