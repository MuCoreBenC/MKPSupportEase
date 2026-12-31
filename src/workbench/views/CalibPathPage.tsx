/**
 * 校准路径编辑器（工作台页）。
 *
 * 数据：直接读工作台资产库里的模型 3MF（`useCalibModelAsset`），解析出的盘网格
 * 既作顶视底图也作 3D 模型；资产变化（`assetsBus` / 外壳 `tick`）会自动重读。
 *
 * 能力：顶视拖线身 / 拖端点 / 框选 / 多选 / 加删复制镜像 / 0.1·0.5 微调 / 吸附槽 /
 * 选中线坐标与长度编辑 / 撤销重做 / 走法切换与动画 / 速度与高度参数 /
 * 3D 视图（three）/ 导出 G-code·TOML·JSON / 粘贴或选文件导入。
 * 走法与导出的纯逻辑在 `./calibPath/*`，UI 规范走工作台 c14.module.css 与 token。
 */
import { useEffect, useMemo, useRef, useState } from 'react'
import type { ChangeEvent, FocusEvent, KeyboardEvent as ReactKeyboardEvent, PointerEvent as ReactPointerEvent } from 'react'
import { usePageKeydown } from '../../components/a11y/keyboard'
import c from '../c14.module.css'
import SelectField from '../c14/field/SelectField'
import p from './CalibPathPage.module.css'
import { useResolvedDark } from '../theme'
import {
  isAppError,
  wb,
  type CalibApplyResult,
  type CalibState,
  type CalibStroke,
  type CalibStrokesDoc,
  type CalibWalkOptDoc,
  type RectGlueDoc,
  type RingGridDoc,
  type ZGlueDoc,
} from '../api'
import { usePageActions } from '../pageActions'
import { toasts } from '../c14/toast'
import { useCalibModelAsset } from './calibPath/useCalibModelAsset'
import { buildBoardLayers, stlDiscOutlines } from './calibPath/boardGeo'
import {
  defaultLinesFor,
  defaultRectGlueFor,
  defaultRingGridFor,
  matchBoardKey,
  RECT_PRECISION_PRESETS,
  rectPrecisionPreset,
  round1,
  slotsFor,
  type BoardKey,
  type RectGlueSpec,
  type RingGridSpec,
} from './calibPath/modelSpec'
import {
  DEFAULT_OPT,
  DEFAULT_STROKE_OFFSETS,
  MAX_STROKE_OFFSETS,
  activeKinds,
  allSteps,
  cloneStrokes,
  expandRectGlueSteps,
  expandRingSteps,
  genGcode,
  genJson,
  genRectGlueGcode,
  genRectGlueJson,
  genRectGlueToml,
  genRingGcode,
  genRingJson,
  genRingToml,
  genToml,
  isHLine,
  lineLen,
  nearestSlot,
  parseImportText,
  planRectGlue,
  planRingGrid,
  rectGlueBounds,
  rectGlueLength,
  ringTravelDistance,
  snapStrokeToSlot,
  type OrderMode,
  type Stroke,
  type WalkMode,
  type WalkOpt,
} from './calibPath/strokes'
import CalibTopSvg from './calibPath/CalibTopSvg'
import CalibPath3D from './calibPath/CalibPath3D'
import CalibApplyModal from './calibPath/CalibApplyModal'
import CalibHistoryModal from './calibPath/CalibHistoryModal'
import { shortSha } from './calibPath/applyDiff'

type View = 'top' | 'iso'
type RightTab = 'walk' | 'export'
type CodeKind = 'gcode' | 'toml' | 'json'
type FieldId = 'sx1' | 'sy1' | 'sx2' | 'sy2' | 'slen'
type OptNumKey = 'strokeSpeed' | 'travelSpeed' | 'firstLayer' | 'strokeZ' | 'liftZ' | 'dwell'
type RectNumKey =
  | 'rectW'
  | 'rectH'
  | 'count'
  | 'centerX'
  | 'centerY'
  | 'pitch'
  | 'offsetStep'
  | 'loopInset'
  | 'fillInset'
  | 'fillStep'
type RingNumKey =
  | 'centerX'
  | 'centerY'
  | 'columns'
  | 'rows'
  | 'spacing'
  | 'radius'
  | 'fillGap'
  | 'offsetStepX'
  | 'offsetStepY'
  | 'segments'
type ZGlueNumKey = 'shiftX' | 'shiftY' | 'squareW' | 'squareH'
type ZGlueRowNumKey = 'x' | 'y' | 'spacing' | 'count'

type DragState =
  | { type: 'end'; i: number; end: 'a' | 'b'; before: Stroke[] }
  | { type: 'move'; ids: number[]; start: { x: number; y: number }; orig: Stroke[]; before: Stroke[] }
  | { type: 'box'; start: { x: number; y: number }; cur: { x: number; y: number } }
  | { type: 'zglue'; start: { x: number; y: number }; orig: ZGlueDoc }

interface BoxRect {
  x0: number
  y0: number
  x1: number
  y1: number
}

const MODE_DESC: Record<WalkMode, string> = {
  ease: '新路径：高位空驶 → 竖直落到胶面 → 按偏移趟次逐条画 → 抬笔；偏移为空时回退原线一个来回。',
  legacy: '原 XY：高位空驶 → X/Y 与 Z 同时插值斜降到胶面 → G4 等待 → 抬笔；单程。',
  both: '两套叠加对比：紫色 = 原 XY 斜降 + 等待，蓝色 = 新路径直落 + 偏移趟次。',
}

const OPT_FIELDS: { key: OptNumKey; label: string; unit: string; min?: number }[] = [
  { key: 'strokeSpeed', label: '涂胶速度', unit: 'mm/s', min: 0 },
  { key: 'travelSpeed', label: '空驶速度', unit: 'mm/s', min: 1 },
  { key: 'firstLayer', label: '首层高', unit: 'mm' },
  { key: 'strokeZ', label: '胶面 Z 偏移', unit: 'mm' },
  { key: 'liftZ', label: '抬笔高度', unit: 'mm' },
  { key: 'dwell', label: '原 XY 停留', unit: 's' },
]

const shortPlateName = (name: string): string => name.replace(/^校准模型-/, '').replace(/\.stl$/i, '')

/* ---------- 仓库草稿（`presets/calib-strokes.toml`）的形状换算与脏判据 ---------- */

const optToDoc = (o: WalkOpt): CalibWalkOptDoc => ({
  roundTrip: o.roundTrip,
  rightAngle: o.rightAngle,
  noDwell: o.noDwell,
  showPath: o.showPath,
  strokeSpeed: o.strokeSpeed,
  travelSpeed: o.travelSpeed,
  firstLayer: o.firstLayer,
  strokeZ: o.strokeZ,
  liftZ: o.liftZ,
  dwell: o.dwell,
  order: o.order,
  strokeOffsets: [...o.strokeOffsets],
})

const docToOpt = (o: CalibWalkOptDoc): WalkOpt => ({
  ...o,
  strokeOffsets: [...(o.strokeOffsets ?? [])],
})

const ringGridDocToSpec = (d: RingGridDoc): RingGridSpec => ({
  centerX: d.centerX,
  centerY: d.centerY,
  columns: d.columns,
  rows: d.rows,
  spacing: d.spacing,
  radius: d.radius,
  fillGap: typeof d.fillGap === 'number' ? d.fillGap : 0.4,
  offsetStepX: d.offsetStepX,
  offsetStepY: d.offsetStepY,
  segments: d.segments,
  order: d.order === 'row' || d.order === 'col' ? d.order : 'shortest',
  start: d.start === 'first' ? 'first' : 'center',
})

const specToRingGridDoc = (s: RingGridSpec): RingGridDoc => ({
  centerX: s.centerX,
  centerY: s.centerY,
  columns: s.columns,
  rows: s.rows,
  spacing: s.spacing,
  radius: s.radius,
  fillGap: s.fillGap,
  offsetStepX: s.offsetStepX,
  offsetStepY: s.offsetStepY,
  segments: s.segments,
  order: s.order,
  start: s.start,
})

const cloneZGlueDoc = (d: ZGlueDoc): ZGlueDoc => ({
  ...d,
  meshDatumX: d.meshDatumX ?? 0,
  meshDatumY: d.meshDatumY ?? 0,
  rows: d.rows.map((r) => ({ ...r, offsets: [...r.offsets] })),
})

const cloneDoc = (d: CalibStrokesDoc): CalibStrokesDoc => ({
  opt: optToDoc(docToOpt(d.opt)),
  boards: d.boards.map((b) => ({
    key: b.key,
    ...(b.strokes ? { strokes: cloneStrokes(b.strokes) } : {}),
    ...(b.ringGrid ? { ringGrid: { ...b.ringGrid } } : {}),
    ...(b.rectGlue ? { rectGlue: { ...b.rectGlue } } : {}),
    ...(b.zGlue ? { zGlue: cloneZGlueDoc(b.zGlue) } : {}),
  })),
})

const rectGlueDocToSpec = (d: RectGlueDoc): RectGlueSpec => ({
  rectW: d.rectW,
  rectH: d.rectH,
  count: d.count,
  centerX: d.centerX,
  centerY: d.centerY,
  pitch: d.pitch,
  offsetStep: d.offsetStep,
  reserveRight: d.reserveRight ?? false,
  loopInset: d.loopInset,
  fillInset: d.fillInset,
  fillStep: d.fillStep,
})

const specToRectGlueDoc = (s: RectGlueSpec): RectGlueDoc => ({ ...s })

/** 稳定序列化：盘按 key 排序，逐条坐标 round1，避免编辑顺序/浮点抖动误报脏 */
const docStamp = (d: CalibStrokesDoc | null): string => {
  if (d === null) return ''
  const boards = [...d.boards]
    .sort((a, b) => a.key.localeCompare(b.key))
    .map((b) => ({
      key: b.key,
      strokes: (b.strokes ?? []).map((s) => [round1(s.x1), round1(s.y1), round1(s.x2), round1(s.y2)]),
      ...(b.ringGrid ? { ringGrid: specToRingGridDoc(ringGridDocToSpec(b.ringGrid)) } : {}),
      ...(b.rectGlue ? { rectGlue: { ...b.rectGlue } } : {}),
      ...(b.zGlue ? { zGlue: cloneZGlueDoc(b.zGlue) } : {}),
    }))
  return JSON.stringify({ opt: d.opt, boards })
}

/**
 * 按盘存草稿时的稳定键：资产 + 盘名（与具体网格解析批次无关）。
 * 多合一第 5/7 盘同名 `校准模型-wPlane.005.stl`：第 5 盘保持旧键，第 7 盘（xrect）
 * 用 `#p7` 后缀区分，避免两盘草稿互串。
 * Z 涂胶盘（zglue）按「资产 + 盘序」命名：与 3MF 盘名字符串解耦，
 * 作者重存 3MF 改盘名（v6_plate → 校准模型-粗略校准）后仍能认到同一盘、同一档。
 */
const boardDocKey = (
  assetId: string,
  plate: { name: string; plateId: number | null; objectId: string },
  boardKey: BoardKey | null,
): string => {
  if (boardKey === 'zglue') return `${assetId}::#p${plate.plateId ?? plate.objectId}`
  const base = `${assetId}::${plate.name}`
  return boardKey === 'xrect' ? `${base}#p${plate.plateId ?? plate.objectId}` : base
}

export default function CalibPathPage({ tick }: { tick?: number }) {
  const themeDark = useResolvedDark()
  const m = useCalibModelAsset(tick)
  const { assets, assetId, selectAsset, plates, plateIndex, selectPlate, loading, error, reload, info } = m
  const plate = plates[plateIndex] ?? null
  const asset = assets.find((a) => a.id === assetId)
  const assetKey = `${asset?.id ?? ''} ${asset?.path ?? ''}`
  const boardKey: BoardKey | null = plate
    ? matchBoardKey(plate.name, { W: plate.W, H: plate.H, zMax: plate.zMax, assetKey })
    : null
  const slots = useMemo(() => slotsFor(boardKey), [boardKey])

  /* ---------- 仓库草稿（`presets/calib-strokes.toml`） ---------- */
  const [baseline, setBaselineState] = useState<CalibStrokesDoc | null>(null)
  const [draft, setDraft] = useState<CalibStrokesDoc | null>(null)
  const draftRef = useRef<CalibStrokesDoc | null>(null)
  const baselineRef = useRef<CalibStrokesDoc | null>(null)
  const setDraftDoc = (d: CalibStrokesDoc | null): void => {
    draftRef.current = d
    setDraft(d)
  }
  const setBaseline = (d: CalibStrokesDoc | null): void => {
    baselineRef.current = d
    setBaselineState(d)
  }
  const [docReady, setDocReady] = useState(false)
  const [saving, setSaving] = useState(false)
  const [draftPath, setDraftPath] = useState('presets/calib-strokes.toml')
  const [draftErr, setDraftErr] = useState<string | null>(null)
  const optRef = useRef<WalkOpt>(DEFAULT_OPT)
  const [opt, setOptState] = useState<WalkOpt>(DEFAULT_OPT)
  const draftKey = plate ? boardDocKey(assetId, plate, boardKey) : ''
  const ringBoard = boardKey === 'ring'
  const rectBoard = boardKey === 'xrect'
  const zGlueBoard = boardKey === 'zglue'

  /* ---------- 正式配置状态 / 应用与历史（只读状态 + 模态框） ---------- */
  const [calib, setCalib] = useState<CalibState | null>(null)
  const [calibErr, setCalibErr] = useState<string | null>(null)
  const [calibNonce, setCalibNonce] = useState(0)
  const [applyOpen, setApplyOpen] = useState(false)
  const [historyOpen, setHistoryOpen] = useState(false)
  const refreshCalib = (): void => setCalibNonce((n) => n + 1)
  useEffect(() => {
    let alive = true
    void wb
      .calibState()
      .then((s) => {
        if (!alive) return
        setCalib(s)
        setCalibErr(null)
      })
      .catch((e: unknown) => {
        if (!alive) return
        setCalibErr(isAppError(e) ? e.message : String(e))
      })
    return () => {
      alive = false
    }
  }, [tick, calibNonce])

  /** 把当前盘的线条并进草稿（用户编辑才走这条，盘切换 / 读盘不走） */
  const syncBoardLines = (next: Stroke[]): void => {
    const d = draftRef.current
    if (!d || !draftKey) return
    const boards = d.boards.filter((b) => b.key !== draftKey)
    boards.push({ key: draftKey, strokes: cloneStrokes(next) })
    setDraftDoc({ ...d, boards })
  }

  /** 把当前圆环盘的阵列参数并进草稿（用户编辑才走这条） */
  const syncBoardRingGrid = (next: RingGridSpec): void => {
    const d = draftRef.current
    if (!d || !draftKey) return
    const boards = d.boards.filter((b) => b.key !== draftKey)
    boards.push({ key: draftKey, ringGrid: specToRingGridDoc(next) })
    setDraftDoc({ ...d, boards })
  }

  /** 把当前矩形涂胶盘参数并进草稿（用户编辑才走这条） */
  const syncBoardRectGlue = (next: RectGlueSpec): void => {
    const d = draftRef.current
    if (!d || !draftKey) return
    const boards = d.boards.filter((b) => b.key !== draftKey)
    boards.push({ key: draftKey, rectGlue: specToRectGlueDoc(next) })
    setDraftDoc({ ...d, boards })
  }

  /** 把当前 Z 涂胶格子参数并进草稿（用户编辑才走这条） */
  const syncBoardZGlue = (next: ZGlueDoc): void => {
    const d = draftRef.current
    if (!d || !draftKey) return
    const boards = d.boards.filter((b) => b.key !== draftKey)
    boards.push({ key: draftKey, zGlue: cloneZGlueDoc(next) })
    setDraftDoc({ ...d, boards })
  }

  useEffect(() => {
    let alive = true
    void wb
      .calibStrokesRead()
      .then((v) => {
        if (!alive) return
        const doc = cloneDoc(v.doc)
        setDraftPath(v.path)
        setBaseline(doc)
        setDraftDoc(cloneDoc(doc))
        const opt0 = docToOpt(doc.opt)
        optRef.current = opt0
        setOptState(opt0)
        setDocReady(true)
      })
      .catch((e: unknown) => {
        if (!alive) return
        setDraftErr(isAppError(e) ? e.message : String(e))
        setDocReady(true)
      })
    return () => {
      alive = false
    }
  }, [])

  /* ---------- 圆环阵列（wPlane.005 圆环盘） ---------- */
  const [ringGrid, setRingGridState] = useState<RingGridSpec | null>(null)
  const ringGridRef = useRef<RingGridSpec | null>(null)
  const setRingGrid = (next: RingGridSpec | null): void => {
    ringGridRef.current = next
    setRingGridState(next)
  }
  const commitRingGrid = (next: RingGridSpec): void => {
    setRingGrid(next)
    syncBoardRingGrid(next)
  }

  /* ---------- 矩形涂胶（第 7 盘 xrect） ---------- */
  const [rectGlue, setRectGlueState] = useState<RectGlueSpec | null>(null)
  const rectGlueRef = useRef<RectGlueSpec | null>(null)
  const setRectGlue = (next: RectGlueSpec | null): void => {
    rectGlueRef.current = next
    setRectGlueState(next)
  }
  const commitRectGlue = (next: RectGlueSpec): void => {
    setRectGlue(next)
    syncBoardRectGlue(next)
  }

  /* ---------- Z 涂胶格子（Z / Z EASE / 粗略校准板） ---------- */
  const [zGlue, setZGlueState] = useState<ZGlueDoc | null>(null)
  const zGlueRef = useRef<ZGlueDoc | null>(null)
  const setZGlue = (next: ZGlueDoc | null): void => {
    zGlueRef.current = next
    setZGlueState(next)
  }
  const commitZGlue = (next: ZGlueDoc): void => {
    setZGlue(next)
    syncBoardZGlue(next)
  }

  /* ---------- 线条 / 选择 / 撤销重做 ---------- */
  const [lines, setLinesState] = useState<Stroke[]>([])
  const linesRef = useRef<Stroke[]>([])
  /** 用户编辑：更新线条并同步进草稿 */
  const commit = (next: Stroke[]): void => {
    linesRef.current = next
    setLinesState(next)
    syncBoardLines(next)
  }
  const commitRef = useRef(commit)
  commitRef.current = commit
  /** 盘切换 / 放弃：只铺线条，不把默认线误记成改动 */
  const loadLines = (next: Stroke[]): void => {
    linesRef.current = next
    setLinesState(next)
  }

  const [sel, setSelState] = useState<Set<number>>(() => new Set())
  const selRef = useRef<Set<number>>(new Set())
  const setSel = (s: Set<number>): void => {
    selRef.current = s
    setSelState(s)
  }

  const undoRef = useRef<Stroke[][]>([])
  const redoRef = useRef<Stroke[][]>([])
  /* Z 格子参数独立于线条撤销栈：Z 盘上 Ctrl+Z 优先退回格子位置 */
  const zHistRef = useRef<{ undo: ZGlueDoc[]; redo: ZGlueDoc[] }>({ undo: [], redo: [] })
  const pushZHist = (before: ZGlueDoc): void => {
    zHistRef.current.undo.push(cloneZGlueDoc(before))
    if (zHistRef.current.undo.length > 200) zHistRef.current.undo.shift()
    zHistRef.current.redo = []
  }
  /* 版本号只负责驱动重渲染（撤销 / 重做是否可点的判断直接读 undoRef/redoRef） */
  const [, setHistVer] = useState(0)
  const bumpHist = (): void => setHistVer((v) => v + 1)

  const pruneSel = (): void => {
    const n = linesRef.current.length
    const cur = selRef.current
    const next = new Set([...cur].filter((i) => i < n))
    if (next.size !== cur.size) setSel(next)
  }
  const pushHist = (snap?: Stroke[]): void => {
    undoRef.current.push(snap ?? cloneStrokes(linesRef.current))
    if (undoRef.current.length > 200) undoRef.current.shift()
    redoRef.current = []
    bumpHist()
  }
  const doUndo = (): void => {
    const zu = zHistRef.current.undo
    if (zGlueBoard && zu.length) {
      const cur = zGlueRef.current
      if (cur) zHistRef.current.redo.push(cloneZGlueDoc(cur))
      commitZGlue(cloneZGlueDoc(zu.pop() as ZGlueDoc))
      bumpHist()
      return
    }
    const u = undoRef.current
    if (!u.length) return
    redoRef.current.push(cloneStrokes(linesRef.current))
    commit(cloneStrokes(u.pop() as Stroke[]))
    pruneSel()
    bumpHist()
  }
  const doRedo = (): void => {
    const zr = zHistRef.current.redo
    if (zGlueBoard && zr.length) {
      const cur = zGlueRef.current
      if (cur) zHistRef.current.undo.push(cloneZGlueDoc(cur))
      commitZGlue(cloneZGlueDoc(zr.pop() as ZGlueDoc))
      bumpHist()
      return
    }
    const r = redoRef.current
    if (!r.length) return
    undoRef.current.push(cloneStrokes(linesRef.current))
    commit(cloneStrokes(r.pop() as Stroke[]))
    pruneSel()
    bumpHist()
  }

  /* 盘变了：先取草稿里这一盘的线条，没有再铺默认线；清历史（同一盘重新解析 → 保留用户线条） */
  const boardNameRef = useRef<string | null>(null)
  const pendingImportRef = useRef<{ key: string; strokes: Stroke[] } | null>(null)
  useEffect(() => {
    if (!plate || !docReady) return
    const key = boardDocKey(assetId, plate, boardKey)
    if (boardNameRef.current === key) return
    boardNameRef.current = key
    const pending = pendingImportRef.current
    pendingImportRef.current = null
    if (boardKey === 'ring') {
      const saved = draftRef.current?.boards.find((b) => b.key === key)
      const def = defaultRingGridFor('ring', { W: plate.W, H: plate.H })
      const next = saved?.ringGrid ? ringGridDocToSpec(saved.ringGrid) : def
      setRingGrid(next)
      setRectGlue(null)
      loadLines([])
      undoRef.current = []
      redoRef.current = []
    } else if (boardKey === 'xrect') {
      setRingGrid(null)
      const saved = draftRef.current?.boards.find((b) => b.key === key)
      const next = saved?.rectGlue ? rectGlueDocToSpec(saved.rectGlue) : defaultRectGlueFor('xrect')
      setRectGlue(next)
      loadLines([])
      undoRef.current = []
      redoRef.current = []
    } else if (boardKey === 'zglue') {
      setRingGrid(null)
      setRectGlue(null)
      const saved = draftRef.current?.boards.find((b) => b.key === key)
      setZGlue(saved?.zGlue ? cloneZGlueDoc(saved.zGlue) : null)
      loadLines([])
      undoRef.current = []
      redoRef.current = []
      zHistRef.current = { undo: [], redo: [] }
    } else {
      setRingGrid(null)
      setRectGlue(null)
      if (pending && pending.key === key) {
        commitRef.current(pending.strokes)
        undoRef.current = [defaultLinesFor(boardKey)]
        redoRef.current = []
      } else {
        const saved = draftRef.current?.boards.find((b) => b.key === key)
        loadLines(saved?.strokes ? cloneStrokes(saved.strokes) : defaultLinesFor(boardKey))
        undoRef.current = []
        redoRef.current = []
      }
    }
    setSel(new Set())
    bumpHist()
  }, [plate, boardKey, docReady, assetId])

  /* 正式档表状态晚于草稿到达时，Z 盘用正式参数补齐默认格子（不改草稿） */
  useEffect(() => {
    if (!zGlueBoard || zGlueRef.current || !draftKey) return
    const formal = calib?.zGlueByBoard?.[draftKey]
    if (formal) setZGlue(cloneZGlueDoc(formal))
  }, [zGlueBoard, draftKey, calib?.zGlueByBoard])

  /* ---------- 视图 / 模式 / 参数 / 面板 ---------- */
  const [view, setView] = useState<View>('top')
  /* 拖动移动默认关：点线只选中，避免误拖；要拖再显式开这一档，或直接用坐标 / 微调按钮 */
  const [moveMode, setMoveMode] = useState(false)
  const [mode, setMode] = useState<WalkMode>('ease')
  const setOpt = (patch: Partial<WalkOpt>): void => {
    const next = { ...optRef.current, ...patch }
    optRef.current = next
    setOptState(next)
    const d = draftRef.current
    if (d) setDraftDoc({ ...d, opt: optToDoc(next) })
  }

  /* ---------- 保存 / 放弃（页头那一槽，与标注台 / 教程页同口径） ---------- */
  const dirty = draft !== null && docStamp(draft) !== docStamp(baseline)

  const save = (): void => {
    const d = draftRef.current
    if (!d || saving || !dirty) return
    setSaving(true)
    setDraftErr(null)
    void wb
      .calibStrokesWrite(d)
      .then((v) => {
        const doc = cloneDoc(v.doc)
        setBaseline(doc)
        setDraftDoc(cloneDoc(doc))
        toasts.push(`已保存草稿：${v.path}（还不是正式配置）`)
        refreshCalib()
      })
      .catch((e: unknown) => {
        const msg = isAppError(e) ? e.message : String(e)
        setDraftErr(msg)
        toasts.push(`草稿保存失败：${msg}`)
      })
      .finally(() => setSaving(false))
  }

  const discard = (): void => {
    const b = baselineRef.current
    if (!b || saving || !dirty) return
    pushHist()
    const doc = cloneDoc(b)
    setDraftDoc(doc)
    const opt0 = docToOpt(doc.opt)
    optRef.current = opt0
    setOptState(opt0)
    const saved = doc.boards.find((x) => x.key === draftKey)
    if (boardKey === 'ring') {
      const def = defaultRingGridFor('ring', size)
      setRingGrid(saved?.ringGrid ? ringGridDocToSpec(saved.ringGrid) : def)
      setRectGlue(null)
      loadLines([])
    } else if (boardKey === 'xrect') {
      setRingGrid(null)
      setRectGlue(saved?.rectGlue ? rectGlueDocToSpec(saved.rectGlue) : defaultRectGlueFor('xrect'))
      loadLines([])
    } else if (boardKey === 'zglue') {
      setRingGrid(null)
      setRectGlue(null)
      const formal = calib?.zGlueByBoard?.[draftKey]
      setZGlue(saved?.zGlue ? cloneZGlueDoc(saved.zGlue) : formal ? cloneZGlueDoc(formal) : null)
      loadLines([])
      zHistRef.current = { undo: [], redo: [] }
    } else {
      setRingGrid(null)
      setRectGlue(null)
      loadLines(saved?.strokes ? cloneStrokes(saved.strokes) : defaultLinesFor(boardKey))
    }
    setSel(new Set())
    toasts.push('已放弃改动。')
  }

  usePageActions('calibPath', {
    dirtyLabel: '草稿有改动没保存',
    savedLabel: '草稿已保存',
    dirty,
    busy: saving,
    savingLabel: '保存草稿中…',
    canSave: dirty && !saving,
    canDiscard: dirty && !saving,
    dirtyTitle: dirty
      ? `校准路径草稿还有改动没保存（${draftPath}）；保存草稿不会改正式配置`
      : `草稿与仓库里那份一致（${draftPath}）`,
    saveTitle: `只保存草稿到 ${draftPath}（正式配置要再点「应用为正式配置…」）。`,
    discardTitle: '退回打开时的样子，可撤销。',
    save,
    discard,
  })
  const [zScale, setZScale] = useState(6)
  const [resetKey, setResetKey] = useState(0)
  const [rightTab, setRightTab] = useState<RightTab>('walk')
  const [code, setCode] = useState<CodeKind>('gcode')
  const [copyMsg, setCopyMsg] = useState('')
  const [box, setBox] = useState<BoxRect | null>(null)

  /* 显示开关 */
  const [showGrid, setShowGrid] = useState(true)
  const [showSlot, setShowSlot] = useState(true)
  const [showBase, setShowBase] = useState(true)
  const [showTeeth, setShowTeeth] = useState(true)
  const [showStlDiscs, setShowStlDiscs] = useState(true)
  const [showRectRange, setShowRectRange] = useState(true)
  const [showZGlue, setShowZGlue] = useState(true)
  /* Z 涂胶格子编辑开关：默认关，防止随手拖动把档表派生位置拖歪；数值输入始终可用 */
  const [zGlueEdit, setZGlueEdit] = useState(false)
  const [snapDrag, setSnapDrag] = useState(false)

  /* 导入 */
  const [importText, setImportText] = useState('')
  const [importMsg, setImportMsg] = useState<{ text: string; err?: boolean } | null>(null)
  const fileRef = useRef<HTMLInputElement | null>(null)
  const outRef = useRef<HTMLTextAreaElement | null>(null)

  /* 播放动画 */
  const [playing, setPlaying] = useState(false)
  const [playIdx, setPlayIdx] = useState(0)

  /* ---------- 派生数据 ---------- */
  const size = useMemo(() => ({ W: plate?.W ?? 0, H: plate?.H ?? 0 }), [plate])
  const layers = useMemo(() => (plate ? buildBoardLayers(plate) : null), [plate])
  const stlDiscs = useMemo(
    () => (ringBoard && layers && plate ? stlDiscOutlines(layers, plate.H) : []),
    [ringBoard, layers, plate],
  )
  const rings = useMemo(
    () => (ringBoard && ringGrid ? planRingGrid(ringGrid) : []),
    [ringBoard, ringGrid],
  )
  const ringTravel = useMemo(() => (rings.length ? ringTravelDistance(rings) : 0), [rings])
  const ringSteps = useMemo(
    () => (ringBoard && ringGrid ? expandRingSteps(rings, ringGrid, opt, size) : []),
    [ringBoard, ringGrid, rings, opt, size],
  )
  const rectPlan = useMemo(
    () => (rectBoard && rectGlue ? planRectGlue(rectGlue) : null),
    [rectBoard, rectGlue],
  )
  const rectRects = useMemo(() => rectPlan?.rects ?? [], [rectPlan])
  const rectActive = useMemo(() => rectRects.filter((r) => !r.reserved), [rectRects])
  const rectReserved = rectRects.length - rectActive.length
  const rectBounds = useMemo(() => rectGlueBounds(rectRects), [rectRects])
  const rectTotalLen = useMemo(() => (rectPlan ? rectGlueLength(rectPlan) : 0), [rectPlan])
  const rectSteps = useMemo(
    () => (rectBoard && rectPlan ? expandRectGlueSteps(rectPlan, opt, size) : []),
    [rectBoard, rectPlan, opt, size],
  )
  const runs = useMemo(
    () =>
      !plate
        ? []
        : rectBoard
          ? [{ kind: 'ease' as const, steps: rectSteps }]
          : ringBoard
            ? [{ kind: 'ease' as const, steps: ringSteps }]
            : activeKinds(mode).map((kind) => ({ kind, steps: allSteps(lines, opt, kind, size) })),
    [plate, rectBoard, rectSteps, ringBoard, ringSteps, mode, lines, opt, size],
  )
  const playSteps = useMemo(
    () =>
      !plate
        ? []
        : rectBoard
          ? rectSteps
          : ringBoard
            ? ringSteps
            : allSteps(lines, opt, mode === 'legacy' ? 'legacy' : 'ease', size),
    [plate, rectBoard, rectSteps, ringBoard, ringSteps, lines, opt, mode, size],
  )
  useEffect(() => {
    if (!playing) return
    if (playIdx >= playSteps.length) {
      setPlaying(false)
      setPlayIdx(0)
      return
    }
    const t = window.setTimeout(() => setPlayIdx((i) => i + 1), 110)
    return () => window.clearTimeout(t)
  }, [playing, playIdx, playSteps])
  const playHead = playing && playIdx < playSteps.length ? playSteps[playIdx] : null

  /* 正式配置状态与「应用为正式配置 / 应用历史」的入口条件 */
  const calibBoard = calib?.boards?.find((b) => b.boardKey === draftKey) ?? null
  const canApplyBoard = calibBoard !== null
  const applyDisabledReason = !calib
    ? calibErr
      ? '读不到校准档表状态'
      : '正在读取校准档表状态…'
    : !calibBoard
      ? '这块盘不参与后处理：只有多合一盘的 Precise EASE（xy-ease）、wPlane.005（xy-ring）与第 7 盘矩形涂胶（xoffset-rect）可应用'
      : !calibBoard.formalValid
        ? (calibBoard.formalError ?? calib.formalError ?? '正式档表校验不过')
        : !calibBoard.canApply
          ? (calib.draftError ?? '正式档表或草稿还没准备好')
          : dirty
            ? '当前草稿有改动没保存：先点页头「保存改动」保存草稿，再应用为正式配置'
            : !calibBoard.draftDiffersFromFormal && calib.formalMatchesOta
              ? '草稿与正式配置一致，没有需要应用的改动'
              : null
  const applyable = applyDisabledReason === null
  const loadDraftFromHistory = (
    strokes: CalibStroke[],
    historyRing?: RingGridDoc | null,
    historyRect?: RectGlueDoc | null,
  ): void => {
    if (!canApplyBoard) return
    if (ringBoard) {
      if (!historyRing) return
      pushHist()
      commitRingGrid(ringGridDocToSpec(historyRing))
      toasts.push('已把历史版本载入草稿（还没应用为正式配置）')
      return
    }
    if (rectBoard) {
      if (!historyRect) return
      pushHist()
      commitRectGlue(rectGlueDocToSpec(historyRect))
      toasts.push('已把历史版本载入草稿（还没应用为正式配置）')
      return
    }
    if (historyRing || historyRect) return
    pushHist()
    commit(cloneStrokes(strokes))
    setSel(new Set())
    toasts.push('已把历史版本载入草稿（还没应用为正式配置）')
  }

  const exportText = useMemo(() => {
    if (!plate) return ''
    const label = boardKey ?? 'plate'
    if (rectBoard && rectGlue && rectPlan) {
      if (code === 'gcode') return genRectGlueGcode(rectPlan, rectGlue, opt, label, size)
      if (code === 'toml') return genRectGlueToml(rectGlue, label)
      return genRectGlueJson(rectPlan, rectGlue, opt, label, size)
    }
    if (ringBoard && ringGrid) {
      if (code === 'gcode') return genRingGcode(rings, ringGrid, opt, label, size)
      if (code === 'toml') return genRingToml(ringGrid, label)
      return genRingJson(rings, ringGrid, opt, label, size)
    }
    if (code === 'gcode') return genGcode(lines, opt, mode === 'legacy' ? 'legacy' : 'ease', label, size)
    if (code === 'toml') return genToml(lines, opt, label)
    return genJson(lines, opt, label, size)
  }, [code, lines, opt, mode, boardKey, plate, size, ringBoard, ringGrid, rings, rectBoard, rectGlue, rectPlan])

  /* ---------- 编辑动作 ---------- */
  const editSel = (fn: (l: Stroke) => void): void => {
    const s = selRef.current
    if (s.size !== 1) return
    const i = [...s][0]
    if (!linesRef.current[i]) return
    pushHist()
    const next = cloneStrokes(linesRef.current)
    fn(next[i])
    commit(next)
  }

  const nudgeSel = (fn: (l: Stroke) => Stroke): void => {
    if (!selRef.current.size) return
    pushHist()
    const next = cloneStrokes(linesRef.current)
    for (const i of selRef.current) {
      const l = next[i]
      if (l) next[i] = fn(l)
    }
    commit(next)
  }

  const nudgeXY = (dx: number, dy: number): void => {
    nudgeSel((l) => ({
      ...l,
      x1: round1(l.x1 + dx),
      y1: round1(l.y1 + dy),
      x2: round1(l.x2 + dx),
      y2: round1(l.y2 + dy),
    }))
  }

  const flipH = (): void => {
    const W = plate?.W ?? 0
    nudgeSel((l) => ({ ...l, x1: round1(W - l.x1), x2: round1(W - l.x2) }))
  }
  const flipV = (): void => {
    const H = plate?.H ?? 0
    nudgeSel((l) => ({ ...l, y1: round1(H - l.y1), y2: round1(H - l.y2) }))
  }

  const snapSelected = (): void => {
    if (!selRef.current.size) return
    pushHist()
    const next = cloneStrokes(linesRef.current)
    for (const i of selRef.current) {
      const l = next[i]
      if (l) next[i] = snapStrokeToSlot(l, slots)
    }
    commit(next)
  }

  const addLine = (x1: number, y1: number, x2: number, y2: number): void => {
    pushHist()
    const next = [...linesRef.current, { x1, y1, x2, y2 }]
    commit(next)
    setSel(new Set([next.length - 1]))
  }
  const addH = (): void => {
    const ref = linesRef.current[linesRef.current.length - 1]
    const y = ref ? round1(ref.y1 + 4) : 16
    const x = ref ? ref.x1 : 10
    const len = ref ? Math.abs(ref.x2 - ref.x1) : 10
    addLine(round1(x), round1(y), round1(x + len), round1(y))
  }
  const addV = (): void => {
    const ref = linesRef.current[linesRef.current.length - 1]
    const x = ref ? ref.x1 + 4 : 22
    const y = ref ? ref.y1 : 10
    const len = ref ? Math.abs(ref.y2 - ref.y1) : 10
    addLine(round1(x), round1(y), round1(x), round1(y + len))
  }
  const addAny = (): void => addLine(20, 20, 30, 30)

  const delSelected = (): void => {
    if (!selRef.current.size) return
    pushHist()
    commit(linesRef.current.filter((_, i) => !selRef.current.has(i)))
    setSel(new Set())
  }
  const dupSelected = (): void => {
    if (!selRef.current.size) return
    pushHist()
    const next = cloneStrokes(linesRef.current)
    const ns = new Set<number>()
    for (const i of selRef.current) {
      const l = next[i]
      if (!l) continue
      next.push({ ...l, y1: round1(l.y1 + 4), y2: round1(l.y2 + 4) })
      ns.add(next.length - 1)
    }
    commit(next)
    setSel(ns)
  }

  const selectAll = (): void => setSel(new Set(linesRef.current.map((_, i) => i)))
  const selectNone = (): void => setSel(new Set())
  const selectH = (): void =>
    setSel(new Set(linesRef.current.map((l, i) => (isHLine(l) ? i : -1)).filter((i) => i >= 0)))
  const selectV = (): void =>
    setSel(new Set(linesRef.current.map((l, i) => (isHLine(l) ? -1 : i)).filter((i) => i >= 0)))
  const selectInvert = (): void => {
    const cur = selRef.current
    setSel(new Set(linesRef.current.map((_, i) => i).filter((i) => !cur.has(i))))
  }

  const resetDefaults = (): void => {
    if (ringBoard) {
      const def = defaultRingGridFor('ring', size)
      if (def) commitRingGrid(def)
      return
    }
    if (rectBoard) {
      const def = defaultRectGlueFor('xrect')
      if (def) commitRectGlue(def)
      return
    }
    if (zGlueBoard) {
      const formal = draftKey ? calib?.zGlueByBoard?.[draftKey] : undefined
      const cur = zGlueRef.current
      if (formal && cur) {
        pushZHist(cur)
        commitZGlue(cloneZGlueDoc(formal))
      }
      return
    }
    pushHist()
    commit(defaultLinesFor(boardKey))
    setSel(new Set())
  }

  const commitRingField = (key: RingNumKey, raw: string): boolean => {
    const cur = ringGridRef.current
    if (!cur) return false
    const v = parseFloat(raw)
    if (!Number.isFinite(v)) return false
    if (key === 'columns' || key === 'rows' || key === 'segments') {
      const iv = Math.round(v)
      if (iv !== v) return false
      if (key === 'segments' ? iv < 3 || iv > 256 : iv < 1 || iv > 64) return false
      if (cur[key] === iv) return false
      commitRingGrid({ ...cur, [key]: iv })
      return true
    }
    const r = key === 'offsetStepX' || key === 'offsetStepY' || key === 'centerX' || key === 'centerY' || key === 'fillGap' || key === 'radius' ? Math.round(v * 1000) / 1000 : Math.round(v * 100) / 100
    if (!Number.isFinite(r)) return false
    if ((key === 'spacing' || key === 'radius') && r <= 0) return false
    if (key === 'fillGap' && (r < 0 || r > 50)) return false
    if (Math.abs(cur[key] - r) < 1e-9) return false
    commitRingGrid({ ...cur, [key]: r })
    return true
  }

  const commitRingEnum = <K extends 'order' | 'start'>(key: K, value: RingGridSpec[K]): void => {
    const cur = ringGridRef.current
    if (!cur || cur[key] === value) return
    commitRingGrid({ ...cur, [key]: value })
  }

  const commitRectField = (key: RectNumKey, raw: string): boolean => {
    const cur = rectGlueRef.current
    if (!cur) return false
    const v = parseFloat(raw)
    if (!Number.isFinite(v)) return false
    if (key === 'count') {
      const iv = Math.round(v)
      if (iv !== v || iv < 1 || iv > 64) return false
      if (cur.count === iv) return false
      commitRectGlue({ ...cur, count: iv })
      return true
    }
    const r = Math.round(v * 10000) / 10000
    if (!Number.isFinite(r)) return false
    if ((key === 'rectW' || key === 'rectH' || key === 'pitch' || key === 'fillStep') && r <= 0) {
      return false
    }
    if (key === 'offsetStep' && (r <= 0 || r >= 10)) return false
    if ((key === 'loopInset' || key === 'fillInset') && r < 0) return false
    const halfW = cur.rectW / 2
    const halfH = cur.rectH / 2
    if ((key === 'loopInset' || key === 'fillInset') && (r >= halfW || r >= halfH)) return false
    if (key === 'rectW' && (cur.loopInset >= r / 2 || cur.fillInset >= r / 2)) return false
    if (key === 'rectH' && (cur.loopInset >= r / 2 || cur.fillInset >= r / 2)) return false
    if (Math.abs(cur[key] - r) < 1e-9) return false
    if (key === 'offsetStep') {
      const preset = rectPrecisionPreset(r)
      if (preset) {
        commitRectGlue({
          ...cur,
          offsetStep: r,
          count: preset.slots,
          reserveRight: preset.reserveRight,
        })
        return true
      }
    }
    commitRectGlue({ ...cur, [key]: r })
    return true
  }

  const commitZGlueField = (key: ZGlueNumKey, raw: string): boolean => {
    const cur = zGlueRef.current
    if (!cur) return false
    const v = parseFloat(raw)
    if (!Number.isFinite(v)) return false
    const r = Math.round(v * 1000) / 1000
    if ((key === 'squareW' || key === 'squareH') && r <= 0) return false
    if (Math.abs(cur[key] - r) < 1e-9) return false
    pushZHist(cur)
    commitZGlue({ ...cur, [key]: r })
    return true
  }

  const commitZGlueRowField = (rowIdx: number, key: ZGlueRowNumKey, raw: string): boolean => {
    const cur = zGlueRef.current
    const row = cur?.rows[rowIdx]
    if (!cur || !row) return false
    const v = parseFloat(raw)
    if (!Number.isFinite(v)) return false
    const next = cloneZGlueDoc(cur)
    const nr = next.rows[rowIdx]
    if (key === 'count') {
      const iv = Math.round(v)
      if (iv !== v || iv < 1 || iv > 64 || nr.count === iv) return false
      nr.count = iv
      if (cur.legacy) {
        nr.offsets = Array.from({ length: iv }, (_, k) => (5 - k) / 10)
      } else {
        while (nr.offsets.length < iv) nr.offsets.push(0)
        nr.offsets.length = iv
      }
    } else {
      const r = Math.round(v * 1000) / 1000
      if (key === 'spacing' && r <= 0) return false
      if (Math.abs(nr[key] - r) < 1e-9) return false
      nr[key] = r
    }
    pushZHist(cur)
    commitZGlue(next)
    return true
  }

  const applyRectPrecision = (step: number): void => {
    const cur = rectGlueRef.current
    const preset = rectPrecisionPreset(step)
    if (!cur || !preset) return
    if (
      Math.abs(cur.offsetStep - preset.step) < 1e-9 &&
      cur.count === preset.slots &&
      cur.reserveRight === preset.reserveRight
    ) {
      return
    }
    commitRectGlue({
      ...cur,
      offsetStep: preset.step,
      count: preset.slots,
      reserveRight: preset.reserveRight,
    })
  }

  const commitField = (id: FieldId, raw: string): boolean => {
    if (selRef.current.size !== 1) return false
    const v = round1(parseFloat(raw))
    if (!Number.isFinite(v)) return false
    const cur = linesRef.current[[...selRef.current][0]]
    if (!cur) return false
    const same =
      id === 'sx1'
        ? Math.abs(cur.x1 - v) < 1e-6
        : id === 'sy1'
          ? Math.abs(cur.y1 - v) < 1e-6
          : id === 'sx2'
            ? Math.abs(cur.x2 - v) < 1e-6
            : id === 'sy2'
              ? Math.abs(cur.y2 - v) < 1e-6
              : Math.abs(lineLen(cur) - v) < 1e-6
    if (same) return false
    editSel((l) => {
      if (id === 'sx1') l.x1 = v
      else if (id === 'sy1') l.y1 = v
      else if (id === 'sx2') l.x2 = v
      else if (id === 'sy2') l.y2 = v
      else {
        const len = lineLen(l)
        const L = Math.max(0.1, v)
        if (len < 1e-9) {
          l.x2 = round1(l.x1 + L)
          return
        }
        const ux = (l.x2 - l.x1) / len
        const uy = (l.y2 - l.y1) / len
        l.x2 = round1(l.x1 + ux * L)
        l.y2 = round1(l.y1 + uy * L)
      }
    })
    return true
  }

  const commitOpt = (key: OptNumKey, raw: string): boolean => {
    const v = round1(parseFloat(raw))
    if (!Number.isFinite(v)) return false
    if (Math.abs(optRef.current[key] - v) < 1e-6) return false
    const min = OPT_FIELDS.find((f) => f.key === key)?.min
    if (min !== undefined && v < min) return false
    setOpt({ [key]: v } as Partial<WalkOpt>)
    return true
  }

  const commitOffset = (i: number, raw: string): boolean => {
    const v = Math.round(parseFloat(raw) * 1000) / 1000
    if (!Number.isFinite(v)) return false
    const cur = optRef.current.strokeOffsets
    if (Math.abs((cur[i] ?? NaN) - v) < 1e-6) return false
    const next = cur.slice()
    next[i] = v
    setOpt({ strokeOffsets: next })
    return true
  }

  const addOffset = (): void => {
    const cur = optRef.current.strokeOffsets
    if (cur.length >= MAX_STROKE_OFFSETS) return
    const step = cur.length >= 2 ? cur[cur.length - 1] - cur[cur.length - 2] : 0.05
    const last = cur.length ? cur[cur.length - 1] : -0.025
    setOpt({ strokeOffsets: [...cur, Math.round((last + step) * 1000) / 1000] })
  }

  const delOffset = (i: number): void => {
    const cur = optRef.current.strokeOffsets
    if (i < 0 || i >= cur.length) return
    setOpt({ strokeOffsets: cur.filter((_, k) => k !== i) })
  }

  const resetOffsets = (): void => setOpt({ strokeOffsets: [...DEFAULT_STROKE_OFFSETS] })

  const blurOnEnter = (e: ReactKeyboardEvent<HTMLInputElement>): void => {
    if (e.key === 'Enter') e.currentTarget.blur()
  }

  /* ---------- 导入 / 导出动作 ---------- */
  const applyImportText = (text: string): void => {
    if (ringBoard) {
      setImportMsg({ text: '圆环盘请在右侧「圆环阵列」参数里编辑，不支持线条导入', err: true })
      return
    }
    if (rectBoard) {
      setImportMsg({ text: '矩形涂胶盘请在右侧「矩形涂胶」参数里编辑，不支持线条导入', err: true })
      return
    }
    try {
      const r = parseImportText(text)
      const strokes = r.lines.map((l) => ({ ...l }))
      let targetIdx = plateIndex
      if (r.model && r.model !== boardKey) {
        const idx = plates.findIndex(
          (pl) => matchBoardKey(pl.name, { W: pl.W, H: pl.H, zMax: pl.zMax, assetKey }) === r.model,
        )
        if (idx >= 0 && idx !== plateIndex) targetIdx = idx
      }
      if (targetIdx !== plateIndex) {
        /* 先记下导入内容再切盘：换盘 effect 会按目标盘键落线，避免被默认线覆盖 */
        const tpl = plates[targetIdx]
        const tBoard = matchBoardKey(tpl.name, {
          W: tpl.W,
          H: tpl.H,
          zMax: tpl.zMax,
          assetKey,
        })
        pendingImportRef.current = {
          key: boardDocKey(assetId, tpl, tBoard),
          strokes,
        }
        selectPlate(targetIdx)
      } else {
        pushHist()
        commit(strokes)
        setSel(new Set())
      }
      setImportMsg({
        text: `已导入 ${r.lines.length} 条线${r.model ? `（板 ${r.model}）` : ''}，可 Ctrl+Z 撤销`,
      })
    } catch (e) {
      setImportMsg({ text: '导入失败：' + (e instanceof Error ? e.message : String(e)), err: true })
    }
  }

  const onFilePick = (e: ChangeEvent<HTMLInputElement>): void => {
    const file = e.target.files?.[0]
    if (!file) return
    const fr = new FileReader()
    fr.onload = () => applyImportText(String(fr.result || ''))
    fr.onerror = () => setImportMsg({ text: '读取文件失败', err: true })
    fr.readAsText(file)
    e.target.value = ''
  }

  const doCopy = (): void => {
    const ta = outRef.current
    if (ta) {
      ta.focus()
      ta.select()
    }
    let ok = false
    try {
      ok = document.execCommand('copy')
    } catch {
      ok = false
    }
    if (navigator.clipboard?.writeText) void navigator.clipboard.writeText(exportText).catch(() => undefined)
    setCopyMsg(ok ? '✓ 已复制' : '已选中，按 Ctrl+C / ⌘C')
    window.setTimeout(() => setCopyMsg(''), 1500)
  }

  const doDownload = (): void => {
    const ext = code === 'gcode' ? 'gcode' : code === 'toml' ? 'toml' : 'json'
    const blob = new Blob([exportText], { type: 'text/plain;charset=utf-8' })
    const url = URL.createObjectURL(blob)
    const a = document.createElement('a')
    a.href = url
    const itemCount = rectBoard ? rectActive.length : lines.length
    a.download = `calib-path-${boardKey ?? 'plate'}-${itemCount}.${ext}`
    a.click()
    URL.revokeObjectURL(url)
  }

  const togglePlay = (): void => {
    if (playing) {
      setPlaying(false)
      setPlayIdx(0)
      return
    }
    if (!playSteps.length) return
    setPlayIdx(0)
    setPlaying(true)
  }

  /* ---------- 顶视交互（指针） ---------- */
  const svgRef = useRef<SVGSVGElement | null>(null)
  const dragRef = useRef<DragState | null>(null)

  const clientToBoard = (clientX: number, clientY: number): { x: number; y: number } | null => {
    const el = svgRef.current
    if (!el || !plate) return null
    const pt = el.createSVGPoint()
    pt.x = clientX
    pt.y = clientY
    const mat = el.getScreenCTM()
    if (!mat) return null
    const loc = pt.matrixTransform(mat.inverse())
    return { x: loc.x, y: plate.H - loc.y }
  }

  const distSeg = (q: { x: number; y: number }, l: Stroke): number => {
    const dx = l.x2 - l.x1
    const dy = l.y2 - l.y1
    const len = dx * dx + dy * dy
    let t = len ? ((q.x - l.x1) * dx + (q.y - l.y1) * dy) / len : 0
    t = Math.max(0, Math.min(1, t))
    return Math.hypot(q.x - (l.x1 + t * dx), q.y - (l.y1 + t * dy))
  }

  const onSvgPointerDown = (e: ReactPointerEvent<SVGSVGElement>): void => {
    if (view !== 'top' || !plate) return
    const target = e.target as Element
    const endAttr = target.getAttribute('data-end')
    const iAttr = target.getAttribute('data-i')
    const q = clientToBoard(e.clientX, e.clientY)
    if (!q) return
    if (target.getAttribute('data-zglue') === '1' && zGlueRef.current) {
      /* 编辑开关关时点格子不产生任何拖动：位置由档表真相源派生，防随手拖歪 */
      if (zGlueEdit && !moveMode) {
        dragRef.current = { type: 'zglue', start: q, orig: cloneZGlueDoc(zGlueRef.current) }
        e.currentTarget.setPointerCapture(e.pointerId)
      }
      return
    }
    if (endAttr === 'a' || endAttr === 'b') {
      const i = Number(iAttr)
      const ns = new Set(selRef.current)
      ns.add(i)
      setSel(ns)
      if (moveMode) dragRef.current = { type: 'end', i, end: endAttr, before: cloneStrokes(linesRef.current) }
    } else {
      let hit = -1
      let best = 0.9
      linesRef.current.forEach((l, idx) => {
        const d = distSeg(q, l)
        if (d < best) {
          best = d
          hit = idx
        }
      })
      if (hit >= 0) {
        const ns = !e.ctrlKey && !e.shiftKey && !selRef.current.has(hit) ? new Set<number>() : new Set(selRef.current)
        ns.add(hit)
        setSel(ns)
        if (moveMode) {
          dragRef.current = {
            type: 'move',
            ids: [...ns],
            start: q,
            orig: cloneStrokes(linesRef.current),
            before: cloneStrokes(linesRef.current),
          }
        }
      } else {
        setSel(new Set())
        dragRef.current = { type: 'box', start: q, cur: q }
        setBox({ x0: q.x, y0: q.y, x1: q.x, y1: q.y })
      }
    }
    e.currentTarget.setPointerCapture(e.pointerId)
  }

  const onSvgPointerMove = (e: ReactPointerEvent<SVGSVGElement>): void => {
    const d = dragRef.current
    if (!d || view !== 'top' || !plate) return
    const q = clientToBoard(e.clientX, e.clientY)
    if (!q) return
    if (d.type === 'end') {
      const cur = linesRef.current[d.i]
      if (!cur) return
      let nx = round1(q.x)
      let ny = round1(q.y)
      if (snapDrag) {
        const s = nearestSlot(slots, nx, ny, isHLine(cur))
        nx = s.x
        ny = s.y
      }
      const next = cloneStrokes(linesRef.current)
      const l = next[d.i]
      if (d.end === 'a') {
        l.x1 = nx
        l.y1 = ny
      } else {
        l.x2 = nx
        l.y2 = ny
      }
      commit(next)
    } else if (d.type === 'move') {
      const dx = q.x - d.start.x
      const dy = q.y - d.start.y
      const next = cloneStrokes(linesRef.current)
      for (const i of d.ids) {
        const o = d.orig[i]
        const l = next[i]
        if (!o || !l) continue
        let x1 = round1(o.x1 + dx)
        let y1 = round1(o.y1 + dy)
        let x2 = round1(o.x2 + dx)
        let y2 = round1(o.y2 + dy)
        if (snapDrag) {
          const mx = (x1 + x2) / 2
          const my = (y1 + y2) / 2
          const s = nearestSlot(slots, mx, my, isHLine({ x1, y1, x2, y2 }))
          const ox = s.x - mx
          const oy = s.y - my
          x1 = round1(x1 + ox)
          y1 = round1(y1 + oy)
          x2 = round1(x2 + ox)
          y2 = round1(y2 + oy)
        }
        next[i] = { ...l, x1, y1, x2, y2 }
      }
      commit(next)
    } else if (d.type === 'zglue') {
      const dx = round1(q.x - d.start.x)
      const dy = round1(q.y - d.start.y)
      commitZGlue({
        ...d.orig,
        shiftX: round1(d.orig.shiftX + dx),
        shiftY: round1(d.orig.shiftY + dy),
      })
    } else if (d.type === 'box') {
      d.cur = q
      setBox({
        x0: Math.min(d.start.x, q.x),
        y0: Math.min(d.start.y, q.y),
        x1: Math.max(d.start.x, q.x),
        y1: Math.max(d.start.y, q.y),
      })
    }
  }

  const onSvgPointerUp = (e: ReactPointerEvent<SVGSVGElement>): void => {
    const d = dragRef.current
    if (!d) return
    if (d.type === 'zglue') {
      if (JSON.stringify(d.orig) !== JSON.stringify(zGlueRef.current)) pushZHist(d.orig)
    } else if (d.type === 'box') {
      const q = clientToBoard(e.clientX, e.clientY) ?? d.cur
      const x0 = Math.min(d.start.x, q.x)
      const x1 = Math.max(d.start.x, q.x)
      const y0 = Math.min(d.start.y, q.y)
      const y1 = Math.max(d.start.y, q.y)
      const ns = new Set(selRef.current)
      linesRef.current.forEach((l, i) => {
        const mx = (l.x1 + l.x2) / 2
        const my = (l.y1 + l.y2) / 2
        if (mx >= x0 && mx <= x1 && my >= y0 && my <= y1) ns.add(i)
      })
      setSel(ns)
      setBox(null)
    } else if (JSON.stringify(d.before) !== JSON.stringify(linesRef.current)) {
      pushHist(d.before)
    }
    dragRef.current = null
  }

  /* ---------- 全局快捷键 ---------- */
  const actionsRef = useRef({
    undo: doUndo,
    redo: doRedo,
    del: delSelected,
    nudge: nudgeXY,
    selAll: selectAll,
  })
  actionsRef.current = { undo: doUndo, redo: doRedo, del: delSelected, nudge: nudgeXY, selAll: selectAll }

  /* 编辑器快捷键走统一仲裁：有模态框开着 / 页面不在前台 / 事件已被消费时一律让位 */
  usePageKeydown((e) => {
    const t = e.target as HTMLElement | null
    if (t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.tagName === 'SELECT')) return
    const mod = e.ctrlKey || e.metaKey
    const k = e.key.toLowerCase()
    const step = e.shiftKey ? 0.5 : 0.1
    if (mod && k === 'z') {
      e.preventDefault()
      if (e.shiftKey) actionsRef.current.redo()
      else actionsRef.current.undo()
    } else if (mod && k === 'y') {
      e.preventDefault()
      actionsRef.current.redo()
    } else if (k === 'delete' || k === 'backspace') {
      actionsRef.current.del()
    } else if (k === 'arrowleft') {
      e.preventDefault()
      actionsRef.current.nudge(-step, 0)
    } else if (k === 'arrowright') {
      e.preventDefault()
      actionsRef.current.nudge(step, 0)
    } else if (k === 'arrowup') {
      e.preventDefault()
      actionsRef.current.nudge(0, step)
    } else if (k === 'arrowdown') {
      e.preventDefault()
      actionsRef.current.nudge(0, -step)
    } else if (mod && k === 'a') {
      e.preventDefault()
      actionsRef.current.selAll()
    }
  })

  /* ---------- 渲染辅助 ---------- */
  const selOne = (() => {
    if (sel.size !== 1) return null
    const i = [...sel][0]
    const l = lines[i]
    return l ? { i, l } : null
  })()
  const selKey = selOne
    ? `${selOne.i}:${selOne.l.x1},${selOne.l.y1},${selOne.l.x2},${selOne.l.y2}`
    : 'none'
  const selSummary = selOne
    ? `#${selOne.i + 1} · 长 ${lineLen(selOne.l).toFixed(2)} mm`
    : sel.size > 1
      ? `选中 ${sel.size} 条 · 总长 ${[...sel]
          .reduce((acc, i) => acc + (lines[i] ? lineLen(lines[i]) : 0), 0)
          .toFixed(2)} mm`
      : '未选中线条'

  const statusLeft = !plate
    ? loading
      ? '正在读取模型网格…'
      : '还没有模型网格'
    : box
      ? `框选 ${(box.x1 - box.x0).toFixed(1)} × ${(box.y1 - box.y0).toFixed(1)} mm`
      : rectBoard && rectGlue
        ? `${asset?.path ?? ''} · 盘 ${plate.plateId ?? '—'} · ${plate.W.toFixed(2)} × ${plate.H.toFixed(2)} mm · 顶层 ${plate.zMax.toFixed(2)} mm · 精度 ${rectGlue.offsetStep} mm · 槽位 ${rectRects.length} 格（实际 ${rectRects.filter((r) => !r.reserved).length} 格${rectGlue.reserveRight && rectRects.some((r) => r.reserved) ? '，最右预留' : ''}） · 单框外圈 ${rectGlue.rectW.toFixed(3)}×${rectGlue.rectH.toFixed(3)} mm · 中心线范围 X[${rectBounds.minX.toFixed(2)}, ${rectBounds.maxX.toFixed(2)}] Y[${rectBounds.minY.toFixed(2)}, ${rectBounds.maxY.toFixed(2)}] · 轨迹 ${rectTotalLen.toFixed(1)} mm${loading ? ' · 刷新中…' : ''}`
        : `${asset?.path ?? ''} · 盘 ${plate.plateId ?? '—'} · ${plate.W.toFixed(2)} × ${plate.H.toFixed(2)} mm · 顶层 ${plate.zMax.toFixed(2)} mm${ringBoard && ringGrid ? ` · ${ringGrid.columns}×${ringGrid.rows} 圆环 · 半径 ${ringGrid.radius} mm · 最短空驶 ${ringTravel.toFixed(2)} mm` : ''}${loading ? ' · 刷新中…' : ''}`
  const playStep = playHead
  const statusRight = playStep
    ? `步 ${playIdx + 1}/${playSteps.length} · ${playStep.k} Z=${(playStep.z ?? 0).toFixed(2)} (${playStep.x.toFixed(2)}, ${playStep.y.toFixed(2)})`
    : ''

  const canEdit = !!plate && !loading

  const fieldInput = (
    id: FieldId,
    label: string,
    value: number,
    wide = false,
  ) => (
    <label key={id} className={wide ? `${p.field} ${p.fieldWide}` : p.field}>
      <span className={p.fieldLabel}>{label}</span>
      <input
        key={`${id}:${selKey}`}
        className={p.inp}
        type="text"
        inputMode="decimal"
        defaultValue={String(value)}
        onBlur={(e: FocusEvent<HTMLInputElement>) => {
          if (!commitField(id, e.target.value)) e.target.value = String(value)
        }}
        onKeyDown={blurOnEnter}
      />
    </label>
  )

  const ringFieldInput = (key: RingNumKey, label: string, value: number, unit = '') => (
    <div key={key} className={p.optRow}>
      <span className={p.optLabel}>{label}</span>
      <input
        key={`${key}:${value}`}
        className={p.inp}
        type="text"
        inputMode="decimal"
        defaultValue={String(value)}
        onBlur={(e: FocusEvent<HTMLInputElement>) => {
          if (!commitRingField(key, e.target.value)) e.target.value = String(value)
        }}
        onKeyDown={blurOnEnter}
      />
      <span className={p.optUnit}>{unit}</span>
    </div>
  )

  const rectFieldInput = (key: RectNumKey, label: string, value: number, unit = '') => (
    <div key={key} className={p.optRow}>
      <span className={p.optLabel}>{label}</span>
      <input
        key={`${key}:${value}`}
        className={p.inp}
        type="text"
        inputMode={key === 'count' ? 'numeric' : 'decimal'}
        defaultValue={String(value)}
        onBlur={(e: FocusEvent<HTMLInputElement>) => {
          if (!commitRectField(key, e.target.value)) e.target.value = String(value)
        }}
        onKeyDown={blurOnEnter}
      />
      <span className={p.optUnit}>{unit}</span>
    </div>
  )

  const zGlueFieldInput = (key: ZGlueNumKey | ZGlueRowNumKey, label: string, value: number, unit = '', rowIdx?: number) => (
    <div key={`${rowIdx ?? 'g'}-${key}`} className={p.optRow}>
      <span className={p.optLabel}>{label}</span>
      <input
        key={`${rowIdx ?? 'g'}-${key}:${value}`}
        className={p.inp}
        type="text"
        inputMode={key === 'count' ? 'numeric' : 'decimal'}
        defaultValue={String(value)}
        onBlur={(e: FocusEvent<HTMLInputElement>) => {
          const ok = rowIdx === undefined
            ? commitZGlueField(key as ZGlueNumKey, e.target.value)
            : commitZGlueRowField(rowIdx, key as ZGlueRowNumKey, e.target.value)
          if (!ok) e.target.value = String(value)
        }}
        onKeyDown={blurOnEnter}
      />
      <span className={p.optUnit}>{unit}</span>
    </div>
  )

  return (
    <div className={p.root}>
      <div className={p.topbar}>
        <div
          className={p.topGroup}
          title="工作台资产库里的校准模型（3MF，自动随资产更新刷新）"
        >
          <span className={p.topLabel}>模型资产</span>
          <SelectField
            label="模型资产"
            size="sm"
            value={assetId}
            options={
              assets.length === 0
                ? [{ value: '', label: '（暂无模型资产）' }]
                : assets.map((a) => ({
                    value: a.id,
                    label: `${a.display || a.name} · ${a.path.split('/').pop() ?? ''}`,
                  }))
            }
            onChange={(v) => selectAsset(v)}
          />
        </div>
        <div className={p.topGroup} title="3MF 内的盘（按盘名认板；认不出的板可手动加线）">
          <span className={p.topLabel}>盘</span>
          <SelectField
            label="盘"
            size="sm"
            value={String(plateIndex)}
            disabled={!plates.length}
            options={plates.map((pl, i) => ({
              value: String(i),
              label: `${pl.plateId != null ? `盘 ${pl.plateId} · ` : ''}${shortPlateName(pl.name)}`,
            }))}
            onChange={(v) => selectPlate(Number(v))}
          />
        </div>
        <button className={`${c.btn} ${c.btnSm}`} onClick={reload} title="重新读取资产清单与网格">
          刷新
        </button>
        {loading && <span className={p.chip}>正在读取网格…</span>}

        {!ringBoard && !rectBoard && (
          <div className={p.topGroup}>
            <span className={p.topLabel}>走法</span>
            <button className={`${c.btn} ${c.btnSm} ${mode === 'ease' ? c.btnOn : ''}`} onClick={() => setMode('ease')}>
              新路径
            </button>
            <button className={`${c.btn} ${c.btnSm} ${mode === 'legacy' ? c.btnOn : ''}`} onClick={() => setMode('legacy')}>
              原 XY
            </button>
            <button className={`${c.btn} ${c.btnSm} ${mode === 'both' ? c.btnOn : ''}`} onClick={() => setMode('both')}>
              对比
            </button>
          </div>
        )}

        <div className={p.topRight}>
          <button className={`${c.btn} ${c.btnSm} ${view === 'top' ? c.btnOn : ''}`} onClick={() => setView('top')}>
            顶视编辑
          </button>
          <button className={`${c.btn} ${c.btnSm} ${view === 'iso' ? c.btnOn : ''}`} onClick={() => setView('iso')}>
            3D 视图
          </button>
          {!ringBoard && !rectBoard && (
            <button
              className={`${c.btn} ${c.btnSm} ${moveMode ? c.btnOn : ''}`}
              onClick={() => setMoveMode((v) => !v)}
              title={moveMode ? '当前可拖线身 / 端点改坐标；点此关掉拖动' : '点线只选中；点此开启拖动移动'}
            >
              {moveMode ? '拖动移动 · 开' : '拖动移动 · 关'}
            </button>
          )}
          {ringBoard ? (
            <span className={p.chip}>
              圆环 <b>{rings.length}</b> · 半径 {ringGrid ? ringGrid.radius : '—'} mm
            </span>
          ) : rectBoard ? (
            <span className={p.chip}>
              矩形 <b>{rectActive.length}</b>/{rectRects.length} 格（{rectGlue?.reserveRight ? '最右预留' : '全部'}） · 精度{' '}
              {rectGlue?.offsetStep ?? '—'} mm
            </span>
          ) : (
            <>
              <span className={p.chip} title={info ? `${info.path}（${info.bytes} 字节）` : undefined}>
                线 <b>{lines.length}</b>
              </span>
              <span className={p.chip}>
                选中 <b>{sel.size}</b>
              </span>
            </>
          )}
          <span className={p.chip}>{plate ? `${plate.W.toFixed(1)}×${plate.H.toFixed(1)} mm` : '—'}</span>
        </div>
      </div>

      {error && (
        <div className={p.errorBox}>
          <strong>读取模型失败：</strong>
          <span>{error}</span>
          <span className={p.spacer} />
          <button className={`${c.btn} ${c.btnSm}`} onClick={reload}>
            重试
          </button>
        </div>
      )}
      {draftErr && (
        <div className={p.errorBox}>
          <strong>校准路径草稿：</strong>
          <span>{draftErr}</span>
        </div>
      )}

      <div className={p.publishBar}>
        <div className={p.publishInfo}>
          <span className={p.publishItem} title={draftPath}>
            <b>草稿</b>
            {dirty
              ? '有编辑没保存'
              : calibBoard?.draftDiffersFromFormal
                ? rectBoard
                  ? `与正式配置不同（矩形参数改动 ${calibBoard.draftChangedRectCount} 项）`
                  : ringBoard
                    ? `与正式配置不同（圆环参数改动 ${calibBoard.draftChangedRingCount} 项）`
                    : `与正式配置不同（改动 ${calibBoard.draftChangedStrokeCount} 条）`
                : '与正式配置一致'}
          </span>
          <span className={p.publishItem} title={calib?.formalPath ?? 'presets/calibration_models.toml'}>
            <b>正式</b>
            <code>{shortSha(calib?.formalSha256, 8)}</code>
          </span>
          <span
            className={p.publishItem}
            title={calib?.otaPath ?? 'presets/assets/calibration/calibration_models.toml'}
          >
            <b>OTA</b>
            {!calib ? '—' : calib.formalMatchesOta ? '一致' : '不一致'}
          </span>
          <span className={p.publishItem} title={calib?.runtime.fallbackReason ?? undefined}>
            <b>运行时</b>
            {!calib
              ? '—'
              : calib.runtime.matchesFormal
                ? `一致（${calib.runtime.source}）`
                : `还是旧档表（${calib.runtime.source}）`}
          </span>
          <span
            className={p.publishItem}
            title={`交付目录：${calib?.delivered.catalogPath ?? 'preset-data/production/delivery/catalog.json'}`}
          >
            <b>交付目录</b>
            {!calib ? '—' : calib.delivered.matchesFormal ? '已刷新' : '待重新生成'}
          </span>
        </div>
        <div className={p.publishActs}>
          <button
            className={`${c.btn} ${c.btnSm} ${c.btnPrimary}`}
            onClick={() => setApplyOpen(true)}
            disabled={!applyable}
            title={applyDisabledReason ?? '先看校验与差异，确认后才写正式配置与 OTA 副本'}
          >
            应用为正式配置…
          </button>
          <button
            className={`${c.btn} ${c.btnSm}`}
            onClick={() => setHistoryOpen(true)}
            title="查看历次正式应用记录与历史运动路径（完整版本在 git）"
          >
            应用历史…
          </button>
        </div>
      </div>
      {calibErr && (
        <div className={p.errorBox}>
          <strong>校准档表状态：</strong>
          <span>{calibErr}</span>
          <span className={p.spacer} />
          <button className={`${c.btn} ${c.btnSm}`} onClick={refreshCalib}>
            重试
          </button>
        </div>
      )}
      {calib && calib.warnings.length > 0 && (
        <div className={p.publishWarn}>
          {calib.warnings.map((w, i) => (
            <div key={i}>· {w}</div>
          ))}
        </div>
      )}

      <div className={p.cols}>
        <aside className={p.side}>
          {ringBoard ? (
            <div className={p.block}>
              <div className={p.blockTitle}>
                <span>圆环阵列</span>
                <small>{ringGrid ? `${ringGrid.columns}×${ringGrid.rows} · ${rings.length} 环` : '—'}</small>
              </div>
              {ringGrid ? (
                <>
                  <p className={p.muted}>
                    <b>青绿色圆 + 圆心点</b>＝从 3MF 网格提取的真实 STL 圆片位置与圆心（{stlDiscs.length} 个）；
                    <b>蓝紫色螺旋线</b>＝涂胶路径（外圈 + 内部螺线填充）。两层直接叠在一起，能看每个胶点相对 STL 圆片的位置、偏移与大小。
                  </p>
                  <p className={p.muted}>
                    最中间环偏移 0（与中心 STL 圆片同心），其余相对各自 STL 圆片按每格 ({ringGrid.offsetStepX}, {ringGrid.offsetStepY}) mm 偏移（X
                    右为正、Y 上为正，当前范围 ±
                    {(((ringGrid.columns - 1) / 2) * Math.abs(ringGrid.offsetStepX)).toFixed(2)} mm）—— 非中心环相对各自圆片错开是刻意的候选偏移，打印后选与圆片最重合的一环。
                  </p>
                  <p className={p.muted}>
                    半径 {ringGrid.radius} mm · 填充间距 {ringGrid.fillGap} mm
                    {ringGrid.fillGap > 0 ? '（内部已填充）' : '（只画外圈）'} · 顺序「{ringGrid.order === 'shortest' ? '最短路径' : ringGrid.order === 'row' ? '按行' : '按列'}」 · 相邻空驶总长 {ringTravel.toFixed(2)} mm。
                  </p>
                </>
              ) : (
                <p className={p.muted}>正在读取圆环参数…</p>
              )}
            </div>
          ) : rectBoard ? (
            <div className={p.block}>
              <div className={p.blockTitle}>
                <span>矩形涂胶范围</span>
                <small>
                  {rectGlue
                    ? `精度 ${rectGlue.offsetStep} · ${rectRects.length} 槽位（涂 ${rectActive.length}${rectReserved > 0 ? '，最右预留' : ''}） · ${rectGlue.rectW.toFixed(2)}×${rectGlue.rectH.toFixed(2)} mm`
                    : '—'}
                </small>
              </div>
              {rectGlue ? (
                <>
                  <p className={p.muted}>
                    <b>半透明矩形</b>＝涂胶范围（与路径外框完全一致：单个{' '}
                    {rectGlue.rectW.toFixed(3)} × {rectGlue.rectH.toFixed(3)} mm，不额外放大 / 不按线宽内缩）；
                    {rectReserved > 0 && <b>虚线框＝最右预留槽位（暂不涂胶）</b>}；
                    <b>外圈 / 内圈</b>＝两道矩形框（内圈单边内缩 {rectGlue.loopInset} mm）；
                    <b>斜向蛇形</b>＝45° 之字填充（填充区单边内缩 {rectGlue.fillInset} mm，步距 {rectGlue.fillStep} mm）。
                  </p>
                          <p className={p.muted}>
                    <b>中位锚点（中间矩形左缘）</b>在 ({rectGlue.centerX}, {rectGlue.centerY}) mm；每列按
                    <b> {rectGlue.offsetStep} mm</b> 偏移（基准间距 {rectGlue.pitch} + 偏移{' '}
                    {rectGlue.offsetStep} = <b>{Math.round((rectGlue.pitch + rectGlue.offsetStep) * 1000) / 1000} mm</b>）；
                    左缘最外左偏{' '}
                    {Math.round(Math.floor((rectGlue.count - 1) / 2) * rectGlue.offsetStep * 1000) / 1000}{' '}
                    mm、右偏{' '}
                    {Math.round(
                      (rectGlue.count - 1 - Math.floor((rectGlue.count - 1) / 2) - (rectGlue.reserveRight ? 1 : 0)) *
                        rectGlue.offsetStep *
                        1000,
                    ) / 1000}{' '}
                    mm。
                  </p>
                  <p className={p.muted}>
                    槽位 {rectRects.length} 格 · 实际涂胶 {rectActive.length} 格
                    {rectReserved > 0 ? `（最右 ${rectReserved} 格预留，暂不涂胶）` : ''} · 路径总范围 X[
                    {rectBounds.minX.toFixed(3)}, {rectBounds.maxX.toFixed(3)}] Y[{rectBounds.minY.toFixed(4)},{' '}
                    {rectBounds.maxY.toFixed(4)}] mm · 轨迹总长 {rectTotalLen.toFixed(1)} mm。
                  </p>
                  <p className={p.muted}>
                    盘网格 {plate ? `${plate.W.toFixed(2)} × ${plate.H.toFixed(2)} × ${plate.zMax.toFixed(2)}` : '—'} mm；
                    新 X 校准模型切片实测挤出盒 150.85 × 26.412 mm（已排除支撑）。
                  </p>
                </>
              ) : (
                <p className={p.muted}>正在读取矩形涂胶参数…</p>
              )}
            </div>
          ) : (
            <>
              <div className={p.block}>
                <div className={p.blockTitle}>
                  <span>选中线</span>
                  <small>{selSummary}</small>
                </div>
                {selOne ? (
                  <div className={p.fields}>
                    {fieldInput('sx1', '起点 X', selOne.l.x1)}
                    {fieldInput('sy1', '起点 Y', selOne.l.y1)}
                    {fieldInput('sx2', '终点 X', selOne.l.x2)}
                    {fieldInput('sy2', '终点 Y', selOne.l.y2)}
                    {fieldInput('slen', '长度（mm，以起点伸缩终点）', Number(lineLen(selOne.l).toFixed(2)), true)}
                  </div>
                ) : (
                  <p className={p.muted}>
                    {sel.size > 1 ? `已选 ${sel.size} 条；用下方方向键微调或吸附槽` : '点一条线可看 / 改起点、终点与长度'}
                  </p>
                )}
              </div>

              <div className={p.block}>
                <div className={p.blockTitle}>
                  <span>线条</span>
                </div>
                <div className={p.grid3}>
                  <button className={`${c.btn} ${c.btnSm}`} onClick={addH}>
                    ＋ 横线
                  </button>
                  <button className={`${c.btn} ${c.btnSm}`} onClick={addV}>
                    ＋ 竖线
                  </button>
                  <button className={`${c.btn} ${c.btnSm}`} onClick={addAny}>
                    ＋ 任意
                  </button>
                </div>
                <div className={p.grid2}>
                  <button className={`${c.btn} ${c.btnSm}`} onClick={delSelected} disabled={!sel.size}>
                    删除选中
                  </button>
                  <button className={`${c.btn} ${c.btnSm}`} onClick={dupSelected} disabled={!sel.size}>
                    复制选中
                  </button>
                </div>
              </div>

              <div className={p.block}>
                <div className={p.blockTitle}>
                  <span>选择与镜像</span>
                </div>
                <div className={p.grid3}>
                  <button className={`${c.btn} ${c.btnSm}`} onClick={selectAll}>
                    全选
                  </button>
                  <button className={`${c.btn} ${c.btnSm}`} onClick={selectNone}>
                    取消
                  </button>
                  <button className={`${c.btn} ${c.btnSm}`} onClick={selectInvert}>
                    反选
                  </button>
                  <button className={`${c.btn} ${c.btnSm}`} onClick={selectH}>
                    只选横线
                  </button>
                  <button className={`${c.btn} ${c.btnSm}`} onClick={selectV}>
                    只选竖线
                  </button>
                </div>
                <div className={p.grid2}>
                  <button className={`${c.btn} ${c.btnSm}`} onClick={flipH} disabled={!sel.size}>
                    左右镜像
                  </button>
                  <button className={`${c.btn} ${c.btnSm}`} onClick={flipV} disabled={!sel.size}>
                    上下镜像
                  </button>
                </div>
              </div>

              <div className={p.block}>
                <div className={p.blockTitle}>
                  <span>微调选中</span>
                  <small>mm</small>
                </div>
                <div className={p.grid4}>
                  <button className={`${c.btn} ${c.btnSm}`} onClick={() => nudgeXY(0, 0.1)} disabled={!sel.size}>
                    ↑0.1
                  </button>
                  <button className={`${c.btn} ${c.btnSm}`} onClick={() => nudgeXY(0, -0.1)} disabled={!sel.size}>
                    ↓0.1
                  </button>
                  <button className={`${c.btn} ${c.btnSm}`} onClick={() => nudgeXY(-0.1, 0)} disabled={!sel.size}>
                    ←0.1
                  </button>
                  <button className={`${c.btn} ${c.btnSm}`} onClick={() => nudgeXY(0.1, 0)} disabled={!sel.size}>
                    →0.1
                  </button>
                  <button className={`${c.btn} ${c.btnSm}`} onClick={() => nudgeXY(0, 0.5)} disabled={!sel.size}>
                    ↑0.5
                  </button>
                  <button className={`${c.btn} ${c.btnSm}`} onClick={() => nudgeXY(0, -0.5)} disabled={!sel.size}>
                    ↓0.5
                  </button>
                  <button className={`${c.btn} ${c.btnSm}`} onClick={() => nudgeXY(-0.5, 0)} disabled={!sel.size}>
                    ←0.5
                  </button>
                  <button className={`${c.btn} ${c.btnSm}`} onClick={() => nudgeXY(0.5, 0)} disabled={!sel.size}>
                    →0.5
                  </button>
                </div>
                <button
                  className={`${c.btn} ${c.btnSm} ${p.fullBtn}`}
                  onClick={snapSelected}
                  disabled={!sel.size || !slots.slotY.length}
                  title="把选中线的中线吸到最近的刻度槽"
                >
                  吸附槽
                </button>
              </div>
            </>
          )}

          <div className={p.block}>
            <div className={p.blockTitle}>
              <span>显示</span>
            </div>
            <div className={p.switchList}>
              {(
                [
                  ...(zGlueBoard
                    ? [
                        { key: 'zGlue', label: 'Z 涂胶格子', on: showZGlue, set: setShowZGlue },
                        { key: 'zGlueEdit', label: '编辑格子（开启后可拖动）', on: zGlueEdit, set: setZGlueEdit },
                      ]
                    : ringBoard
                      ? [{ key: 'stlDiscs', label: 'STL 圆片轮廓（3MF）', on: showStlDiscs, set: setShowStlDiscs }]
                    : rectBoard
                      ? [
                          { key: 'rectRange', label: '半透明涂胶范围', on: showRectRange, set: setShowRectRange },
                          { key: 'stlDiscs', label: '参考范围轮廓（带涂胶 STL）', on: showStlDiscs, set: setShowStlDiscs },
                        ]
                      : [
                          { key: 'snap', label: '拖动时自动吸附', on: snapDrag, set: setSnapDrag },
                          { key: 'slot', label: '槽中心参考', on: showSlot, set: setShowSlot },
                        ]),
                  { key: 'grid', label: '1 mm 网格', on: showGrid, set: setShowGrid },
                  { key: 'base', label: '底板 / 实体', on: showBase, set: setShowBase },
                  ...(ringBoard || rectBoard
                    ? []
                    : [{ key: 'teeth', label: '刻度齿（最高层）', on: showTeeth, set: setShowTeeth }]),
                ] as const
              ).map((it) => (
                <label key={it.key} className={p.switch}>
                  <input
                    className={p.switchInput}
                    type="checkbox"
                    checked={it.on}
                    onChange={(e) => it.set(e.target.checked)}
                  />
                  <span className={p.switchTrack} />
                  <span>{it.label}</span>
                  <span className={p.switchState}>{it.on ? '开' : '关'}</span>
                </label>
              ))}
            </div>
          </div>

          <p className={p.hint}>
            {ringBoard
              ? '切到盘 5（校准模型-wPlane.005.stl）就是圆环盘。右侧「走法 → 圆环阵列」可改胶圈半径、内部填充间距、偏移步距、中心、行列、间距、分段数、顺序与起点；画布上青绿轮廓是 STL 圆片，蓝紫线是胶。'
              : rectBoard
                ? '第 7 盘（与盘 5 同名但外形 143.5×27.06）是新增的 X 矩形涂胶盘。右侧「走法 → 矩形涂胶」可改宽高、间距、数量、起点与内缩/填充步距；画布上青绿半透明块是涂胶范围，绿线是双圈与 45° 之字填充。'
                : zGlueBoard
                  ? 'Z 涂胶盘：浅绿小方格就是后处理实际要涂的 Z 校准格子，格内数字是高度偏移值（由档表派生，旧式档依次往下压）。优先在右侧「走法 → Z 涂胶格子」填精确数值；要拖动画布格子，先打开左侧「编辑格子」开关。Ctrl+Z 撤销 / Ctrl+Y 重做。'
                  : '点线选中、框选或 Ctrl / Shift 点击多选；改位置用上面的坐标框、微调按钮或方向键（Shift = 0.5 mm）。要拖线身 / 端点，先点右上角「拖动移动 · 开」。Ctrl+Z 撤销 / Ctrl+Y 重做。'}
          </p>
          <p className={p.hint}>
            {`这里改的是草稿（${draftPath}）：页头「保存改动」只保存草稿，后处理不读它。正式生效要走上方「应用为正式配置…」（校验 → 看差异 → 确认）。`}
          </p>
        </aside>

        <section className={p.stage}>
          <div className={p.stageTop}>
            <div className={p.legend}>
              {ringBoard ? (
                <>
                  <span className={p.legendItem}>
                    <i className={`${p.legendLine} ${p.legendEase}`} />
                    涂胶轨迹（含内部填充）
                  </span>
                  <span className={p.legendItem}>
                    <i
                      className={p.legendLine}
                      style={{ background: 'var(--cp-stl-disc)', height: 3 }}
                    />
                    STL 圆片轮廓 / 圆心
                  </span>
                  <span className={p.legendItem}>
                    <i className={`${p.legendLine} ${p.legendTravel}`} />
                    空驶（虚线）
                  </span>
                  <span className={p.legendItem}>上方数字 = 涂胶顺序</span>
                </>
              ) : zGlueBoard ? (
                <>
                  <span className={p.legendItem}>
                    <i
                      className={p.legendLine}
                      style={{ background: 'var(--cp-zglue-fill)', height: 8, border: '1px solid var(--cp-zglue-edge)' }}
                    />
                    Z 涂胶格子（档表派生）
                  </span>
                  <span className={p.legendItem}>
                    <i className={p.legendLine} style={{ background: 'var(--cp-board-teeth)', height: 8 }} />
                    STL 齿块
                  </span>
                  <span className={p.legendItem}>格内数字 = 高度偏移 mm</span>
                </>
              ) : rectBoard ? (
                <>
                  <span className={p.legendItem}>
                    <i
                      className={p.legendLine}
                      style={{ background: 'var(--cp-stl-fill)', height: 8, opacity: 0.75 }}
                    />
                    涂胶范围（= 路径外框）
                  </span>
                  <span className={p.legendItem}>
                    <i className={`${p.legendLine} ${p.legendEase}`} />
                    外圈 / 内圈 + 45° 之字填充
                  </span>
                  <span className={p.legendItem}>
                    <i className={`${p.legendLine} ${p.legendTravel}`} />
                    空驶（虚线）
                  </span>
                  <span className={p.legendItem}>上方数字 = 矩形顺序</span>
                </>
              ) : (
                <>
                  <span className={p.legendItem}>
                    <i className={`${p.legendLine} ${p.legendEase}`} />
                    新·涂胶
                  </span>
                  <span className={p.legendItem}>
                    <i className={`${p.legendLine} ${p.legendLegacy}`} />
                    原·斜降
                  </span>
                  <span className={p.legendItem}>
                    <i className={`${p.legendLine} ${p.legendTravel}`} />
                    空驶
                  </span>
                  <span className={p.legendItem}>
                    <i className={`${p.legendLine} ${p.legendSel}`} />
                    选中
                  </span>
                  <span className={p.legendItem}>
                    <i className={p.legendLineDash} />
                    槽中心
                  </span>
                  <span className={p.legendItem}>
                    <i className={`${p.legendLine} ${p.legendBoard}`} />
                    刻度齿
                  </span>
                </>
              )}
            </div>
            {view === 'iso' && (
              <span className={p.isoControls}>
                Z 放大 ×
                <input
                  className={p.inp}
                  type="number"
                  min={1}
                  max={20}
                  step={1}
                  value={zScale}
                  onChange={(e) => {
                    const v = parseFloat(e.target.value)
                    if (Number.isFinite(v)) setZScale(Math.max(1, Math.min(20, v)))
                  }}
                />
                <button className={`${c.btn} ${c.btnSm}`} onClick={() => setResetKey((k) => k + 1)}>
                  复位
                </button>
                <span>左键旋转 · 滚轮缩放 · 右键平移</span>
              </span>
            )}
          </div>

          <div className={p.canvasWrap}>
            {plate && layers && view === 'top' && (
              <CalibTopSvg
                plate={plate}
                layers={layers}
                lines={lines}
                rings={ringBoard ? rings : undefined}
                ringGrid={ringBoard ? ringGrid : null}
                stlDiscs={ringBoard ? stlDiscs : undefined}
                rectPlan={rectBoard ? rectPlan : null}
                zGlue={zGlueBoard ? zGlue : null}
                showZGlue={showZGlue}
                zGlueEditable={zGlueEdit && !moveMode}
                showRectRange={showRectRange}
                showStlDiscs={showStlDiscs}
                sel={sel}
                slots={slots}
                showGrid={showGrid}
                showSlot={showSlot}
                showBase={showBase}
                showTeeth={ringBoard ? false : showTeeth}
                showPath={opt.showPath}
                both={mode === 'both'}
                moveMode={moveMode}
                runs={runs}
                playHead={playHead}
                box={box}
                svgRef={svgRef}
                onPointerDown={onSvgPointerDown}
                onPointerMove={onSvgPointerMove}
                onPointerUp={onSvgPointerUp}
              />
            )}
            {plate && view === 'iso' && (
              <CalibPath3D
                plate={plate}
                runs={runs}
                zScale={zScale}
                resetKey={resetKey}
                playHead={playHead}
                themeDark={themeDark}
              />
            )}
            {!plate && (
              <p className={p.muted} style={{ padding: 18 }}>
                {loading ? '正在读取资产库里的校准模型…' : '没有可用的模型盘，检查资产库里的校准模型 3MF。'}
              </p>
            )}
          </div>

          <div className={p.statusBar}>
            <span title={statusLeft}>{statusLeft}</span>
            <span className={p.statusR}>{statusRight}</span>
          </div>
        </section>

        <aside className={`${p.side} ${p.sideRight}`}>
          <div className={p.topGroup}>
            <button
              className={`${c.btn} ${c.btnSm} ${rightTab === 'walk' ? c.btnOn : ''}`}
              onClick={() => setRightTab('walk')}
            >
              走法
            </button>
            <button
              className={`${c.btn} ${c.btnSm} ${rightTab === 'export' ? c.btnOn : ''}`}
              onClick={() => setRightTab('export')}
            >
              导出 / 导入
            </button>
          </div>

          {rightTab === 'walk' ? (
            <>
              <p className={p.hint}>
                {ringBoard
                  ? '圆环阵列：最中间圆环偏移 0，其余按每格偏移步距在 X/Y 方向偏移；按最短路径排序，环与环之间抬笔空驶。'
                  : rectBoard
                    ? '矩形涂胶：每个矩形依次画内圈 → 外圈 → 45° 之字填充；子路径之间抬笔空驶，胶面不拖线。'
                    : zGlueBoard
                      ? 'Z 涂胶格子：按排逐格涂胶，格内数字是每格相对基准层的高度偏移（mm），直接拖动或输入坐标调整落点。'
                      : MODE_DESC[mode]}
              </p>
              <div className={p.block}>
                <div className={p.blockTitle}>
                  <span>走法开关</span>
                </div>
                <div className={p.switchList}>
                  {(
                    [
                      ...(ringBoard || rectBoard
                        ? []
                        : [{ key: 'roundTrip', label: '新路径：一个来回（偏移为空时生效）' }]),
                      { key: 'rightAngle', label: '新路径：直角落笔' },
                      { key: 'noDwell', label: '新路径：无等待（不写 G4）' },
                      {
                        key: 'showPath',
                        label: ringBoard || rectBoard ? '显示空驶虚线连线（胶路常显）' : '显示完整走法与空驶',
                      },
                    ] as const
                  ).map((it) => {
                    const on = Boolean(opt[it.key as keyof WalkOpt])
                    return (
                      <label key={it.key} className={p.switch}>
                        <input
                          className={p.switchInput}
                          type="checkbox"
                          checked={on}
                          onChange={(e) => setOpt({ [it.key]: e.target.checked } as Partial<WalkOpt>)}
                        />
                        <span className={p.switchTrack} />
                        <span>{it.label}</span>
                        <span className={p.switchState}>{on ? '开' : '关'}</span>
                      </label>
                    )
                  })}
                </div>
              </div>

              {ringBoard && ringGrid && (
                <div className={p.block}>
                  <div className={p.blockTitle}>
                    <span>圆环阵列</span>
                    <small>参数可调</small>
                  </div>
                  <div className={p.optList}>
                    {ringFieldInput('radius', '胶圈半径', ringGrid.radius, 'mm')}
                    {ringFieldInput('fillGap', '内部填充间距', ringGrid.fillGap, 'mm')}
                    {ringFieldInput('spacing', '圆环间距', ringGrid.spacing, 'mm')}
                    {ringFieldInput('offsetStepX', 'X 偏移步距', ringGrid.offsetStepX, 'mm')}
                    {ringFieldInput('offsetStepY', 'Y 偏移步距', ringGrid.offsetStepY, 'mm')}
                    {ringFieldInput('centerX', '阵列中心 X', ringGrid.centerX, 'mm')}
                    {ringFieldInput('centerY', '阵列中心 Y', ringGrid.centerY, 'mm')}
                    {ringFieldInput('columns', '列数', ringGrid.columns)}
                    {ringFieldInput('rows', '行数', ringGrid.rows)}
                    {ringFieldInput('segments', '每圆分段数', ringGrid.segments)}
                    <div className={p.optRow}>
                      <span className={p.optLabel}>顺序</span>
                      <SelectField
                        label="顺序"
                        size="sm"
                        value={ringGrid.order}
                        options={[
                          { value: 'shortest', label: '最短路径（最近邻 + 2-opt）' },
                          { value: 'row', label: '按行' },
                          { value: 'col', label: '按列' },
                        ]}
                        onChange={(v) => commitRingEnum('order', v as RingGridSpec['order'])}
                      />
                      <span />
                    </div>
                    <div className={p.optRow}>
                      <span className={p.optLabel}>起点</span>
                      <SelectField
                        label="起点"
                        size="sm"
                        value={ringGrid.start}
                        options={[
                          { value: 'center', label: '中心圆环' },
                          { value: 'first', label: '第一环（左下）' },
                        ]}
                        onChange={(v) => commitRingEnum('start', v as RingGridSpec['start'])}
                      />
                      <span />
                    </div>
                  </div>
                  <p className={p.hint}>
                    半径改小就直接改「胶圈半径」（当前默认 1.5 mm，小于圆片外壁约 1.74 mm）。「内部填充间距」= 相邻内圈的径向间距：默认 0.4 mm 先画一圈外圈、再一圈圈往里螺线填到圆心（实心胶点）；填 0（或不小于半径）就只画外圈一圈。改完点画布外任意处生效，再点页头「保存改动」写草稿，「应用为正式配置」后后处理按此生成。
                  </p>
                </div>
              )}

              {rectBoard && rectGlue && (
                <div className={p.block}>
                  <div className={p.blockTitle}>
                    <span>矩形涂胶</span>
                    <small>参数可调 · 实时预览</small>
                  </div>
                  <div className={p.optList}>
                    {rectFieldInput('rectW', '矩形宽（路径外框）', rectGlue.rectW, 'mm')}
                    {rectFieldInput('rectH', '矩形高（路径外框）', rectGlue.rectH, 'mm')}
                    {rectFieldInput('count', '槽位总数（含预留）', rectGlue.count)}
                    {rectFieldInput('centerX', '中位锚点 X（中间矩形左缘）', rectGlue.centerX, 'mm')}
                    {rectFieldInput('centerY', '矩形中心 Y', rectGlue.centerY, 'mm')}
                    {rectFieldInput('pitch', '基准间距（垫块中心距）', rectGlue.pitch, 'mm')}
                    {rectFieldInput('offsetStep', '每列偏移步距（= 精度）', rectGlue.offsetStep, 'mm')}
                    {rectFieldInput('loopInset', '内圈内缩', rectGlue.loopInset, 'mm')}
                    {rectFieldInput('fillInset', '填充内缩', rectGlue.fillInset, 'mm')}
                    {rectFieldInput('fillStep', '填充步距', rectGlue.fillStep, 'mm')}
                    <div className={p.optRow}>
                      <span className={p.optLabel}>校准精度</span>
                      <span style={{ display: 'flex', gap: 4, flexWrap: 'wrap' }}>
                        {RECT_PRECISION_PRESETS.map((preset) => {
                          const active =
                            Math.abs(rectGlue.offsetStep - preset.step) < 1e-9 &&
                            rectGlue.count === preset.slots &&
                            rectGlue.reserveRight === preset.reserveRight
                          return (
                            <button
                              key={preset.step}
                              type="button"
                              className={`${c.btn} ${c.btnSm} ${active ? c.btnOn : ''}`}
                              onClick={() => applyRectPrecision(preset.step)}
                              title={`精度 ${preset.step} mm · ${preset.slots} 格${preset.reserveRight ? '（最右 1 格预留）' : ''}`}
                            >
                              {preset.step} mm
                            </button>
                          )
                        })}
                      </span>
                      <span />
                    </div>
                  </div>
                  <p className={p.hint}>
                    坐标为模型归零后的局部 mm；<b>中间槽位是 0 点锚点、固定不动</b>（中心 X=
                    {rectGlue.centerX}、Y={rectGlue.centerY}），左右分别按所选精度的步距依次错开
                    {rectGlue.offsetStep} / {Math.round(rectGlue.offsetStep * 2000) / 1000} / … mm。精度档（按四份参照
                    STL）：0.2→9 格全画、0.5→9 格全画、1.0→9 格（最右 1 格预留，实际 8 格）、2.0→9
                    格（最右 1 格预留，实际 8 格）；当前
                    {rectGlue.reserveRight ? '最右格预留、暂不生成涂胶路径。' : '全部格子生成涂胶路径。'}矩形宽高就是给定路径外框
                    {rectGlue.rectW}×{rectGlue.rectH} mm，<b>不额外放大、不按线宽补偿</b>。后处理前也会弹出精度选择，结果说明页会显示所选精度与左右偏移。
                  </p>
                </div>
              )}

              {zGlueBoard && zGlue && (
                <div className={p.block}>
                  <div className={p.blockTitle}>
                    <span>Z 涂胶格子</span>
                    <small>数值优先 · 实时预览</small>
                  </div>
                  <div className={p.optList}>
                    {zGlueFieldInput('shiftX', '整体 X 平移', zGlue.shiftX, 'mm')}
                    {zGlueFieldInput('shiftY', '整体 Y 平移', zGlue.shiftY, 'mm')}
                    {!zGlue.legacy && (
                      <>
                        {zGlueFieldInput('squareW', '方块宽', zGlue.squareW, 'mm')}
                        {zGlueFieldInput('squareH', '方块高', zGlue.squareH, 'mm')}
                      </>
                    )}
                    {zGlue.rows.map((r, i) => (
                      <div key={i} className={p.block} style={{ padding: '6px 0' }}>
                        <div className={p.optLabel}>
                          第 {i + 1} 排（偏移{' '}
                          {r.offsets.map((o) => (o >= 0 ? '+' : '') + o.toFixed(1)).join(' / ')}
                          {zGlue.legacy ? ' · 内核派生' : ''}）
                        </div>
                        {zGlueFieldInput('x', '首格 X', r.x, 'mm', i)}
                        {zGlueFieldInput('y', '首格 Y', r.y, 'mm', i)}
                        {zGlueFieldInput('spacing', '格间距', r.spacing, 'mm', i)}
                        {zGlueFieldInput('count', '格数', r.count, '', i)}
                      </div>
                    ))}
                  </div>
                  <p className={p.hint}>
                    浅绿小方格与格内数字由档表唯一真相源派生（旧式档偏移 +0.5 起步、每格 -0.1 依次往下压，不写回档表），坐标原点 = 模型包围盒左下角、+X 向右、+Y 向上。<b>优先在上方填数值</b>；要拖动画布格子整体平移，先打开左侧「编辑格子」开关（默认关，防误拖）。改完点页头「保存改动」写草稿，再点「应用为正式配置」后处理按此落点。
                  </p>
                </div>
              )}

              {!ringBoard && !rectBoard && !zGlueBoard && (
                <div className={p.block}>
                  <div className={p.blockTitle}>
                    <span>偏移趟次</span>
                    <small>相对标准线垂直偏移 mm</small>
                  </div>
                  <div className={p.optList}>
                    {opt.strokeOffsets.map((o, i) => (
                      <div key={i} className={p.offsetRow}>
                        <span className={p.optLabel}>
                          第 {i + 1} 趟 {i % 2 === 0 ? '去' : '回'}
                        </span>
                        <input
                          key={`off:${i}:${o}`}
                          className={p.inp}
                          type="text"
                          inputMode="decimal"
                          defaultValue={String(o)}
                          onBlur={(e: FocusEvent<HTMLInputElement>) => {
                            if (!commitOffset(i, e.target.value)) e.target.value = String(o)
                          }}
                          onKeyDown={blurOnEnter}
                        />
                        <button
                          className={p.offsetDel}
                          title="删除这一趟"
                          onClick={() => delOffset(i)}
                          disabled={!canEdit}
                        >
                          ×
                        </button>
                      </div>
                    ))}
                  </div>
                  <div className={p.topGroup} style={{ marginTop: 8 }}>
                    <button
                      className={`${c.btn} ${c.btnSm}`}
                      onClick={addOffset}
                      disabled={!canEdit || opt.strokeOffsets.length >= MAX_STROKE_OFFSETS}
                    >
                      + 加一趟
                    </button>
                    <button
                      className={`${c.btn} ${c.btnSm}`}
                      onClick={resetOffsets}
                      disabled={!canEdit}
                    >
                      恢复默认 4 趟
                    </button>
                  </div>
                  <p className={p.hint}>
                    每条标准线按上面的偏移逐趟画，原线本身留空；偶数趟沿原线方向、奇数趟反向，趟与趟之间落笔衔接。
                    清空全部趟则回退到「一个来回」单线走法。
                  </p>
                </div>
              )}

              <div className={p.block}>
                <div className={p.blockTitle}>
                  <span>速度与高度</span>
                </div>
                <div className={p.optList}>
                  {OPT_FIELDS.map((f) => (
                    <div key={f.key} className={p.optRow}>
                      <span className={p.optLabel}>{f.label}</span>
                      <input
                        key={`${f.key}:${opt[f.key]}`}
                        className={p.inp}
                        type="text"
                        inputMode="decimal"
                        defaultValue={String(opt[f.key])}
                        onBlur={(e: FocusEvent<HTMLInputElement>) => {
                          if (!commitOpt(f.key, e.target.value)) e.target.value = String(opt[f.key])
                        }}
                        onKeyDown={blurOnEnter}
                      />
                      <span className={p.optUnit}>{f.unit}</span>
                    </div>
                  ))}
                  {!ringBoard && !rectBoard && (
                    <div className={p.optRow}>
                      <span className={p.optLabel}>线序</span>
                      <SelectField
                        label="线序"
                        size="sm"
                        value={opt.order}
                        options={[
                          { value: 'seq', label: '按列表顺序' },
                          { value: 'hfirst', label: '先横后竖' },
                          { value: 'vfirst', label: '先竖后横' },
                        ]}
                        onChange={(v) => setOpt({ order: v as OrderMode })}
                      />
                      <span />
                    </div>
                  )}
                </div>
                <p className={p.hint}>
                  {ringBoard
                    ? '涂胶速度 / 空驶速度 / 首层高 / 胶面 Z 偏移 / 等待秒数只影响本页预览与导出；「应用为正式配置」写入 圆环阵列参数 + 直落 / 抬笔高度 / 无等待 三项走法。'
                    : rectBoard
                      ? '涂胶速度 / 空驶速度 / 首层高 / 胶面 Z 偏移 / 等待秒数 / 抬笔高度只影响本页预览与导出；「应用为正式配置」写入 矩形涂胶参数 + 直落 / 抬笔高度 / 无等待 三项走法，后处理按 insertBeforeZ = 0.4 生成。'
                      : '涂胶速度 / 空驶速度 / 首层高 / 胶面 Z 偏移 / 等待秒数 / 线序只影响本页预览与导出；「应用为正式配置」写入 线条清单 + 偏移趟次 / 来回 / 直落 / 抬笔高度 / 无等待 五项走法。'}
                </p>
              </div>

              <div className={p.block}>
                <div className={p.blockTitle}>
                  <span>操作</span>
                </div>
                <button className={`${c.btn} ${c.btnPrimary} ${p.fullBtn}`} onClick={togglePlay}>
                  {playing ? '■ 停止播放' : '▶ 播放当前走法动画'}
                </button>
                <button className={`${c.btn} ${c.btnSm} ${p.fullBtn}`} onClick={resetDefaults} disabled={!canEdit}>
                  {ringBoard
                    ? '恢复默认 9×9 圆环'
                    : rectBoard
                      ? '恢复默认 0.2 精度（9 格）'
                      : '恢复默认 11 横 + 11 竖'}
                </button>
                <p className={p.hint}>
                  {ringBoard
                    ? '恢复默认会把阵列中心放回板中心（W/2, H/2）、9×9、间距 5 mm、半径 1.5 mm、填充间距 0.4 mm、偏移步距 0.2 mm。'
                    : rectBoard
                      ? '恢复默认：精度 0.2 mm（9 格全画）、路径外框 10.679×21.674、中位锚点（中间矩形左缘）(71.75, 13.5306)、基准间距 15、内圈内缩 0.457、填充内缩 0.846、填充步距 0.656 mm。'
                      : '默认线按当前板测得的刻度基准铺放（L 阶梯每格 (i−5)×0.2 mm）；认不出的板（如 Z 偏移板）不给默认线，可手动加线。'}
                </p>
              </div>
            </>
          ) : (
            <>
              <div className={p.block}>
                <div className={p.blockTitle}>
                  <span>导出</span>
                </div>
                <div className={p.topGroup}>
                  {(['gcode', 'toml', 'json'] as const).map((k) => (
                    <button
                      key={k}
                      className={`${c.btn} ${c.btnSm} ${code === k ? c.btnOn : ''}`}
                      onClick={() => setCode(k)}
                    >
                      {k === 'gcode' ? 'G-code' : k === 'toml' ? 'TOML' : 'JSON'}
                    </button>
                  ))}
                </div>
                <textarea ref={outRef} className={p.codeBox} readOnly spellCheck={false} value={exportText} />
                <div className={p.grid2}>
                  <button className={`${c.btn} ${c.btnSm} ${c.btnPrimary}`} onClick={doCopy}>
                    复制
                  </button>
                  <button className={`${c.btn} ${c.btnSm}`} onClick={doDownload}>
                    下载文件
                  </button>
                </div>
                {copyMsg && <p className={p.msgOk}>{copyMsg}</p>}
                <p className={p.hint}>
                  {ringBoard
                    ? code === 'toml'
                      ? 'TOML 圆环阵列参数：可对照正式档表或发给后处理侧。'
                      : code === 'gcode'
                        ? 'G-code 片段（圆环阵列预览）用于核对走法与坐标；实际生效需「应用为正式配置」。'
                        : '留档 / 分享：含板号、尺寸、圆环参数与规划结果。'
                    : rectBoard
                      ? code === 'toml'
                        ? 'TOML 矩形涂胶参数：可对照后处理档表或发给后处理侧。'
                        : code === 'gcode'
                          ? 'G-code 片段（矩形涂胶预览：双周圈 + 45° 之字填充）用于核对走法与坐标；实际生效需「应用为正式配置」。'
                          : '留档 / 分享：含板号、尺寸、矩形参数与规划结果。'
                      : code === 'toml'
                        ? 'TOML strokes 草稿：可粘回「导入」或发给后处理侧对照。'
                        : code === 'gcode'
                          ? 'G-code 片段用于核对走法与坐标；实际生效需写回档表 / 后处理。'
                          : '留档 / 分享：含板号、尺寸、参数与线条。'}
                </p>
              </div>

              {!ringBoard && !rectBoard && (
                <div className={p.block}>
                  <div className={p.blockTitle}>
                    <span>导入</span>
                  </div>
                  <textarea
                    className={`${p.codeBox} ${p.importBox}`}
                    spellCheck={false}
                    value={importText}
                    onChange={(e) => setImportText(e.target.value)}
                    placeholder="粘贴 JSON / TOML strokes / 本工具导出的 G-code，再点「解析并导入」"
                  />
                  <div className={p.grid2}>
                    <button className={`${c.btn} ${c.btnSm} ${c.btnPrimary}`} onClick={() => applyImportText(importText)}>
                      解析并导入
                    </button>
                    <button className={`${c.btn} ${c.btnSm}`} onClick={() => fileRef.current?.click()}>
                      选择文件…
                    </button>
                  </div>
                  <input
                    ref={fileRef}
                    type="file"
                    accept=".json,.toml,.txt,.gcode,.nc,.gco"
                    style={{ display: 'none' }}
                    onChange={onFilePick}
                  />
                  {importMsg && <p className={importMsg.err ? p.msgErr : p.msgOk}>{importMsg.text}</p>}
                  <p className={p.hint}>导入会替换当前线条（可 Ctrl+Z 撤销）。支持 .json / .toml / .txt / .gcode。</p>
                </div>
              )}
            </>
          )}
        </aside>
      </div>

      {applyOpen && draftKey !== '' && (
        <CalibApplyModal
          boardKey={draftKey}
          onClose={() => setApplyOpen(false)}
          onApplied={(res: CalibApplyResult) => {
            setCalib(res.state)
            setCalibErr(null)
          }}
        />
      )}
      {historyOpen && (
        <CalibHistoryModal
          canLoad={canApplyBoard}
          ringBoard={ringBoard}
          rectBoard={rectBoard}
          onLoadDraft={loadDraftFromHistory}
          onClose={() => setHistoryOpen(false)}
        />
      )}
    </div>
  )
}
