/*
 * 一次用户操作的编号与阶段记录（写进 `ui.log`）。
 *
 * # 两个号不是一回事
 *
 *   opId     一次完整用户动作的身份（前端 `startOp` 生成，显式传给命中的 IPC 命令）
 *   traceId  单条 IPC 命令的身份（Rust 包装层生成，报错时露给用户）
 *
 * 一次点击可能打七八条命令：靠 opId 串起来，不靠 400ms 批/时间相邻去猜；
 * 并行操作各持各的句柄，没有全局「当前操作」变量，不会串线。
 *
 * # 阶段记录
 *
 * 每个流程自己声明阶段表，约定**每个阶段恰好一条记录**：没走到的分支用 `skip` 写明原因。
 * 这样日志里「缺了某阶段」不再等于「函数没执行」—— 它要么写了 skipped，要么连声明都没有。
 *
 * # 不挡事
 *
 * 与 `track()` 同一条立场：入队 O(1)、失败吞掉；永不因为日志抛错影响界面。
 */

import type { UiEvent } from '../../api/contract'
import { trackUi } from './track'

/** `data` 只收这些键：SHA / 版本 / 记录号 / 结论 / 来源 / 计数 —— 不记参数值与正文 */
const DATA_KEYS = new Set([
  'sha',
  'shaBefore',
  'shaAfter',
  'version',
  'versionBefore',
  'versionAfter',
  'recordId',
  'recordIdBefore',
  'recordIdAfter',
  'compat',
  'schema',
  'client',
  'source',
  'sourceBefore',
  'sourceAfter',
  'mode',
  'modeBefore',
  'modeAfter',
  'count',
  'pending',
  'remaining',
  'cloudReady',
  'indexed',
  'verified',
  'changed',
  'written',
  'release',
  'path',
  'fileName',
  'kind',
  'result',
  'identityId',
  'filled',
  'replaced',
  'compatSnapshot',
])

/** data 序列化后的上限（与 `ui.log` 单条 detail 同量级） */
const MAX_DATA = 512

export type OpResult = 'ok' | 'failed' | 'skipped' | 'cancelled'

export type OpData = Record<string, string | number | boolean | null | undefined>

export interface StartOpOptions {
  /** 动作类型：`preset.update` / `preset.download` / `preset.use` / `preset.source.switch` */
  action: string
  /** 操作对象：文件名 / `custom` / `next` 这类简短标识，不放正文 */
  target: string
  /** 触发这个动作的界面对象 `data-debug-id`（可选） */
  debugId?: string
}

export interface OpHandle {
  readonly id: string
  readonly action: string
  readonly target: string
  readonly debugId?: string
  /** 记录一个走到的阶段（同一阶段只记第一条，重复调用忽略） */
  stage: (name: string, data?: OpData) => void
  /** 显式记录没走到的分支与原因（同一阶段只记第一条） */
  skip: (name: string, reason: string, data?: OpData) => void
  /** 收尾（只记第一条；不调用也不会丢前面的事件） */
  end: (result: OpResult, reason?: string, data?: OpData) => void
}

/* ————————————————— 显式 opId：按时间可排的 uuid v7 ————————————————— */

let lastMs = 0
let seqInMs = 0

function randomBytes(n: number): Uint8Array {
  const out = new Uint8Array(n)
  const c = (globalThis as { crypto?: { getRandomValues?: (a: Uint8Array) => Uint8Array } }).crypto
  if (c !== undefined && typeof c.getRandomValues === 'function') {
    c.getRandomValues(out)
    return out
  }
  for (let i = 0; i < n; i++) out[i] = Math.floor(Math.random() * 256)
  return out
}

function hex2(n: number): string {
  return n.toString(16).padStart(2, '0')
}

/**
 * 新的操作号（RFC 9562 uuid v7，小写带连字符）。
 *
 * 前 48 位是毫秒时间戳；同一毫秒内用 12 位计数递增 —— 按字典序排就是按发生顺序排，
 * 翻日志时不用去对毫秒。
 */
export function newOpId(): string {
  const now = Date.now()
  if (now > lastMs) {
    lastMs = now
    seqInMs = randomBytes(2)[0] % 2048
  } else {
    seqInMs = (seqInMs + 1) & 0xfff
  }
  const b = randomBytes(16)
  b[0] = (lastMs / 2 ** 40) & 0xff
  b[1] = (lastMs / 2 ** 32) & 0xff
  b[2] = (lastMs / 2 ** 24) & 0xff
  b[3] = (lastMs / 2 ** 16) & 0xff
  b[4] = (lastMs / 2 ** 8) & 0xff
  b[5] = lastMs & 0xff
  /* version 7 + 高 12 位（计数）；variant 10xx + 余下随机位 */
  b[6] = 0x70 | ((seqInMs >> 8) & 0x0f)
  b[7] = seqInMs & 0xff
  b[8] = 0x80 | (b[8] & 0x3f)
  const s = Array.from(b, hex2).join('')
  return `${s.slice(0, 8)}-${s.slice(8, 12)}-${s.slice(12, 16)}-${s.slice(16, 20)}-${s.slice(20)}`
}

/* ———————————————— 事件打包 ———————————————— */

function packData(data?: OpData): string | undefined {
  if (data === undefined) return undefined
  const kept: Record<string, string | number | boolean | null> = {}
  for (const [k, v] of Object.entries(data)) {
    if (!DATA_KEYS.has(k) || v === undefined) continue
    kept[k] = v
  }
  if (Object.keys(kept).length === 0) return undefined
  let text = JSON.stringify(kept)
  if (text.length > MAX_DATA) text = `${text.slice(0, MAX_DATA)}…`
  return text
}

/** 测试用：白名单过滤与截断的纯函数 */
export function packOpData(data?: OpData): string | undefined {
  return packData(data)
}

function emit(fields: Omit<UiEvent, 'page'>): void {
  trackUi(fields)
}

/** 开始一次操作。句柄显式持有、显式传下去；并行操作互不干扰。 */
export function startOp(opts: StartOpOptions): OpHandle {
  const id = newOpId()
  const { action, target, debugId } = opts
  const seen = new Set<string>()
  let ended = false

  emit({
    event: 'op.start',
    opId: id,
    action,
    target,
    ...(debugId === undefined ? {} : { debugId }),
  })

  return {
    id,
    action,
    target,
    debugId,
    stage(name, data) {
      if (seen.has(name)) return
      seen.add(name)
      const packed = packData(data)
      emit({
        event: 'op.stage',
        opId: id,
        action,
        target,
        ...(debugId === undefined ? {} : { debugId }),
        stage: name,
        result: 'ok',
        ...(packed === undefined ? {} : { data: packed }),
      })
    },
    skip(name, reason, data) {
      if (seen.has(name)) return
      seen.add(name)
      const packed = packData(data)
      emit({
        event: 'op.stage',
        opId: id,
        action,
        target,
        ...(debugId === undefined ? {} : { debugId }),
        stage: name,
        result: 'skipped',
        reason,
        ...(packed === undefined ? {} : { data: packed }),
      })
    },
    end(result, reason, data) {
      if (ended) return
      ended = true
      const packed = packData(data)
      emit({
        event: 'op.end',
        opId: id,
        action,
        target,
        ...(debugId === undefined ? {} : { debugId }),
        result,
        ...(reason === undefined ? {} : { reason }),
        ...(packed === undefined ? {} : { data: packed }),
      })
    },
  }
}
