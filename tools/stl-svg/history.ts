/*
 * 工作台完整撤销 / 重做 + 逐项差异。
 *
 * 每次编辑落盘前调用 push() 记一份快照；一次改动算一步（连续拖同一个滑杆
 * 用 coalesceKey 合并成一步）。撤销/重做把快照整体还原到 cfg / pal / doc，
 * 于是角色、隐藏、刻度值、文案、文本行拆分合并、配色、几何参数都能回退。
 *
 * 保存模态框用 changes() 展示「相对打开这块板时」的所有净改动，
 * 可导出 JSON / 复制到剪贴板发给别人核对。
 */
import type { Config, Doc, Palettes, Role, TextRun } from './core/types.ts'

export interface ShapeState {
  id: string
  role: Role
  hidden: boolean
  value?: number
  label?: string
}

export interface State {
  cfg: Config
  pal: Palettes
  shapes: ShapeState[]
  texts: TextRun[]
}

export interface Change {
  /** 分类：图形 / 文本行 / 配色 / 参数 */
  scope: string
  /** 对象标识（图形 id、文本行 id、参数名、配色套名） */
  target: string
  field: string
  from: string
  to: string
  /** 一行可读描述 */
  text: string
}

const clone = <T,>(v: T): T => structuredClone(v)
const show = (v: unknown): string =>
  v === undefined ? '（无）' : typeof v === 'string' ? v : JSON.stringify(v)

/** 采集当前可编辑状态（不含选区/悬停/缩放等纯视图状态） */
export function capture(cfg: Config, pal: Palettes, doc: Doc | null): State {
  return {
    cfg: clone(cfg),
    pal: clone(pal),
    shapes: (doc?.shapes ?? []).map((s) => ({
      id: s.id,
      role: s.role,
      hidden: Boolean(s.hidden),
      ...(s.value === undefined ? {} : { value: s.value }),
      ...(s.label === undefined ? {} : { label: s.label }),
    })),
    texts: clone(doc?.texts ?? []),
  }
}

/** 把快照还原到调用方提供的可变对象上 */
export function applyState(
  state: State,
  host: { cfg: Config; pal: Palettes; doc: Doc | null },
) {
  host.cfg = clone(state.cfg)
  host.pal = clone(state.pal)
  if (host.doc) {
    const byId = new Map(state.shapes.map((s) => [s.id, s]))
    for (const s of host.doc.shapes) {
      const snap = byId.get(s.id)
      if (!snap) continue
      s.role = snap.role
      s.hidden = snap.hidden
      s.value = snap.value
      s.label = snap.label
    }
    host.doc.texts = clone(state.texts)
  }
}

export const sameState = (a: State, b: State): boolean =>
  JSON.stringify(a) === JSON.stringify(b)

const ROLE_CN: Record<string, string> = {
  plate: '底板',
  pad: '刻度块',
  mark: '细线',
  bar: '连接条',
  glyph: '刻字',
  ignore: '丢弃',
  text: '文本',
}

const VALUE_LABEL: Record<string, string> = {
  nzMin: '朝上面阈值',
  weld: '焊接精度',
  tol: '简化容差',
  tolFace: '面模式简化容差',
  minLoopArea: '丢弃小环面积',
  zBucket: '分层桶高',
  decimals: '小数位',
  flatTol: '同高容差',
  triFallback: '斜面三角面填充',
  walk: '岔口按顺时针',
  byZ: '按 Z 分层求环',
  padSizeTol: '刻度块尺寸容差',
  group: '编号方式',
  autoRuns: '自动聚文本行',
  lineGap: '行间距',
  letterFit: '字宽对齐',
  baselineNudge: '基线微调',
  ghost: '对照刻字轮廓',
  fontFamily: '字体栈',
  fontWeight: '字重',
  hitGrow: '热区外扩',
  hitShape: '命中用矩形',
  selectMode: '允许多选',
  showHit: '显示热区框',
  clickableRoles: '可点角色',
  palette: '当前配色套',
}

const COLOR_CN: Record<string, string> = {
  bg: '背景',
  plateFill: '底板填充',
  plateStroke: '底板描边',
  plateWidth: '底板描边宽',
  padFill: '刻度块填充',
  padStroke: '刻度块描边',
  padWidth: '刻度块描边宽',
  markFill: '细线填充',
  markStroke: '细线描边',
  markWidth: '细线描边宽',
  xFill: 'X 轴填充',
  xStroke: 'X 轴描边',
  xSel: 'X 轴选中',
  yFill: 'Y 轴填充',
  yStroke: 'Y 轴描边',
  ySel: 'Y 轴选中',
  barFill: '连接条填充',
  barStroke: '连接条描边',
  barWidth: '连接条描边宽',
  glyphFill: '刻字填充',
  glyphStroke: '刻字描边',
  glyphWidth: '刻字描边宽',
  selFill: '选中填充',
  selStroke: '选中描边',
  selWidth: '选中描边宽',
}

const make = (
  scope: string,
  target: string,
  field: string,
  from: unknown,
  to: unknown,
): Change => ({
  scope,
  target,
  field,
  from: show(from),
  to: show(to),
  text: `${scope}「${target}」${field}：${show(from)} → ${show(to)}`,
})

function cmpObj(
  before: Record<string, unknown>,
  after: Record<string, unknown>,
  scope: string,
  names: Record<string, string>,
): Change[] {
  const out: Change[] = []
  const keys = new Set([...Object.keys(before ?? {}), ...Object.keys(after ?? {})])
  for (const k of keys) {
    const a = before?.[k]
    const b = after?.[k]
    if (JSON.stringify(a) === JSON.stringify(b)) continue
    const label = names[k] ?? k
    out.push(make(scope, label, '', a, b))
  }
  return out
}

/** 逐项比较两份快照，产出人类可读的改动清单 */
export function diff(before: State, after: State): Change[] {
  const out: Change[] = []

  // 1) 配置分组（几何 / 分组 / 命中 / 排版 / 配色套选择）
  const cfgGroups: [string, keyof Config][] = [
    ['几何', 'geom'],
    ['分组', 'group'],
    ['命中', 'hit'],
    ['排版', 'text'],
  ]
  for (const [scope, key] of cfgGroups) {
    out.push(
      ...cmpObj(
        (before.cfg[key] ?? {}) as Record<string, unknown>,
        (after.cfg[key] ?? {}) as Record<string, unknown>,
        scope,
        VALUE_LABEL,
      ),
    )
  }
  if (before.cfg.palette !== after.cfg.palette) {
    out.push(make('配色', '当前配色套', '', before.cfg.palette, after.cfg.palette))
  }

  // 2) 各套配色的手工改动（含正在调的 st.cfg.theme 差异）
  const themes = new Set([
    ...Object.keys(before.pal),
    ...Object.keys(after.pal),
    before.cfg.palette ?? '',
    after.cfg.palette ?? '',
  ])
  for (const name of themes) {
    if (!name) continue
    out.push(
      ...cmpObj(
        (before.pal[name] ?? {}) as Record<string, unknown>,
        (after.pal[name] ?? {}) as Record<string, unknown>,
        `配色·${name}`,
        COLOR_CN,
      ),
    )
  }

  // 3) 图形角色 / 隐藏 / 刻度值 / 标签
  const sBefore = new Map(before.shapes.map((s) => [s.id, s]))
  const sAfter = new Map(after.shapes.map((s) => [s.id, s]))
  for (const [id, a] of sAfter) {
    const b = sBefore.get(id)
    if (!b) {
      out.push(make('图形', id, '新增', '', `${ROLE_CN[a.role] ?? a.role}${a.label ? ` ${a.label}` : ''}`))
      continue
    }
    if (a.role !== b.role)
      out.push(make('图形', id, '角色', ROLE_CN[b.role] ?? b.role, ROLE_CN[a.role] ?? a.role))
    if (a.hidden !== b.hidden)
      out.push(make('图形', id, '可见性', b.hidden ? '隐藏' : '显示', a.hidden ? '隐藏' : '显示'))
    if (a.value !== b.value) out.push(make('图形', id, '刻度值', b.value, a.value))
    if (a.label !== b.label) out.push(make('图形', id, '标签', b.label, a.label))
  }
  for (const id of sBefore.keys()) {
    if (!sAfter.has(id)) out.push(make('图形', id, '移除', '存在', '移除'))
  }

  // 4) 文本行（文案 / 字号 / 可点 / 拆分合并）
  const tBefore = new Map(before.texts.map((r) => [r.id, r]))
  const tAfter = new Map(after.texts.map((r) => [r.id, r]))
  for (const [id, a] of tAfter) {
    const b = tBefore.get(id)
    if (!b) {
      out.push(make('文本行', id, '新增/拆分', '', a.text || '（待填）'))
      continue
    }
    if (a.text !== b.text) out.push(make('文本行', id, '文案', b.text, a.text))
    if (a.filled !== b.filled)
      out.push(make('文本行', id, '状态', b.filled ? '已填' : '待填', a.filled ? '已填' : '待填'))
    if (a.fontSize !== b.fontSize) out.push(make('文本行', id, '字号', b.fontSize, a.fontSize))
    if (a.hit !== b.hit)
      out.push(make('文本行', id, '可点', b.hit ? '可点' : '不可点', a.hit ? '可点' : '不可点'))
  }
  for (const id of tBefore.keys()) {
    if (!tAfter.has(id)) out.push(make('文本行', id, '移除/合并', tBefore.get(id)?.text || '（待填）', '移除'))
  }

  return out
}

interface Entry {
  state: State
  key: string
  time: number
}

/** 多步撤销/重做栈；base 为「打开这块板时」的基线，用于保存清单 */
export class History {
  private past: Entry[] = []
  private future: State[] = []
  private base: State | null = null
  private current: State | null = null
  readonly limit: number

  constructor(limit = 100) {
    this.limit = limit
  }

  /** 载入/新建板时重置历史与基线 */
  reset(state: State) {
    this.past = []
    this.future = []
    this.base = clone(state)
    this.current = clone(state)
  }

  /**
   * 记一步改动：past 存「改动前」的状态，current 始终是当前状态。
   * coalesceKey 相同且间隔 < 700ms 时只更新 current、不另起一步
   * （连续拖同一个滑杆只算一步；单次点选/改值各自独立）。
   */
  push(state: State, coalesceKey = '') {
    if (!this.current) {
      this.reset(state)
      return
    }
    const snap = clone(state)
    if (sameState(this.current, snap)) return
    const now = Date.now()
    const last = this.past[this.past.length - 1]
    if (
      coalesceKey &&
      last &&
      last.key === coalesceKey &&
      now - last.time < 700 &&
      this.future.length === 0
    ) {
      last.time = now
      this.current = snap
      return
    }
    this.past.push({ state: clone(this.current), key: coalesceKey, time: now })
    if (this.past.length > this.limit) this.past.shift()
    this.future = []
    this.current = snap
  }

  canUndo(): boolean {
    return this.past.length > 0
  }

  canRedo(): boolean {
    return this.future.length > 0
  }

  pastCount(): number {
    return this.past.length
  }

  futureCount(): number {
    return this.future.length
  }

  undo(): State | null {
    const entry = this.past.pop()
    if (!entry) return null
    if (this.current) this.future.push(clone(this.current))
    this.current = entry.state
    return clone(entry.state)
  }

  redo(): State | null {
    const next = this.future.pop()
    if (!next) return null
    this.past.push({ state: clone(this.current), key: '', time: Date.now() })
    this.current = next
    return clone(next)
  }

  /** 相对打开板时的净改动（保存模态框用） */
  changes(): Change[] {
    return this.base && this.current ? diff(this.base, this.current) : []
  }
}
