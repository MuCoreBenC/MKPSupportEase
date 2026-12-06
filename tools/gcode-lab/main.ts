/*
 * 试验台装配：拖入 → 切块 → 2D/3D → 逐条诊断。
 *
 * 两列口径别混：
 *   实际 = 产物里的 Z（`parse.ts` 读出来的 `level`）—— 内核真做的决定；
 *   预测 = `band.ts` 按当前「外几条 × 线距」算的 —— 只在这里存在。
 * 顶栏滑杆只重算预测，不重解析文件。
 */

import { unzipSync } from 'fflate'

import {
  findMetaName,
  findOriginalName,
  findTraceName,
  isOriginalName,
  pairsWith,
  pairsWithOriginal,
  pairsWithTrace,
  traceNameOf,
} from '../../src/app/glueLab/files'
import { EdgeField } from '../../src/app/glueLab/band'
import type { EdgeRule } from '../../src/app/glueLab/band'
import { PRINT_KINDS, countLevels, landedMoves, parseBlocksFromLines, parsePrintFromLines, shiftBlocks } from '../../src/app/glueLab/parse'
import type { BBox, LabBlock, LabMove, PrintKind, PrintModel } from '../../src/app/glueLab/parse'
import {
  groupOfSegments,
  groupSegmentsBySurface,
  groupSegmentsGlobal,
  parseGroupMarks,
  segmentInfos,
} from '../../src/app/glueLab/groups'
import type { GroupParseIssue, SegGroup, SegInfo, SurfaceBox } from '../../src/app/glueLab/groups'
import { alignLines } from '../../src/app/glueLab/diff'
import type { LineAlignment } from '../../src/app/glueLab/diff'
import { indexLines, splitLines } from '../../src/app/glueLab/lines'
import { buildImportCandidates } from '../../src/app/glueLab/importFiles'
import type { ImportCandidate, ImportRole } from '../../src/app/glueLab/importFiles'
import { boundsOfGlobalMoves, buildGlobalMoveIndex } from '../../src/app/glueLab/gcodeGeometry'
import type { GlobalMoveIndex } from '../../src/app/glueLab/gcodeGeometry'
import { resolveGeometryRefs } from '../../src/app/glueLab/geometryRefs'
import type { GeometryRefsResolution } from '../../src/app/glueLab/geometryRefs'
import type { GeometrySegment, HighlightGroups } from './highlight'
import { buildWorkbenchModel } from '../../src/app/glueLab/pipelineEvents'
import type { WorkbenchMode } from '../../src/app/glueLab/pipelineEvents'
import { parseTrace } from '../../src/app/glueLab/trace'
import type { TraceDocument, TraceRecord } from '../../src/app/glueLab/trace'
import type { LineIndex } from '../../src/app/glueLab/lines'
import {
  ZERO_OFFSETS,
  metaPathOf,
  originalPathOf,
  readEdgeLines,
  readGlueOffsets,
} from '../../src/app/glueLab/meta'
import type { GlueOffsets } from '../../src/app/glueLab/meta'
import { estimatePitch } from '../../src/app/glueLab/pitch'
import type { PitchEstimate } from '../../src/app/glueLab/pitch'
import { UNDER_KINDS, UNDER_MATERIAL_KINDS, buildUnder, layerIndexBelow, layerStrokes, minMarginOfMove } from '../../src/app/glueLab/under'
import type { UnderCoverage } from '../../src/app/glueLab/under'
import { CodePanel } from './code'
import type { CodeAction } from './code'
import { onThemeChange, palette } from './theme'
import { View2d } from './view2d'
import { ViewCube } from './viewcube'
import { View3d } from './view3d'
import { FlowView } from './view-flow'
import { PipelineView } from './view-pipeline'
import { WorkbenchView } from './view-workbench'
import { GROUP_COLORS, ViewLayer } from './view-layer'
import type { LayerColorMode } from './view-layer'

const $ = <T extends HTMLElement>(id: string): T => {
  const el = document.getElementById(id)
  if (!el) throw new Error(`缺元素 #${id}`)
  return el as T
}

const state = {
  fileName: '',
  blocks: [] as LabBlock[],
  index: 0,
  lines: 2,
  view: '2d' as '2d' | '3d' | 'layer' | 'flow',
  /** 右栏内核工作台开没开；中间舞台永远由 `view` 决定 */
  workbenchOpen: false,
  /** 当前事件里几何引用的解析结果 */
  wbResolution: null as GeometryRefsResolution | null,
  /** 当前聚焦的几何引用下标；切视口后要重新取景 */
  wbFocusIndex: -1,
  /** 产物全文的 G-code move 索引；不塞进涂胶块 */
  globalGeometry: null as GlobalMoveIndex | null,
  selected: null as number | null,
  field: null as EdgeField | null,
  pitch: { mm: 0.4, samples: 0, fallback: true } as PitchEstimate,
  mask: null as Uint8Array | null,
  predicted: new Uint8Array(0),
  /** 每块有没有窄面（后台扫，见 `scanNarrow`） */
  narrow: new Map<number, boolean>(),
  print: null as PrintModel | null,
  /** 产物原样的涂胶块（没做偏移平移） */
  rawBlocks: [] as LabBlock[],
  /** 笔尖位置（产物坐标减掉这次实际生效的 XY 偏移）：判「下方支撑」用这一份 */
  tipBlocks: [] as LabBlock[],
  /** 下方支撑余量的阈值（mm） */
  underMm: 0.5,
  /** 采信下方支撑判据：决定「建议」那一列 */
  trustUnder: false,
  /** 当前块的承托覆盖（上一层支撑）；`null` = 下方无支撑 */
  under: null as UnderCoverage | null,
  /** 每条移动的最小余量（mm，空走与无支撑是 NaN） */
  underMargin: new Float32Array(0),
  /** 每条移动的余量是否不足阈值（1 = 不足），画红点用 */
  underLow: new Uint8Array(0),
  /** 承托覆盖按层缓存：拖滑杆时不重铺 */
  underCache: new Map<number, UnderCoverage | null>(),
  /** 这次运行实际生效的偏移（读不到 meta 时全是 0） */
  actualOffsets: { ...ZERO_OFFSETS } as GlueOffsets,
  /** 有没有读到 meta：面归属要靠 meta 里的笔偏移把涂胶贴回模型 */
  hasMeta: false,
  /** 界面上填的偏移：与 `actualOffsets` 相等 = 照原样显示 */
  offsets: { ...ZERO_OFFSETS } as GlueOffsets,
  /** 层滑块指向第几层（`state.print.layers` 的下标） */
  layerIndex: 0,
  layerMode: 'all' as 'all' | 'current',
  /** 层视图的着色：原始路径块 / 内核分组 */
  layerColor: 'raw' as LayerColorMode,
  /** 层视图只在有涂胶的层之间跳 */
  glueOnly: false,
  /** 层视图里选中的段（块内下标）；与 `layerPickGroup` 二选一 */
  layerPick: null as number | null,
  /** 层视图里选中的整组（组下标）：点组头时整组一起亮 */
  layerPickGroup: null as number | null,
  /** 层视图可见的模型类别（与 3D 的「显示」面板共用同一份） */
  visibleKinds: new Set<PrintKind>(['outer', 'inner', 'fill', 'support', 'supportFace', 'ironing']),
  /** 分组规则：产物注释（默认）/ 按支撑面归属 / 全局聚类 */
  groupRule: 'annotation' as 'annotation' | 'surface' | 'global',
  /** 全局聚类的 bbox 间隙阈值（mm） */
  groupGap: 1,
  /** 每块的段，按 `LabBlock.index` 缓存 */
  segCache: new Map<number, SegInfo[]>(),
  /** 每块按「规则 + 间隙」缓存的组与段→组 */
  groupCache: new Map<string, { groups: SegGroup[]; groupOf: Int32Array; issues: GroupParseIssue[] }>(),
  /** 涂胶偏移卡开着没有（层视图强制收起，不看这一位） */
  offsetOpen: true,
  /** 正拖着缩放滑杆：这期间别让视图把值写回来 */
  zoomBusy: false,
  /** 产物全文（切好的行）：代码面板与逐行索引共用这一份 */
  textLines: [] as string[],
  lineIndex: null as LineIndex | null,
  /** 后处理原件（`_original.gcode`）：没有就是空 */
  originalName: '',
  /** 过程 trace（`*_trace.jsonl`） */
  trace: null as TraceDocument | null,
  traceName: '',
  flowStage: 0,
  flowLayer: -1,
  flowTimer: null as number | null,
  originalLines: null as string[] | null,
  originalIndex: null as LineIndex | null,
  diff: null as LineAlignment | null,
}

const el = {
  drop: $('drop'),
  file: $('file'),
  fileImport: $('file-import'),
  fileImportList: $('file-import-list'),
  fileImportCount: $('file-import-count'),
  fileImportConfirm: $<HTMLButtonElement>('file-import-confirm'),
  fileImportCancel: $<HTMLButtonElement>('file-import-cancel'),
  fileImportClose: $<HTMLButtonElement>('file-import-close'),
  lines: $<HTMLInputElement>('lines'),
  linesVal: $('lines-val'),
  pitch: $('pitch'),
  lift: $('lift'),
  under: $<HTMLInputElement>('under'),
  underVal: $('under-val'),
  trust: $('trust'),
  exag: $<HTMLInputElement>('exag'),
  exagVal: $('exag-val'),
  view: $('view'),
  blocks: $('blocks'),
  blocksCount: $('blocks-count'),
  detail: $('detail'),
  detailTitle: $('detail-title'),
  detailSub: $('detail-sub'),
  faces: $('faces'),
  scale: $('scale'),
  badge: $('badge'),
  layers: $('layers'),
  layerOther: $('layer-other'),
  reset: $('reset'),
  explode: $('explode'),
  real: $('real'),
  object: $<HTMLSelectElement>('object'),
  offset: $('offset'),
  offtoggle: $('offtoggle'),
  offNote: $('off-note'),
  offX: $<HTMLInputElement>('off-x'),
  offY: $<HTMLInputElement>('off-y'),
  offTz: $<HTMLInputElement>('off-tz'),
  offGz: $<HTMLInputElement>('off-gz'),
  offZero: $('off-zero'),
  refit: $('refit'),
  ortho: $('ortho'),
  layermode: $('layermode'),
  side: $('side'),
  layer: $<HTMLInputElement>('layer'),
  layerVal: $('layer-val'),
  zoom: $<HTMLInputElement>('zoom'),
  zoomVal: $('zoom-val'),
  cube: $<HTMLCanvasElement>('cube'),
  c2d: $<HTMLCanvasElement>('c2d'),
  c3d: $<HTMLCanvasElement>('c3d'),
  clayer: $<HTMLCanvasElement>('clayer'),
  cz: $<HTMLCanvasElement>('cz'),
  busy: $('busy'),
  busyText: $('busy-text'),
  strip: $('strip'),
  stripTitle: $('strip-title'),
  code: $('code'),
  layerctl: $('layerctl'),
  lmode: $('lmode'),
  lrule: $('lrule'),
  lgap: $<HTMLInputElement>('lgap'),
  lgapWrap: $('lgapwrap'),
  lgapVal: $('lgap-val'),
  flow: $('flow'),
  flowStatus: $('flow-status'),
  flowPrev: $<HTMLButtonElement>('flow-prev'),
  flowPlay: $<HTMLButtonElement>('flow-play'),
  flowNext: $<HTMLButtonElement>('flow-next'),
  flowLayer: $<HTMLInputElement>('flow-layer'),
  flowLayerVal: $('flow-layer-val'),
  flowStages: $('flow-stages'),
  flowHunks: $('flow-hunks'),
  flowCanvas: $<HTMLCanvasElement>('flow-canvas'),
  flowOverview: $('flow-overview'),
  workbench: $('workbench'),
  wbLeft: $('wb-left'),
  wbRight: $('wb-right'),
  wbTimeline: $('wb-timeline'),
  wbStatus: $('wb-status'),
  wbPipeline: $('wb-pipeline'),
  wbClose: $<HTMLButtonElement>('wb-close'),
  llayer: $<HTMLInputElement>('llayer'),
  llayerVal: $('llayer-val'),
  lprev: $('lprev'),
  lnext: $('lnext'),
  lglue: $('lglue'),
  groups: $('groups'),
  groupsSum: $('groups-sum'),
  groupsList: $('groups-list'),
}

const view2d = new View2d(
  el.c2d,
  (mmPer100) => {
    el.scale.textContent = `100px = ${mmPer100.toFixed(1)}mm`
    /* 2D 的缩放滑杆跟着滚轮走（2D 那套是「以光标为锚点」的，这里只做回显） */
    if (!state.zoomBusy && state.view === '2d') {
      el.zoom.value = String(toSlider(100 / mmPer100, ZOOM_RANGE['2d']))
      /* 2D 的比例尺在右下角那块，这里不重复写数字 */
      el.zoomVal.textContent = ''
    }
  },
  (index) => selectMove(index, { center: false }),
)
const view3d = new View3d(el.c3d)
const viewLayer = new ViewLayer(
  el.clayer,
  () => {
    /* 层视图的比例尺画在画布右下角，这里不重复写 */
  },
  (index) => {
    state.layerPick = index
    renderGroups()
  },
)
const flowView = new FlowView(el.flowCanvas)
const pipelineView = new PipelineView(el.wbPipeline, (pass) => {
  const first = buildWorkbenchModel(state.trace).events.find((event) => event.pass === pass)
  if (first !== undefined) selectWorkbenchEvent(first.instanceKey)
})
let workbenchView: WorkbenchView

function movesInRange(range: { start: number; end: number }): number[] {
  const index = state.lineIndex
  if (index === null) return []
  const out: number[] = []
  for (let line = range.start - 1; line <= range.end - 1 && out.length < 5000; line += 1) {
    if (line < 0 || line >= index.moveOfLine.length) continue
    if (index.blockOfLine[line] !== state.index) continue
    const move = index.moveOfLine[line]
    if (move >= 0) out.push(move)
  }
  return out
}

function segsOfMoves(moves: readonly number[]): number[] {
  const block = state.blocks[state.index]
  if (block === undefined) return []
  const set = new Set(moves)
  return block.segments.flatMap((seg, i) => {
    for (let move = seg.first; move <= seg.last; move += 1) if (set.has(move)) return [i]
    return []
  })
}

function currentWorkbenchEvent() {
  const model = buildWorkbenchModel(state.trace)
  return model.byInstance.get(workbenchView.currentEventKey) ?? model.events[0] ?? null
}

/** 几何引用优先；全局 move 走绝对段，块内引用仍走原有下标 */
function applyGeometryHighlight(focusIndex = -1): void {
  const resolution = state.wbResolution
  const localFeature: number[] = []
  const localEdge: number[] = []
  const absoluteFeature: GeometrySegment[] = []
  const absoluteEdge: GeometrySegment[] = []
  for (const hit of resolution?.resolved ?? []) {
    const segment: GeometrySegment = hit.global === undefined
      ? { from: { ...hit.from, z: 0 }, to: { ...hit.to, z: 0 } }
      : { from: hit.global.from, to: hit.global.to }
    if (hit.global !== undefined) {
      absoluteFeature.push(segment)
      if (hit.index === focusIndex) absoluteEdge.push(segment)
    } else if (hit.blockIndex === state.index) {
      localFeature.push(hit.moveIndex)
      if (hit.index === focusIndex) localEdge.push(hit.moveIndex)
    }
  }

  const event = currentWorkbenchEvent()
  if (localFeature.length === 0 && absoluteFeature.length === 0 && event?.outputRange !== undefined) {
    localFeature.push(...movesInRange(event.outputRange))
  }

  const local: HighlightGroups = {
    feature: localFeature,
    ...(localEdge.length === 0 ? {} : { edge: localEdge }),
  }
  const absolute: HighlightGroups = {
    feature: absoluteFeature,
    ...(absoluteEdge.length === 0 ? {} : { edge: absoluteEdge }),
  }
  view2d.setHighlights(local)
  view3d.setHighlights(local)
  viewLayer.setHighlights({
    feature: segsOfMoves(localFeature),
    ...(localEdge.length === 0 ? {} : { edge: segsOfMoves(localEdge) }),
  })
  view2d.setAbsoluteHighlights(absolute)
  view3d.setAbsoluteHighlights(absolute)
  viewLayer.setAbsoluteHighlights(absolute)
}

function resolveCurrentEvent(focusIndex = -1): GeometryRefsResolution | null {
  const event = currentWorkbenchEvent()
  const resolution = event === null
    ? null
    : resolveGeometryRefs(
        event.geometryRefs,
        event.featureIds,
        state.blocks,
        state.lineIndex,
        state.globalGeometry,
      )
  state.wbResolution = resolution
  workbenchView.setResolution(resolution)
  applyGeometryHighlight(focusIndex)
  return resolution
}

function syncWorkbenchFromLine(line: number): void {
  const hit = buildWorkbenchModel(state.trace).events.find((event) => {
    const range = event.outputRange
    return range !== undefined && line + 1 >= range.start && line + 1 <= range.end
  })
  if (hit !== undefined && hit.instanceKey !== workbenchView.currentEventKey) {
    workbenchView.setEvent(hit.instanceKey)
    resolveCurrentEvent()
  }
}

function selectWorkbenchEvent(eventKey: string): void {
  workbenchView.setEvent(eventKey)
  const resolution = resolveCurrentEvent()
  const hit = resolution?.resolved[0]
  if (hit?.global !== undefined) {
    focusGeometryRef(hit.index)
    return
  }
  if (hit !== undefined && hit.blockIndex !== state.index) loadBlock(hit.blockIndex)
  else applyGeometryHighlight()
  if (hit !== undefined) selectMove(hit.moveIndex, { center: true })
}

/** Resolve → Navigate → Frame → Highlight → Inspect；全局 move 不借 blocks 承载 */
function focusGeometryRef(index: number): void {
  const hit = state.wbResolution?.resolved.find((r) => r.index === index)
  if (hit === undefined) return
  state.wbFocusIndex = index

  if (hit.global !== undefined) {
    if (hit.layerIndex !== undefined && hit.layerIndex >= 0 && hit.layerIndex !== state.layerIndex) {
      setLayer(hit.layerIndex)
    }
    if (hit.objectId !== undefined && hit.objectId > 0) {
      el.object.value = String(hit.objectId)
      view3d.setObjectFilter(hit.objectId)
    }
    const bounds = boundsOfGlobalMoves([hit.global])
    if (bounds !== null) {
      view2d.frameBounds(bounds)
      view3d.frameBounds(bounds, hit.global.from.z)
      viewLayer.frameBounds(bounds)
    }
    applyGeometryHighlight(index)
    return
  }

  if (hit.blockIndex !== state.index) loadBlock(hit.blockIndex)
  applyGeometryHighlight(index)
  selectMove(hit.moveIndex, { center: true })
}

function refreshWorkbench(): void {
  const model = buildWorkbenchModel(state.trace)
  pipelineView.setModel(model)
  workbenchView.setModel(model, state.trace)
  resolveCurrentEvent()
}

function setWorkbenchMode(mode: WorkbenchMode): void {
  el.workbench.querySelectorAll<HTMLElement>('[data-wb-mode]').forEach((b) => {
    b.classList.toggle('on', b.dataset.wbMode === mode)
  })
  workbenchView.setMode(mode)
}

function syncViewButtons(): void {
  el.view.querySelectorAll<HTMLButtonElement>('button').forEach((b) => {
    const on = b.dataset.view === 'workbench' ? state.workbenchOpen : b.dataset.view === state.view
    b.classList.toggle('on', on)
    b.setAttribute('aria-pressed', String(on))
  })
}

function syncRightPanel(): void {
  const wb = state.workbenchOpen
  const stageOnly = state.view === 'layer' || state.view === 'flow'
  el.faces.classList.toggle('hidden', wb || stageOnly)
  el.detail.classList.toggle('hidden', wb || stageOnly)
  el.code.classList.toggle('hidden', wb || stageOnly)
  el.groups.classList.toggle('hidden', wb || state.view !== 'layer')
  el.detailTitle.textContent = wb ? '内核工作台' : state.view === 'layer' ? '层分组' : '逐条诊断'
  if (wb) el.detailSub.textContent = ''
}

/** 内核面板只占右栏；中间舞台的 2D/3D/层视图不受影响 */
function toggleWorkbench(open: boolean): void {
  if (open && state.view === 'flow') applyView('2d')
  state.workbenchOpen = open
  el.workbench.classList.toggle('hidden', !open)
  syncViewButtons()
  syncRightPanel()
  if (open) {
    refreshWorkbench()
    requestAnimationFrame(() => workbenchView.render())
  }
}

workbenchView = new WorkbenchView(
  {
    root: el.workbench,
    left: el.wbLeft,
    right: el.wbRight,
    timeline: el.wbTimeline,
    status: el.wbStatus,
    pipeline: el.wbPipeline,
  },
  {
    onMode: (mode) => setWorkbenchMode(mode),
    onEvent: (eventKey) => selectWorkbenchEvent(eventKey),
    onGeometryRef: (eventKey, index) => {
      if (workbenchView.currentEventKey !== eventKey) selectWorkbenchEvent(eventKey)
      focusGeometryRef(index)
    },
  },
)
el.workbench.addEventListener('click', (e) => {
  const btn = (e.target as HTMLElement).closest<HTMLElement>('[data-wb-mode]')
  const mode = btn?.dataset.wbMode
  if (mode === 'pipeline' || mode === 'spatial' || mode === 'trace') setWorkbenchMode(mode)
})
el.wbClose.addEventListener('click', () => toggleWorkbench(false))
const viewCube = new ViewCube(el.cube)
viewCube.onPick = (dir) => view3d.setDirection(dir)
const code = new CodePanel(el.code)
code.onSelectLine = (line) => selectLine(line)
code.onHoverLine = (line) => hoverLine(line)
code.onAction = (action) => codeAction(action)
view2d.onHover = (index) => hoverMove(index)
/* 3D 的指到与点中走同一条路，不另开一套选中状态 */
view3d.onHover = (move) => hoverMove(move)
view3d.onPick = (move) => selectMove(move)

const rule = (): EdgeRule => ({ lines: state.lines, pitchMm: state.pitch.mm })

/**
 * 写「外几条」：状态、滑杆、显示值三处一起改。
 *
 * 导入与手拖共用这一处 —— 预测必须与产物同一套参数才有可比性，所以导入时
 * 先把滑杆改成 meta 里那次运行真正用的数（`readEdgeLines`），之后用户照样可以拖。
 */
function setEdgeLines(n: number): void {
  const min = Number(el.lines.min)
  const max = Number(el.lines.max)
  const lines = Math.max(min, Math.min(max, Math.round(n)))
  state.lines = lines
  el.lines.value = String(lines)
  el.linesVal.textContent = String(lines)
}

/** 底部台阶带：`renderStrip` 画一条就记一条，悬停 / 点击靠它反查移动 */
let stripHits: { x0: number; x1: number; mi: number }[] = []
const STRIP_GAP = 4

/** 先拖进来的 meta / 原件：等同名 gcode；分两次拖时靠它配对 */
let pendingMeta: { name: string; data: unknown } | null = null
let pendingOriginal: { name: string; text: string } | null = null
let pendingTrace: { name: string; text: string } | null = null
let importCandidates: ImportCandidate<File>[] = []
let groupChecks = new Map<string, HTMLInputElement>()
let rowChecks: HTMLInputElement[] = []

/** 一份后处理原件（分两次拖、zip 里、`?gcode=` 旁边取回来，都是这一形状） */
interface OriginalPiece {
  name: string
  text: string
}

/* ---------------- 文件 ---------------- */

function nextPaint(): Promise<void> {
  return new Promise((resolve) => requestAnimationFrame(() => setTimeout(resolve, 0)))
}

/**
 * 大文件解析前先把模态挂上去。
 *
 * 直接同步 parse 的话，浏览器一帧都拿不到 —— 转圈根本来不及画出来。
 * 让一帧再干活，至少用户看得见"在忙"；结束再让一帧，免得模态与结果同帧闪一下。
 */
async function loadText(
  name: string,
  text: string,
  meta?: unknown,
  original?: OriginalPiece,
  traceText?: string,
): Promise<void> {
  const began = performance.now()
  el.busyText.textContent = '解析中…'
  el.busy.classList.remove('hidden')
  await nextPaint()
  try {
    loadTextSync(name, text, meta, original, traceText)
  } finally {
    el.busyText.textContent = '完成'
    await nextPaint()
    /* 小文件解析不到一帧：让它至少挂 240ms，别闪一下就没了 */
    const left = 240 - (performance.now() - began)
    if (left > 0) await new Promise((resolve) => setTimeout(resolve, left))
    el.busy.classList.add('hidden')
  }
}

function loadTextSync(
  name: string,
  text: string,
  meta?: unknown,
  original?: OriginalPiece,
  traceText?: string,
): void {
  state.textLines = splitLines(text)
  state.globalGeometry = buildGlobalMoveIndex(state.textLines)
  const carriedTrace =
    traceText ??
    (pendingTrace !== null && pairsWithTrace(name, pendingTrace.name) ? pendingTrace.text : undefined)
  if (carriedTrace !== undefined && traceText === undefined) pendingTrace = null
  state.trace = carriedTrace === undefined ? null : parseTrace(carriedTrace)
  state.traceName = state.trace === null ? '' : traceNameOf(name)
  state.flowStage = 0
  state.flowLayer = -1
  stopFlowPlayback()
  state.rawBlocks = parseBlocksFromLines(state.textLines)
  state.lineIndex = indexLines(state.textLines, state.rawBlocks)
  state.hasMeta = meta !== undefined
  state.actualOffsets = (meta === undefined ? null : readGlueOffsets(meta)) ?? { ...ZERO_OFFSETS }
  /* 一开始按「真实生效的那一套」显示：偏移与产物里的一模一样 */
  state.offsets = { ...state.actualOffsets }
  /*
   * 「外几条」也按 meta 走：产物是几条就按几条判，不拿写死的 2 去比。
   * 读不到（没 meta / 旧产物没这个字段）就保持滑杆现状，并让人看得出来。
   */
  const edgeLines = meta === undefined ? null : readEdgeLines(meta)
  if (edgeLines !== null) setEdgeLines(edgeLines)
  refreshTipBlocks()
  fillOffsetInputs()
  el.offNote.textContent =
    meta === undefined
      ? '未读到 meta · 可再拖同名 meta'
      : edgeLines === null
        ? '已读 meta · 无「边缘带条数」'
        : '已读 meta'
  applyOffsetVisibility()
  layoutOverlays()
  const blocks = shiftBlocks(state.rawBlocks, offsetShift())
  state.fileName = name
  state.blocks = blocks
  state.index = 0
  state.selected = null
  state.segCache.clear()
  state.groupCache.clear()
  state.layerPick = null
  state.layerPickGroup = null
  /*
   * 原件：显式带来的优先；否则看之前是不是先拖了一份同名的。
   * 配不上就留在 pending 里等它的产物，别拿别的记录的原件来对比。
   */
  const explicit = original !== undefined && pairsWithOriginal(name, original.name) ? original : undefined
  const carried =
    explicit ??
    (pendingOriginal !== null && pairsWithOriginal(name, pendingOriginal.name) ? pendingOriginal : undefined)
  if (carried !== undefined) {
    pendingOriginal = null
    setOriginal(carried.name, carried.text)
  } else {
    clearOriginal()
  }
  refreshFileLabel()
  el.blocksCount.textContent = String(blocks.length)
  el.drop.classList.add('off')
  el.badge.textContent = '实际 = 产物里的 Z · 预测 = 试验台口径（只算涂胶线）'
  el.badge.title =
    '产物里的 Z 是当时那套参数做的决定；预测按顶栏「外几条 × 线距」现算，两者本来就可能不一样。'
  el.badge.classList.remove('hidden')
  renderBlocks()
  const print = parsePrintFromLines(state.textLines)
  state.print = print
  /* 认不出的 `; FEATURE:` 不给它单开一格，折进「其它」那张；一格都没有就不显示 */
  el.layerOther.classList.toggle('hidden', print.unknown.length === 0)
  /* 对象下拉：全部 + 每个 `label id`；只有 0 号（不属于任何模型的移动）时不显示 */
  const ids = print.objects.filter((o) => o.id !== 0)
  el.object.innerHTML = '<option value="">全部模型</option>'
  for (const obj of ids) {
    const opt = document.createElement('option')
    opt.value = String(obj.id)
    opt.textContent = `#${obj.id}`
    el.object.appendChild(opt)
  }
  el.object.disabled = ids.length < 2
  view3d.setObjectFilter(null)
  view3d.setPrint(print)
  view3d.setBlocks(blocks, 0)
  loadBlock(0, { refit: true })
  el.side.classList.remove('hidden')
  /* 默认停在最顶层：一开始就是「全看」，往下拖才切 */
  const top = Math.max(0, print.layers.length - 1)
  el.layer.max = String(top)
  el.layer.value = String(top)
  el.llayer.max = String(top)
  el.llayer.value = String(top)
  setLayer(top)
  if (state.view === 'layer') refreshLayerView(true)
  refreshWorkbench()
  scanNarrow()
}

function loadBlock(index: number, opts: { refit?: boolean; fromLayer?: boolean } = {}): void {
  const block = state.blocks[index]
  if (!block) return
  state.index = index
  /* 换块了：层视图里选中的段/组都是上一块的，作废 */
  state.layerPick = null
  state.layerPickGroup = null
  /* 从左边列表点进来的：层跟着这一块走；从层滑块来的就别再回写，否则会互相拽 */
  if (opts.fromLayer !== true) syncLayerFromBlock(index)
  state.selected = null
  /* 悬停是按移动下标记的：换块后旧下标指向别的线，三个地方一起清掉 */
  hoverIndex = null
  view2d.setHover(null)
  view3d.setHover(null)
  const landed = landedMoves(block)
  state.field = EdgeField.build(landed)
  state.pitch = estimatePitch(landed)
  el.pitch.textContent = state.pitch.fallback
    ? `${state.pitch.mm.toFixed(2)}mm 回落`
    : `${state.pitch.mm.toFixed(2)}mm 实测`
  el.lift.textContent = block.raisedZ === null ? '—' : `${block.liftMm.toFixed(2)}mm`
  refreshRule(opts.refit === true)
  view3d.select(index)
  el.c2d.classList.remove('fade-in')
  void el.c2d.offsetWidth
  el.c2d.classList.add('fade-in')
  renderBlocks()
  refreshWorkbench()
}

/** 笔尖位置的块：产物坐标减掉这次实际生效的 XY 偏移 —— 判下方支撑只认这一份 */
function refreshTipBlocks(): void {
  state.tipBlocks = shiftBlocks(state.rawBlocks, {
    dx: -state.actualOffsets.x,
    dy: -state.actualOffsets.y,
    dz: 0,
  })
  state.underCache.clear()
}

/**
 * 这一块的承托面（上一层支撑）与每条移动的余量。
 *
 * 取 `block.layerZ` 下面最近的一层：涂胶块写在层的开头，笔落下去时托着它的是上一层。
 * 换块 / 补 meta 时重算；拖阈值滑杆只重算 `underLow`，不动这里。
 */
function refreshUnder(block: LabBlock): void {
  const print = state.print
  const tip = state.tipBlocks[state.index]
  if (print === null || tip === undefined) {
    state.under = null
    state.underMargin = new Float32Array(0)
    return
  }
  const below = layerIndexBelow(print, blockLayer(block))
  let cov: UnderCoverage | null = null
  if (below >= 0) {
    const hit = state.underCache.get(below)
    if (hit !== undefined) cov = hit
    else {
      cov = buildUnder(
        layerStrokes(print, below, UNDER_KINDS),
        layerStrokes(print, below, UNDER_MATERIAL_KINDS),
        print.layers[below] as number,
      )
      state.underCache.set(below, cov)
    }
  }
  state.under = cov
  const margins = new Float32Array(tip.moves.length)
  tip.moves.forEach((m, i) => {
    const level = block.moves[i]?.level ?? 'up'
    margins[i] = cov === null || level === 'up' ? Number.NaN : minMarginOfMove(cov, m.from, m.to)
  })
  state.underMargin = margins
}

function refreshRule(refit = false): void {
  const block = state.blocks[state.index]
  if (!block) return
  const r = rule()
  state.mask = state.field ? state.field.bandMask(r) : null
  state.predicted = new Uint8Array(block.moves.length)
  block.moves.forEach((m, i) => {
    if (m.level === 'up' || !state.field) return
    state.predicted[i] = state.field.isEdge(m.from, r) ? 1 : 0
  })
  refreshUnder(block)
  const low = computeUnderLow(block)
  state.underLow = low
  view2d.setData(
    {
      block,
      field: state.field,
      rule: r,
      predicted: state.predicted,
      mask: state.mask,
      under: state.under === null ? null : { field: state.under.field, mask: state.under.mask },
      underLow: low,
    },
    refit,
  )
  /* 3D 与 2D 同一份预测、同一张带宽：红标与发光范围不许两边各算一套 */
  view3d.setPredicted(state.predicted)
  view3d.setBand(state.field, state.mask, `${state.index}:${r.lines}:${r.pitchMm}`, blockLayer(block))
  view2d.select(state.selected)
  renderFaces()
  renderDetail()
  renderStrip()
  renderCode()
}

/* ---------------- 原件与代码面板 ---------------- */

/** 原件到了：切行、建索引、与产物对齐。三者都只在这一刻算一次 */
function setOriginal(name: string, text: string): void {
  state.originalName = name
  state.originalLines = splitLines(text)
  state.originalIndex = indexLines(state.originalLines, [])
  state.diff = alignLines(state.originalLines, state.textLines)
}

function clearOriginal(): void {
  state.originalName = ''
  state.originalLines = null
  state.originalIndex = null
  state.diff = null
}

/** 后拖的原件：只补对比，不重开产物 */
function attachOriginal(piece: OriginalPiece): void {
  if (state.textLines.length === 0) return
  setOriginal(piece.name, piece.text)
  refreshFileLabel()
  renderCode()
}

/** 后到的 trace：只补流程视图，不重开产物 */
function attachTrace(name: string, text: string): void {
  if (state.textLines.length === 0) return
  state.trace = parseTrace(text)
  state.traceName = name
  state.flowStage = 0
  state.flowLayer = -1
  stopFlowPlayback()
  refreshWorkbench()
  if (state.view === 'flow') renderFlow()
}

function refreshFileLabel(): void {
  /* 头栏只有一行：差异条数塞进 tooltip，面板上「产物 / 原始」两个页签已经说明对上了 */
  el.file.textContent = `${state.fileName} · ${state.blocks.length} 块`
  const d = state.diff
  if (d === null) {
    el.file.title = '拖入同名 _original.gcode 可逐行对比'
    return
  }
  el.file.title = `原件已对齐 · 新增 ${d.stats.added} · 删除 ${d.stats.removed} · 改动 ${d.stats.changed}`
}

function renderCode(): void {
  const block = state.blocks[state.index]
  const index = state.lineIndex
  if (!block || index === null) {
    code.clear()
    return
  }
  code.setData({
    lines: state.textLines,
    index,
    blockIndex: state.index,
    block,
    move: state.selected,
    predicted: state.predicted,
    mismatch: mismatchCount(block),
    original: state.originalLines,
    originalIndex: state.originalIndex,
    diff: state.diff,
  })
}

/** 选中这个块里的某条移动：2D / 3D / 详情 / 色带 / 代码面板走同一条路 */
function selectMove(index: number | null, opts: { center?: boolean; at?: 'from' | 'to' | 'mid' } = {}): void {
  state.selected = index
  view2d.select(index)
  renderDetail()
  renderStrip()
  code.setMove(index)
  const pickedLine = state.blocks[state.index]?.moves[index ?? -1]?.line
  if (pickedLine !== undefined) syncWorkbenchFromLine(pickedLine)
  if (index === null || opts.center !== true) return
  const block = state.blocks[state.index]
  const m = block?.moves[index]
  if (!block || !m) return
  const at = opts.at ?? 'mid'
  const p =
    at === 'from' ? m.from : at === 'to' ? m.to : { x: (m.from.x + m.to.x) / 2, y: (m.from.y + m.to.y) / 2 }
  view2d.centerOn(p.x, p.y)
  view3d.focusMove(index, at)
}

/** 代码面板点了一行：是移动就选中并居中，注释行只停在那儿 */
function selectLine(line: number): void {
  const index = state.lineIndex
  const block = state.blocks[state.index]
  if (!index || !block) return
  const move = index.blockOfLine[line] === state.index ? (index.moveOfLine[line] as number) : -1
  if (move >= 0) {
    selectMove(move, { center: true })
    return
  }
  syncWorkbenchFromLine(line)
  code.showLine(line)
}

/** 悬停一条移动：2D 与 3D 各描一道，代码面板高亮那一行 */
let hoverIndex: number | null = null
function hoverMove(move: number | null): void {
  if (move === hoverIndex) return
  hoverIndex = move
  view2d.setHover(move)
  view3d.setHover(move)
  code.setHoverMove(move)
}

/** 代码面板悬停一行：反查到移动再让图上高亮 */
function hoverLine(line: number | null): void {
  const index = state.lineIndex
  if (line === null || index === null) {
    hoverMove(null)
    return
  }
  const move = index.blockOfLine[line] === state.index ? (index.moveOfLine[line] as number) : -1
  hoverMove(move >= 0 ? move : null)
}

/** 落笔移动的序号表（空走不算），巡览只在这上面走 */
function landedIndices(): number[] {
  const block = state.blocks[state.index]
  if (!block) return []
  const out: number[] = []
  block.moves.forEach((m, i) => {
    if (m.level !== 'up') out.push(i)
  })
  return out
}

/** 从当前那条往前 / 往后挪一条落笔；没选就从第一 / 最后开始，绕回另一头 */
function stepMove(delta: 1 | -1): void {
  const landed = landedIndices()
  if (landed.length === 0) return
  const cur = state.selected === null ? -1 : landed.indexOf(state.selected)
  const next =
    cur < 0
      ? delta === 1
        ? 0
        : landed.length - 1
      : (cur + delta + landed.length) % landed.length
  selectMove(landed[next] as number, { center: true })
}

/** 下一处判定不一致（绕回）；没有就不动 */
function stepMismatch(): void {
  const block = state.blocks[state.index]
  if (!block) return
  const bad: number[] = []
  block.moves.forEach((m, i) => {
    if (m.level === 'up') return
    if ((state.predicted[i] === 1) !== (m.level === 'raised')) bad.push(i)
  })
  if (bad.length === 0) return
  const cur = state.selected === null ? -1 : bad.indexOf(state.selected)
  selectMove(bad[(cur + 1) % bad.length] as number, { center: true })
}

function codeAction(action: CodeAction): void {
  const block = state.blocks[state.index]
  if (!block) return
  if (action === 'prev') stepMove(-1)
  else if (action === 'next') stepMove(1)
  else if (action === 'start') {
    if (state.selected !== null) selectMove(state.selected, { center: true, at: 'from' })
  } else if (action === 'end') {
    if (state.selected !== null) selectMove(state.selected, { center: true, at: 'to' })
  } else if (action === 'mismatch') stepMismatch()
  else if (action === 'block-begin') code.showLine(block.beginLine)
  else if (action === 'block-end') code.showLine(block.endLine)
}

/* ---------------- 左栏 ---------------- */

function renderBlocks(): void {
  el.blocks.innerHTML = ''
  state.blocks.forEach((block, i) => {
    const counts = countLevels(block)
    const row = document.createElement('button')
    row.type = 'button'
    row.className = `block-row${i === state.index ? ' on' : ''}`
    const narrow = state.narrow.get(block.index) === true
    /*
     * 这里写**层高**（与层滑块同一个数），不是笔尖 Z：笔尖比层高多一个机械偏移，
     * 拿它当层号看会把「第一处涂胶」误读成 4.45mm 那一层。
     */
    const layerZ = blockLayer(block)
    row.title =
      block.normalZ === null
        ? ''
        : `笔尖 Z ${block.normalZ.toFixed(2)}${block.raisedZ === null ? '' : ` · 抬到 ${block.raisedZ.toFixed(2)}`}`
    row.innerHTML = `<span class="idx">#${i}</span>
      <span class="meta">Z ${layerZ.toFixed(2)} · ${counts.normal + counts.raised} 条 · 抬 ${counts.raised}</span>
      <span class="narrow" style="opacity:${narrow ? 0.9 : 0}"></span>`
    row.addEventListener('click', () => loadBlock(i))
    el.blocks.appendChild(row)
  })
}

/**
 * 后台逐块扫一遍「这一块有没有窄面」，把左栏那个红标点亮。
 *
 * 一次全算会卡半秒，所以按块让出主线程；算过的块记在 `state.narrow` 里，
 * 切块时不再重算。窄 = 短边小于 2.5mm —— 正是这次要抓的那一类。
 */
function scanNarrow(): void {
  state.narrow.clear()
  let i = 0
  const step = (): void => {
    const block = state.blocks[i]
    if (!block) return
    const field =
      i === state.index && state.field ? state.field : EdgeField.build(landedMoves(block))
    state.narrow.set(
      block.index,
      field !== null && field.faces.some((f) => f.id !== 0 && f.shortMm < 2.5),
    )
    const row = el.blocks.children[i] as HTMLElement | undefined
    const mark = row?.querySelector('.narrow')
    mark?.setAttribute('style', `opacity:${state.narrow.get(block.index) ? 0.9 : 0}`)
    i += 1
    setTimeout(step, 0)
  }
  setTimeout(step, 0)
}

/* ---------------- 右栏 ---------------- */

function renderFaces(): void {
  const block = state.blocks[state.index]
  if (!block || !state.field) {
    el.faces.innerHTML = ''
    return
  }
  const r = rule()
  const rows = state.field.faces
    .filter((f) => f.id !== 0)
    .map((f) => {
      const band = state.field?.bandMm(f.shortMm, r) ?? 0
      return `<div class="face-line${f.shortMm < 2.5 ? ' narrow' : ''}">
        <i class="dot"></i>
        <span class="short">#${f.id} ${f.shortMm.toFixed(2)}mm</span>
        <span class="band">带 ${band.toFixed(2)}mm</span>
      </div>`
    })
  el.faces.innerHTML = rows.join('') || '<div class="empty">这一块没有落笔面</div>'
}

function renderDetail(): void {
  /* 层视图是组清单；内核面板开着时右栏归工作台，逐条诊断不抢标题 */
  if (state.view === 'layer' || state.workbenchOpen) return
  const block = state.blocks[state.index]
  if (!block) {
    el.detailTitle.textContent = '逐条诊断'
    el.detailSub.textContent = ''
    el.detail.innerHTML = '<div class="empty">这一层还没涂胶，点左边任意一块看那一块的。</div>'
    return
  }
  const counts = countLevels(block)
  el.detailTitle.textContent = `逐条诊断 · #${state.index}`
  el.detailSub.textContent = `${block.segments.length} 段`
  const bad = mismatchCount(block)
  const under = underCounts(block)
  const underLine = !underOn()
    ? `下方余量 <b>判据关闭</b><br />`
    : under.none === counts.normal + counts.raised
      ? `下方支撑 <b>无</b><br />`
      : `下方余量够 <b>${under.ok}</b> 条 · 不足 ${under.low}${under.none > 0 ? ` · 无支撑 ${under.none}` : ''}<br />`
  let html = `<div class="summary">
    落笔 <b>${counts.normal + counts.raised}</b> 条（正常 ${counts.normal} · 抬 ${counts.raised}）<br />
    判定不一致 <b>${bad}</b> 条<br />
    ${underLine}
    ${block.note ? `<span style="color:#d29922">${block.note}</span>` : ''}
  </div>`

  const m = state.selected === null ? null : block.moves[state.selected]
  if (m && m.level !== 'up') {
    html += moveRows(m, state.selected as number)
  } else {
    html += '<div class="empty">点画面上任意一条涂胶线，看它那一条的判定。</div>'
  }
  el.detail.innerHTML = html
}

function mismatchCount(block: LabBlock): number {
  let n = 0
  block.moves.forEach((m, i) => {
    if (m.level === 'up') return
    if ((state.predicted[i] === 1) !== (m.level === 'raised')) n += 1
  })
  return n
}

/**
 * 下方余量判据参不参与。
 *
 * 阈值滑杆拖到 0 = **关掉这条减法**（回落到纯边缘带），不是「任何余量都算够」。
 * 按后者算的话 0 会让每条有支撑的线都判「够」，等于把边缘带整个废掉。
 */
function underOn(): boolean {
  return state.underMm > 0
}

/** 按当前阈值把「余量不足」标出来：红点、汇总、建议共用这一份 */
function computeUnderLow(block: LabBlock): Uint8Array {
  const low = new Uint8Array(block.moves.length)
  if (!underOn()) return low
  block.moves.forEach((m, i) => {
    if (m.level === 'up') return
    const margin = state.underMargin[i] as number
    low[i] = Number.isFinite(margin) && margin < state.underMm ? 1 : 0
  })
  return low
}

/** 这一块里余量够 / 不足 / 无支撑的落笔条数（判据与 `underLow` 同一套） */
function underCounts(block: LabBlock): { ok: number; low: number; none: number } {
  let ok = 0
  let low = 0
  let none = 0
  block.moves.forEach((m, i) => {
    if (m.level === 'up') return
    const margin = state.underMargin[i] as number
    if (!underOn() || !Number.isFinite(margin)) none += 1
    else if (margin >= state.underMm) ok += 1
    else low += 1
  })
  return { ok, low, none }
}

function moveRows(m: LabMove, index: number): string {
  const field = state.field
  const r = rule()
  const d = field ? field.edgeDistance(m.from) : 0
  const short = field ? field.faceShortMm(m.from) : 0
  const band = field ? field.bandMm(short, r) : 0
  const pred = state.predicted[index] === 1
  const actual = m.level === 'raised'
  const bad = pred !== actual
  const fmt = (n: number): string => n.toFixed(2)
  const margin = state.underMargin[index] as number
  const hasUnder = Number.isFinite(margin)
  const enough = underOn() && hasUnder && margin >= state.underMm
  /*
   * 建议只回答「按判据该不该抬」，**不看产物实际做了什么**。
   *
   * 以前这里回落到 `actual`，于是「建议」和「实际档」永远是同一个值，
   * 产物没抬时建议也跟着说「正常」—— 那一栏就失去了对照的意义。
   * 现在三档各有出处：不在带里 = 正常，带里且余量够 = 不必抬，带里但余量不足 = 抬起。
   */
  const suggest = !pred ? '正常' : state.trustUnder && enough ? '不必抬' : '抬起'
  const enoughTone = !underOn() ? 'muted' : enough ? '' : 'bad'
  return `<dl class="kv">
    <dt>行号</dt><dd>${m.line + 1}</dd>
    <dt>起点</dt><dd>${fmt(m.from.x)}, ${fmt(m.from.y)}</dd>
    <dt>终点</dt><dd>${fmt(m.to.x)}, ${fmt(m.to.y)}</dd>
    <dt>长度</dt><dd>${fmt(Math.hypot(m.to.x - m.from.x, m.to.y - m.from.y))}mm</dd>
    <dt>实际档</dt><dd class="${bad ? 'bad' : ''}">${actual ? '抬起' : '正常'}（Z ${m.z.toFixed(2)}）</dd>
    <dt>预测</dt><dd class="${bad ? 'bad' : ''}">${pred ? '边缘带' : '里面'}</dd>
    <dt>下方余量</dt><dd class="${hasUnder ? enoughTone : 'muted'}">${hasUnder ? `${fmt(margin)}mm` : '无支撑'}</dd>
    <dt>建议</dt><dd class="${suggest === '正常' ? '' : bad ? 'bad' : 'good'}">${suggest}</dd>
    <dt>距边界</dt><dd>${fmt(d)}mm</dd>
    <dt>面短边</dt><dd>#${field ? field.faceId(m.from) : 0} ${fmt(short)}mm</dd>
    <dt>带宽</dt><dd>${fmt(band)}mm</dd>
  </dl>`
}

/* ---------------- 底部 Z 阶梯 ---------------- */

function renderStrip(): void {
  const block = state.blocks[state.index]
  const canvas = el.cz
  const rect = canvas.getBoundingClientRect()
  const dpr = window.devicePixelRatio || 1
  const w = Math.max(1, rect.width)
  const h = Math.max(1, rect.height)
  canvas.width = Math.round(w * dpr)
  canvas.height = Math.round(h * dpr)
  const ctx = canvas.getContext('2d')
  if (!ctx) return
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0)
  ctx.clearRect(0, 0, w, h)
  stripHits = []
  if (!block) {
    el.stripTitle.textContent = '落笔档'
    return
  }

  const landed: number[] = []
  block.moves.forEach((m, i) => {
    if (m.level !== 'up') landed.push(i)
  })
  if (landed.length === 0) return

  const padL = 12
  const padR = 12
  const top = 14
  const bottom = h - 16
  const gaps = Math.max(0, block.segments.length - 1)
  const bw = (w - padL - padR - gaps * STRIP_GAP) / landed.length

  /* 两条档位基线 */
  ctx.strokeStyle = palette().grid
  ctx.lineWidth = 1
  ctx.beginPath()
  for (const y of [top, bottom]) {
    ctx.moveTo(padL, Math.round(y) + 0.5)
    ctx.lineTo(w - padR, Math.round(y) + 0.5)
  }
  ctx.stroke()

  /* 一段一块：浅底 + 细边 + 段号，移动之间不再糊成一条长带 */
  block.segments.forEach((seg, si) => {
    const idxs: number[] = []
    for (let mi = seg.first; mi <= seg.last; mi += 1) {
      if (block.moves[mi]?.level !== 'up') idxs.push(mi)
    }
    if (idxs.length === 0) return
    const before = landed.indexOf(idxs[0] as number)
    const x0 = padL + before * bw + si * STRIP_GAP
    const x1 = x0 + idxs.length * bw
    ctx.fillStyle = palette().bg2
    ctx.globalAlpha = 0.5
    ctx.fillRect(x0, top - 2, x1 - x0, bottom - top + 4)
    ctx.globalAlpha = 1
    ctx.strokeStyle = palette().line
    ctx.strokeRect(Math.round(x0) + 0.5, Math.round(top - 2) + 0.5, Math.round(x1 - x0), bottom - top + 3)
    if (x1 - x0 > 28) {
      ctx.fillStyle = palette().dim
      ctx.font = '9px ui-monospace, monospace'
      ctx.fillText(`#${si + 1}`, x0 + 3, top - 5)
    }
  })

  landed.forEach((mi, k) => {
    const m = block.moves[mi]
    const raised = m.level === 'raised'
    const pred = state.predicted[mi] === 1
    const bad = pred !== raised
    const seg = block.segments.findIndex((v) => mi >= v.first && mi <= v.last)
    const x = padL + k * bw + Math.max(0, seg) * STRIP_GAP
    const y = raised ? top : bottom - 10
    ctx.fillStyle = bad ? palette().red : raised ? palette().amber : palette().teal
    ctx.fillRect(x, y, Math.max(1, bw - 0.6), 10)
    if (mi === state.selected) {
      ctx.strokeStyle = palette().text
      ctx.lineWidth = 1
      ctx.strokeRect(Math.round(x) + 0.5, Math.round(y) + 0.5, Math.max(1, bw - 1), 9)
    }
    stripHits.push({ x0: x, x1: x + bw, mi })
  })

  ctx.fillStyle = palette().dim
  ctx.font = '10px ui-monospace, monospace'
  ctx.fillText('抬起', padL, top - 4)
  ctx.fillText('正常', padL, bottom + 12)
  el.stripTitle.textContent = `落笔档（${block.segments.length} 段 · 按移动顺序）`
}

/** 底部台阶带：悬停读行号，点击选中那一条 */
function stripHitAt(x: number): number | null {
  const hit = stripHits.find((h) => x >= h.x0 && x < h.x1)
  return hit ? hit.mi : null
}

el.cz.addEventListener('pointermove', (e) => {
  const rect = el.cz.getBoundingClientRect()
  const mi = stripHitAt(e.clientX - rect.left)
  const m = mi === null ? null : (state.blocks[state.index]?.moves[mi] ?? null)
  hoverMove(mi)
  if (m === null) {
    el.stripTitle.textContent = `落笔档（${state.blocks[state.index]?.segments.length ?? 0} 段 · 按移动顺序）`
    return
  }
  const pred = mi !== null && state.predicted[mi] === 1
  el.stripTitle.textContent = `行 ${m.line + 1} · ${m.level === 'raised' ? '抬起' : '正常'} · 判定${pred ? '边缘' : '内侧'}`
})

el.cz.addEventListener('pointerleave', () => {
  hoverMove(null)
  renderStrip()
})

el.cz.addEventListener('click', (e) => {
  const rect = el.cz.getBoundingClientRect()
  const mi = stripHitAt(e.clientX - rect.left)
  if (mi === null) return
  selectMove(mi)
})

/* ---------------- 事件 ---------------- */

el.lines.addEventListener('input', () => {
  setEdgeLines(Number(el.lines.value))
  refreshRule()
})

/* 下方余量的阈值：只换「够 / 不足」这一档，不重铺覆盖图 */
el.under.addEventListener('input', () => {
  state.underMm = Number(el.under.value) / 100
  el.underVal.textContent = state.underMm.toFixed(2)
  const block = state.blocks[state.index]
  if (!block) return
  state.underLow = computeUnderLow(block)
  view2d.setUnderLow(state.underLow)
  renderDetail()
})

/* 采信：决定「建议」那一列要不要听下方余量 */
el.trust.addEventListener('click', () => {
  state.trustUnder = !state.trustUnder
  el.trust.setAttribute('aria-pressed', state.trustUnder ? 'true' : 'false')
  renderDetail()
})

function setExag(n: number): void {
  el.exag.value = String(Math.round(n))
  el.exagVal.textContent = String(Math.round(n))
  view3d.setExaggeration(n)
}

el.exag.addEventListener('input', () => setExag(Number(el.exag.value)))

/* 真实高度：Z 倍数回 1:1，抬 0.5mm 就画 0.5mm */
el.real.addEventListener('click', () => {
  setExag(1)
  view3d.refit()
})

/* 爆炸动画每帧把当前倍数报回来，顶栏必须跟着走 */
view3d.onExaggeration = (z) => {
  el.exag.value = String(Math.round(z))
  el.exagVal.textContent = String(Math.round(z))
}

function syncZoomReadout(): void {
  /* 层视图没有缩放滑杆（滚轮直接改画布） */
  if (state.view === 'layer') return
  /* 两把尺子不是同一个量，切过去先把滑杆摆到当前视图的位置 */
  if (state.view === '3d') {
    const d = view3d.distance()
    el.zoom.value = String(toSlider(d, ZOOM_RANGE['3d']))
    el.zoomVal.textContent = d < 10 ? `视距 ${d.toFixed(2)}` : `视距 ${d.toFixed(0)}`
  } else {
    el.zoom.value = String(toSlider(view2d.scaleOf(), ZOOM_RANGE['2d']))
    el.zoomVal.textContent = ''
  }
}

/** 涂胶偏移卡的显隐：层视图强制收起，2D/3D 看用户按过的那个状态 */
function applyOffsetVisibility(): void {
  const shown = state.offsetOpen && state.view !== 'layer'
  el.offset.classList.toggle('hidden', !shown)
  el.offtoggle.setAttribute('aria-pressed', String(shown))
}

function applyView(next: '2d' | '3d' | 'layer' | 'flow'): void {
  state.view = next
  document.body.dataset.view = next
  syncViewButtons()
  el.c2d.classList.toggle('hidden', next !== '2d')
  el.clayer.classList.toggle('hidden', next !== 'layer')
  el.flow.classList.toggle('hidden', next !== 'flow')
  el.scale.classList.toggle('hidden', next !== '2d')
  /* 「显示」眼睛（模型类别）在 3D 与层视图都用 */
  el.layers.classList.toggle('hidden', next !== '3d' && next !== 'layer')
  el.cube.classList.toggle('hidden', next !== '3d')
  el.layerctl.classList.toggle('hidden', next !== 'layer')
  el.lgapWrap.classList.toggle('hidden', state.groupRule !== 'global')
  el.side.classList.toggle('hidden', next === 'layer' || next === 'flow')
  applyOffsetVisibility()
  el.strip.classList.toggle('hidden', next === 'layer' || next === 'flow')
  syncRightPanel()
  for (const node of document.querySelectorAll<HTMLElement>('[data-hide-in-layer]')) {
    node.classList.toggle('hidden', next === 'layer')
  }

  if (next === '3d') viewCube.resize()
  view3d.setVisible(next === '3d')
  if (next === '2d') view2d.resize()
  /* 从层视图回来：右栏与色带被跳过了，重新写一遍 */
  if (next !== 'layer' && next !== 'flow') {
    renderFaces()
    renderDetail()
    renderStrip()
  }
  if (next === 'flow') {
    view3d.setVisible(false)
    renderFlow()
    flowView.resize()
    return
  }
  if (next === 'layer') {
    viewLayer.resize()
    /*
     * 第一次切过来时如果当前层没有涂胶（默认停最顶层，指针常落在没有涂胶的地方），
     * 跳到最后一个涂胶块所在的那一层 —— 层视图是来看涂胶的，不是来看空层的。
     */
    const last = state.blocks[state.blocks.length - 1]
    if (last !== undefined && last.layerZ !== null && state.print !== null && blockAtLayer(state.layerIndex) === null) {
      const below = layerIndexBelow(state.print, last.layerZ)
      if (below >= 0 && below !== state.layerIndex) setLayer(below)
    }
    refreshLayerView(true)
    /* setData 会重新铺满整层：全局目标要再框一次，不能停在层 bbox */
    const active = state.wbResolution?.resolved.find((r) => r.index === state.wbFocusIndex)
    if (active?.global !== undefined) {
      const bounds = boundsOfGlobalMoves([active.global])
      if (bounds !== null) viewLayer.frameBounds(bounds)
    }
  }
  layoutOverlays()
  syncZoomReadout()
}

/**
 * 3D 的两块浮层摆哪：偏移卡让到「显示」面板右边一列；
 * 左下角再放不下视角立方体时，立方体也跟着让到偏移卡下面。
 *
 * 两张卡的高度都会变（`其它` 出现、meta 读没读到、窗口变矮），按当前矩形现算，不写死像素。
 */
function layoutOverlays(): void {
  const three = state.view === '3d' && !el.layers.classList.contains('hidden')
  if (!three) {
    el.offset.style.left = '10px'
    el.offset.style.top = 'auto'
    el.offset.style.bottom = '158px'
    el.cube.style.left = '10px'
    el.cube.style.top = 'auto'
    el.cube.style.bottom = '34px'
    return
  }
  const stage = el.layers.parentElement
  if (stage === null) return
  const sr = stage.getBoundingClientRect()
  const lr = el.layers.getBoundingClientRect()
  const left = Math.round(lr.right - sr.left + 8)
  const top = Math.round(lr.top - sr.top)
  el.offset.style.left = `${left}px`
  el.offset.style.top = `${top}px`
  el.offset.style.bottom = 'auto'

  /* 立方体 112 高、离底 34：左下角剩下的高度不够就搬到偏移卡下面 */
  const cubeTop = sr.height - 34 - 112
  const tight = cubeTop < lr.bottom - sr.top + 8
  if (tight) {
    const or = el.offset.getBoundingClientRect()
    el.cube.style.left = `${left}px`
    el.cube.style.top = `${Math.round(or.bottom - sr.top + 8)}px`
    el.cube.style.bottom = 'auto'
  } else {
    el.cube.style.left = '10px'
    el.cube.style.top = 'auto'
    el.cube.style.bottom = '34px'
  }
}

el.offtoggle.addEventListener('click', () => {
  state.offsetOpen = !state.offsetOpen
  applyOffsetVisibility()
  layoutOverlays()
})

el.flowPrev.addEventListener('click', () => {
  stopFlowPlayback()
  state.flowStage = Math.max(0, state.flowStage - 1)
  renderFlow()
})

el.flowNext.addEventListener('click', () => {
  stopFlowPlayback()
  const count = state.trace?.records.length ?? 0
  state.flowStage = Math.min(Math.max(0, count - 1), state.flowStage + 1)
  renderFlow()
})

el.flowPlay.addEventListener('click', () => {
  if (state.flowTimer !== null) {
    stopFlowPlayback()
    return
  }
  if ((state.trace?.records.length ?? 0) === 0) return
  el.flowPlay.setAttribute('aria-pressed', 'true')
  el.flowPlay.textContent = '暂停'
  state.flowTimer = window.setInterval(() => {
    const count = state.trace?.records.length ?? 0
    if (state.flowStage >= count - 1) {
      state.flowStage = 0
    } else {
      state.flowStage += 1
    }
    renderFlow()
  }, 900)
})

el.flowLayer.addEventListener('input', () => {
  state.flowLayer = Number(el.flowLayer.value)
  renderFlow()
})

window.addEventListener('resize', () => {
  if (state.view === 'flow') flowView.resize()
  if (state.workbenchOpen) workbenchView.render()
})


el.view.addEventListener('click', (e) => {
  const btn = (e.target as HTMLElement).closest('button')
  if (!btn) return
  if (btn.dataset.view === 'workbench') {
    toggleWorkbench(!state.workbenchOpen)
    return
  }
  const next =
    btn.dataset.view === '3d'
      ? '3d'
      : btn.dataset.view === 'layer'
        ? 'layer'
        : btn.dataset.view === 'flow'
          ? 'flow'
          : '2d'
  if (next === state.view) return
  /* 进出层视图直接换；不做 3D 伪顶视那套过渡 */
  if (next === 'layer' || next === 'flow' || state.view === 'layer' || state.view === 'flow') {
    applyView(next)
    return
  }
  if (next === '2d') {
    /*
     * 伪 2D：3D 先翻到与 2D 同朝向、同取景的顶视；末帧画完的那一帧直接切画布，
     * 不淡入淡出 —— 2D 第一帧接的就是 3D 最后一帧。
     */
    view3d.flyToTop(view2d.viewOf(), () => applyView('2d'))
    return
  }
  /*
   * 从 2D 回 3D：把 3D 摆出来后，立刻用**当前 2D 视图**摆成伪顶视，
   * 再从这个姿态飞回原机位。两步在同一个任务里，第一帧不会露出旧相机。
   */
  const view = view2d.viewOf()
  applyView('3d')
  view3d.flyFromTop(view, () => {})
  syncZoomReadout()
})

el.object.addEventListener('change', () => {
  const v = el.object.value
  view3d.setObjectFilter(v === '' ? null : Number(v))
  if (state.view === 'layer') refreshLayerView()
})

/* 「视角」= 当前视图的还原：2D 回到铺满那一块，3D 回到默认机位 */
el.reset.addEventListener('click', () => {
  if (state.view === '2d') view2d.fit()
  else view3d.resetView()
})

/* 「居中」= 只摆位置、不动缩放与朝向 */
el.refit.addEventListener('click', () => {
  if (state.view === '2d') view2d.recenter()
  else view3d.refit()
})

/* 爆炸图：一层一层沿 Z 拉开，镜头同时往后拉、往上抬 */
el.explode.addEventListener('click', () => {
  view3d.toggleExplode()
  el.explode.setAttribute('aria-pressed', view3d.isExploded() ? 'true' : 'false')
})

/* 透视 / 正交：钮上写的是**现在**是哪一档 */
el.ortho.addEventListener('click', () => {
  view3d.setOrtho(!view3d.isOrtho())
  el.ortho.textContent = view3d.isOrtho() ? '正交' : '透视'
})

/* ---- 涂胶偏移 ---- */

function offsetShift(): { dx: number; dy: number; dz: number } {
  return {
    dx: state.offsets.x - state.actualOffsets.x,
    dy: state.offsets.y - state.actualOffsets.y,
    dz: 0,
  }
}

/** 两个 Z 偏移各自与「实际」的差，加在一起交给 3D 抬高涂胶 */
function glueZDelta(): number {
  return (
    state.offsets.toolZ -
    state.actualOffsets.toolZ +
    (state.offsets.glueZ - state.actualOffsets.glueZ)
  )
}

function fillOffsetInputs(): void {
  el.offX.value = String(round2(state.offsets.x))
  el.offY.value = String(round2(state.offsets.y))
  el.offTz.value = String(round2(state.offsets.toolZ))
  el.offGz.value = String(round2(state.offsets.glueZ))
}

function round2(v: number): number {
  return Math.round(v * 100) / 100
}

function readOffsetInputs(): void {
  const num = (input: HTMLInputElement): number => {
    const v = Number(input.value)
    return Number.isFinite(v) ? v : 0
  }
  state.offsets = {
    x: num(el.offX),
    y: num(el.offY),
    toolZ: num(el.offTz),
    glueZ: num(el.offGz),
  }
}

/** 偏移改了：块整体平移（2D/3D 都吃这一份），Z 那两笔交给 3D */
function applyOffsets(): void {
  state.blocks = shiftBlocks(state.rawBlocks, offsetShift())
  view3d.setBlocks(state.blocks, state.index, false)
  view3d.setGlueZShift(glueZDelta())
  renderBlocks()
  loadBlock(state.index, { fromLayer: true })
}

for (const input of [el.offX, el.offY, el.offTz, el.offGz]) {
  input.addEventListener('input', () => {
    readOffsetInputs()
    applyOffsets()
  })
}

/*
 * 归零只回 X/Y：产物里的涂胶 Z 已经含着那两笔偏移，Z 再按 0 算就会沉到层下面。
 * 保留实际值的 Z 等于「回到这一层表面」；手动把 Z 填 0 仍然看得到下沉的对照。
 */
el.offZero.addEventListener('click', () => {
  state.offsets = { x: 0, y: 0, toolZ: state.actualOffsets.toolZ, glueZ: state.actualOffsets.glueZ }
  fillOffsetInputs()
  applyOffsets()
})

/* ---- 后到的 meta ---- */

/** 分两次拖：gcode 已打开，后来补上同名 meta */
function applyMeta(name: string, meta: unknown): void {
  const edgeLines = readEdgeLines(meta)
  if (edgeLines !== null) {
    setEdgeLines(edgeLines)
    refreshRule()
  }
  const offsets = readGlueOffsets(meta)
  if (offsets === null) {
    el.offNote.textContent = `${name} 里没有偏移`
    return
  }
  state.actualOffsets = { ...offsets }
  state.offsets = { ...offsets }
  refreshTipBlocks()
  fillOffsetInputs()
  el.offNote.textContent = edgeLines === null ? '已读 meta · 无「边缘带条数」' : '已读 meta'
  applyOffsets()
}

/** 从 zip 里读 gcode 与配对的 meta / 原件；没有 gcode 就返回 null */
async function readZip(
  file: File,
): Promise<{
  name: string
  text: string
  meta?: unknown
  original?: OriginalPiece
  traceText?: string
} | null> {
  const entries = unzipSync(new Uint8Array(await file.arrayBuffer()))
  const names = Object.keys(entries).filter((n) => !n.endsWith('/'))
  const gcodeName = names.find((n) => /\.gcode$/i.test(n) && !isOriginalName(n))
  if (gcodeName === undefined) return null
  const decoder = new TextDecoder()
  const text = decoder.decode(entries[gcodeName])
  const metaName = findMetaName(gcodeName, names)
  let meta: unknown
  if (metaName !== null) {
    try {
      meta = JSON.parse(decoder.decode(entries[metaName]))
    } catch {
      meta = undefined
    }
  }
  const originalName = findOriginalName(gcodeName, names)
  const original =
    originalName === null
      ? undefined
      : { name: originalName.split(/[\\/]/).pop() ?? originalName, text: decoder.decode(entries[originalName]) }
  const traceName = findTraceName(gcodeName, names)
  let traceText: string | undefined
  if (traceName !== null) traceText = decoder.decode(entries[traceName])
  return { name: gcodeName.split(/[\\/]/).pop() ?? gcodeName, text, meta, original, traceText }
}

async function readMeta(file: File): Promise<unknown> {
  try {
    return JSON.parse(await file.text()) as unknown
  } catch {
    return undefined
  }
}

const ROLE_LABEL: Record<ImportRole, string> = {
  product: '产物',
  original: '原始',
  meta: '元数据',
  trace: '过程记录',
  zip: '压缩包',
  other: '其他',
}

function importSizeText(bytes = 0): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`
}

function importTimeText(ms = 0): string {
  if (ms <= 0) return '—'
  return new Date(ms).toLocaleString('zh-CN', { hour12: false })
}

function syncImportChecks(): void {
  importCandidates.forEach((c, i) => {
    const check = rowChecks[i]
    if (check !== undefined) check.checked = c.checked
  })
  const groups = new Map<string, ImportCandidate<File>[]>()
  for (const c of importCandidates) {
    const list = groups.get(c.group) ?? []
    list.push(c)
    groups.set(c.group, list)
  }
  for (const [group, list] of groups) {
    const check = groupChecks.get(group)
    if (check === undefined) continue
    const n = list.filter((c) => c.checked).length
    check.checked = n === list.length
    check.indeterminate = n > 0 && n < list.length
  }
}

function updateImportCount(): void {
  const n = importCandidates.filter((c) => c.checked).length
  el.fileImportCount.textContent = `已选 ${n} / ${importCandidates.length}`
  el.fileImportConfirm.textContent = n === 0 ? '导入' : `导入 ${n} 个`
  el.fileImportConfirm.disabled = n === 0
  syncImportChecks()
}

function closeImportModal(): void {
  el.fileImport.classList.add('hidden')
  if (state.blocks.length === 0) el.drop.classList.remove('off')
}

function openImportModal(files: File[]): void {
  importCandidates = buildImportCandidates(files, state.fileName)
  el.fileImportList.innerHTML = ''
  groupChecks = new Map()
  rowChecks = []

  const groups = new Map<string, ImportCandidate<File>[]>()
  for (const candidate of importCandidates) {
    const list = groups.get(candidate.group) ?? []
    list.push(candidate)
    groups.set(candidate.group, list)
  }

  for (const [group, list] of groups) {
    const section = document.createElement('section')
    section.className = 'import-group'

    const head = document.createElement('label')
    head.className = 'import-group-head'
    const headCheck = document.createElement('input')
    headCheck.type = 'checkbox'
    headCheck.checked = list.every((c) => c.checked)
    headCheck.addEventListener('change', () => {
      for (const c of list) c.checked = headCheck.checked
      updateImportCount()
    })
    groupChecks.set(group, headCheck)
    const title = document.createElement('span')
    title.className = 'import-group-name'
    title.textContent = group
    title.title = group
    const meta = document.createElement('span')
    meta.className = 'import-group-meta'
    meta.textContent = `${list.length} 个文件 · ${importTimeText(list[0]?.groupTime ?? 0)}`
    head.append(headCheck, title, meta)
    section.appendChild(head)

    for (const candidate of list) {
      const row = document.createElement('div')
      row.className = 'import-row'
      const cell = document.createElement('div')
      cell.className = 'import-cell'

      const check = document.createElement('input')
      check.type = 'checkbox'
      check.checked = candidate.checked
      rowChecks.push(check)
      check.addEventListener('change', () => {
        candidate.checked = check.checked
        updateImportCount()
      })

      const name = document.createElement('span')
      name.className = 'import-name'
      name.textContent = candidate.name
      name.title = candidate.note === '' ? candidate.name : `${candidate.name} · ${candidate.note}`
      if (candidate.note !== '') {
        const note = document.createElement('span')
        note.className = 'import-note'
        note.textContent = candidate.note
        name.appendChild(note)
      }

      const role = document.createElement('span')
      role.className = 'import-role'
      role.textContent = ROLE_LABEL[candidate.role]
      const time = document.createElement('span')
      time.className = 'import-time'
      time.textContent = importTimeText(candidate.file.lastModified)
      const size = document.createElement('span')
      size.className = 'import-size'
      size.textContent = importSizeText(candidate.file.size)

      cell.append(check, name, role, time, size)
      row.appendChild(cell)
      section.appendChild(row)
    }
    el.fileImportList.appendChild(section)
  }
  updateImportCount()
  el.drop.classList.add('off')
  el.fileImport.classList.remove('hidden')
}

async function confirmImport(): Promise<void> {
  const picked = importCandidates.filter((c) => c.checked)
  if (picked.length === 0) return
  closeImportModal()

  const zip = picked.find((c) => c.role === 'zip')
  if (zip !== undefined) {
    const inside = await readZip(zip.file)
    if (inside === null) {
      el.offNote.textContent = 'zip 里没有 gcode'
      return
    }
    await loadText(inside.name, inside.text, inside.meta, inside.original, inside.traceText)
    return
  }

  const product = picked.find((c) => c.role === 'product')
  if (product !== undefined) {
    const metaFile =
      picked.find((c) => c.role === 'meta' && pairsWith(product.name, c.name)) ??
      picked.find((c) => c.role === 'meta')
    const originalFile =
      picked.find((c) => c.role === 'original' && pairsWithOriginal(product.name, c.name)) ??
      picked.find((c) => c.role === 'original')
    const traceFile =
      picked.find((c) => c.role === 'trace' && pairsWithTrace(product.name, c.name)) ??
      picked.find((c) => c.role === 'trace')

    let meta: unknown
    if (metaFile !== undefined) {
      meta = await readMeta(metaFile.file)
      pendingMeta = null
    } else if (pendingMeta !== null && pairsWith(product.name, pendingMeta.name)) {
      meta = pendingMeta.data
      pendingMeta = null
    }
    const original =
      originalFile === undefined ? undefined : { name: originalFile.name, text: await originalFile.file.text() }
    const traceText = traceFile === undefined ? undefined : await traceFile.file.text()
    if (traceFile !== undefined) pendingTrace = null
    await loadText(product.name, await product.file.text(), meta, original, traceText)
    return
  }

  /* 没有产物：逐项补到当前打开的那一份，或暂存等同名产物 */
  for (const c of picked) {
    if (c.role === 'trace') {
      const text = await c.file.text()
      if (state.textLines.length > 0) attachTrace(c.name, text)
      else {
        pendingTrace = { name: c.name, text }
        el.flowStatus.textContent = `已收 trace · 再打开同名产物（${c.name}）`
      }
    } else if (c.role === 'original') {
      const text = await c.file.text()
      if (state.textLines.length > 0 && pairsWithOriginal(state.fileName, c.name)) {
        attachOriginal({ name: c.name, text })
      } else {
        pendingOriginal = { name: c.name, text }
        el.file.textContent = `${c.name} · 等同名产物`
      }
    } else if (c.role === 'meta' || /\.json$/i.test(c.name)) {
      const meta = await readMeta(c.file)
      if (state.textLines.length > 0 && pairsWith(state.fileName, c.name)) applyMeta(c.name, meta)
      else {
        pendingMeta = { name: c.name, data: meta }
        el.offNote.textContent = '已收 meta · 再拖同名 gcode'
      }
    }
  }
}

el.fileImportConfirm.addEventListener('click', () => { void confirmImport() })
el.fileImportCancel.addEventListener('click', closeImportModal)
el.fileImportClose.addEventListener('click', closeImportModal)
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && !el.fileImport.classList.contains('hidden')) closeImportModal()
})

/* ---- 层滑块 ---- */

function blockLayer(block: LabBlock): number {
  return block.layerZ ?? block.normalZ ?? 0
}

/* ---- 层视图 ---- */

/**
 * 这一层的涂胶块：涂胶块写在层开头，笔落下去托着它的是**下面那一层**
 * （与 `refreshUnder` 同一口径）。
 */
function blockAtLayer(layerIndex: number): LabBlock | null {
  const print = state.print
  if (print === null) return null
  for (const block of state.blocks) {
    if (block.layerZ === null) continue
    if (layerIndexBelow(print, block.layerZ) === layerIndex) return block
  }
  return null
}

/**
 * 当前层每片支撑面的范围（按模型对象）。
 *
 * 先取 `supportFace` + `ironing`（涂胶真正落上去的那一面）；这一层两者都没有
 * 才退回 `support`。一片都没有 ⇒ 空数组，按面归属会把所有段标成面外。
 */
function surfaceBoxes(layerIndex: number): SurfaceBox[] {
  const print = state.print
  if (print === null || layerIndex < 0) return []
  /*
   * 模型是模型坐标，涂胶块是**喷嘴坐标**（产物里已经加过笔偏移）。
   * 偏移卡上那个值就是两者的差：`显示涂胶 = 模型 + offsets`。
   * 所以给模型 bbox 加上 offsets，两边就落在同一个坐标系里。
   */
  const ox = state.offsets.x
  const oy = state.offsets.y
  const out: SurfaceBox[] = []
  for (const obj of print.objects) {
    let b: BBox | null = null
    for (const kinds of [
      ['supportFace', 'ironing', 'support'] as const,
    ]) {
      for (const kind of kinds) {
        const arr = obj.kinds[kind]
        const from = (obj.bounds[kind][layerIndex] ?? 0) * 6
        const to = (obj.bounds[kind][layerIndex + 1] ?? 0) * 6
        for (let k = from; k < to; k += 6) {
          const x1 = arr[k] as number
          const y1 = arr[k + 1] as number
          const x2 = arr[k + 3] as number
          const y2 = arr[k + 4] as number
          if (!Number.isFinite(x1) || !Number.isFinite(y1)) continue
          if (b === null) {
            b = { minX: Math.min(x1, x2), minY: Math.min(y1, y2), maxX: Math.max(x1, x2), maxY: Math.max(y1, y2) }
          } else {
            b.minX = Math.min(b.minX, x1, x2)
            b.minY = Math.min(b.minY, y1, y2)
            b.maxX = Math.max(b.maxX, x1, x2)
            b.maxY = Math.max(b.maxY, y1, y2)
          }
        }
        /* supportFace / ironing 有就不用再退到支撑体 */
        if (b !== null) break
      }
      if (b !== null) break
    }
    if (b !== null) {
      out.push({
        id: obj.id,
        bbox: { minX: b.minX + ox, minY: b.minY + oy, maxX: b.maxX + ox, maxY: b.maxY + oy },
      })
    }
  }
  return out
}

/** 涂胶段从喷嘴坐标换回模型坐标：减去偏移卡上那个值（0 时原样返回） */
function shiftSegToModel(seg: SegInfo): SegInfo {
  const ox = -state.offsets.x
  const oy = -state.offsets.y
  if (Math.abs(ox) < 1e-9 && Math.abs(oy) < 1e-9) return seg
  return {
    ...seg,
    points: seg.points.map((p) => ({ x: p.x + ox, y: p.y + oy })),
    bbox: {
      minX: seg.bbox.minX + ox,
      minY: seg.bbox.minY + oy,
      maxX: seg.bbox.maxX + ox,
      maxY: seg.bbox.maxY + oy,
    },
  }
}

/** 一块的段 / 组 / 段→组；切层不重算，换规则或换文件才重算 */
function layerCacheOf(block: LabBlock): {
  segs: SegInfo[]
  groups: SegGroup[]
  groupOf: Int32Array
  issues: GroupParseIssue[]
} {
  let segs = state.segCache.get(block.index)
  if (segs === undefined) {
    segs = segmentInfos(block)
    state.segCache.set(block.index, segs)
  }
  /* 面归属看的是「这一层」，缓存键要把层带进来 */
  const key =
    state.groupRule === 'annotation'
      ? `${block.index}|annotation|${block.groupMarks.length}`
      : state.groupRule === 'surface'
        ? `${block.index}|surface|${state.layerIndex}`
        : `${block.index}|${state.groupRule}|${state.groupGap}`
  const hit = state.groupCache.get(key)
  if (hit !== undefined) return { segs, ...hit }
  /*
   * 面归属靠 meta 里的笔偏移把涂胶贴回模型；没有 meta 或这一层没有支撑面数据时
   * 退回全局聚类 —— 不许拿对不齐的坐标硬判「面外」。
   */
  const surfaces = state.groupRule === 'surface' && state.hasMeta ? surfaceBoxes(state.layerIndex) : []
  const parsed =
    state.groupRule === 'annotation'
      ? parseGroupMarks(segs, block.groupMarks)
      : { groups: [] as SegGroup[], issues: [] as GroupParseIssue[] }
  let groups: SegGroup[]
  if (state.groupRule === 'annotation' && parsed.groups.length > 0) {
    groups = parsed.groups
  } else if (state.groupRule === 'surface' && surfaces.length > 0) {
    groups = groupSegmentsBySurface(segs, surfaces)
  } else {
    groups = groupSegmentsGlobal(segs, { gapMm: state.groupGap })
  }
  const groupOf = groupOfSegments(groups, segs.length)
  const entry = { groups, groupOf, issues: parsed.issues }
  state.groupCache.set(key, entry)
  return { segs, ...entry }
}

function layerIndexOfSlider(): number {
  const layers = state.print?.layers ?? []
  if (layers.length === 0) return -1
  return Math.max(0, Math.min(state.layerIndex, layers.length - 1))
}

/** 把当前层交给层视图；refit = 换文件时重新铺满 */
function refreshLayerView(refit = false): void {
  if (state.view !== 'layer') return
  const print = state.print
  const layers = print?.layers ?? []
  const index = layerIndexOfSlider()
  const layerZ = index >= 0 ? (layers[index] as number) : 0
  const block = index >= 0 ? blockAtLayer(index) : null
  const entry = block === null ? null : layerCacheOf(block)
  const objectValue = el.object.value
  /*
   * 层视图里涂胶要贴回模型：产物是喷嘴坐标（已经加过笔偏移），减掉偏移卡上
   * 那个值就是模型坐标。只在展示时平移，缓存与分组仍按原坐标算。
   */
  const segs = entry === null ? [] : entry.segs.map(shiftSegToModel)

  if (state.layerPick !== null && (entry === null || state.layerPick >= entry.segs.length)) {
    state.layerPick = null
  }
  if (state.layerPickGroup !== null && (entry === null || state.layerPickGroup >= entry.groups.length)) {
    state.layerPickGroup = null
  }
  viewLayer.setData(
    {
      layerIndex: index,
      layerCount: layers.length,
      layerZ,
      print,
      objectFilter: objectValue === '' ? null : Number(objectValue),
      kinds: state.visibleKinds,
      segs,
      groups: entry?.groups ?? [],
      groupOf: entry?.groupOf ?? new Int32Array(0),
      mode: state.layerColor,
      hasBlock: block !== null,
    },
    refit,
  )
  if (state.layerPickGroup !== null) viewLayer.selectGroup(state.layerPickGroup)
  else viewLayer.select(state.layerPick)
  renderGroups()
  /* setData 换层会清高亮：同一事件的引用要立刻铺回这一层 */
  applyGeometryHighlight()
}

/** 流程回放：阶段列表 + 行级 hunk，点一步就停在这一步 */
function stopFlowPlayback(): void {
  if (state.flowTimer !== null) {
    window.clearInterval(state.flowTimer)
    state.flowTimer = null
  }
  el.flowPlay.setAttribute('aria-pressed', 'false')
  el.flowPlay.textContent = '播放'
}

function renderFlowOverview(record: TraceRecord, trace: TraceDocument): void {
  const before = record.beforeLines
  const after = record.afterLines
  const kept = Math.min(before, after)
  const removed = Math.max(0, before - after)
  const added = Math.max(0, after - before)
  const max = Math.max(trace.header.inputLines, before, after, 1)
  const widthOf = (n: number) => `${((n / max) * 100).toFixed(2)}%`

  el.flowOverview.innerHTML = ''
  const title = document.createElement('div')
  title.className = 'flow-overview-title'
  title.textContent = `行段：1–${before} → 1–${after} · ${record.name}`
  el.flowOverview.appendChild(title)

  const track = document.createElement('div')
  track.className = 'flow-overview-track'
  for (const [cls, n] of [['kept', kept], ['removed', removed], ['added', added]] as const) {
    if (n <= 0) continue
    const part = document.createElement('i')
    part.className = cls
    part.style.width = widthOf(n)
    track.appendChild(part)
  }
  el.flowOverview.appendChild(track)

  const layerIds = [...new Set(record.layers.map((l) => l.layerIndex))]
    .filter((n) => n >= 0)
    .sort((a, b) => a - b)
  const note = document.createElement('div')
  note.className = 'flow-overview-note'
  note.textContent = `保留 ${kept} 行 · 删除 ${removed} 行 · 新增 ${added} 行 · ${
    layerIds.length === 0 ? '这一阶段未记层号' : `层：${layerIds.map((n) => `第 ${n + 1} 层`).join(' · ')}`
  }`
  el.flowOverview.appendChild(note)
}

function renderFlow(): void {
  el.flowStages.innerHTML = ''
  el.flowHunks.innerHTML = ''
  el.flowOverview.innerHTML = ''
  const trace = state.trace
  if (trace === null || trace.records.length === 0) {
    el.flowStatus.textContent = trace === null ? '没有 process trace' : 'trace 里没有阶段记录'
    const empty = document.createElement('div')
    empty.className = 'flow-empty'
    empty.textContent =
      trace === null
        ? '拖入同名 *_trace.jsonl，或打开新内核跑出来的产物（归档里已有第四件套）。'
        : trace.issues.join('；')
    el.flowHunks.appendChild(empty)
    flowView.setHunk(null)
    return
  }

  if (state.flowStage >= trace.records.length) state.flowStage = trace.records.length - 1
  const layers = [...new Set(trace.records.flatMap((r) => r.layers.map((l) => l.layerIndex)))]
    .filter((n) => n >= 0)
    .sort((a, b) => a - b)
  const oldMax = el.flowLayer.max
  const oldVal = el.flowLayer.value
  el.flowLayer.min = '-1'
  el.flowLayer.max = String(Math.max(-1, layers.length - 1))
  if (oldMax !== el.flowLayer.max) el.flowLayer.value = '-1'
  else el.flowLayer.value = oldVal
  state.flowLayer = Math.min(Number(el.flowLayer.value), layers.length - 1)
  if (state.flowLayer < 0) state.flowLayer = -1
  updateFlowLayerLabel(layers)

  const selectedLayer = state.flowLayer >= 0 ? layers[state.flowLayer] : undefined
  trace.records.forEach((record, i) => {
    const btn = document.createElement('button')
    btn.type = 'button'
    btn.className = 'flow-stage' + (i === state.flowStage ? ' on' : '')
    const num = document.createElement('span')
    num.className = 'flow-stage-num'
    num.textContent = String(i + 1)
    const name = document.createElement('span')
    name.className = 'flow-stage-name'
    name.textContent = record.name
    const lines = document.createElement('span')
    lines.className = 'flow-stage-lines'
    lines.textContent = `1–${record.beforeLines} → 1–${record.afterLines}`
    btn.append(num, name, lines)
    btn.title = `${record.id} · 行 1–${record.beforeLines} → 1–${record.afterLines}`
    btn.addEventListener('click', () => {
      stopFlowPlayback()
      state.flowStage = i
      renderFlow()
    })
    el.flowStages.appendChild(btn)
  })

  const record = trace.records[state.flowStage]
  if (record === undefined) return
  renderFlowOverview(record, trace)
  const hunks = selectedLayer === undefined
    ? record.hunks
    : record.hunks.filter((h) => record.layers.some((l) => l.layerIndex === selectedLayer && l.afterStart <= h.afterStart && l.afterEnd >= h.afterEnd))
  el.flowStatus.textContent = `第 ${state.flowStage + 1}/${trace.records.length} 步 · ${record.name} · ${hunks.length} 处变更`
  if (hunks.length === 0) {
    const meta = document.createElement('div')
    meta.className = 'flow-hunk'
    const pairs = Object.entries(record.meta)
    const counts = pairs.length === 0 ? '' : ` · ${pairs.map(([k, v]) => `${k}: ${String(v)}`).join(' · ')}`
    meta.textContent = `行 1–${record.beforeLines} → 1–${record.afterLines} · 这一阶段只记了计数${counts}`
    el.flowHunks.appendChild(meta)
  }
  for (const hunk of hunks) {
    const box = document.createElement('div')
    box.className = 'flow-hunk'
    const head = document.createElement('div')
    head.className = 'flow-hunk-head'
    head.textContent = `行 ${hunk.beforeStart}–${hunk.beforeEnd} → 行 ${hunk.afterStart}–${hunk.afterEnd}${hunk.truncated ? ' · 截断' : ''}`
    box.appendChild(head)
    for (const line of hunk.before) {
      const node = document.createElement('div')
      node.className = 'flow-line before'
      node.textContent = `- ${line}`
      box.appendChild(node)
    }
    for (const line of hunk.after) {
      const node = document.createElement('div')
      node.className = 'flow-line after'
      node.textContent = `+ ${line}`
      box.appendChild(node)
    }
    box.addEventListener('click', () => flowView.setHunk(hunk))
    el.flowHunks.appendChild(box)
  }
  flowView.setHunk(hunks[0] ?? null)
}

function updateFlowLayerLabel(layers: number[]): void {
  const idx = state.flowLayer
  el.flowLayerVal.textContent = idx >= 0 ? `第 ${layers[idx] ?? idx} 层` : '全部'
}

/** 右栏：当前层的组清单（组 → 块），点组或点块都会在画布上选中 */
function renderGroups(): void {
  if (state.view !== 'layer') return
  el.groupsList.innerHTML = ''
  const index = layerIndexOfSlider()
  const block = index >= 0 ? blockAtLayer(index) : null
  const entry = block === null ? null : layerCacheOf(block)
  if (entry === null || entry.segs.length === 0) {
    el.groupsSum.textContent = state.print === null ? '还没有打开文件' : '这一层没有涂胶面'
    return
  }

  const total = entry.segs.reduce((sum, seg) => sum + seg.lengthMm, 0)
  const pick = state.layerPick
  /* 块上的 z 是「涂胶写在层开头」的层高，跟当前显示层的 z 差一层，写出来免得对不上 */
  const blockZ = block === null || block.layerZ === null ? '—' : block.layerZ.toFixed(2)
  /* 选的是「注释」但这块没有组标记：说清楚现在是按全局聚类顶上的 */
  const fallbackNote =
    state.groupRule === 'annotation' && (block?.groupMarks.length ?? 0) === 0
      ? ' · 无组注释，按全局聚类'
      : ''
  const issueNote =
    state.groupRule === 'annotation' && entry.issues.length > 0
      ? ` · 注释异常 ${entry.issues.length}`
      : ''
  el.groupsSum.textContent = `块 Z${blockZ} · ${entry.segs.length} 段 · ${entry.groups.length} 组 · ${total.toFixed(2)} mm${fallbackNote}${issueNote}`
  el.groupsSum.title =
    state.groupRule === 'annotation' && entry.issues.length > 0
      ? entry.issues.slice(0, 8).map((x) => `${x.code}: ${x.message}`).join('\n')
      : ''

  for (const group of entry.groups) {
    const header = document.createElement('button')
    header.type = 'button'
    header.className = 'grp'
    header.dataset.group = String(group.index)

    const swatch = document.createElement('i')
    swatch.className = 'grp-sw'
    swatch.style.background =
      group.outside === true
        ? '#9aa4b0'
        : (GROUP_COLORS[group.index % GROUP_COLORS.length] ?? '#888888')
    const name = document.createElement('span')
    name.className = 'grp-name'
    name.textContent = group.outside === true ? '面外' : `组 ${group.index + 1}`
    const meta = document.createElement('span')
    meta.className = 'grp-meta'
    meta.textContent = `${group.members.length} 块 · ${group.lengthMm.toFixed(2)} mm`
    header.append(swatch, name, meta)
    /* 注释档才有速度和停留；速度和组末 G4 都从产物里读 */
    const pace: string[] = []
    if (group.feedMmMin !== undefined && group.feedMmMin !== null) {
      pace.push(`${Math.round(group.feedMmMin / 60)} mm/s`)
    }
    if (group.waitMs !== undefined && group.waitMs > 0) {
      pace.push(`停 ${(group.waitMs / 1000).toFixed(1)}s`)
    }
    if (pace.length > 0) {
      const paceNode = document.createElement('span')
      paceNode.className = 'grp-pace'
      paceNode.textContent = pace.join(' · ')
      header.append(paceNode)
    }
    if (state.layerPickGroup === group.index) header.classList.add('on')
    header.addEventListener('click', () => {
      /* 点组头：整组一起亮，不挑代表块 */
      state.layerPick = null
      state.layerPickGroup = group.index
      viewLayer.selectGroup(group.index)
      renderGroups()
    })
    el.groupsList.appendChild(header)

    for (let k = 0; k < group.members.length; k += 1) {
      const member = group.members[k]
      if (member === undefined) continue
      const seg = entry.segs[member]
      if (seg === undefined) continue
      const reason = group.reasons[k]
      const why =
        reason === undefined || reason.kind === 'first'
          ? '首块'
          : reason.kind === 'iou'
            ? '重叠'
            : reason.kind === 'surface'
              ? '同面'
              : reason.kind === 'outside'
                ? '面外'
                : reason.kind === 'gap'
                  ? `间隙 ${reason.mm.toFixed(2)}mm`
                  : '同组'

      const row = document.createElement('button')
      row.type = 'button'
      row.className = 'grp-row'
      if (pick === member) row.classList.add('on')
      row.textContent = `#${member + 1} · 行 ${seg.firstLine + 1} · ${seg.lengthMm.toFixed(2)}mm · ${why}`
      row.addEventListener('click', () => {
        state.layerPick = member
        state.layerPickGroup = group.index
        viewLayer.select(member)
        renderGroups()
      })
      el.groupsList.appendChild(row)
    }
  }
}

/** 上一层 / 下一层；`glueOnly` 时只落在有涂胶的层 */
function stepLayer(dir: number): void {
  const layers = state.print?.layers ?? []
  if (layers.length === 0) return
  let i = state.layerIndex + dir
  if (state.glueOnly) {
    while (i >= 0 && i < layers.length && blockAtLayer(i) === null) i += dir
  }
  if (i < 0 || i >= layers.length) return
  state.layerPick = null
  setLayer(i)
}

function syncLayerSlider(index: number): void {
  const layers = state.print?.layers ?? []
  if (layers.length === 0) {
    el.llayerVal.textContent = '—'
    return
  }
  el.llayer.value = String(index)
  const z = layers[index] as number
  el.llayerVal.textContent = `${index + 1}/${layers.length} Z${z.toFixed(2)}`
}

function updateLayerLabel(): void {
  const layers = state.print?.layers ?? []
  if (layers.length === 0) return
  const i = Math.min(state.layerIndex, layers.length - 1)
  const z = layers[i] as number
  el.layerVal.textContent = `${i + 1}/${layers.length} Z${z.toFixed(2)}`
  syncLayerSlider(i)
}

/**
 * 选中某一块时把层跟着挪过去。
 *
 * 取「第一个 ≥ 这一块层高」的打印层：切面画的是「看到这一层为止」，
 * 取下面那层会把这一块自己切没，于是看起来像两层混在一起。
 */
function syncLayerFromBlock(index: number): void {
  const layers = state.print?.layers ?? []
  const block = state.blocks[index]
  if (layers.length === 0 || block === undefined) return
  const z = blockLayer(block)
  /*
   * 层视图看的是「这张胶涂在哪一层」—— 涂胶块写在层开头，托着它的是下面那一层；
   * 2D/3D 看的是「这一块属于哪一层」，取第一个不低于它的层。
   */
  let i =
    state.view === 'layer' && state.print !== null
      ? layerIndexBelow(state.print, z)
      : layers.findIndex((v) => v >= z - 1e-9)
  if (i < 0) i = state.view === 'layer' ? 0 : layers.length - 1
  if (i === state.layerIndex) return
  state.layerIndex = i
  state.layerPick = null
  state.layerPickGroup = null
  el.layer.value = String(i)
  updateLayerLabel()
  view3d.setLayer(i, state.layerMode)
  /* 从左侧列表点块进来时，层视图要跟着换到这张胶所在的那一层 */
  if (state.view === 'layer') refreshLayerView()
}

function setLayer(index: number): void {
  const layers = state.print?.layers ?? []
  if (layers.length === 0) return
  const i = Math.max(0, Math.min(index, layers.length - 1))
  state.layerIndex = i
  state.layerPick = null
  state.layerPickGroup = null
  updateLayerLabel()
  view3d.setLayer(i, state.layerMode)
  if (state.view === 'layer') {
    refreshLayerView()
    /* 层视图的「当前块」= 涂在这层上的那一块，不是不高于这层的最后一块 */
    const here = blockAtLayer(i)
    const picked = here === null ? -1 : state.blocks.findIndex((b) => b.index === here.index)
    if (picked >= 0 && picked !== state.index) loadBlock(picked, { fromLayer: true })
    else if (picked < 0 && state.index >= 0) clearBlock()
    return
  }
  /*
   * 涂胶块跟着层走：取**不高于这一层的最后一块**。
   * 不用「最近的一块」—— 那样在两条涂胶层之间来回拖会前后跳（作者报的「位置总在变化」），
   * 而且「这一层时的涂胶状态」本来就是最近一次涂过的那块。
   * 一块都还没轮到（第一处涂胶之前）时不留选择：那一层确实没有涂胶。
   */
  const z = layers[i] as number
  let best = -1
  state.blocks.forEach((block, k) => {
    if (blockLayer(block) <= z + 1e-9) best = k
  })
  if (best >= 0) {
    if (best !== state.index) loadBlock(best, { fromLayer: true })
    return
  }
  if (state.index >= 0) clearBlock()
}

/**
 * 这一层还没有涂胶：块、面板、3D 高亮一起收掉。
 *
 * 留着上一块会让「第一层」顶着 #0 的诊断与代码行、上一条下一条还在数那一块的
 * 245 条移动 —— 那是 4.45mm 之后的事，与眼前这一层无关。
 */
function clearBlock(): void {
  state.index = -1
  state.selected = null
  state.field = null
  state.predicted = new Uint8Array(0)
  state.under = null
  state.underMargin = new Float32Array(0)
  state.underLow = new Uint8Array(0)
  hoverIndex = null
  view3d.select(-1)
  view3d.setBand(null, null, '', 0)
  view2d.clear('这一层还没涂胶')
  renderBlocks()
  renderFaces()
  renderDetail()
  renderStrip()
  renderCode()
}

el.layer.addEventListener('input', () => setLayer(Number(el.layer.value)))

/* ---- 层视图控件 ---- */

el.llayer.addEventListener('input', () => setLayer(Number(el.llayer.value)))
el.lprev.addEventListener('click', () => stepLayer(-1))
el.lnext.addEventListener('click', () => stepLayer(1))
el.lglue.addEventListener('click', () => {
  state.glueOnly = !state.glueOnly
  el.lglue.setAttribute('aria-pressed', state.glueOnly ? 'true' : 'false')
  el.lglue.classList.toggle('on', state.glueOnly)
})
el.lmode.addEventListener('click', (e) => {
  const btn = (e.target as HTMLElement).closest('button')
  if (!btn) return
  const mode: LayerColorMode = btn.dataset.mode === 'group' ? 'group' : 'raw'
  if (mode === state.layerColor) return
  state.layerColor = mode
  el.lmode.querySelectorAll('button').forEach((b) => {
    b.classList.toggle('on', b.dataset.mode === mode)
  })
  refreshLayerView()
})

el.lrule.addEventListener('click', (e) => {
  const btn = (e.target as HTMLElement).closest<HTMLButtonElement>('button[data-rule]')
  if (btn === null) return
  const rule = btn.dataset.rule
  if (rule !== 'annotation' && rule !== 'surface' && rule !== 'global') return
  if (rule === state.groupRule) return
  state.groupRule = rule
  el.lrule.querySelectorAll('button').forEach((b) => {
    b.classList.toggle('on', (b as HTMLElement).dataset.rule === rule)
  })
  el.lgapWrap.classList.toggle('hidden', rule !== 'global')
  /* 组号变了：上一套选中作废 */
  state.layerPick = null
  state.layerPickGroup = null
  refreshLayerView()
})

el.lgap.addEventListener('input', () => {
  const gap = Number(el.lgap.value)
  el.lgapVal.textContent = `${gap}mm`
  if (gap === state.groupGap) return
  state.groupGap = gap
  if (state.groupRule !== 'global') return
  state.layerPick = null
  state.layerPickGroup = null
  refreshLayerView()
})

el.layermode.addEventListener('click', () => {
  state.layerMode = state.layerMode === 'all' ? 'current' : 'all'
  el.layermode.textContent = state.layerMode === 'all' ? '全部层' : '当前层'
  setLayer(state.layerIndex)
})

/* ---- 缩放滑杆（2D / 3D 同一把，对数刻度） ---- */

const ZOOM_RANGE = {
  '2d': { lo: 0.4, hi: 400 },
  '3d': { lo: 0.01, hi: 2000 },
} as const

function fromSlider(t: number, range: { lo: number; hi: number }): number {
  const a = Math.log10(range.lo)
  return 10 ** (a + (Math.log10(range.hi) - a) * t)
}

function toSlider(v: number, range: { lo: number; hi: number }): number {
  const a = Math.log10(range.lo)
  const t = (Math.log10(Math.max(range.lo, Math.min(range.hi, v))) - a) / (Math.log10(range.hi) - a)
  return Math.round(t * 1000)
}

el.zoom.addEventListener('input', () => {
  const t = Number(el.zoom.value) / 1000
  if (state.view === '2d') view2d.setScale(fromSlider(t, ZOOM_RANGE['2d']))
  else view3d.setDistance(fromSlider(t, ZOOM_RANGE['3d']))
})

for (const ev of ['pointerdown', 'pointerup', 'pointercancel'] as const) {
  el.zoom.addEventListener(ev, () => {
    state.zoomBusy = ev === 'pointerdown'
  })
}

/* 3D 每帧把视距报回来，滑杆与读数跟着滚轮走 */
view3d.onFrame = (d) => {
  viewCube.update(view3d.cameraQuaternion())
  if (state.zoomBusy || state.view !== '3d') return
  el.zoom.value = String(toSlider(d, ZOOM_RANGE['3d']))
  el.zoomVal.textContent = d < 10 ? `视距 ${d.toFixed(2)}` : `视距 ${d.toFixed(0)}`
}

/*
 * 显示开关：点一下切换；**按住往下拖会一路扫过去**，把经过的那几行都设成同一档
 * （Blender 大纲视图里按着眼睛往下抹那种）。一次拖拽里每行只设一次，不会来回翻。
 */
let paintOn: boolean | null = null

function isPrintKind(value: string): value is PrintKind {
  return (PRINT_KINDS as readonly string[]).includes(value)
}

function setKindRow(row: HTMLElement, on: boolean): void {
  row.setAttribute('aria-pressed', on ? 'true' : 'false')
  row.querySelector('use')?.setAttribute('href', on ? '#eye-on' : '#eye-off')
  const kind = row.dataset.kind
  if (kind === undefined) return
  view3d.setKindVisible(kind, on)
  if (!isPrintKind(kind)) return
  if (on) state.visibleKinds.add(kind)
  else state.visibleKinds.delete(kind)
  if (state.view === 'layer') refreshLayerView()
}

/** 光标底下是哪一行（拖拽期间指针被捕获在面板上，只能靠坐标找） */
function rowAt(x: number, y: number): HTMLElement | null {
  const hit = document.elementFromPoint(x, y)?.closest('[data-kind]')
  return hit instanceof HTMLElement && el.layers.contains(hit) ? hit : null
}

el.layers.addEventListener('pointerdown', (e) => {
  const row = (e.target as HTMLElement).closest<HTMLElement>('[data-kind]')
  if (!row) return
  e.preventDefault()
  paintOn = row.getAttribute('aria-pressed') !== 'true'
  setKindRow(row, paintOn)
  el.layers.setPointerCapture(e.pointerId)
})

el.layers.addEventListener('pointermove', (e) => {
  if (paintOn === null) return
  const row = rowAt(e.clientX, e.clientY)
  if (row) setKindRow(row, paintOn)
})

for (const ev of ['pointerup', 'pointercancel'] as const) {
  window.addEventListener(ev, () => {
    paintOn = null
  })
}

/* 键盘：回车 / 空格切换当前这一行 */
el.layers.addEventListener('keydown', (e) => {
  if (e.key !== 'Enter' && e.key !== ' ') return
  const row = (e.target as HTMLElement).closest<HTMLElement>('[data-kind]')
  if (!row) return
  e.preventDefault()
  setKindRow(row, row.getAttribute('aria-pressed') !== 'true')
})

window.addEventListener('keydown', (e) => {
  if (e.target instanceof HTMLElement && e.target.closest('input, select, textarea') !== null) return
  if (e.key === '[') {
    e.preventDefault()
    stepMove(-1)
    return
  }
  if (e.key === ']') {
    e.preventDefault()
    stepMove(1)
    return
  }
  if (e.key !== 'ArrowUp' && e.key !== 'ArrowDown') return
  const delta = e.key === 'ArrowUp' ? -1 : 1
  const next = Math.min(state.blocks.length - 1, Math.max(0, state.index + delta))
  if (next !== state.index) {
    e.preventDefault()
    loadBlock(next)
  }
})

window.addEventListener('resize', () => {
  view2d.resize()
  viewLayer.resize()
  view3d.resize()
  viewCube.resize()
  renderStrip()
  layoutOverlays()
})

/* 系统换深浅色：canvas 的颜色是从 CSS 变量读的，缓存清了就得整张重画 */
onThemeChange(() => {
  view2d.resize()
  viewLayer.resize()
  view3d.refreshTheme()
  viewCube.refreshTheme()
  renderStrip()
})

window.addEventListener('dragover', (e) => {
  e.preventDefault()
  el.drop.classList.remove('off')
})

window.addEventListener('drop', async (e) => {
  e.preventDefault()
  const files = [...(e.dataTransfer?.files ?? [])]
  if (files.length === 0) return

  /* 单个 zip 保持原样直接开；多份一律先弹列表，不再悄悄只吃第一份 */
  const first = files[0]
  if (files.length === 1 && first !== undefined && /\.zip$/i.test(first.name)) {
    const inside = await readZip(first)
    if (inside === null) {
      el.offNote.textContent = 'zip 里没有 gcode'
      return
    }
    await loadText(inside.name, inside.text, inside.meta, inside.original, inside.traceText)
    return
  }

  openImportModal(files)
})

/* 拖进来之后遮罩要能再藏回去 */
el.drop.addEventListener('dragleave', () => {
  if (state.blocks.length > 0) el.drop.classList.add('off')
})

/*
 * `?gcode=<同源路径>`：上手时省掉一次拖文件。路径要能被 dev server 取到
 * （仓库根下的文件都行，比如先拷到 `.scratch/lab/`）。
 */
/** 同目录下的元数据；没有就当没读到（404 不算错） */
async function fetchMeta(path: string): Promise<unknown> {
  try {
    const r = await fetch(path)
    if (!r.ok) return undefined
    return (await r.json()) as unknown
  } catch {
    return undefined
  }
}

/** 同目录下的过程 trace；没有就当没读到（404 不算错） */
async function fetchTrace(path: string): Promise<string | undefined> {
  const name = traceNameOf(path.split('/').pop() ?? path)
  const url = path.replace(/[^/]*$/, name)
  try {
    const r = await fetch(url)
    if (!r.ok) return undefined
    return await r.text()
  } catch {
    return undefined
  }
}

/** 同目录下的原件；没有就当没读到（404 不算错） */
async function fetchOriginal(path: string): Promise<OriginalPiece | undefined> {
  try {
    const r = await fetch(path)
    if (!r.ok) return undefined
    return { name: path.split('/').pop() ?? path, text: await r.text() }
  } catch {
    return undefined
  }
}

const preset = new URLSearchParams(location.search).get('gcode')
if (preset) {
  fetch(preset)
    .then((r) => (r.ok ? r.text() : Promise.reject(new Error(`HTTP ${r.status}`))))
    .then(async (text) => {
      const meta = await fetchMeta(metaPathOf(preset))
      const original = await fetchOriginal(originalPathOf(preset))
      const traceText = await fetchTrace(preset)
      await loadText(preset.split('/').pop() ?? preset, text, meta, original, traceText)
    })
    .catch((err: unknown) => {
      el.file.textContent = `读不到 ${preset}：${String(err)}`
    })
}

syncViewButtons()
syncRightPanel()
view2d.resize()
viewLayer.resize()
renderStrip()

/* 排查探针：自动化验与临时查数从这里读内部状态，界面不依赖它 */
Object.assign(window, {
  __lab: {
    state,
    view2d,
    viewLayer,
    view3d,
    code,
    applyView,
    toggleWorkbench,
    selectWorkbenchEvent,
    focusGeometryRef,
    resolveCurrentEvent,
    blockAtLayer,
    layerCacheOf,
    refreshLayerView,
    renderGroups,
    setLayer,
  },
})
