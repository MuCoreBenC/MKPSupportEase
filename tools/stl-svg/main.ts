import { buildDoc, pathOf } from './core/build.ts'
import { adopt } from './core/adopt.ts'
import { applyShapePatches, classify, renumber } from './core/classify.ts'
import { applyPatches, anchorOf, buildRuns, fitFontSize } from './core/textruns.ts'
import {
  emitConfig,
  emitHotspots,
  emitSvg,
  emitTs,
  hotspotsOf,
  liveRuns,
  mergeConfig,
  shapePatches,
  textPatches,
  visible,
} from './core/emit.ts'
import { DEFAULTS, LIMITS, MODEL_FREE, ROLE_CN, ROLES, clamp } from './core/types.ts'
import { zip } from './core/zip.ts'
import type { Config, Doc, Palettes, Role, Shape, TextRun } from './core/types.ts'
import type { Req, Res } from './worker.ts'
import { createDropdown } from './dropdown.ts'
import { appPaletteOf } from './appPalette.ts'
import { History, applyState, capture } from './history.ts'

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T
const el = {
  file: $<HTMLInputElement>('file'),
  writeBack: $('writeBack'),
  stat: $('stat'),
  warn: $('warn'),
  listPane: $('listPane'),
  rows: $('rows'),
  listStat: $('listStat'),
  renumber: $('renumber'),
  canvas: $('canvas'),
  readout: $('readout'),
  perf: $('perf'),
  panel: $('panel'),
  drop: $('drop'),
  zoomFit: $('zoomFit'),
  clearSel: $('clearSel'),
  undoBtn: $<HTMLButtonElement>('undoBtn'),
  redoBtn: $<HTMLButtonElement>('redoBtn'),
  saveModal: $('saveModal'),
  saveModalTitle: $('saveModalTitle'),
  saveModalSummary: $('saveModalSummary'),
  saveModalList: $('saveModalList'),
  saveModalClose: $('saveModalClose'),
  saveModalCopy: $('saveModalCopy'),
  saveModalJson: $('saveModalJson'),
  saveModalOk: $('saveModalOk'),
  exportSvg: $('exportSvg'),
  saveState: $('saveState'),
  exportZip: $('exportZip'),
  exportJson: $('exportJson'),
  exportTs: $('exportTs'),
  exportCfg: $('exportCfg'),
  importCfg: $<HTMLInputElement>('importCfg'),
}

/** 存储 key 带版本：改过参数结构就换 key，免得旧配置（含旧文案）跟新模型混在一起画 */
const K_CFG = 'mkp.stlsvg.v2.cfg'
/**
 * 各套配色的手工改动单独一个 key：内置五套只是「默认」，改过的差异存在这里。
 * 于是「在浅色上改了，浅色从此就是我改的样子」，切来切回无损；换模型也不影响配色。
 */
const K_PAL = `${K_CFG}.pal`

/**
 * 配色四套：
 * - 浅色 / 深色 = 工作台原本那两套默认，颜色原样不动（悬停已与主软件一致整条去掉）；
 * - 软件浅色 / 软件深色 = 主软件校准板当前生效的配色（见 appPalette.ts，按模型族 Z/XY 解析），
 *   在工作台里选它，预览与客户端里看到的是同一副样子。
 * 这里是「默认」，改过的差异存在 K_PAL 里。
 */
const SOFT_LIGHT = '软件浅色'
const SOFT_DARK = '软件深色'
const PALETTE_NAMES = ['浅色', '深色', SOFT_LIGHT, SOFT_DARK] as const

/** 首次打开（没有本地记录）默认跟系统外观走：亮色 → 软件浅色，暗色 → 软件深色 */
const SYSTEM_DARK = (() => {
  try {
    return window.matchMedia('(prefers-color-scheme: dark)').matches
  } catch {
    return false
  }
})()
const DEF_PAL = SYSTEM_DARK ? SOFT_DARK : SOFT_LIGHT

const BUILTIN: Record<string, Partial<Config['theme']>> = {
  浅色: {
    bg: '#ffffff',
    plateFill: '#999999',
    plateWidth: 0,
    selFill: '#fe2b20',
    selStroke: '#545454',
    selWidth: 0.2,
  },
  深色: {
    bg: '#1c1c1e',
    plateFill: '#b0b0b0',
    plateStroke: '#48484a',
    plateWidth: 0,
    padFill: '#3a3a3c',
    padStroke: '#636366',
    padWidth: 0.18,
    markFill: '#98989d',
    markStroke: '#00000000',
    markWidth: 0,
    glyphFill: '#f5f5f7',
    glyphStroke: '#00000000',
    glyphWidth: 0,
    selFill: '#ff3b30',
    selStroke: '#828282',
    selWidth: 0.2,
  },
}

const isKnownPalette = (name: string) => (PALETTE_NAMES as readonly string[]).includes(name)

/** 某一套的内置默认值：软件两套按当前模型族（Z / XY）现算 */
const builtinOf = (name: string, model = ''): Partial<Config['theme']> => {
  if (name === SOFT_LIGHT) return appPaletteOf(model, false)
  if (name === SOFT_DARK) return appPaletteOf(model, true)
  return BUILTIN[name] ?? {}
}

/** 主题字段白名单：旧 localStorage / config.json 里残留的 hover 等废弃键一律丢掉 */
const THEME_KEYS = new Set(Object.keys(DEFAULTS.theme))
const cleanTheme = <T extends Partial<Config['theme']>>(theme: T): T => {
  const rec = theme as Record<string, unknown>
  for (const k of Object.keys(rec)) if (!THEME_KEYS.has(k)) delete rec[k]
  return theme
}

/** 只认固定四套名 + 合法主题键：旧版残留的 hover 键 / 野套名一律丢掉 */
const keepKnown = (pal: Palettes): Palettes => {
  const out: Palettes = {}
  for (const name of PALETTE_NAMES) {
    const diff = pal[name]
    if (!diff) continue
    const clean: Record<string, unknown> = {}
    for (const [k, v] of Object.entries(diff)) if (THEME_KEYS.has(k)) clean[k] = v
    if (Object.keys(clean).length > 0) out[name] = clean as Palettes[string]
  }
  return out
}

/** 软件套新增 X/Y 分色与连接条描边，旧本地差异缓存作废：换 rev 清一次 */
const PAL_REV = '4'

/**
 * 参数分两层存：
 * - 全局键只放「与模型无关」的偏好（配色 + 排版风格），换模型时继承；
 * - 模型键放这块板自己的一切，尤其是角色改动与文案 —— 那些按包围盒就近匹配，
 *   跨模型套过去会把「这根线是底板」硬安到另一块板位置相近的线上。
 */
const load = (model: string): Config => {
  const cfg = structuredClone(DEFAULTS)
  try {
    const g = localStorage.getItem(K_CFG)
    if (g) {
      const p = JSON.parse(g) as Partial<Config>
      if (p.theme) cfg.theme = { ...cfg.theme, ...p.theme }
      if (p.palette) cfg.palette = p.palette
      for (const k of MODEL_FREE.text) {
        if (p.text?.[k] !== undefined) Object.assign(cfg.text, { [k]: p.text[k] })
      }
    }
    cleanTheme(cfg.theme)
    const m = localStorage.getItem(`${K_CFG}.${model}`)
    const out = m ? mergeConfig(cfg, JSON.parse(m)) : cfg
    cleanTheme(out.theme)
    // 存过的套名可能已经不在了（配色削到两套），回落默认那套，免得一个按钮都不亮
    if (!out.palette || !isKnownPalette(out.palette)) out.palette = DEF_PAL
    // 软件配色跟模型族走：换模型后按新族重新解析，不吃上一个模型存下来的旧解析值
    if (out.palette === SOFT_LIGHT || out.palette === SOFT_DARK) {
      out.theme = palTheme(out.palette, model)
    }
    return out
  } catch {
    return cfg
  }
}

const loadPal = (): Palettes => {
  try {
    const raw = localStorage.getItem(K_PAL)
    const pal = keepKnown(raw ? (JSON.parse(raw) as Palettes) : {})
    if (localStorage.getItem(`${K_PAL}.rev`) !== PAL_REV) {
      delete pal[SOFT_LIGHT]
      delete pal[SOFT_DARK]
      localStorage.setItem(`${K_PAL}.rev`, PAL_REV)
    }
    return pal
  } catch {
    return {}
  }
}

const savePal = () => {
  try {
    localStorage.setItem(K_PAL, JSON.stringify(st.pal))
    localStorage.setItem(`${K_PAL}.rev`, PAL_REV)
  } catch {
    /* 无痕模式：忽略 */
  }
}

/** 某一套此刻的完整值：全局默认 → 内置那一套（软件套按模型族）→ 他改过的差异 */
const palTheme = (name: string, model = st.model): Config['theme'] => ({
  ...DEFAULTS.theme,
  ...builtinOf(name, model),
  ...(st.pal[name] ?? {}),
})

/** 写回给主软件的配色名固定是 浅色 / 深色（内容取当前模型族的软件配色，见 exportThemes） */

/** 改了什么就记进「当前这一套」：只存与该套内置默认不同的键 */
function writeThrough() {
  const name = st.cfg.palette ?? DEF_PAL
  const base = { ...DEFAULTS.theme, ...builtinOf(name, st.model) } as unknown as Record<string, unknown>
  const diff: Record<string, unknown> = {}
  for (const [k, v] of Object.entries(st.cfg.theme)) {
    if (THEME_KEYS.has(k) && JSON.stringify(v) !== JSON.stringify(base[k])) diff[k] = v
  }
  if (Object.keys(diff).length > 0) st.pal[name] = diff as Palettes[string]
  else delete st.pal[name]
  savePal()
}

/**
 * 只留与默认值不同的键 —— `mergeConfig` 读的时候会把缺的补回来。
 * 存全量的话几十个键里绝大多数是默认值，既浪费也让人看不出「我到底改了什么」。
 */
function thin(cfg: Config) {
  const out: Record<string, unknown> = {}
  for (const seg of ['geom', 'group', 'theme', 'hit', 'text'] as const) {
    const diff: Record<string, unknown> = {}
    for (const [k, v] of Object.entries(cfg[seg])) {
      const def = (DEFAULTS[seg] as unknown as Record<string, unknown>)[k]
      if (JSON.stringify(v) !== JSON.stringify(def)) diff[k] = v
    }
    if (Object.keys(diff).length > 0) out[seg] = diff
  }
  if (cfg.palette) out.palette = cfg.palette
  if (cfg.texts?.length) out.texts = cfg.texts
  if (cfg.shapes?.length) out.shapes = cfg.shapes
  return out
}
const history = new History()
let historyMuted = false
let pendingHistoryReset = false

/** 撤销/重做按钮的可用态 */
function syncHistoryButtons() {
  el.undoBtn.disabled = !history.canUndo()
  el.redoBtn.disabled = !history.canRedo()
}

/** 存的是「参数 + 手工改动」：角色、隐藏、刻度值、文案都一起进去，刷新即回到现在这个样子 */
const save = (coalesceKey = '') => {
  try {
    const full: Config = st.doc
      ? { ...st.cfg, texts: textPatches(st.doc), shapes: shapePatches(st.doc) }
      : st.cfg
    // 让后续重算能按当前手工改动复原（撤销/重做切几何参数时不能丢角色/文案）
    if (st.doc) {
      st.cfg.texts = full.texts
      st.cfg.shapes = full.shapes
    }
    if (st.model) {
      localStorage.setItem(`${K_CFG}.${st.model}`, JSON.stringify(thin(full)))
      // 打包时用的是缓存里的 cfg，这里同步一下，免得导出的是载入那一刻的旧参数
      const cached = st.models.get(st.model)
      if (cached) cached.cfg = st.cfg
    }
    // 全局键只留与模型无关的偏好：它是「下一个模型的起点」，不该带上这块板的改动
    const pref: Config = {
      ...structuredClone(DEFAULTS),
      theme: st.cfg.theme,
      ...(st.cfg.palette ? { palette: st.cfg.palette } : {}),
    }
    for (const k of MODEL_FREE.text) Object.assign(pref.text, { [k]: st.cfg.text[k] })
    localStorage.setItem(K_CFG, JSON.stringify(thin(pref)))
  } catch {
    /* 无痕模式：忽略 */
  }
  if (!historyMuted) {
    history.push(capture(st.cfg, st.pal, st.doc), coalesceKey)
    syncHistoryButtons()
  }
}

const st = {
  cfg: structuredClone(DEFAULTS) as Config,
  doc: null as Doc | null,
  buf: null as ArrayBuffer | null,
  model: '',
  /**
   * 这块板是怎么来的：
   * - 'model'    从 .stl/.obj 转出来，几何参数一改就重跑；
   * - 'artifact' 从 src/calib 的产物直接打开，没有模型文件，几何只能原样保留。
   */
  source: 'model' as 'model' | 'artifact',
  sel: new Set<string>(),
  /** 鼠标悬在左侧列表某一行时对应的图形 id：只在工作台上辅助定位，不改板子/导出 */
  hover: null as string | null,
  zoom: 1,
  pan: { x: 0, y: 0 },
  /** 各套配色的手工改动 */
  pal: loadPal(),
  /** 本次会话载入过的模型：一键导出 ZIP 会把它们一起打包，每个占一个子目录 */
  models: new Map<string, { buf: ArrayBuffer; cfg: Config }>(),
  /** 待显示的一句话：转换完成后接在耗时读数后面，免得被瞬间盖掉 */
  hint: '',
}

/** 载入新板后把当前状态定为历史基线（之前的操作不参与撤销） */
function resetHistory() {
  history.reset(capture(st.cfg, st.pal, st.doc))
  syncHistoryButtons()
}

/* ---------- 顶部/列表里的下拉（自定义，替代原生 <select>） ---------- */
const openLiveDD = createDropdown({
  placeholder: '打开正在用的板…',
  title: '打开正在用的板',
  onChange: (model) => {
    if (model) void openLive(model)
  },
})
$('openLive').append(openLiveDD.el)

const openSampleDD = createDropdown({
  placeholder: '打开新的一次性板…',
  title: '打开新的一次性板',
  options: [
    { value: 'ease2-zoffset', label: '一次性 Z · ZOffset EASE2svg.stl' },
    { value: 'ease1-precise', label: '一次性 XY · Precise EASE1svg.stl' },
  ],
  onChange: async (key) => {
    if (!key) return
    try {
      const res = await fetch(`/__stl/${encodeURIComponent(key)}`)
      if (!res.ok) throw new Error(await res.text())
      const buf = await res.arrayBuffer()
      await loadFile(new File([buf], `${key}.stl`, { type: 'model/stl' }))
    } catch (err) {
      el.warn.hidden = false
      el.warn.textContent = `载入示例失败：${err instanceof Error ? err.message : String(err)}`
    }
    openSampleDD.setValue('')
  },
})
$('openSample').append(openSampleDD.el)

const bulkRoleDD = createDropdown({
  placeholder: '批量改角色…',
  title: '批量改角色',
  options: [
    { value: 'plate', label: '底板 plate' },
    { value: 'pad', label: '刻度块 pad' },
    { value: 'mark', label: '细线 mark' },
    { value: 'glyph', label: '刻字 glyph' },
    { value: 'ignore', label: '丢弃 ignore' },
  ],
  onChange: (role) => {
    if (!role || !st.doc) return
    for (const id of st.sel) setRole(id, role as Role)
    bulkRoleDD.setValue('')
  },
})
$('bulkRole').append(bulkRoleDD.el)

const worker = new Worker(new URL('./worker.ts', import.meta.url), { type: 'module' })
let pending = false

function recompute() {
  // 从产物打开的板没有模型文件：重跑无从谈起。几何那一段面板已经置灰，
  // 这里静静返回而不是假装转换，免得「点了没反应」被当成 bug
  if (st.source === 'artifact') {
    paint()
    return
  }
  if (!st.buf) return
  pending = true
  el.perf.textContent = '转换中…'
  const req: Req = { buf: st.buf.slice(0), model: st.model, cfg: st.cfg }
  worker.postMessage(req)
}

worker.onmessage = (e: MessageEvent<Res>) => {
  pending = false
  if (!e.data.ok) {
    el.warn.hidden = false
    el.warn.textContent = e.data.error
    return
  }
  el.warn.hidden = true
  st.doc = e.data.doc
  // 把上次保存的手工改动（角色 / 隐藏 / 刻度值）认回来
  applyShapePatches(st.doc.shapes, st.cfg.shapes)
  renumber(st.doc.shapes, st.cfg.group)
  restoreSelection(st.doc)
  if (pendingHistoryReset) {
    pendingHistoryReset = false
    resetHistory()
  }
  paint()
}

/* ---------- 载入 ---------- */

async function loadFile(file: File) {
  st.model = file.name.replace(/\.(stl|obj)$/i, '').replace(/\s+/g, '-').toLowerCase()
  st.buf = await file.arrayBuffer()
  st.source = 'model'
  openLiveDD.setValue('')
  // 参数按模型各存一份：不说清楚的话，换模型后「参数自己变了」很容易被当成 bug
  const had = localStorage.getItem(`${K_CFG}.${st.model}`) !== null
  st.cfg = load(st.model)
  st.cfg.palette ??= DEF_PAL
  pendingHistoryReset = true
  st.sel.clear() // 换模型重新按主软件默认选中中间
  st.models.set(st.model, { buf: st.buf, cfg: st.cfg })
  const packed = st.models.size > 1 ? ` · 本次已载入 ${st.models.size} 个模型，一键导出会一起打包` : ''
  st.hint =
    (had
      ? `已套用「${st.model}」上次存的参数`
      : `「${st.model}」第一次载入 · 配色沿用，热区与角色改动从默认开始`) + packed
  buildPanel()
  applyTheme()
  recompute()
}

el.file.addEventListener('change', () => {
  const f = el.file.files?.[0]
  if (f) void loadFile(f)
})

let dragDepth = 0
window.addEventListener('dragenter', (e) => {
  e.preventDefault()
  dragDepth += 1
  el.drop.hidden = false
})
window.addEventListener('dragover', (e) => e.preventDefault())
window.addEventListener('dragleave', () => {
  dragDepth = Math.max(0, dragDepth - 1)
  if (dragDepth === 0) el.drop.hidden = true
})
window.addEventListener('drop', (e) => {
  e.preventDefault()
  dragDepth = 0
  el.drop.hidden = true
  const f = e.dataTransfer?.files?.[0]
  if (f) void loadFile(f)
})

/* ---------- 打开正在用的板 ---------- */

/**
 * 直接从 src/calib 的产物进入可编辑状态：不用找 STL、几何不重跑。
 * 几何 / 角色 / 刻度值 / 文案 / 热区以产物为真相，配色用软件浅色/深色（按模型族实际生效值），
 * 同目录的 config.json 只补产物里没有的参数（排版细节那些）。
 */
async function openLive(model: string) {
  try {
    const res = await fetch(`/__calib/read?model=${encodeURIComponent(model)}`)
    const data = (await res.json()) as { ts?: string; config?: string | null; error?: string }
    if (!res.ok || !data.ts) throw new Error(data.error ?? '读不到产物')

    const got = adopt(data.ts, data.config ?? null)
    const prevPalette = st.cfg.palette
    st.model = model
    st.source = 'artifact'
    st.buf = null
    st.doc = got.doc
    st.cfg = got.cfg
    cleanTheme(st.cfg.theme)
    // 预览配色永远走客户端实际用的那两套（软件浅色 / 软件深色，按模型族解析）；
    // 当前已经在软件套上就保持当前这套（跟随系统/用户选择），否则按产物自带明暗映射过去。
    // 不再把产物里嵌的旧配色写进「浅色 / 深色」—— 那会改掉工作台自己的旧配色。
    const softActive =
      prevPalette === SOFT_LIGHT || prevPalette === SOFT_DARK
        ? prevPalette
        : st.cfg.palette === '深色'
          ? SOFT_DARK
          : SOFT_LIGHT
    st.cfg.palette = softActive
    st.cfg.theme = palTheme(softActive, model)
    restoreSelection(got.doc)
    pendingHistoryReset = false
    resetHistory()
    st.hint = `从产物打开${got.notes.length ? ` · ${got.notes.join(' · ')}` : ''}`
    el.warn.hidden = true
    buildPanel()
    applyTheme()
    paint()
  } catch (err) {
    el.warn.hidden = false
    el.warn.textContent = `打开「${model}」失败：${err instanceof Error ? err.message : String(err)}`
    openLiveDD.setValue('')
  }
}

/** 列出项目里正在被 import 的板 —— 端点只在 dev 存在，拿不到就把下拉藏起来 */
async function fillLive() {
  try {
    const res = await fetch('/__calib/list')
    const { models } = (await res.json()) as { models: string[] }
    if (!models?.length) throw new Error('一块板都没有')
    openLiveDD.setOptions(models.map((m) => ({ value: m, label: m })))
  } catch {
    openLiveDD.setHidden(true)
  }
}

/* ---------- 绘制 ---------- */

const SVG_NS = 'http://www.w3.org/2000/svg'

function applyTheme() {
  const t = st.cfg.theme
  const set = (name: string, v: string | number) =>
    document.documentElement.style.setProperty(name, String(v))
  // 底色偏暗时整页也跟着切深色：Apple 那套的前提是「界面让位于内容」，
  // 深色画布套在浅色外壳里两边都难看
  const hex = t.bg.replace('#', '').slice(0, 6)
  const lum =
    hex.length === 6
      ? (0.2126 * parseInt(hex.slice(0, 2), 16) +
          0.7152 * parseInt(hex.slice(2, 4), 16) +
          0.0722 * parseInt(hex.slice(4, 6), 16)) /
        255
      : 1
  const dark = lum < 0.35
  document.body.dataset.dark = String(dark)
  // 让原生控件（滑杆/复选框/取色器/滚动条）也跟着深浅走，别在深色里闪白
  document.documentElement.style.colorScheme = dark ? 'dark' : 'light'
  set('--calib-bg', t.bg)
  set('--calib-plate-fill', t.plateFill)
  set('--calib-plate-stroke', t.plateStroke)
  set('--calib-plate-width', t.plateWidth)
  set('--calib-pad-fill', t.padFill)
  set('--calib-pad-stroke', t.padStroke)
  set('--calib-pad-width', t.padWidth)
  set('--calib-mark-fill', t.markFill)
  set('--calib-mark-stroke', t.markStroke)
  set('--calib-mark-width', t.markWidth)
  set('--calib-x-fill', t.xFill)
  set('--calib-x-stroke', t.xStroke)
  set('--calib-x-sel', t.xSel)
  set('--calib-y-fill', t.yFill)
  set('--calib-y-stroke', t.yStroke)
  set('--calib-y-sel', t.ySel)
  set('--calib-bar-fill', t.barFill)
  set('--calib-bar-stroke', t.barStroke)
  set('--calib-bar-width', t.barWidth)
  set('--calib-glyph-fill', t.glyphFill)
  set('--calib-glyph-stroke', t.glyphStroke)
  set('--calib-glyph-width', t.glyphWidth)
  set('--calib-sel-fill', t.selFill)
  set('--calib-sel-stroke', t.selStroke)
  set('--calib-sel-width', t.selWidth)
}

const shapeOf = (id: string) => st.doc?.shapes.find((s) => s.id === id)

/*
 * 选中逻辑对齐主软件：
 * - 刻度块 pad：一次一块（单选）；
 * - 细线 mark 按方向分轴：竖线 = X 轴、横线 = Y 轴，每轴各保持一条，X/Y 互不影响；
 * - 其余（底板 / 刻字 / 整块 mark）各自单组。
 */
const isThinLine = (s: Shape) =>
  s.role === 'mark' && Math.min(s.w, s.h) <= 2.5 && Math.max(s.w, s.h) >= 3

const lineAxis = (s: Shape) => (s.h > s.w ? 'line-x' : 'line-y')

const selectGroup = (id: string): string => {
  const s = shapeOf(id)
  if (!s) return 'other'
  if (s.role === 'pad') return 'pad'
  if (isThinLine(s)) return lineAxis(s)
  return `one:${s.role}`
}

/** 主软件默认按当前偏移高亮中间那格 / 中间两条线；工作台打开时照同一口径先选好 */
function defaultPick(shapes: Shape[]): string[] {
  const pads = shapes.filter((s) => s.role === 'pad')
  if (pads.length > 0) {
    const zero = pads.find((s) => s.value === 0)
    if (zero) return [zero.id]
    const sorted = [...pads].sort((a, b) => a.bbox[0] + a.bbox[2] - (b.bbox[0] + b.bbox[2]))
    const mid = sorted[Math.floor((sorted.length - 1) / 2)]
    return mid ? [mid.id] : []
  }
  const lines = shapes.filter(isThinLine)
  const picks: string[] = []
  for (const axis of ['line-x', 'line-y'] as const) {
    const group = lines.filter((s) => lineAxis(s) === axis)
    if (group.length === 0) continue
    const vertical = axis === 'line-x'
    group.sort((a, b) => {
      const ca = vertical ? a.bbox[0] + a.bbox[2] : a.bbox[1] + a.bbox[3]
      const cb = vertical ? b.bbox[0] + b.bbox[2] : b.bbox[1] + b.bbox[3]
      return ca - cb
    })
    picks.push(group[Math.floor((group.length - 1) / 2)].id)
  }
  return picks
}

/** 重算/载入后：保留仍然存在的选中；没有选中就落回默认的中间格 / 中间线 */
function restoreSelection(doc: Doc) {
  const existing = new Set(doc.shapes.map((s) => s.id))
  const kept = [...st.sel].filter((id) => existing.has(id))
  st.hover = null
  st.sel.clear()
  if (kept.length > 0) for (const id of kept) st.sel.add(id)
  else for (const id of defaultPick(doc.shapes)) st.sel.add(id)
}

const who = (s: Shape) =>
  `${ROLE_CN[s.role]}${s.label ? ` ${s.label}` : ''} · ${s.w}×${s.h}mm`

function paintSvg() {
  const doc = st.doc
  el.canvas.textContent = ''
  if (!doc) return
  const svg = document.createElementNS(SVG_NS, 'svg')
  svg.setAttribute('viewBox', doc.viewBox.join(' '))
  svg.setAttribute('width', `${doc.viewBox[2] * 8 * st.zoom}`)
  svg.dataset.showhit = String(st.cfg.hit.showHit)
  svg.style.transform = `translate(${st.pan.x}px, ${st.pan.y}px)`

  for (const s of visible(doc)) {
    const hit = st.cfg.hit.clickableRoles.includes(s.role)
    const node = document.createElementNS(SVG_NS, 'path')
    const axisCls = s.role === 'mark' && (s.axis === 'x' || s.axis === 'y') ? ` axis-${s.axis}` : ''
    node.setAttribute('class', `${s.open ? 'open' : s.role}${axisCls}${s.tri ? ' tri' : ''}`)
    node.setAttribute('fill-rule', s.tri ? 'nonzero' : 'evenodd')
    node.setAttribute('d', pathOf(s))
    node.dataset.id = s.id
    node.dataset.hit = String(hit)
    if (st.sel.has(s.id)) node.dataset.on = 'true'
    if (st.hover === s.id) node.dataset.rowhover = 'true'
    if (s.value !== undefined) node.dataset.value = String(s.value)
    svg.append(node)

    // 细线太细不好点：额外铺一个透明矩形热区。热区本身永不显形，
    // 只有开「显示热区框」时才描个虚线出来核对
    if (hit && st.cfg.hit.hitShape === 'rect') {
      node.dataset.hit = 'false'
      const g = st.cfg.hit.hitGrow
      const r = document.createElementNS(SVG_NS, 'rect')
      r.setAttribute('class', 'hit')
      r.setAttribute('x', String(s.bbox[0] - g))
      r.setAttribute('y', String(s.bbox[1] - g))
      r.setAttribute('width', String(s.bbox[2] - s.bbox[0] + g * 2))
      r.setAttribute('height', String(s.bbox[3] - s.bbox[1] + g * 2))
      r.dataset.id = s.id
      r.dataset.hit = 'true'
      svg.append(r)
    }
  }

  // 对照层：原折线刻字压在真字下面，用来核对字号与基线
  if (st.cfg.text.ghost) {
    for (const s of doc.shapes) {
      if (s.role !== 'text') continue
      const g = document.createElementNS(SVG_NS, 'path')
      g.setAttribute('class', 'ghost')
      g.setAttribute('fill-rule', s.tri ? 'nonzero' : 'evenodd')
      g.setAttribute('d', pathOf(s))
      svg.append(g)
    }
  }

  for (const run of liveRuns(doc)) {
    const at = anchorOf(run, st.cfg.text.baselineNudge)
    const node = document.createElementNS(SVG_NS, 'text')
    node.setAttribute('class', 'label')
    node.setAttribute('x', String(at.x))
    node.setAttribute('y', String(at.y))
    node.setAttribute('font-size', String(fitFontSize(run)))
    node.setAttribute('font-family', st.cfg.text.fontFamily)
    node.setAttribute('font-weight', String(st.cfg.text.fontWeight))
    const middle = run.vertical || run.anchor === 'middle'
    node.setAttribute('text-anchor', middle ? 'middle' : run.anchor)
    if (middle) node.setAttribute('dominant-baseline', 'central')
    if (at.rotate) node.setAttribute('transform', `rotate(${at.rotate} ${at.x} ${at.y})`)
    if (st.cfg.text.letterFit === 'textLength' && run.text.length > 1) {
      node.setAttribute('textLength', String(run.runLength))
      node.setAttribute('lengthAdjust', 'spacing')
    }
    node.textContent = run.text
    node.dataset.id = run.id
    node.dataset.hit = String(run.hit)
    if (st.sel.has(run.id)) node.dataset.on = 'true'
    if (st.hover === run.id) node.dataset.rowhover = 'true'
    svg.append(node)
  }

  el.canvas.append(svg)
}

/** 左侧列表悬停 → 右侧画布对应图形加描边（只改 data-rowhover 属性，不重画） */
function syncRowHover() {
  const id = st.hover
  for (const node of el.canvas.querySelectorAll<SVGElement>('[data-id]')) {
    if (id && node.dataset.id === id) node.dataset.rowhover = 'true'
    else delete node.dataset.rowhover
  }
}

function paintRows() {
  const doc = st.doc
  el.rows.textContent = ''
  if (!doc) return
  const counts = new Map<Role, number>()
  for (const s of doc.shapes) counts.set(s.role, (counts.get(s.role) ?? 0) + 1)
  el.listStat.textContent = [
    ...ROLES.filter((r) => counts.get(r)).map((r) => `${ROLE_CN[r]} ${counts.get(r)}`),
    doc.texts.length ? `文本行 ${doc.texts.length}（待填 ${doc.stats.pending}）` : '',
  ]
    .filter(Boolean)
    .join(' · ')

  // 文本行排在最前，没填文案的再往前
  doc.texts.forEach((run, i) => {
    const row = document.createElement('div')
    row.className = 'row textRow'
    row.dataset.id = run.id
    row.dataset.on = String(st.sel.has(run.id))
    row.dataset.pending = String(!run.filled)
    row.style.order = run.filled ? '1' : '0'

    const input = document.createElement('input')
    input.className = 'textIn'
    input.value = run.text
    input.placeholder = `${run.vertical ? '竖' : '横'} ${run.members.length} 个刻字图形 · 填真字`
    input.title = `包围盒 ${(run.bbox[2] - run.bbox[0]).toFixed(2)}×${(run.bbox[3] - run.bbox[1]).toFixed(2)}mm · 字号 ${fitFontSize(run)}`
    input.addEventListener('click', (e) => e.stopPropagation())
    input.addEventListener('change', () => setRunText(run, input.value))
    row.append(input)

    const hit = document.createElement('button')
    hit.type = 'button'
    hit.className = 'mini'
    hit.textContent = run.hit ? '可点' : '不可点'
    hit.addEventListener('click', (e) => {
      e.stopPropagation()
      run.hit = !run.hit
      paint()
    })

    // 单符号：给几个常用箭头，省得去找输入法
    if (run.symbol || run.members.length <= 2) {
      for (const sym of ['↑', '↓', '←', '→']) {
        const b = document.createElement('button')
        b.type = 'button'
        b.className = 'mini'
        b.textContent = sym
        b.addEventListener('click', (e) => {
          e.stopPropagation()
          setRunText(run, sym)
        })
        row.append(b)
      }
    }


    const up = document.createElement('button')
    up.type = 'button'
    up.className = 'mini'
    up.textContent = '并上'
    up.title = '与上一行合并'
    up.addEventListener('click', (e) => {
      e.stopPropagation()
      mergeUp(i)
    })

    const cut = document.createElement('button')
    cut.type = 'button'
    cut.className = 'mini'
    cut.textContent = '拆'
    cut.title = '在最大空隙处一分为二'
    cut.addEventListener('click', (e) => {
      e.stopPropagation()
      splitRun(i)
    })

    row.append(hit, up, cut)
    el.rows.append(row)
  })

  const sorted = [...doc.shapes].sort(
    (a, b) => Number(b.open) - Number(a.open) || (a.index ?? 99) - (b.index ?? 99) || b.area - a.area,
  )
  for (const s of sorted) {
    if (s.role === 'text') continue
    const row = document.createElement('div')
    row.className = 'row'
    row.dataset.id = s.id
    row.dataset.on = String(st.sel.has(s.id))
    row.dataset.open = String(s.open)
    row.dataset.hidden = String(Boolean(s.hidden))
    row.innerHTML = `<span class="who">${who(s)}</span><span class="val">${s.points}点</span>`

    const roleDD = createDropdown({
      options: ROLES.map((r) => ({ value: r, label: ROLE_CN[r] })),
      value: s.role,
      title: '改角色',
      onChange: (v) => setRole(s.id, v as Role),
    })
    roleDD.el.addEventListener('click', (e) => e.stopPropagation())
    row.append(roleDD.el)

    if (s.role === 'pad') {
      const val = document.createElement('input')
      val.className = 'valIn'
      val.value = s.label ?? String(s.value ?? '')
      val.title = '手工改这一块的刻度值 / 标签'
      val.addEventListener('click', (e) => e.stopPropagation())
      val.addEventListener('change', () => {
        const num = Number(val.value)
        s.label = val.value
        if (Number.isFinite(num)) s.value = num
        save()
        paint()
      })
      row.append(val)
    }

    const eye = document.createElement('button')
    eye.type = 'button'
    eye.className = 'mini'
    eye.textContent = s.hidden ? '显' : '隐'
    eye.title = '在预览与导出里隐藏这一块'
    eye.addEventListener('click', (e) => {
      e.stopPropagation()
      s.hidden = !s.hidden
      save()
      paint()
    })
    row.append(eye)
    el.rows.append(row)
  }
}

function paintStat() {
  const doc = st.doc
  if (!doc) {
    el.stat.textContent = '把 .stl 或 .obj 拖到页面任意位置，或从上面打开正在用的板'
    return
  }
  const s = doc.stats
  const hots = hotspotsOf(doc, st.cfg).length
  // 产物模式没有面数 / 厚度 / 投影这些「从模型来的」读数，报能核对的那几个
  el.stat.textContent =
    st.source === 'artifact'
      ? `${doc.model} · 产物 · 图形 ${visible(doc).length} · 热区 ${hots} · 文本行 ${doc.texts.length} · 轮廓点 ${s.points}`
      : `${doc.model} · 面 ${s.triangles} · 图形 ${visible(doc).length} · ` +
        `厚度 ${s.thickness}mm · 投影 ${s.plane} 平面 · 轮廓点 ${s.rawPoints}→${s.points}`
  el.perf.textContent =
    st.source === 'artifact'
      ? `图形 ${visible(doc).length}${st.hint ? ` · ${st.hint}` : ''}`
      : `${s.ms}ms · 图形 ${visible(doc).length}${st.hint ? ` · ${st.hint}` : ''}`
  st.hint = ''
  const thick = st.source !== 'artifact' && s.thickness > Math.max(doc.viewBox[2], doc.viewBox[3]) * 0.25
  const open = doc.shapes.some((x) => x.open)
  const msgs = []
  if (visible(doc).length === 0) {
    msgs.push('一个图形都没认出来：检查导出时是否勾了三角化、或模型是不是空的')
  }
  if (thick) msgs.push('这个模型不是平板，顶视投影会丢信息')
  if (open) msgs.push(`${doc.shapes.filter((x) => x.open).length} 个未闭合环（已描边标红）`)
  el.warn.hidden = msgs.length === 0
  el.warn.textContent = msgs.join(' · ')
}

function paint() {
  paintSvg()
  paintRows()
  paintStat()
  paintReadout()
  syncColorContext()
}

function paintReadout() {
  const id = [...st.sel][st.sel.size - 1]
  const run = id ? st.doc?.texts.find((r) => r.id === id) : undefined
  if (run) {
    const w = (run.bbox[2] - run.bbox[0]).toFixed(2)
    const h = (run.bbox[3] - run.bbox[1]).toFixed(2)
    // 真字实测宽 vs 原刻字包围盒宽：调字号 / 字距时看这个偏差
    const node = el.canvas.querySelector<SVGTextElement>(`text[data-id="${run.id}"]`)
    const real = node?.getComputedTextLength?.()
    const diff = real === undefined ? '' : ` · 实测宽 ${real.toFixed(2)}（差 ${(real - run.runLength).toFixed(2)}mm）`
    el.readout.textContent =
      `${run.id} · 文本行${run.vertical ? '（竖排）' : ''} · ${run.members.length} 个刻字图形 · ` +
      `包围盒 ${w}×${h}mm · 字号 ${fitFontSize(run)}${diff} · ${run.filled ? `「${run.text}」` : '待填文案'}`
    return
  }
  const s = id ? shapeOf(id) : undefined
  if (!s) {
    el.readout.textContent = st.doc ? '把鼠标移到图形上；点击选中' : '—'
    return
  }
  const cx = ((s.bbox[0] + s.bbox[2]) / 2).toFixed(2)
  const cy = ((s.bbox[1] + s.bbox[3]) / 2).toFixed(2)
  el.readout.textContent =
    `${s.id} · ${ROLE_CN[s.role]}` +
    `${s.index === undefined ? '' : ` · #${s.index}`}` +
    `${s.label ? ` · ${s.label}（${s.value}）` : ''}` +
    ` · ${s.w}×${s.h}mm · 中心 (${cx}, ${cy}) · ${s.points} 点` +
    `${st.sel.size > 1 ? ` · 已选 ${st.sel.size}` : ''}`
}

/* ---------- 角色与编号 ---------- */

function setRole(id: string, role: Role) {
  const s = shapeOf(id)
  if (!s || !st.doc) return
  s.role = role
  s.locked = true // 手工指定过的不再被自动分类覆盖
  renumber(st.doc.shapes, st.cfg.group)
  save()
  paint()
}

function reclassify() {
  if (!st.doc) return
  // 产物里的角色是他定过的结论，自动分类一跑就全被按几何重猜一遍
  if (st.source === 'artifact') {
    el.perf.textContent = '产物模式不重跑自动分类：角色以产物为准，要重猜请走「选择模型」'
    return
  }
  classify(st.doc.shapes, st.cfg.group)
  paint()
}

/** 重跑文本行聚类：先把让位的图形还原成刻字，再按当前参数聚一遍，已填的文案照旧认回来 */
function rerunText() {
  const doc = st.doc
  if (!doc) return
  // 产物里的文案已经是真字，成员刻字折线没跟着出来：重聚一遍只会把文案清空
  if (st.source === 'artifact') {
    el.perf.textContent = '产物模式不重跑文本聚类：文案已是真字，原刻字折线不在产物里'
    return
  }
  const keep = textPatches(doc)
  for (const s of doc.shapes) {
    if (s.role === 'text') s.role = 'glyph'
  }
  doc.texts = st.cfg.text.autoRuns ? applyPatches(buildRuns(doc.shapes, st.cfg.text), keep) : []
  const byId = new Map(doc.shapes.map((s) => [s.id, s]))
  for (const run of doc.texts) {
    if (!run.filled) continue
    for (const id of run.members) {
      const s = byId.get(id)
      if (s) s.role = 'text'
    }
  }
  doc.stats.runs = doc.texts.length
  doc.stats.pending = doc.texts.filter((r) => !r.filled).length
  paint()
}

/** 改了某一行的文案：填了就让成员图形让位，清空就退回折线字 */
function setRunText(run: TextRun, text: string) {
  const doc = st.doc
  if (!doc) return
  run.text = text
  run.filled = text.length > 0
  const byId = new Map(doc.shapes.map((s) => [s.id, s]))
  for (const id of run.members) {
    const s = byId.get(id)
    if (s) s.role = run.filled ? 'text' : 'glyph'
  }
  doc.stats.pending = doc.texts.filter((r) => !r.filled).length
  save()
  paint()
}

const bboxUnion = (a: TextRun['bbox'], b: TextRun['bbox']): TextRun['bbox'] => [
  Math.min(a[0], b[0]),
  Math.min(a[1], b[1]),
  Math.max(a[2], b[2]),
  Math.max(a[3], b[3]),
]

/** 与上一行合并：聚类切碎了一句话时用 */
function mergeUp(index: number) {
  const doc = st.doc
  if (!doc || index <= 0) return
  const prev = doc.texts[index - 1]
  const cur = doc.texts[index]
  prev.bbox = bboxUnion(prev.bbox, cur.bbox)
  prev.members = [...prev.members, ...cur.members]
  prev.runLength = Number(
    (prev.vertical ? prev.bbox[3] - prev.bbox[1] : prev.bbox[2] - prev.bbox[0]).toFixed(3),
  )
  prev.text = `${prev.text}${cur.text}`
  prev.filled = prev.text.length > 0
  doc.texts.splice(index, 1)
  setRunText(prev, prev.text)
}

/** 在最大空隙处一分为二：聚类把两句并成一行时用 */
function splitRun(index: number) {
  const doc = st.doc
  if (!doc) return
  const run = doc.texts[index]
  const byId = new Map(doc.shapes.map((s) => [s.id, s]))
  const axis = run.vertical ? 1 : 0
  const parts = run.members
    .map((id) => byId.get(id))
    .filter((s): s is Shape => Boolean(s))
    .sort((a, b) => a.bbox[axis] - b.bbox[axis])
  if (parts.length < 2) return
  let cut = 1
  let best = -Infinity
  for (let i = 1; i < parts.length; i += 1) {
    const g = parts[i].bbox[axis] - parts[i - 1].bbox[axis + 2]
    if (g > best) {
      best = g
      cut = i
    }
  }
  const make = (list: Shape[], id: string): TextRun => {
    const bbox: TextRun['bbox'] = [
      Math.min(...list.map((s) => s.bbox[0])),
      Math.min(...list.map((s) => s.bbox[1])),
      Math.max(...list.map((s) => s.bbox[2])),
      Math.max(...list.map((s) => s.bbox[3])),
    ]
    return {
      ...run,
      id,
      bbox,
      members: list.map((s) => s.id),
      runLength: Number((run.vertical ? bbox[3] - bbox[1] : bbox[2] - bbox[0]).toFixed(3)),
      text: '',
      filled: false,
    }
  }
  const left = make(parts.slice(0, cut), `${run.id}a`)
  const right = make(parts.slice(cut), `${run.id}b`)
  doc.texts.splice(index, 1, left, right)
  for (const s of parts) s.role = 'glyph'
  doc.stats.runs = doc.texts.length
  doc.stats.pending = doc.texts.filter((r) => !r.filled).length
  paint()
}

el.renumber.addEventListener('click', () => {
  if (!st.doc) return
  renumber(st.doc.shapes, st.cfg.group)
  paint()
})

/* ---------- 点击、键盘（主软件已去掉悬停：指针划过只有 cursor:pointer，不改样式） ---------- */

function toggle(id: string) {
  if (!shapeOf(id)) return
  if (st.sel.has(id)) {
    st.sel.delete(id)
    paint()
    return
  }
  // 同组互斥（X 轴 / Y 轴各一条、刻度块一块）；跨组保留 —— 与主软件选法一致
  const group = selectGroup(id)
  for (const cur of [...st.sel]) if (selectGroup(cur) === group) st.sel.delete(cur)
  st.sel.add(id)
  paint()
}

el.canvas.addEventListener('click', (e) => {
  const t = e.target as HTMLElement
  const id = t.dataset?.id
  if (!id) return
  // 画布模拟实际使用：只有可点角色（热区）响应，连接线/底板/横杠点不了
  const s = shapeOf(id)
  if (!s || !st.cfg.hit.clickableRoles.includes(s.role)) return
  toggle(id)
})

el.rows.addEventListener('click', (e) => {
  const row = (e.target as HTMLElement).closest<HTMLElement>('.row')
  if (row?.dataset.id) toggle(row.dataset.id)
})

/* 悬停左侧列表某一行：右侧画布上对应图形描边高亮，方便确认是哪一件 */
el.rows.addEventListener('pointermove', (e) => {
  const row = (e.target as HTMLElement).closest<HTMLElement>('.row')
  const id = row?.dataset.id ?? null
  if (id === st.hover) return
  st.hover = id
  syncRowHover()
})

const clearRowHover = () => {
  if (st.hover === null) return
  st.hover = null
  syncRowHover()
}
el.rows.addEventListener('pointerleave', clearRowHover)
el.listPane.addEventListener('pointerleave', clearRowHover)
el.listPane.addEventListener('scroll', clearRowHover, { passive: true })

el.clearSel.addEventListener('click', () => {
  st.sel.clear()
  paint()
})

window.addEventListener('keydown', (e) => {
  // 撤销/重做：输入框里也照常生效（编辑文案后 Ctrl+Z 回退这一步）
  if ((e.ctrlKey || e.metaKey) && !e.altKey) {
    const k = e.key.toLowerCase()
    if (k === 'z' || k === 'y') {
      if (k === 'y' || (k === 'z' && e.shiftKey)) {
        if (history.canRedo()) {
          e.preventDefault()
          doRedo()
        }
      } else if (history.canUndo()) {
        e.preventDefault()
        doUndo()
      }
      return
    }
  }
  if (!el.saveModal.hidden) {
    if (e.key === 'Escape') {
      e.preventDefault()
      closeSaveModal()
    }
    return
  }
  const typing = e.target instanceof HTMLElement && /^(input|select|textarea)$/i.test(e.target.tagName)
  if (typing || !st.doc) return
  if (e.key === 'Escape') {
    st.sel.clear()
    paint()
    return
  }
  if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return
  const pads = st.doc.shapes.filter((s) => s.role === 'pad').sort((a, b) => (a.index ?? 0) - (b.index ?? 0))
  if (pads.length === 0) return
  const cur = pads.findIndex((s) => st.sel.has(s.id))
  const next = clamp(cur + (e.key === 'ArrowRight' ? 1 : -1), 0, pads.length - 1)
  st.sel.clear()
  st.sel.add(pads[cur < 0 ? 0 : next].id)
  paint()
})

/* ---------- 缩放与平移 ---------- */

el.canvas.addEventListener(
  'wheel',
  (e) => {
    e.preventDefault()
    st.zoom = clamp(st.zoom * (e.deltaY > 0 ? 0.92 : 1.08), 0.15, 20)
    paintSvg()
  },
  { passive: false },
)

let drag: { x: number; y: number; px: number; py: number } | null = null
el.canvas.addEventListener('pointerdown', (e) => {
  if (e.button !== 1 && !e.altKey) return
  drag = { x: st.pan.x, y: st.pan.y, px: e.clientX, py: e.clientY }
  el.canvas.setPointerCapture(e.pointerId)
})
el.canvas.addEventListener('pointermove', (e) => {
  if (!drag) return
  st.pan = { x: drag.x + (e.clientX - drag.px), y: drag.y + (e.clientY - drag.py) }
  paintSvg()
})
el.canvas.addEventListener('pointerup', () => {
  drag = null
})
el.canvas.addEventListener('dblclick', () => {
  st.zoom = 1
  st.pan = { x: 0, y: 0 }
  paintSvg()
})
el.zoomFit.addEventListener('click', () => {
  st.zoom = 1
  st.pan = { x: 0, y: 0 }
  paintSvg()
})

/* ---------- 右侧面板 ---------- */

type Group = 'geom' | 'group' | 'text'

/** 自绘滑杆：把当前值换算成 0~100% 写进 --p，CSS 据此画「左绿右灰」的轨道 */
function syncRange(input: HTMLInputElement) {
  const min = Number(input.min)
  const max = Number(input.max)
  const v = Number(input.value)
  const p = max > min ? ((v - min) / (max - min)) * 100 : 0
  input.style.setProperty('--p', `${clamp(p, 0, 100)}%`)
}

function numField(
  parent: HTMLElement,
  label: string,
  group: Group,
  key: string,
  step: number,
  limit: readonly [number, number],
  after: () => void,
) {
  const wrap = document.createElement('label')
  wrap.className = 'field'
  const obj = st.cfg[group] as unknown as Record<string, number>
  wrap.innerHTML = `<span>${label}</span>`
  const range = document.createElement('input')
  range.type = 'range'
  range.min = String(limit[0])
  range.max = String(limit[1])
  range.step = String(step)
  range.value = String(obj[key])
  syncRange(range)
  const num = document.createElement('input')
  num.type = 'number'
  num.step = String(step)
  num.value = String(obj[key])
  const push = (v: number) => {
    const next = clamp(v, limit[0], limit[1])
    obj[key] = next
    range.value = String(next)
    syncRange(range)
    num.value = String(next)
    save(`num:${group}.${key}`)
    after()
  }
  range.addEventListener('input', () => push(Number(range.value)))
  num.addEventListener('change', () => push(Number(num.value)))
  wrap.append(range, num)
  parent.append(wrap)
}

function checkField(
  parent: HTMLElement,
  label: string,
  get: () => boolean,
  set: (v: boolean) => void,
  off?: () => boolean,
) {
  const wrap = document.createElement('label')
  wrap.className = 'check'
  const box = document.createElement('input')
  box.type = 'checkbox'
  box.checked = get()
  if (off?.()) {
    box.disabled = true
    wrap.title = '此刻不起作用：先打开它依赖的那个开关'
  }
  box.addEventListener('change', () => {
    set(box.checked)
    save()
  })
  wrap.append(box, document.createTextNode(label))
  parent.append(wrap)
}

/** 拆出 6 位色与 0-1 的透明度；不是十六进制（rgba() / 颜色名）就返回 null */
function splitHex(raw: string): { rgb: string; a: number } | null {
  const m = /^#([\da-f]{6})([\da-f]{2})?$/i.exec(raw.trim())
  if (!m) return null
  return { rgb: `#${m[1].toLowerCase()}`, a: m[2] === undefined ? 1 : parseInt(m[2], 16) / 255 }
}

/** 不透明就回 6 位，配置文件里不平白多出一串 ff */
function joinHex(rgb: string, a: number): string {
  if (a >= 1) return rgb
  return (
    rgb +
    Math.round(clamp(a, 0, 1) * 255)
      .toString(16)
      .padStart(2, '0')
  )
}

/** 每个色槽对应板上的哪一块 —— 悬停/选中时高亮相关色槽，消除「背景到底是什么」的困惑 */
const COLOR_HINT: Record<string, string> = {
  bg: '背景 = 整块板之外的画布底色（不是板子本身）',
  plateFill: '底板填充 = 板子主体那一大块面的颜色',
  plateStroke: '底板描边 = 板子外轮廓的边线（描边宽为 0 时不显示）',
  padFill: '刻度块填充 = Z 板上一个个可点小格 / 格子的颜色',
  padStroke: '刻度块描边 = 小格子的边线',
  markFill: '细线填充 = XY 板校准线的通用颜色（可用下面 X/Y 分开调）',
  markStroke: '细线描边 = 校准线的通用边线（可用下面 X/Y 分开调）',
  xFill: 'X 轴填充 = XY 板竖着的可点校准线（X 标注那一组）的颜色',
  xStroke: 'X 轴描边 = X 轴竖线的边线',
  xSel: 'X 轴选中 = 点中 X 轴竖线后它变成的颜色（可与 Y 轴不同）',
  yFill: 'Y 轴填充 = XY 板横着的可点校准线（Y 标注那一组）的颜色',
  yStroke: 'Y 轴描边 = Y 轴横线的边线',
  ySel: 'Y 轴选中 = 点中 Y 轴横线后它变成的颜色（可与 X 轴不同）',
  barFill: '连接条填充 = 中间横杠 / 底部横梁（不可点，与底板不同色的那块）',
  barStroke: '连接条描边 = 横杠 / 横梁的边线',
  glyphFill: '刻字填充 = 板上数字与说明文字的颜色',
  glyphStroke: '刻字描边 = 文字的边线',
  selFill: '选中填充 = 点中某个小格/线之后它变成的颜色',
  selStroke: '选中描边 = 选中项的边线',
}

/** 按角色 + 轴向挑出这个图形受哪些色槽影响 */
const colorKeysOf = (s: Shape): string[] => {
  if (s.role === 'pad') return ['padFill', 'padStroke', 'selFill', 'selStroke']
  if (s.role === 'mark') {
    if (s.axis === 'x') return ['xFill', 'xStroke', 'xSel']
    if (s.axis === 'y') return ['yFill', 'yStroke', 'ySel']
    return ['markFill', 'markStroke', 'selFill', 'selStroke']
  }
  if (s.role === 'bar') return ['barFill', 'barStroke']
  if (s.role === 'glyph') return ['glyphFill', 'glyphStroke']
  return ['plateFill', 'plateStroke', 'selFill', 'selStroke']
}

/** 让配色区高亮当前选中图形所用的色槽，并显示一句可读说明 */
function syncColorContext() {
  const selected = [...st.sel].map((id) => shapeOf(id)).filter(Boolean) as Shape[]
  const roles = new Set(selected.map((s) => s.role))
  const keys = new Set<string>()
  for (const s of selected) for (const k of colorKeysOf(s)) keys.add(k)
  for (const row of el.panel.querySelectorAll<HTMLElement>('.field.color')) {
    row.dataset.context = keys.has(row.dataset.colorKey ?? '') ? 'on' : ''
  }
  const ctx = el.panel.querySelector<HTMLElement>('#paletteContext')
  if (ctx) {
    if (selected.length === 0) {
      ctx.textContent = '先在左侧列表或画布选中一个图形，这里会标出它对应的颜色项。'
    } else {
      const names = [...roles].map((r) => ROLE_CN[r] ?? r).join(' / ')
      ctx.textContent = `当前选中 ${selected.length} 项（${names}）· 已高亮它对应的颜色项；「背景」是板外底色，改板面请调「底板填充」。`
    }
  }
}

/**
 * 一行 = 取色器 + 透明度滑杆 + 文本框。
 * 必须自己拼 alpha：<input type=color> 规范上只吃 #RRGGBB，之前直接把第 8、9 位截掉，
 * 所以任何半透明色一碰取色器就变回不透明。
 */
/** 描边颜色行 → 对应的描边宽度键；改颜色时若宽度为 0 自动补一个可见宽度 */
const STROKE_WIDTH: Record<string, string> = {
  plateStroke: 'plateWidth',
  padStroke: 'padWidth',
  markStroke: 'markWidth',
  xStroke: 'markWidth',
  yStroke: 'markWidth',
  barStroke: 'barWidth',
  glyphStroke: 'glyphWidth',
  selStroke: 'selWidth',
}

function colorField(parent: HTMLElement, label: string, key: string) {
  const wrap = document.createElement('label')
  wrap.className = 'field color'
  wrap.dataset.colorKey = key
  wrap.title = COLOR_HINT[key] ?? label
  wrap.innerHTML = `<span>${label}</span>`
  const theme = st.cfg.theme as unknown as Record<string, string | number>
  const raw = String(theme[key])
  const parts = splitHex(raw)

  const color = document.createElement('input')
  color.type = 'color'
  color.value = parts ? parts.rgb : '#000000'
  const markClear = (p: { a: number } | null) => {
    color.classList.toggle('is-clear', Boolean(p && p.a === 0))
    color.title = p && p.a === 0 ? '完全透明（不画）' : ''
  }
  markClear(parts)

  const alpha = document.createElement('input')
  alpha.type = 'range'
  alpha.className = 'alpha'
  alpha.min = '0'
  alpha.max = '100'
  alpha.step = '1'
  alpha.value = String(Math.round((parts?.a ?? 1) * 100))
  syncRange(alpha)
  alpha.title = '透明度 %（0 = 完全透明，等于不画）'
  alpha.disabled = parts === null

  const text = document.createElement('input')
  text.type = 'text'
  text.value = raw

  const push = (v: string) => {
    theme[key] = v
    text.value = v
    const p = splitHex(v)
    markClear(p)
    if (p) {
      color.value = p.rgb
      alpha.value = String(Math.round(p.a * 100))
      syncRange(alpha)
    }
    // 手写的 rgba()/transparent 不去猜它的 alpha，滑杆停用比给个假读数好
    alpha.disabled = p === null
    // 描边颜色可调，但宽度为 0 时看不出效果 → 自动补一个可见宽度并同步宽度行
    const wk = STROKE_WIDTH[key]
    if (wk && theme[wk] <= 0) {
      theme[wk] = 0.18
      for (const row of el.panel.querySelectorAll<HTMLElement>('[data-width-key]')) {
        if (row.dataset.widthKey !== wk) continue
        for (const inp of row.querySelectorAll<HTMLInputElement>('input')) {
          inp.value = String(0.18)
          if (inp.type === 'range') syncRange(inp)
        }
      }
    }
    writeThrough()
    save(`color:${st.cfg.palette ?? DEF_PAL}.${key}`)
    applyTheme()
  }

  // 取色器与滑杆走同一个通道，避免各写一半互相覆盖
  const fromWidgets = () => push(joinHex(color.value, Number(alpha.value) / 100))
  color.addEventListener('input', fromWidgets)
  alpha.addEventListener('input', fromWidgets)
  text.addEventListener('change', () => push(text.value))
  wrap.append(color, alpha, text)
  parent.append(wrap)
}

function section(title: string) {
  const box = document.createElement('div')
  box.className = 'group'
  box.innerHTML = `<p class="groupTitle">${title}</p>`
  el.panel.append(box)
  return box
}

const debounce = (fn: () => void, ms: number) => {
  let t: number | null = null
  return () => {
    if (t !== null) window.clearTimeout(t)
    t = window.setTimeout(fn, ms)
  }
}
const recomputeSoon = debounce(recompute, 120)

/** 覆盖式操作（恢复默认 / 导入配置）给一句说明，真正的回退交给撤销栈 */
function snapshot(what: string) {
  el.perf.textContent = `${what} · 点「撤销」可退回`
}

/** 还原一份历史快照：几何参数变了要重算，否则直接重绘 */
function restoreFromHistory(state: ReturnType<typeof capture>) {
  const geomChanged =
    JSON.stringify(st.cfg.geom) !== JSON.stringify(state.cfg.geom) ||
    JSON.stringify(st.cfg.group) !== JSON.stringify(state.cfg.group)
  historyMuted = true
  applyState(state, st)
  savePal()
  save() // 还原也要落盘，免得刷新后回到撤销前的状态
  historyMuted = false
  buildPanel()
  applyTheme()
  if (geomChanged && st.source === 'model') recompute()
  else paint()
  syncHistoryButtons()
}

function doUndo() {
  const state = history.undo()
  if (!state) return
  restoreFromHistory(state)
  el.perf.textContent = `已撤销 · 还可撤销 ${history.pastCount()} 步`
}

function doRedo() {
  const state = history.redo()
  if (!state) return
  restoreFromHistory(state)
  el.perf.textContent = `已重做 · 还可重做 ${history.futureCount()} 步`
}

el.undoBtn.addEventListener('click', doUndo)
el.redoBtn.addEventListener('click', doRedo)

/** 切到某一套：各套的改动各存各的，所以切换是无损的，不用快照 */
function useP(name: string) {
  st.cfg.palette = name
  st.cfg.theme = palTheme(name)
  save()
  buildPanel()
  applyTheme()
  el.perf.textContent = `当前配色：「${name}」· 在这里改颜色就是改这一套`
}

/**
 * 产物模式下把一段面板置灰：这些参数只有「从模型重跑」才有意义，
 * 留着能点但点了没反应，比灰掉更难受。
 */
function lockFromModel(box: HTMLElement, why: string) {
  if (st.source !== 'artifact') return
  for (const node of box.querySelectorAll('input, select, button')) {
    ;(node as HTMLInputElement).disabled = true
  }
  const tip = document.createElement('p')
  tip.className = 'hint'
  tip.textContent = why
  box.append(tip)
}

function buildPanel() {
  // 面板很长，重建时把滚动位置留住 —— 否则勾一个开关就弹回顶部
  const keep = el.panel.scrollTop
  el.panel.textContent = ''

  const geom = section('几何')
  numField(geom, '朝上面阈值', 'geom', 'nzMin', 0.01, LIMITS.nzMin, recomputeSoon)
  numField(geom, '焊接精度 mm', 'geom', 'weld', 0.001, LIMITS.weld, recomputeSoon)
  numField(geom, '简化容差 mm', 'geom', 'tol', 0.005, LIMITS.tol, recomputeSoon)
  numField(geom, '丢弃小环 mm²', 'geom', 'minLoopArea', 0.05, LIMITS.minLoopArea, recomputeSoon)
  numField(geom, '分层桶高 mm', 'geom', 'zBucket', 0.01, LIMITS.zBucket, recomputeSoon)
  numField(geom, '小数位', 'geom', 'decimals', 1, LIMITS.decimals, recomputeSoon)
  numField(geom, '同高容差 mm', 'geom', 'flatTol', 0.005, LIMITS.flatTol, recomputeSoon)
  checkField(
    geom,
    '斜面用三角面填充（几何精确、点多）',
    () => st.cfg.geom.triFallback,
    (v) => {
      st.cfg.geom.triFallback = v
      recompute()
    },
  )
  checkField(
    geom,
    '岔口按经典面遍历（默认最顺时针）',
    () => st.cfg.geom.walk === 'ccw',
    (v) => {
      st.cfg.geom.walk = v ? 'ccw' : 'cw'
      recompute()
    },
  )
  checkField(
    geom,
    '按 Z 分层求环（共面干扰时打开）',
    () => st.cfg.geom.byZ,
    (v) => {
      st.cfg.geom.byZ = v
      recompute()
    },
  )

  const group = section('分组与编号')
  numField(group, '尺寸聚类容差', 'group', 'padSizeTol', 0.05, LIMITS.padSizeTol, reclassify)
  numField(group, '最小重复次数', 'group', 'padMinCount', 1, LIMITS.padMinCount, reclassify)
  numField(group, '刻度块最小边', 'group', 'padMinSize', 0.5, LIMITS.padMinSize, reclassify)
  numField(group, '细线长宽比', 'group', 'markRatio', 0.5, LIMITS.markRatio, reclassify)
  numField(group, '刻字尺寸上限', 'group', 'glyphMax', 0.5, LIMITS.glyphMax, reclassify)
  numField(group, '编号起值', 'group', 'valueFrom', 0.1, [-100, 100], reclassify)
  numField(group, '编号步长', 'group', 'valueStep', 0.05, [-10, 10], reclassify)
  numField(group, '编号小数位', 'group', 'valueDecimals', 1, [0, 4], reclassify)
  checkField(
    group,
    '编号按 Y 排序（默认按 X）',
    () => st.cfg.group.order === 'y',
    (v) => {
      st.cfg.group.order = v ? 'y' : 'x'
      reclassify()
    },
  )
  lockFromModel(geom, '这块板是从产物打开的：几何要改请用上面「选择模型」重跑一遍')
  lockFromModel(group, '角色与刻度值以产物为准；只想重排编号用左边「按 X 重新编号」')


  const text = section('文本（刻字换真字）')
  numField(text, '粗成行间隙', 'text', 'lineGap', 0.5, LIMITS.lineGap, rerunText)
  numField(text, '断句间隙', 'text', 'charGap', 0.05, LIMITS.charGap, rerunText)
  numField(text, '跨行重叠比', 'text', 'overlap', 0.05, LIMITS.overlap, rerunText)
  numField(text, '字号系数', 'text', 'sizeFactor', 0.02, LIMITS.sizeFactor, rerunText)
  numField(text, '基线微调 mm', 'text', 'baselineNudge', 0.05, LIMITS.baselineNudge, paint)
  numField(text, '符号尺寸上限', 'text', 'symbolMax', 0.5, LIMITS.symbolMax, rerunText)
  numField(text, '字重', 'text', 'fontWeight', 100, [100, 900], paint)

  const fontRow = document.createElement('label')
  fontRow.className = 'field wide'
  fontRow.innerHTML = '<span>字体栈</span>'
  const fontIn = document.createElement('input')
  fontIn.type = 'text'
  fontIn.value = st.cfg.text.fontFamily
  fontIn.addEventListener('change', () => {
    st.cfg.text.fontFamily = fontIn.value
    save()
    paint()
  })
  fontRow.append(fontIn)
  text.append(fontRow)

  checkField(
    text,
    '自动把刻字聚成文本行',
    () => st.cfg.text.autoRuns,
    (v) => {
      st.cfg.text.autoRuns = v
      rerunText()
    },
  )
  checkField(
    text,
    '对照刻字轮廓（核对字号与基线）',
    () => st.cfg.text.ghost,
    (v) => {
      st.cfg.text.ghost = v
      paint()
    },
  )
  for (const [label, mode] of [
    ['行宽用 textLength 顶满', 'textLength'],
    ['行宽用字距顶满', 'letterSpacing'],
  ] as [string, Config['text']['letterFit']][]) {
    checkField(
      text,
      label,
      () => st.cfg.text.letterFit === mode,
      (v) => {
        st.cfg.text.letterFit = v ? mode : 'none'
        paint()
      },
    )
  }

  if (st.source === 'artifact') {
    const tip = document.createElement('p')
    tip.className = 'hint'
    tip.textContent =
      '产物模式：文案已是真字，聚类不会重跑（原刻字折线不在产物里，清空也回不去），字号 / 字距 / 字体仍可调'
    text.append(tip)
  }

  const hit = section('点击')
  for (const role of ['plate', 'pad', 'mark', 'glyph'] as Role[]) {
    checkField(
      hit,
      `${ROLE_CN[role]}可点`,
      () => st.cfg.hit.clickableRoles.includes(role),
      (v) => {
        const set = new Set(st.cfg.hit.clickableRoles)
        if (v) set.add(role)
        else set.delete(role)
        st.cfg.hit.clickableRoles = [...set]
        paint()
      },
    )
  }
  checkField(
    hit,
    '多选',
    () => st.cfg.hit.selectMode === 'multi',
    (v) => {
      st.cfg.hit.selectMode = v ? 'multi' : 'single'
    },
  )
  checkField(
    hit,
    '用矩形热区（细线更好点）',
    () => st.cfg.hit.hitShape === 'rect',
    (v) => {
      st.cfg.hit.hitShape = v ? 'rect' : 'path'
      paint()
    },
  )
  checkField(
    hit,
    '显示热区框（只为核对，导出物里不上色）',
    () => st.cfg.hit.showHit,
    (v) => {
      st.cfg.hit.showHit = v
      paint()
    },
  )
  const hitGrow = document.createElement('label')
  hitGrow.className = 'field'
  hitGrow.innerHTML = '<span>热区外扩 mm</span>'
  const grow = document.createElement('input')
  grow.type = 'range'
  grow.min = String(LIMITS.hitGrow[0])
  grow.max = String(LIMITS.hitGrow[1])
  grow.step = '0.1'
  grow.value = String(st.cfg.hit.hitGrow)
  syncRange(grow)
  const growNum = document.createElement('input')
  growNum.type = 'number'
  growNum.step = '0.1'
  growNum.value = String(st.cfg.hit.hitGrow)
  const pushGrow = (v: number) => {
    st.cfg.hit.hitGrow = clamp(v, LIMITS.hitGrow[0], LIMITS.hitGrow[1])
    grow.value = String(st.cfg.hit.hitGrow)
    syncRange(grow)
    growNum.value = String(st.cfg.hit.hitGrow)
    save('hit:hitGrow')
    paint()
  }
  grow.addEventListener('input', () => pushGrow(Number(grow.value)))
  growNum.addEventListener('change', () => pushGrow(Number(growNum.value)))
  hitGrow.append(grow, growNum)
  hit.append(hitGrow)

  const theme = section('配色')
  const presets = document.createElement('div')
  presets.className = 'listTools'
  const mkBtn = (label: string, onClick: () => void) => {
    const b = document.createElement('button')
    b.type = 'button'
    b.className = 'btn tiny'
    b.textContent = label
    b.addEventListener('click', onClick)
    presets.append(b)
    return b
  }

  const active = st.cfg.palette ?? DEF_PAL
  // 主软件同款分段胶囊：四套里点一下切到那一套，各套改动各存各的
  const palSeg = document.createElement('div')
  palSeg.className = 'seg'
  palSeg.setAttribute('role', 'group')
  palSeg.setAttribute('aria-label', '配色')
  for (const name of PALETTE_NAMES) {
    const b = document.createElement('button')
    b.type = 'button'
    b.className = 'segBtn'
    b.textContent = name
    b.setAttribute('aria-pressed', String(name === active))
    const touched = st.pal[name] && Object.keys(st.pal[name]).length > 0
    b.title = touched ? `${name}（已按你的改动保存）` : name
    b.addEventListener('click', () => useP(name))
    palSeg.append(b)
  }
  presets.append(palSeg)

  mkBtn('恢复这一套', () => {
    snapshot(`已把「${active}」恢复成默认`)
    delete st.pal[active]
    savePal()
    useP(isKnownPalette(active) ? active : DEF_PAL)
  }).title = '只清掉当前这一套的手工改动，其它套不受影响'

  theme.append(presets)

  const ctx = document.createElement('p')
  ctx.id = 'paletteContext'
  ctx.className = 'paletteContext'
  theme.append(ctx)

  const COLORS: [string, string][] = [
    ['背景', 'bg'],
    ['底板填充', 'plateFill'],
    ['底板描边', 'plateStroke'],
    ['刻度块填充', 'padFill'],
    ['刻度块描边', 'padStroke'],
    ['细线填充', 'markFill'],
    ['细线描边', 'markStroke'],
    ['X 轴填充', 'xFill'],
    ['X 轴描边', 'xStroke'],
    ['X 轴选中', 'xSel'],
    ['Y 轴填充', 'yFill'],
    ['Y 轴描边', 'yStroke'],
    ['Y 轴选中', 'ySel'],
    ['连接条填充', 'barFill'],
    ['连接条描边', 'barStroke'],
    ['刻字填充', 'glyphFill'],
    ['刻字描边', 'glyphStroke'],
    ['选中填充', 'selFill'],
    ['选中描边', 'selStroke'],
  ]
  for (const [label, key] of COLORS) {
    colorField(theme, label, key)
  }

  const widths = section('描边宽度')
  for (const [label, key] of [
    ['底板', 'plateWidth'],
    ['刻度块', 'padWidth'],
    ['细线 / X / Y', 'markWidth'],
    ['连接条', 'barWidth'],
    ['刻字', 'glyphWidth'],
    ['选中', 'selWidth'],
  ] as [string, string][]) {
    const wrap = document.createElement('label')
    wrap.className = 'field'
    wrap.dataset.widthKey = key
    wrap.innerHTML = `<span>${label}</span>`
    const t = st.cfg.theme as unknown as Record<string, number>
    const r = document.createElement('input')
    r.type = 'range'
    r.min = String(LIMITS.width[0])
    r.max = String(LIMITS.width[1])
    r.step = '0.02'
    r.value = String(t[key])
    syncRange(r)
    const n = document.createElement('input')
    n.type = 'number'
    n.step = '0.02'
    n.value = String(t[key])
    const push = (v: number) => {
      t[key] = clamp(v, LIMITS.width[0], LIMITS.width[1])
      r.value = String(t[key])
      syncRange(r)
      n.value = String(t[key])
      writeThrough()
      save(`width:${st.cfg.palette ?? DEF_PAL}.${key}`)
      applyTheme()
    }
    r.addEventListener('input', () => push(Number(r.value)))
    n.addEventListener('change', () => push(Number(n.value)))
    wrap.append(r, n)
    widths.append(wrap)
  }

  const misc = section('其他')
  const reset = document.createElement('button')
  reset.type = 'button'
  reset.className = 'btn tiny'
  reset.textContent = '恢复默认参数'
  reset.addEventListener('click', () => {
    snapshot('已恢复默认参数')
    st.cfg = structuredClone(DEFAULTS)
    st.pal = {} // 各套的手工改动一起清，撤销能把两者一起拿回来
    savePal()
    save()
    buildPanel()
    applyTheme()
    recompute()
  })
  misc.append(reset)
  el.panel.scrollTop = keep
}

/* ---------- 导出 ---------- */

function download(name: string, text: string) {
  const url = URL.createObjectURL(new Blob([text], { type: 'text/plain;charset=utf-8' }))
  const a = document.createElement('a')
  a.href = url
  a.download = name
  a.click()
  URL.revokeObjectURL(url)
  void navigator.clipboard?.writeText(text).catch(() => {})
  el.perf.textContent = `已导出 ${name} · ${(text.length / 1024).toFixed(1)} KB（同时复制到剪贴板）`
}

const guard = (fn: (doc: Doc) => void) => () => {
  if (!st.doc || pending) return
  fn(st.doc)
}

/* ---------- 保存改动清单模态框 ---------- */

/** 供导出 JSON / 剪贴板使用的结构化改动报告 */
function changeReport() {
  const changes = history.changes()
  return {
    model: st.model || '(未命名)',
    source: st.source,
    palette: st.cfg.palette ?? DEF_PAL,
    savedAt: new Date().toISOString(),
    changeCount: changes.length,
    changes,
  }
}

function closeSaveModal() {
  el.saveModal.hidden = true
}

el.saveState.addEventListener('click', () => {
  save()
  const report = changeReport()
  el.saveModalTitle.textContent = `已保存 · 本次改动 ${report.changeCount} 项`
  el.saveModalSummary.textContent = report.changeCount
    ? `板「${report.model}」相对打开时的净改动如下，可导出 JSON 或复制发给我核对；已存进浏览器本机，刷新自动恢复。`
    : `板「${report.model}」相对打开时没有改动，当前状态已存进浏览器本机。`
  el.saveModalList.textContent = ''
  if (report.changeCount === 0) {
    const empty = document.createElement('p')
    empty.className = 'modalEmpty'
    empty.textContent = '还没有改动任何角色、刻度值、文案、配色或参数。'
    el.saveModalList.append(empty)
  } else {
    for (const c of report.changes) {
      const row = document.createElement('div')
      row.className = 'modalRow'
      row.innerHTML =
        `<span class="mScope">${escHtml(c.scope)}</span>` +
        `<span class="mText">${escHtml(c.text)}</span>`
      el.saveModalList.append(row)
    }
  }
  el.saveModal.hidden = false
  el.perf.textContent = `已保存 · 改动 ${report.changeCount} 项（详见改动清单）`
})

const escHtml = (s: string) =>
  s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')

el.saveModalClose.addEventListener('click', closeSaveModal)
el.saveModalOk.addEventListener('click', closeSaveModal)
el.saveModal.addEventListener('click', (e) => {
  if (e.target === el.saveModal) closeSaveModal()
})

el.saveModalCopy.addEventListener('click', () => {
  const text = JSON.stringify(changeReport(), null, 2)
  const done = () => {
    el.saveModalCopy.textContent = '已复制 ✓'
    window.setTimeout(() => {
      el.saveModalCopy.textContent = '复制到剪贴板'
    }, 1500)
  }
  navigator.clipboard?.writeText(text).then(done).catch(() => {
    download(`${st.model || 'stl-svg'}.changes.json`, text)
  })
})

el.saveModalJson.addEventListener('click', () => {
  download(`${st.model || 'stl-svg'}.changes.json`, JSON.stringify(changeReport(), null, 2))
})

/**
 * 写回/导出给主软件用的配色：主软件 PageCalib 固定按「浅色 / 深色」取 THEMES，
 * 所以产物里这两个名字永远放软件色（按这块模型的 Z / XY 族），不能把工作台自用的
 * 浅色 / 深色（白底红选）写进去。
 */
function appExportTheme(model: string, dark: boolean): Config['theme'] {
  return palTheme(dark ? SOFT_DARK : SOFT_LIGHT, model)
}
function exportCfg(cfg: Config, model: string): Config {
  const dark = cfg.palette === SOFT_DARK || cfg.palette === '深色'
  const mapped = dark ? '深色' : '浅色'
  return { ...cfg, palette: mapped, theme: appExportTheme(model, dark) }
}
function exportThemes(model: string): Record<string, Config['theme']> {
  return { 浅色: appExportTheme(model, false), 深色: appExportTheme(model, true) }
}

/** 四份产物的文本：ZIP 与「写回项目」共用这一层，两条路吐出来的字节必须一样 */
function filesOf(doc: Doc, cfg: Config, model = st.model) {
  const ecfg = exportCfg(cfg, model)
  return {
    svg: emitSvg(doc, ecfg, exportThemes(model)),
    'hotspots.json': emitHotspots(doc, cfg),
    'generated.ts': emitTs(doc, ecfg, exportThemes(model)),
    'config.json': emitConfig({ ...cfg, palettes: st.pal }, doc),
  }
}

/** 一份模型的四件产物 + 一段统计，供打包与 README 共用 */
function bundleOf(name: string, buf: ArrayBuffer | null, cfg: Config, ready?: Doc) {
  // 产物模式没有 buf，用内存里这份 doc；有 buf 就按 cfg 重跑一遍，保证与参数一致
  const doc = ready ?? buildDoc((buf as ArrayBuffer).slice(0), name, cfg)
  if (!ready) {
    applyShapePatches(doc.shapes, cfg.shapes)
    renumber(doc.shapes, cfg.group)
  }
  const roles = new Map<Role, number>()
  for (const s of doc.shapes) roles.set(s.role, (roles.get(s.role) ?? 0) + 1)
  const texts = filesOf(doc, cfg, name)
  return {
    files: [
      { name: `${name}/${name}.svg`, text: texts.svg },
      { name: `${name}/${name}.hotspots.json`, text: texts['hotspots.json'] },
      { name: `${name}/${name}.generated.ts`, text: texts['generated.ts'] },
      { name: `${name}/${name}.config.json`, text: texts['config.json'] },
    ],
    lines: [
      `【${name}】`,
      `  viewBox ${doc.viewBox.join(' ')}（mm）· 面 ${doc.stats.triangles} · 图形 ${visible(doc).length} · 轮廓点 ${doc.stats.points}`,
      `  角色 ${[...roles].map(([r, n]) => `${ROLE_CN[r]} ${n}`).join(' · ')}`,
      `  可点角色 ${cfg.hit.clickableRoles.map((r) => ROLE_CN[r]).join(' / ')} · 热区 ${JSON.parse(emitHotspots(doc, cfg)).hotspots.length} 个`,
      doc.texts.length ? `  文本行 ${doc.texts.length}（待填 ${doc.stats.pending}）` : '  文本行：未启用',
    ],
  }
}

/** 一键导出：本次载入过的每个模型各一个子目录，外加一份总说明 */
el.exportZip.addEventListener(
  'click',
  guard(() => {
    // 当前模型的参数以内存里最新的为准
    if (st.model && st.buf) st.models.set(st.model, { buf: st.buf, cfg: st.cfg })

    const files: { name: string; text: string }[] = []
    const stats: string[] = []
    for (const [name, m] of st.models) {
      const b = bundleOf(name, m.buf, m.cfg)
      files.push(...b.files)
      stats.push(...b.lines, '')
    }
    // 从产物打开的板没有 buf，不在 st.models 里，单独并进来
    if (st.source === 'artifact' && st.doc) {
      const b = bundleOf(st.model, null, st.cfg, st.doc)
      files.push(...b.files)
      stats.push(...b.lines, '')
    }


    const themes = ['浅色', '深色']
    const readme = [
      `模型 ${st.models.size} 个 · 每个占一个子目录`,
      '',
      ...stats,
      `配色：当前「${st.cfg.palette ?? DEF_PAL}」· 共 ${themes.length} 套（${themes.join(' / ')}），每个 SVG 都内嵌了全部套`,
      '',
      '每个子目录里：',
      '  *.svg             独立可看的 SVG，颜色走 --calib-* 变量',
      '  *.hotspots.json   热区表（id / role / value / label / bbox / center）',
      '  *.generated.ts    应用直接 import：PATHS / TEXTS / HOTSPOTS / THEMES',
      '  *.config.json     这块板用的全部参数、文案与各套配色，导回工作台即复现',
      '',
      '想直接改已经落地的板：工作台顶栏「打开正在用的板」，改完点「写回项目」，',
      'src/calib 与 public/calib 两处一起覆盖，不用再手拷（几何要改才需要重新选模型）。',
      '',
      '换配色的两种办法：',
      '  1) 改 SVG 根元素的 data-theme="套名"，全部套都已内嵌在 <style> 里',
      '  2) 从 generated.ts 的 THEMES 取那一套，把 --calib-* 灌到宿主元素的 style 上',
      '',
      '两块板的手工改动（角色 / 热区 / 刻度值 / 文案）各自独立，互不影响。',
    ].join('\n')

    const blob = zip([...files, { name: 'README.txt', text: `${readme}\n` }])
    const names = files.map((f) => f.name.split('/')[0]).filter((n, i, a) => a.indexOf(n) === i)
    const stamp = names.length > 1 ? 'calib-all' : `${names[0] ?? 'calib'}-calib`
    const url = URL.createObjectURL(blob)
    const a = document.createElement('a')
    a.href = url
    a.download = `${stamp}.zip`
    a.click()
    URL.revokeObjectURL(url)
    el.perf.textContent = `已导出 ${stamp}.zip · ${names.length} 个模型 / ${files.length + 1} 个文件 · ${(blob.size / 1024).toFixed(1)} KB`
  }),
)

/**
 * 写回项目：四份产物直接覆盖 src/calib 与 public/calib，改完刷新应用就看到。
 * 端点只在 dev 存在（tools/stl-svg/server/calibFs.ts），生产构建里没有这条路。
 */
async function writeBack() {
  if (!st.doc || pending) return
  const doc = st.doc
  if (!/^[a-z0-9][a-z0-9-]*$/.test(st.model)) {
    el.perf.textContent = `板名「${st.model}」不能直接写回：只收小写字母、数字与连字符`
    return
  }
  el.perf.textContent = `写回「${st.model}」…`
  try {
    const res = await fetch('/__calib/write', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ model: st.model, files: filesOf(doc, st.cfg) }),
    })
    const data = (await res.json()) as { ok?: boolean; wrote?: string[]; error?: string }
    if (!res.ok || !data.ok) {
      const half = data.wrote?.length ? ` · 已写：${data.wrote.join('、')}，其余没动，可用 git checkout 回滚` : ''
      throw new Error(`${data.error ?? res.statusText}${half}`)
    }
    el.perf.textContent = `已写回 ${data.wrote?.length ?? 0} 个文件 · ${data.wrote?.join('、') ?? ''} · 应用会自己刷新`
  } catch (err) {
    el.warn.hidden = false
    el.warn.textContent = `写回失败：${err instanceof Error ? err.message : String(err)}`
  }
}

el.writeBack.addEventListener('click', () => void writeBack())

el.exportSvg.addEventListener(
  'click',
  guard((doc) =>
    download(
      `${doc.model}.svg`,
      emitSvg(doc, exportCfg(st.cfg, doc.model), exportThemes(doc.model)),
    ),
  ),
)
el.exportJson.addEventListener(
  'click',
  guard((doc) => download(`${doc.model}.hotspots.json`, emitHotspots(doc, st.cfg))),
)
el.exportTs.addEventListener(
  'click',
  guard((doc) =>
    download(
      `${doc.model}.generated.ts`,
      emitTs(doc, exportCfg(st.cfg, doc.model), exportThemes(doc.model)),
    ),
  ),
)
el.exportCfg.addEventListener('click', () =>
  download(
    `${st.model || 'stl-svg'}.config.json`,
    emitConfig({ ...st.cfg, palettes: st.pal }, st.doc ?? undefined),
  ),
)

el.importCfg.addEventListener('change', async () => {
  const f = el.importCfg.files?.[0]
  if (!f) return
  try {
    snapshot('已导入配置')
    st.cfg = mergeConfig(DEFAULTS, JSON.parse(await f.text()))
    cleanTheme(st.cfg.theme)
    // 配置里带着各套配色就一起收下，但只认现在这四套名
    if (st.cfg.palettes) {
      st.pal = keepKnown(st.cfg.palettes)
      savePal()
    }
    if (!st.cfg.palette || !isKnownPalette(st.cfg.palette)) st.cfg.palette = DEF_PAL
    if (st.cfg.palette === SOFT_LIGHT || st.cfg.palette === SOFT_DARK) {
      st.cfg.theme = palTheme(st.cfg.palette, st.model)
    }
    save()
    buildPanel()
    applyTheme()
    recompute()
  } catch (err) {
    el.warn.hidden = false
    el.warn.textContent = `配置读不动：${err instanceof Error ? err.message : String(err)}`
  }
})

/* ---------- 启动 ---------- */

st.cfg.palette ??= DEF_PAL
st.cfg.theme = palTheme(st.cfg.palette, '')
resetHistory()
void fillLive()
buildPanel()
applyTheme()
paint()








