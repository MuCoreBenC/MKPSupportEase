/*
 * **加投影的三份预设**：形状 / 阴影 / 组合，各是一份清单。
 *
 * 形状 = 四边留白 + 圆角 + 平滑 + 自由画布；阴影 = 接触阴影 + 环境光。
 * 两套算法互不相干，所以各自存、各自套；「组合」只是把它们配成一对。
 *
 * # 谁在用
 *
 * 调参台与加投影弹窗共用这一份（`localStorage` 的 `mkpse.framePresets.v2`），
 * 经模块级 store 订阅（与 `assetsBus.ts` 同一条路子）：一处保存，另一处立刻看到，
 * 不必关掉重开。
 *
 * 旧版那个「一条预设 = 全部参数」的 key 直接删掉 —— 字段跟现在对不上，留着只会被误读。
 *
 * # 跨尺寸
 *
 * 形状套存比例（`inset*` 占画布、`radius` 按内容短边），阴影套存像素。
 * 套到别的图上时按**内容短边**等比缩放（与 `FrameLab.paramsFromMeasure` 的 `k` 同一口径），
 * 所以 2880 宽的图上量出来的一套，套到 920 宽上仍然成立。
 */
import { FRAME_PARAMS_DEFAULT } from './api'
import type { FrameParams } from './api'

const STORE_KEY = 'mkpse.framePresets.v2'
const LEGACY_KEY = 'mkpse.framePresets'

/** 形状那一组（四个比例 + 圆角 + 平滑 + 自由画布） */
export interface FrameShape {
  insetX: number
  insetRight: number
  insetTop: number
  insetBottom: number
  radius: number
  smooth: number
  freeCanvas: boolean
}

/** 阴影那两组（接触阴影 + 环境光），模糊与偏移是整数像素 */
export interface FrameShadow {
  blur: number
  offsetY: number
  alpha: number
  blurAmbient: number
  offsetAmbientY: number
  alphaAmbient: number
}

/**
 * 一条形状预设。
 *
 * `refShort` = 存下它时的**内容短边**（像素）；套用时按两边比值缩放圆角。
 * `0` = 当时尺寸未知，按 1:1 套。
 */
export interface ShapePreset {
  name: string
  shape: FrameShape
  refShort: number
}

/** 一条阴影预设；`refShort` 同上，缩放模糊与偏移 */
export interface ShadowPreset {
  name: string
  shadow: FrameShadow
  refShort: number
}

/**
 * 一条组合预设：形状 × 阴影。
 *
 * `shapeRef` / `shadowRef` 记下保存时分别取自哪条（没有就是当场自定义），
 * 只用于列表里那句副标题 —— 源预设删了不影响组合本身。
 */
export interface ComboPreset {
  name: string
  shape: FrameShape
  shadow: FrameShadow
  shapeRef: string | null
  shadowRef: string | null
  refShort: number
}

export interface PresetBook {
  shapes: ShapePreset[]
  shadows: ShadowPreset[]
  combos: ComboPreset[]
}

/** 给 `useSyncExternalStore` 的快照：清单 + 上一次读写的错误（没有就 `null`） */
export interface PresetsSnapshot {
  book: PresetBook
  error: string | null
}

const EMPTY_BOOK: PresetBook = { shapes: [], shadows: [], combos: [] }

/** 从当前参数里摘出形状那一组 */
export function shapeFromParams(p: FrameParams): FrameShape {
  return {
    insetX: p.insetX,
    insetRight: p.insetRight,
    insetTop: p.insetTop,
    insetBottom: p.insetBottom,
    radius: p.radius,
    smooth: p.smooth,
    freeCanvas: p.freeCanvas,
  }
}

/** 从当前参数里摘出阴影那一组 */
export function shadowFromParams(p: FrameParams): FrameShadow {
  return {
    blur: p.blur,
    offsetY: p.offsetY,
    alpha: p.alpha,
    blurAmbient: p.blurAmbient,
    offsetAmbientY: p.offsetAmbientY,
    alphaAmbient: p.alphaAmbient,
  }
}

function num(v: unknown, fallback: number): number {
  return typeof v === 'number' && Number.isFinite(v) ? v : fallback
}

function obj(raw: unknown): Record<string, unknown> {
  return raw !== null && typeof raw === 'object' ? (raw as Record<string, unknown>) : {}
}

/** 一份可能缺字段的形状 → 补齐（读旧文件时不至于整条作废） */
export function normalizeShape(raw: unknown): FrameShape {
  const src = obj(raw)
  const d = FRAME_PARAMS_DEFAULT
  const insetX = num(src.insetX, d.insetX)
  return {
    insetX,
    insetRight: num(src.insetRight, insetX),
    insetTop: num(src.insetTop, d.insetTop),
    insetBottom: num(src.insetBottom, d.insetBottom),
    radius: num(src.radius, d.radius),
    smooth: num(src.smooth, d.smooth),
    freeCanvas: src.freeCanvas === false ? false : d.freeCanvas,
  }
}

/** 一份可能缺字段的阴影 → 补齐 */
export function normalizeShadow(raw: unknown): FrameShadow {
  const src = obj(raw)
  const d = FRAME_PARAMS_DEFAULT
  return {
    blur: num(src.blur, d.blur),
    offsetY: num(src.offsetY, d.offsetY),
    alpha: num(src.alpha, d.alpha),
    blurAmbient: num(src.blurAmbient, d.blurAmbient),
    offsetAmbientY: num(src.offsetAmbientY, d.offsetAmbientY),
    alphaAmbient: num(src.alphaAmbient, d.alphaAmbient),
  }
}

/**
 * 存下来那套尺寸 → 目标尺寸的缩放比。
 *
 * 夹在 0.2~3：差太远时圆角与阴影要么看不见、要么糊成一片，宁可按边界给。
 * 任一边缺尺寸（`0`）就不缩放。
 */
function scaleOf(refShort: number, targetShort: number): number {
  if (!(refShort > 0) || !(targetShort > 0)) return 1
  return Math.min(3, Math.max(0.2, targetShort / refShort))
}

/** 形状套 → 目标尺寸下的那一组值（圆角按内容短边等比走，其余原样） */
export function shapeAt(shape: FrameShape, refShort: number, targetShort: number): FrameShape {
  const k = scaleOf(refShort, targetShort)
  return { ...shape, radius: Math.round(shape.radius * k * 10) / 10 }
}

/** 阴影套 → 目标尺寸下的那一组值（模糊与偏移等比走，浓度原样） */
export function shadowAt(
  shadow: FrameShadow,
  refShort: number,
  targetShort: number,
): FrameShadow {
  const k = scaleOf(refShort, targetShort)
  return {
    blur: Math.round(shadow.blur * k),
    offsetY: Math.round(shadow.offsetY * k),
    alpha: shadow.alpha,
    blurAmbient: Math.round(shadow.blurAmbient * k),
    offsetAmbientY: Math.round(shadow.offsetAmbientY * k),
    alphaAmbient: shadow.alphaAmbient,
  }
}

/* 容差沿用族表那一档：比例 0.002（面板步长 0.1%）、圆角 0.6px、平滑 0.02 */
const near = (a: number, b: number, tol: number): boolean => Math.abs(a - b) <= tol

function sameShape(a: FrameShape, b: FrameShape): boolean {
  return (
    a.freeCanvas === b.freeCanvas &&
    near(a.insetX, b.insetX, 0.002) &&
    near(a.insetRight, b.insetRight, 0.002) &&
    near(a.insetTop, b.insetTop, 0.002) &&
    near(a.insetBottom, b.insetBottom, 0.002) &&
    near(a.radius, b.radius, 0.6) &&
    near(a.smooth, b.smooth, 0.02)
  )
}

/** 模糊/偏移是整数像素，留 ±1；浓度留 0.01 */
function sameShadow(a: FrameShadow, b: FrameShadow): boolean {
  return (
    near(a.blur, b.blur, 1) &&
    near(a.offsetY, b.offsetY, 1) &&
    near(a.alpha, b.alpha, 0.01) &&
    near(a.blurAmbient, b.blurAmbient, 1) &&
    near(a.offsetAmbientY, b.offsetAmbientY, 1) &&
    near(a.alphaAmbient, b.alphaAmbient, 0.01)
  )
}

/** 当前形状正好等于哪条（还原到当前尺寸后比；没有就 `null`） */
export function matchShape(
  book: PresetBook,
  params: FrameParams,
  targetShort: number,
): ShapePreset | null {
  const cur = shapeFromParams(params)
  return (
    book.shapes.find((p) => sameShape(shapeAt(p.shape, p.refShort, targetShort), cur)) ?? null
  )
}

/** 当前阴影正好等于哪条 */
export function matchShadow(
  book: PresetBook,
  params: FrameParams,
  targetShort: number,
): ShadowPreset | null {
  const cur = shadowFromParams(params)
  return (
    book.shadows.find((p) => sameShadow(shadowAt(p.shadow, p.refShort, targetShort), cur)) ?? null
  )
}

/** 当前这套「形状 + 阴影」正好等于哪条组合（两侧分别比） */
export function matchCombo(
  book: PresetBook,
  params: FrameParams,
  targetShort: number,
): ComboPreset | null {
  const shape = shapeFromParams(params)
  const shadow = shadowFromParams(params)
  return (
    book.combos.find(
      (c) =>
        sameShape(shapeAt(c.shape, c.refShort, targetShort), shape) &&
        sameShadow(shadowAt(c.shadow, c.refShort, targetShort), shadow),
    ) ?? null
  )
}

/** 组合在目标尺寸下还原出来的两份值（套用与勾选共用这一条） */
export function comboAt(
  combo: ComboPreset,
  targetShort: number,
): { shape: FrameShape; shadow: FrameShadow } {
  return {
    shape: shapeAt(combo.shape, combo.refShort, targetShort),
    shadow: shadowAt(combo.shadow, combo.refShort, targetShort),
  }
}

/**
 * 读一份存下来的清单。
 *
 * 结构不对（不是对象、三个清单不是数组）整份作废并给一句错；单条缺名字的跳过并计数，
 * 缺数值的按默认补齐 —— 旧条目还能用，不至于因为一格数字把整份清单清空。
 */
export function parseBook(raw: unknown): { book: PresetBook; dropped: number } {
  const src = obj(raw)
  const shapeRaw = src.shapes
  const shadowRaw = src.shadows
  const comboRaw = src.combos
  if (!Array.isArray(shapeRaw) || !Array.isArray(shadowRaw) || !Array.isArray(comboRaw)) {
    throw new Error('三个清单不齐')
  }
  let dropped = 0
  const nameOf = (item: unknown): string | null => {
    const o = obj(item)
    const name = typeof o.name === 'string' ? o.name.trim() : ''
    if (name === '') {
      dropped += 1
      return null
    }
    return name
  }

  const shapes: ShapePreset[] = []
  for (const item of shapeRaw) {
    const name = nameOf(item)
    if (name === null) continue
    const o = obj(item)
    shapes.push({ name, shape: normalizeShape(o.shape), refShort: num(o.refShort, 0) })
  }

  const shadows: ShadowPreset[] = []
  for (const item of shadowRaw) {
    const name = nameOf(item)
    if (name === null) continue
    const o = obj(item)
    shadows.push({ name, shadow: normalizeShadow(o.shadow), refShort: num(o.refShort, 0) })
  }

  const combos: ComboPreset[] = []
  for (const item of comboRaw) {
    const name = nameOf(item)
    if (name === null) continue
    const o = obj(item)
    combos.push({
      name,
      shape: normalizeShape(o.shape),
      shadow: normalizeShadow(o.shadow),
      shapeRef: typeof o.shapeRef === 'string' ? o.shapeRef : null,
      shadowRef: typeof o.shadowRef === 'string' ? o.shadowRef : null,
      refShort: num(o.refShort, 0),
    })
  }

  return { book: { shapes, shadows, combos }, dropped }
}

function hasStorage(): boolean {
  return typeof window !== 'undefined' && window.localStorage !== undefined
}

function messageOf(e: unknown): string {
  return e instanceof Error ? e.message : String(e)
}

/**
 * 作者不要的旧预设名：读到就清掉（用户 2026-12-31：「把截图去掉吧，不要那个了」）。
 *
 * 它只存在用户本机的 localStorage 里，仓库没有字面量；这里按名字做一次清理迁移。
 */
const REMOVED_PRESET_NAMES: readonly string[] = ['Bambu 截图']

/** 清掉点名的旧预设（shapes / shadows / combos 全过滤）；返回是否动过 */
export function pruneBook(book: PresetBook): { book: PresetBook; changed: boolean } {
  const gone = (name: string): boolean => REMOVED_PRESET_NAMES.includes(name.trim())
  const shapes = book.shapes.filter((p) => !gone(p.name))
  const shadows = book.shadows.filter((p) => !gone(p.name))
  const combos = book.combos.filter((p) => !gone(p.name))
  if (
    shapes.length === book.shapes.length &&
    shadows.length === book.shadows.length &&
    combos.length === book.combos.length
  ) {
    return { book, changed: false }
  }
  return { book: { shapes, shadows, combos }, changed: true }
}

function read(): PresetsSnapshot {
  if (!hasStorage()) return { book: EMPTY_BOOK, error: null }
  let raw: string | null
  try {
    raw = window.localStorage.getItem(STORE_KEY)
    /* 旧版「一条预设 = 全部参数」，字段对不上；读过一次就清掉 */
    window.localStorage.removeItem(LEGACY_KEY)
  } catch (e) {
    return { book: EMPTY_BOOK, error: `读不了预设：${messageOf(e)}` }
  }
  if (raw === null) return { book: EMPTY_BOOK, error: null }
  try {
    const parsed = parseBook(JSON.parse(raw))
    const pruned = pruneBook(parsed.book)
    if (pruned.changed) {
      try {
        window.localStorage.setItem(STORE_KEY, JSON.stringify({ version: 2, ...pruned.book }))
      } catch {
        /* 写不回就只影响这一次展示；下次读还会再清一次 */
      }
    }
    return {
      book: pruned.book,
      error: parsed.dropped > 0 ? `有 ${parsed.dropped} 条预设有问题，已跳过` : null,
    }
  } catch (e) {
    return { book: EMPTY_BOOK, error: `预设内容读不懂：${messageOf(e)}` }
  }
}

let snapshot: PresetsSnapshot | null = null
const listeners = new Set<() => void>()

function current(): PresetsSnapshot {
  snapshot ??= read()
  return snapshot
}

function write(next: PresetBook): void {
  if (!hasStorage()) throw new Error('这个环境存不了预设')
  try {
    window.localStorage.setItem(STORE_KEY, JSON.stringify({ version: 2, ...next }))
  } catch (e) {
    throw new Error(`预设存不下去：${messageOf(e)}`)
  }
  snapshot = { book: next, error: null }
  for (const fn of listeners) fn()
}

function upsert<T extends { name: string }>(list: readonly T[], item: T): T[] {
  return [...list.filter((p) => p.name !== item.name), item]
}

/** 清掉读取时报过的错（用户看过之后不该一直挂着） */
export function clearPresetError(): void {
  const cur = current()
  if (cur.error === null) return
  snapshot = { book: cur.book, error: null }
  for (const fn of listeners) fn()
}

/** 预设清单的 store：`get()` 只在真变过时换引用（`useSyncExternalStore` 靠它） */
export const presetsStore = {
  subscribe(fn: () => void): () => void {
    listeners.add(fn)
    return () => {
      listeners.delete(fn)
    }
  },
  get(): PresetsSnapshot {
    return current()
  },
}

/** 存一条形状套（同名覆盖） */
export function saveShape(name: string, shape: FrameShape, refShort: number): void {
  const book = current().book
  write({ ...book, shapes: upsert(book.shapes, { name, shape, refShort }) })
}

/** 存一条阴影套（同名覆盖） */
export function saveShadow(name: string, shadow: FrameShadow, refShort: number): void {
  const book = current().book
  write({ ...book, shadows: upsert(book.shadows, { name, shadow, refShort }) })
}

/** 存一条组合（同名覆盖） */
export function saveCombo(name: string, combo: Omit<ComboPreset, 'name'>): void {
  const book = current().book
  write({ ...book, combos: upsert(book.combos, { name, ...combo }) })
}

/** 删掉一条；没有这个名字就什么也不做 */
export function removePreset(kind: 'shape' | 'shadow' | 'combo', name: string): void {
  const book = current().book
  if (kind === 'shape') write({ ...book, shapes: book.shapes.filter((p) => p.name !== name) })
  else if (kind === 'shadow') write({ ...book, shadows: book.shadows.filter((p) => p.name !== name) })
  else write({ ...book, combos: book.combos.filter((p) => p.name !== name) })
}
