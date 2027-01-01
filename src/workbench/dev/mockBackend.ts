/*
 * 测试用 IPC 桩 —— **只有显式 `?mock=1` 才装**（2026-10-02 定，见 main.tsx）。
 *
 * 它不是产品运行时的能力，是**探针的测试后端**：
 *
 *   · 正常人跑 `tauri:workbench:dev` / 生产构建 → **永远走真 Tauri IPC**，这段不装。
 *     以前是"dev 且没有 Tauri 就自动装"，于是浏览器里打开工作台看起来能跑，
 *     读的却是一份手写夹具 —— 与真盘上的 `workbench/bootstrap.json` 毫无关系，
 *     "我在终端改了配置界面没变"就是这么来的。
 *   · `scripts/probes/*.mjs` 跑在 vite preview + 浏览器里，本来就该显式说"我要桩"：
 *     启动时带上 `?mock=1`（探针自己加）。
 *
 * 为什么还需要它：参数台的验收判据是 C14 README 里那些**量过的数**
 * （行高 43/39、G-code 框 172×88、模态框 630×547、弃用四处落法……），
 * 量它们必须让页面带着数据渲染起来，而在浏览器里没有 Tauri `invoke`。
 * 这个桩把一份**手写夹具**（形状 = api.ts 的 DTO 手抄镜像）从
 * `window.__TAURI_INTERNALS__.invoke` 后面喂给界面，让验收可以在浏览器里做。
 *
 * 边界（重要）：
 *  - 这里**没有任何业务判定**搬进前端 —— 夹具里的弃用标记、blocked 句子、
 *    impact 等，都是照真后端的行为**手工预填/按同一规则现算的测试数据**，
 *    判据的唯一出处仍在 src-tauri；
 *  - **桩里的值与真盘无关**：`wb_set_bootstrap` 只写内存、不做 GitHub → raw 规范化
 *    （那是真后端 `delivery::normalize_bootstrap_url` 的活，有单元测试钉着）——
 *    所以别拿浏览器里的行为当"配置生效了"的证据；
 *  - 写路径在这里是**内存里的假草稿**，落盘、快照、指纹这些一概没有。
 */

type Json = Record<string, unknown>

/**
 * 显示名留空时的兜底 —— 与 `views/BundlesPage.tsx` 的 `expectedBundleDisplay`
 * **同一条口径**（这里不去 import 视图文件：桩要能不依赖 React 单独跑）。
 * 以前这里写死 `'推荐'`，于是新建出来的套餐全同名（作者 2026-10-16 点名的病）。
 */
const fallbackDisplay = (id: string): string => id.trim()

/**
 * 「生成预览」桩里回的那张 webp（1×1 透明）—— **只是让预览这条路能跑通**：
 * 探针要验的是"按了按钮有没有拿到一张能显示的图"，真内容由 `render.rs` 在真机上烧。
 * （base64 直接写死；演示后端没有图像编码器，也不该为它引一个。）
 */
const MOCK_SHOT_B64 =
  'UklGRiIAAABXRUJQVlA4TBYAAAAvAAAAAAfQ//73gIiJ7n8AAAA='

type MockCalibWalk = {
  roundTrip: boolean
  rightAngle: boolean
  noDwell: boolean
  liftZ: number
  strokeOffsets: number[]
}

const MOCK_CALIB_DEFAULT_OFFSETS = [-0.075, -0.025, 0.025, 0.075]

/* 「校准路径」草稿桩：内存里一份同形 `CalibStrokesDoc`（空盘表 + 默认参数） */
let MOCK_CALIB_STROKES_STATE: Json = {
  opt: {
    roundTrip: true,
    rightAngle: true,
    noDwell: true,
    showPath: true,
    strokeSpeed: 0,
    travelSpeed: 150,
    firstLayer: 0.2,
    strokeZ: 0,
    liftZ: 3,
    dwell: 3,
    order: 'seq',
    strokeOffsets: [...MOCK_CALIB_DEFAULT_OFFSETS],
  },
  boards: [],
}

/* 「校准路径」正式应用桩：只记内存里的轻量状态（不是真文件系统） */
const MOCK_CALIB_EASE_BOARD = 'calibration-combined::校准模型-Precise EASE.stl'
const MOCK_CALIB_RING_BOARD = 'calibration-combined::校准模型-wPlane.005.stl'
const MOCK_CALIB_RECT_BOARD = 'calibration-combined::校准模型-wPlane.005.stl#p7'
const MOCK_CALIB_RECT_GLUE: Json = {
  rectW: 10.679,
  rectH: 21.674,
  count: 9,
  centerX: 71.75,
  centerY: 13.5306,
  pitch: 15,
  offsetStep: 0.2,
  reserveRight: false,
  loopInset: 0.457,
  fillInset: 0.846,
  fillStep: 0.656,
}
const MOCK_CALIB_RING_GRID: Json = {
  centerX: 27.5,
  centerY: 27.5,
  columns: 9,
  rows: 9,
  spacing: 5,
  radius: 1.5,
  fillGap: 0.4,
  offsetStepX: 0.2,
  offsetStepY: 0.2,
  segments: 24,
  order: 'shortest',
  start: 'center',
}
const mockCalibSha = (label: string): string => `${label}${'0'.repeat(64)}`.slice(0, 64)
const MOCK_CALIB_FORMAL: {
  sha256: string
  strokes: Json[]
  walk: MockCalibWalk
} = {
  sha256: mockCalibSha('a1'),
  strokes: [],
  walk: {
    roundTrip: true,
    rightAngle: true,
    noDwell: true,
    liftZ: 3,
    strokeOffsets: [...MOCK_CALIB_DEFAULT_OFFSETS],
  },
}
const MOCK_RING_FORMAL: { ringGrid: Json } = { ringGrid: { ...MOCK_CALIB_RING_GRID } }
const MOCK_RECT_FORMAL: { rectGlue: Json } = { rectGlue: { ...MOCK_CALIB_RECT_GLUE } }
let MOCK_CALIB_OTA_SHA = MOCK_CALIB_FORMAL.sha256
let MOCK_CALIB_DRAFT_SHA = mockCalibSha('d1')
const MOCK_CALIB_LEDGER: Json[] = []
const MOCK_CALIB_VERSIONS = new Map<string, { strokes: Json[]; walk: Json; ringGrid?: Json; rectGlue?: Json; kind?: string; profileId?: string }>()
MOCK_CALIB_VERSIONS.set(MOCK_CALIB_FORMAL.sha256, {
  strokes: [],
  walk: MOCK_CALIB_FORMAL.walk as unknown as Json,
  kind: 'strokes',
  profileId: 'xy-ease',
})

const mockCalibBoardEntry = (key: string): Json | undefined => {
  const boards = (MOCK_CALIB_STROKES_STATE.boards as Json[] | undefined) ?? []
  return boards.find((b) => b.key === key)
}

const mockCalibDraftStrokes = (): Json[] => {
  const board = mockCalibBoardEntry(MOCK_CALIB_EASE_BOARD)
  return ((board?.strokes as Json[] | undefined) ?? []).map((s) => ({ ...s }))
}

const mockCalibDraftRing = (): Json | null => {
  const board = mockCalibBoardEntry(MOCK_CALIB_RING_BOARD)
  return board?.ringGrid && typeof board.ringGrid === 'object' ? { ...(board.ringGrid as Json) } : null
}

const mockCalibDraftRect = (): Json | null => {
  const board = mockCalibBoardEntry(MOCK_CALIB_RECT_BOARD)
  return board?.rectGlue && typeof board.rectGlue === 'object' ? { ...(board.rectGlue as Json) } : null
}

const mockCalibDraftWalk = (): MockCalibWalk => {
  const opt = (MOCK_CALIB_STROKES_STATE.opt as Json | undefined) ?? {}
  return {
    roundTrip: opt.roundTrip !== false,
    rightAngle: opt.rightAngle !== false,
    noDwell: opt.noDwell !== false,
    liftZ: typeof opt.liftZ === 'number' ? opt.liftZ : 3,
    strokeOffsets: Array.isArray(opt.strokeOffsets)
      ? (opt.strokeOffsets as number[])
      : [...MOCK_CALIB_DEFAULT_OFFSETS],
  }
}

const mockCalibChanges = (before: Json[], after: Json[]): Json[] => {
  const out: Json[] = []
  const n = Math.max(before.length, after.length)
  for (let i = 0; i < n; i++) {
    const b = before[i]
    const a = after[i]
    const same =
      b && a
        ? ['x1', 'y1', 'x2', 'y2'].every((k) => Math.abs(Number(b[k]) - Number(a[k])) < 1e-9)
        : b === a
    if (!same) {
      out.push({
        index: i,
        ...(b ? { before: b } : {}),
        ...(a ? { after: a } : {}),
      })
    }
  }
  return out
}

const mockCalibWalkChanges = (before: MockCalibWalk, after: MockCalibWalk): Json[] => {
  const rows: [string, unknown, unknown][] = [
    ['strokeOffsets', before.strokeOffsets, after.strokeOffsets],
    ['roundTrip', before.roundTrip, after.roundTrip],
    ['plungeRightAngle', before.rightAngle, after.rightAngle],
    ['liftZ', before.liftZ, after.liftZ],
    ['noDwell', before.noDwell, after.noDwell],
  ]
  return rows
    .filter(([, b, a]) =>
      Array.isArray(b) && Array.isArray(a)
        ? JSON.stringify(b) !== JSON.stringify(a)
        : typeof b === 'number'
          ? Math.abs(b - (a as number)) >= 1e-9
          : b !== a,
    )
    .map(([key, b, a]) => ({
      key,
      before: Array.isArray(b) ? `[${b.join(', ')}]` : String(b),
      after: Array.isArray(a) ? `[${a.join(', ')}]` : String(a),
    }))
}

const mockCalibRingChanges = (before: Json, after: Json | null): Json[] => {
  if (!after) return [{ key: 'ringGrid', before: '（有）', after: '（无）' }]
  const keys = ['centerX', 'centerY', 'columns', 'rows', 'spacing', 'radius', 'fillGap', 'offsetStepX', 'offsetStepY', 'segments', 'order', 'start']
  return keys
    .filter((k) => before[k] !== after[k])
    .map((k) => ({ key: k, before: String(before[k]), after: String(after[k]) }))
}

const mockCalibRectChanges = (before: Json, after: Json | null): Json[] => {
  if (!after) return [{ key: 'rectGlue', before: '（有）', after: '（无）' }]
  const keys = ['rectW', 'rectH', 'count', 'centerX', 'centerY', 'pitch', 'offsetStep', 'reserveRight', 'loopInset', 'fillInset', 'fillStep']
  return keys
    .filter((k) => before[k] !== after[k])
    .map((k) => ({ key: k, before: String(before[k]), after: String(after[k]) }))
}

const mockCalibState = (): Json => {
  const strokes = mockCalibDraftStrokes()
  const walk = mockCalibDraftWalk()
  const changes = mockCalibChanges(MOCK_CALIB_FORMAL.strokes, strokes)
  const walkChanges = mockCalibWalkChanges(MOCK_CALIB_FORMAL.walk, walk)
  const ring = mockCalibDraftRing()
  const ringChanges = mockCalibRingChanges(MOCK_RING_FORMAL.ringGrid, ring)
  const rect = mockCalibDraftRect()
  const rectChanges = mockCalibRectChanges(MOCK_RECT_FORMAL.rectGlue, rect)
  return {
    formalPath: 'presets/calibration_models.toml',
    formalExists: true,
    formalSha256: MOCK_CALIB_FORMAL.sha256,
    formalValid: true,
    formalError: null,
    formalStrokeCount: MOCK_CALIB_FORMAL.strokes.length,
    formalMatchesOta: MOCK_CALIB_FORMAL.sha256 === MOCK_CALIB_OTA_SHA,
    otaPath: 'presets/assets/calibration/calibration_models.toml',
    otaExists: true,
    otaSha256: MOCK_CALIB_OTA_SHA,
    draftPath: 'presets/calib-strokes.toml',
    draftExists: true,
    draftSha256: MOCK_CALIB_DRAFT_SHA,
    draftError: null,
    draftEase1Exists: true,
    draftStrokeCount: strokes.length,
    draftDiffersFromFormal: changes.length > 0 || walkChanges.length > 0,
    draftChangedStrokeCount: changes.length,
    draftWalkDiffers: walkChanges.length > 0,
    mappedBoardKey: MOCK_CALIB_EASE_BOARD,
    profileId: 'xy-ease',
    boards: [
      {
        boardKey: MOCK_CALIB_EASE_BOARD,
        profileId: 'xy-ease',
        kind: 'strokes',
        draftExists: mockCalibBoardEntry(MOCK_CALIB_EASE_BOARD) !== undefined,
        draftStrokeCount: strokes.length,
        draftRingExists: false,
        draftDiffersFromFormal: changes.length > 0 || walkChanges.length > 0,
        draftChangedStrokeCount: changes.length,
        draftWalkDiffers: walkChanges.length > 0,
        draftChangedRingCount: 0,
        draftRectExists: false,
        draftChangedRectCount: 0,
        canApply: strokes.length > 0,
        formalValid: true,
        formalError: null,
      },
      {
        boardKey: MOCK_CALIB_RING_BOARD,
        profileId: 'xy-ring',
        kind: 'ringGrid',
        draftExists: ring !== null,
        draftStrokeCount: 0,
        draftRingExists: ring !== null,
        draftDiffersFromFormal: ringChanges.length > 0,
        draftChangedStrokeCount: 0,
        draftWalkDiffers: false,
        draftChangedRingCount: ringChanges.length,
        draftRectExists: false,
        draftChangedRectCount: 0,
        canApply: ring !== null,
        formalValid: true,
        formalError: null,
      },
      {
        boardKey: MOCK_CALIB_RECT_BOARD,
        profileId: 'xoffset-rect',
        kind: 'rectGlue',
        draftExists: rect !== null,
        draftStrokeCount: 0,
        draftRingExists: false,
        draftDiffersFromFormal: rectChanges.length > 0,
        draftChangedStrokeCount: 0,
        draftWalkDiffers: false,
        draftChangedRingCount: 0,
        draftRectExists: rect !== null,
        draftChangedRectCount: rectChanges.length,
        canApply: rect !== null,
        formalValid: true,
        formalError: null,
      },
    ],
    runtime: {
      source: 'ota',
      sha256: MOCK_CALIB_FORMAL.sha256,
      matchesFormal: true,
      fallbackReason: null,
    },
    delivered: {
      catalogPath: 'preset-data/production/delivery/catalog.json',
      expectedSha256: MOCK_CALIB_FORMAL.sha256,
      matchesFormal: true,
    },
    historyCount: MOCK_CALIB_LEDGER.length,
    canApply: strokes.length > 0,
    warnings: [],
  }
}

const mockCalibPreview = (boardKey: string): Json => {
  const isRing = boardKey === MOCK_CALIB_RING_BOARD
  const isRect = boardKey === MOCK_CALIB_RECT_BOARD
  if (boardKey !== MOCK_CALIB_EASE_BOARD && !isRing && !isRect) {
    throw { code: 'INVALID_ARGUMENT', message: '这块盘不参与后处理，不能应用为正式配置', traceId: 'mock' }
  }
  const strokes = isRing || isRect ? [] : mockCalibDraftStrokes()
  const walk = mockCalibDraftWalk()
  const ring = isRing ? mockCalibDraftRing() : null
  const rect = isRect ? mockCalibDraftRect() : null
  const changes = isRing || isRect ? [] : mockCalibChanges(MOCK_CALIB_FORMAL.strokes, strokes)
  const walkChanges = mockCalibWalkChanges(MOCK_CALIB_FORMAL.walk, walk).filter(
    (w) => (!isRing && !isRect) || (w.key !== 'strokeOffsets' && w.key !== 'roundTrip'),
  )
  const ringChanges = isRing ? mockCalibRingChanges(MOCK_RING_FORMAL.ringGrid, ring) : []
  const rectChanges = isRect ? mockCalibRectChanges(MOCK_RECT_FORMAL.rectGlue, rect) : []
  const candidateSha = mockCalibSha('c' + MOCK_CALIB_DRAFT_SHA.slice(0, 6))
  const valid = isRing
    ? ring !== null && Number(ring.radius) > 0
    : isRect
      ? rect !== null && Number(rect.rectW) > 0
      : strokes.length > 0 && walk.liftZ > 0
  const unchanged =
    changes.length === 0 &&
    walkChanges.length === 0 &&
    ringChanges.length === 0 &&
    rectChanges.length === 0 &&
    MOCK_CALIB_FORMAL.sha256 === MOCK_CALIB_OTA_SHA
  return {
    boardKey,
    profileId: isRing ? 'xy-ring' : isRect ? 'xoffset-rect' : 'xy-ease',
    kind: isRing ? 'ringGrid' : isRect ? 'rectGlue' : 'strokes',
    draftPath: 'presets/calib-strokes.toml',
    draftSha256: MOCK_CALIB_DRAFT_SHA,
    formalPath: 'presets/calibration_models.toml',
    formalSha256: MOCK_CALIB_FORMAL.sha256,
    otaPath: 'presets/assets/calibration/calibration_models.toml',
    otaSha256: MOCK_CALIB_OTA_SHA,
    candidateFormalSha256: valid ? candidateSha : null,
    candidateOtaSha256: valid ? candidateSha : null,
    strokeCountBefore: MOCK_CALIB_FORMAL.strokes.length,
    strokeCountAfter: strokes.length,
    currentStrokes: isRing || isRect ? [] : MOCK_CALIB_FORMAL.strokes,
    nextStrokes: strokes,
    currentRingGrid: isRing ? MOCK_RING_FORMAL.ringGrid : null,
    nextRingGrid: ring,
    currentRectGlue: isRect ? MOCK_RECT_FORMAL.rectGlue : null,
    nextRectGlue: rect,
    currentWalk: MOCK_CALIB_FORMAL.walk,
    nextWalk: walk,
    changes,
    walkChanges,
    ringChanges,
    rectChanges,
    changedStrokeCount: changes.length,
    valid,
    validationError: valid ? null : '候选正式档表校验不过（mock）',
    unchanged,
    formalMatchesOta: MOCK_CALIB_FORMAL.sha256 === MOCK_CALIB_OTA_SHA,
    runtime: { source: 'ota', sha256: MOCK_CALIB_FORMAL.sha256, matchesFormal: true, fallbackReason: null },
    runtimeMatchesCandidate: candidateSha === MOCK_CALIB_FORMAL.sha256,
    delivered: {
      catalogPath: 'preset-data/production/delivery/catalog.json',
      expectedSha256: MOCK_CALIB_FORMAL.sha256,
      matchesFormal: true,
    },
    deliveredMatchesCandidate: candidateSha === MOCK_CALIB_FORMAL.sha256,
    warnings: [],
  }
}

/* 「图片教程」桩：内存里一份同形夹具（形状 = `TutorialsView`，文字只带中文底稿） */
let MOCK_TUTORIALS_STATE: Json[] = [
  {
    id: 'postproc',
    name: '后处理脚本怎么填',
    platform: 'macos',
    title: '后处理脚本怎么填',
    lead: '切片软件不会自己跑后处理，要在这个框里填一次命令。',
    note: '也可以在首选项里打开「开发者模式」',
    steps: [{ text: '回本软件点「复制脚本」' }, { text: '切片软件里切到「工艺」，点「高级」', note: '普通模式看不到这一项' }],
    pages: [{ asset: 'guide-bambu-advanced', step: 2, caption: 'Bambu Studio 准备页：「工艺」那一行的「高级」开关' }],
  },
]


/* ---------- 词表（照抄 domain/wording.rs 的字面量） ---------- */

const WORDS: Json = {
  build: {
    built: { label: '已生成', explain: '磁盘里的生成物和当前配方一致，不用重新生成' },
    stale: { label: '待更新', explain: '磁盘里已经有上一版产物，配方改过了还没重新生成 —— 生成之后客户端才会拿到新的' },
    neverBuilt: { label: '未生成', explain: '还没生成过，客户端现在下载不到这一版' },
    noResources: { label: '配方文件缺失', explain: '这个版本没有配方文件 —— 这是异常，不是正常状态：版本一建出来就该带着配方文件。参数照样能看能改，但生成不了' },
  },
  artifact: {
    fresh: { label: '已生成', explain: '所有该有产物的版本都是最新的' },
    stale: { label: '待更新', explain: '有版本的配方改过了，产物还没跟上' },
    missing: { label: '未生成', explain: '一个产物都还没生成过' },
  },
  save: { saved: { label: '已保存', explain: null }, dirty: { label: '未保存', explain: null } },
  bbsAssign: {
    assigned: { label: '已分配', explain: '在某个套餐里，客户端装那个套餐就会拿到' },
    optional: { label: '可选', explain: '没进任何套餐，客户端能手动下' },
    archiveOnly: { label: '仅归档', explain: '客户端完全不知道这个文件存在' },
  },
  identity: {
    inBundle: { label: '进套餐', explain: '客户端首页按版本自动下载 —— 进套餐在套餐页管，资产库不直接设' },
    optional: { label: '可选', explain: '客户端预设页看得到，用户手动下载' },
    bundled: { label: '随包', explain: '构建期随程序包带进客户端，不下载不更新，页面上也不出现' },
    archiveOnly: { label: '仅归档', explain: '仓库里留着，客户端完全不消费' },
  },
  bbsSource: {
    own: { label: '本版本单独一份', explain: '这个版本自己挑的曲线清单' },
    inheritedFromMachine: { label: '跟随机型', explain: '用机型默认那份清单' },
  },
  origin: {
    factory: { label: '出厂', explain: '注册表里的默认值，全机型共用' },
    machine: { label: '机型', explain: '这台机器的基线，没自己写过的版本都跟着它' },
    version: { label: '版本', explain: '这个版本自己钉着的值' },
  },
  level: { machine: { label: '机型基线', explain: null }, version: { label: '版本', explain: null } },
  visibility: {
    menu: { label: '菜单可见', explain: '客户端的菜单里能看到、能下载' },
    archiveOnly: { label: '仅归档', explain: '文件在仓库里，但客户端看不到' },
  },
  bulkKind: {
    detaching: { label: '挂回继承', explain: null },
    changing: { label: '改值', explain: null },
    noChange: { label: '值不变', explain: null },
  },
  placeholder: {
    blank: '空',
    notApplicable: '不适用',
    undeclared: '未声明',
    unconfigured: '未配置',
    unsupported: '暂不支持',
  },
  disabled: {
    detachNothing: '这一层没有单独设过这一项，本来就是继承来的',
    detachReady: '删掉这一层的这一项，让它跟着上一层变',
    blockedByCondition: '上一项没打开，这一项现在不生效，所以不让改',
    notApplicable: '这台机型没有这一项，不是值为空',
    bulkRefusesGcode: 'G-code 不做批量：一段多行脚本被整体盖掉是不可逆的误操作，请逐列点开改',
    buildBlocked: '有阻断问题没解决，生成一定会出错',
    buildNothingToDo: '所有产物都和当前配方一致，没有要生成的',
    buildNoResources: '这一版没有可交付的产物，生成不出东西来',
    nothingToSave: '没有未保存的改动',
    nothingToUndo: '没有可以撤销的操作',
    notUndoable: '删除和生成记录不进撤销栈；删掉的版本在回收站里',
    deprecatedWriteBlocked: '已弃用，不能改（上游已标记）',
    deleteAssetInUse: '还有套餐装着它，或还有机型把它当图 / 图标用 —— 先解除引用',
    publishBlocked: '有阻断问题没解决，不许发布',
  },
  empty: {
    noIssues: '都过了 —— 没有阻断、没有待办、没有提示',
    trashEmpty: '回收站是空的',
    noDisabledFallback: '当前没有关掉的回退规则',
    matrixNoMatch: '没有匹配的参数',
    matrixNoCols: '先勾选要对照的列',
    matrixSearchSpansAllTabs: '搜索跨全部分类',
    selectBundle: '左边选一个套餐',
    selectAsset: '左边选一条文件，这里显示它被谁引用',
  },
  relate: { goFixIt: '去改那一项', showAnyway: '仍然展开看', foldBack: '收起来' },
  snapshot: {
    current: { label: '快照已跟上', explain: '停手之后已经写过一次崩溃快照，现在崩了也不丢' },
    pending: { label: '待落盘', explain: '刚改的还在内存里，停手 2 秒后会写一次快照' },
    failed: { label: '快照写不进去', explain: '快照写不进去，这会儿崩了会丢掉未保存的改动。改动本身没受影响' },
  },
  /* 与后端 `words.rs` 的 `param_status` 同一副两档：徽章只说"跟不跟基线"，
  「改了还没保存」由还原按钮与右上角「未保存 N」表达（`app/words.rs` 有断言拦这一条） */
  paramStatus: {
    follow: {
      label: '跟随基线',
      explain: '这一层没有自己的值，用的是基线的；基线以后改了它跟着改',
    },
    own: { label: '不跟随', explain: '这一层自己写了值；基线以后怎么改都不影响它' },
  },
  /* 三档检查标签，与后端 `Severity::label()` / `explain()` 逐字一致 */
  severity: {
    block: { label: '阻断', explain: '照这份数据生成，产出来的东西一定是坏的' },
    todo: { label: '待办', explain: '有个空该人填。不挡生成' },
    hint: { label: '提示', explain: '合法，但值得看一眼。不挡生成' },
  },
  paramDeprecated: {
    label: '已弃用',
    explain: '上游已标记这一项不再使用 —— 值照旧读得到（老配方里可能还写着它），但不要再改它',
  },
  paramDeprecatedChoice: {
    label: '已弃用',
    explain: '这一档放开的参数已经全部弃用 —— 选它不会带来任何还改得动的东西',
  },
  matrixRow: {
    notOwn: { label: '本机无此项', explain: '这一行是别的机型的参数，这台对比机型没有 —— 没有基线可比' },
    diff: { label: '差异', explain: '有勾选列的值与机型基线不同 —— 绿底的那几格就是' },
    same: { label: '一致', explain: '勾选列的值都与机型基线一致' },
  },
}

/* ---------- 参数夹具（照 ParamView / ChoiceView 的形状手写） ---------- */

interface FixtureParam {
  key: string
  label: string
  desc: string
  sectionId: string
  tabId: string
  order: number
  valueType: 'float' | 'int' | 'bool' | 'string'
  uiComponent: 'number' | 'switch' | 'segmented' | 'select' | 'gcode'
  defaultValue: unknown
  min: number | null
  max: number | null
  step: number | null
  unit: string | null
  choices: {
    label: string
    value: string
    deprecated: boolean
    deprecatedMachines?: string[]
  }[]
  showWhen: { key: string; op: 'eq' | 'neq' | 'gt'; value: unknown } | null
  parentKey: string | null
  /** 空 = 不限机型（真源里是逗号串，这里按拆好的数组存） */
  machineFilter: string[]
  depth: number
  /** 全局弃用（所有机型） */
  deprecated: boolean
  /** 只在这些机型上弃用（与 `deprecated` 叠加） */
  deprecatedMachines?: string[]
  /** 译文台账（2026-11-02）：哪几册还是旧中文的译本。空/缺省 = 没问题 */
  staleTranslations?: string[]
}

const p = (over: Partial<FixtureParam> & { key: string; label: string }): FixtureParam => ({
  desc: '',
  sectionId: 'wipe',
  tabId: 'wiping',
  order: 1,
  valueType: 'float',
  uiComponent: 'number',
  defaultValue: 0,
  min: null,
  max: null,
  step: null,
  unit: null,
  choices: [],
  showWhen: null,
  parentKey: null,
  machineFilter: [],
  depth: 0,
  deprecated: false,
  ...over,
})

const PARAMS: FixtureParam[] = [
  p({ key: 'wiping.mode', label: '擦料方式', order: 1, valueType: 'string', uiComponent: 'segmented',
      defaultValue: 'tower',
      choices: [{ label: '擦料塔', value: 'tower', deprecated: false }, { label: '圆盘擦拭', value: 'disk', deprecated: false }] }),
  p({ key: 'wiping.speed', label: '擦料塔速度与质量', order: 2, defaultValue: 45, min: 0, max: 100, step: 1, unit: 'mm/s',
      parentKey: 'wiping.mode', depth: 1,
      showWhen: { key: 'wiping.mode', op: 'eq', value: 'tower' } }),
  p({ key: 'wiping.legacy', label: '旧版擦料计数', order: 3, defaultValue: 7, deprecated: true }),
  p({ key: 'wiping.have_components', label: '启用擦料组', order: 4, valueType: 'bool', uiComponent: 'switch', defaultValue: false }),
  p({ key: 'frame.type', label: '外围结构', order: 5, sectionId: 'shell', valueType: 'string', uiComponent: 'segmented',
      defaultValue: 'brim',
      choices: [
        { label: '斜肋外墙', value: 'brim', deprecated: false },
        /* 「护套」放开的 2 条（frame.shell.*）全被上游标了弃用 —— 推出来的选项级弃用 */
        { label: '护套', value: 'sheath', deprecated: true },
      ] }),
  p({ key: 'frame.shell.speed', label: '护套打印速度', order: 6, sectionId: 'shell', defaultValue: 40, min: 1, max: 200, step: 1,
      parentKey: 'frame.type', depth: 1, deprecated: true,
      showWhen: { key: 'frame.type', op: 'eq', value: 'sheath' } }),
  p({ key: 'frame.shell.wall', label: '护套壁宽', order: 7, sectionId: 'shell', defaultValue: 0.8, min: 0.1, max: 3, step: 0.1, unit: 'mm',
      parentKey: 'frame.type', depth: 1, deprecated: true,
      showWhen: { key: 'frame.type', op: 'eq', value: 'sheath' } }),
  /*
   * 照真数据摆：`wiping.ironing_coverage_threshold` 是 **float + 百分比输入框**
   * （unit % · 0~100 · 步进 1），身上**不带** choices —— 真源里那三条 0/50/90
   * 没有任何消费方，却被一路误读成「只能三选一」，已按「`choices` 是取值域、
   * 只对 string 开」这道判据从 `presets/registry/param_registry.toml` 删掉。
   */
  p({ key: 'ironing.threshold', label: '熨烫覆盖阈值', order: 8, sectionId: 'ironing', tabId: 'ironing',
      defaultValue: 10, min: 0, max: 100, step: 1, unit: '%' }),
  p({ key: 'toolhead.script', label: '装载胶箱 G-code', order: 9, sectionId: 'space', tabId: 'space',
      valueType: 'string', uiComponent: 'gcode', defaultValue: GCODE_SAMPLE() }),
  /*
   * —— C15 A2「整卡收起」的两张演示卡 ——
   *
   * 真数据里两种关法都存在，各摆一张（照 `presets/layout_schema.toml` 与
   * `presets/registry/param_registry.toml` 的实况）：
   *
   *   tower_position   门槛写在**布局表**上（section 级 showWhen，真数据里就是那一段
   *                    `tower_position` 指 `wiping.have_wiping_components = tower`）
   *                    → 整组被 section 级条件关掉，后端给整句话（`offNote`）
   *   tower_structure  门槛写在**参数**上（字段级 showWhen，真数据里那 9 条塔参数就是）
   *                    → 后端不给整组的话，收起时摆第一行那句 `blockedHint`
   *
   * 切到「圆盘擦拭」（`wiping.mode = disk`）这两张卡就整张收起来 —— 正是作者
   * 「切换到圆盘擦拭的时候那些擦料塔的都隐藏」那句话要的形状。
   */
  p({ key: 'wiping.wiper_x', label: '擦料塔位置 X', sectionId: 'tower_position', order: 10, defaultValue: -1, unit: 'mm' }),
  p({ key: 'wiping.wiper_y', label: '擦料塔位置 Y', sectionId: 'tower_position', order: 11, defaultValue: 18.6, unit: 'mm' }),
  p({ key: 'wiping.tower_first_layer_flow', label: '擦料塔首层流量', sectionId: 'tower_structure', order: 12, defaultValue: 1, unit: 'x',
      showWhen: { key: 'wiping.mode', op: 'eq', value: 'tower' } }),
  p({ key: 'wiping.outer_structure', label: '外围结构', sectionId: 'tower_structure', order: 13, valueType: 'string', uiComponent: 'segmented',
      defaultValue: 'brim',
      choices: [
        { label: 'brim', value: 'brim', deprecated: false },
        { label: '斜肋外墙', value: 'rib', deprecated: false },
      ],
      showWhen: { key: 'wiping.mode', op: 'eq', value: 'tower' } }),
]

/**
 * **section 级条件**（照 `presets/layout_schema.toml` 的 `[tabs.sections.showWhen]` 手抄一条）。
 *
 * 真后端把这一档读进 `Registry::section_show_when`，命中时给 `Cell.blocked` 添一条
 * `scope: 'section'` —— `derive.rs` 的 `group_off_note` 就靠它认出「整组被 section 级
 * 条件关掉」，把那句话写进 `DeskGroup.offNote`（界面据此把整组收起来）。
 * 这里只抄形状，不抄数据：条件指向的还是夹具那个模式开关。
 */
const SECTION_SHOW_WHEN: Record<string, { key: string; op: 'eq' | 'neq' | 'gt'; value: unknown }> = {
  tower_position: { key: 'wiping.mode', op: 'eq', value: 'tower' },
}


function GCODE_SAMPLE(): string {
  return [
    'G92 E0',
    'M204 S800',
    'G1 X261 F10000',
    'L801 ;wipe tower start',
    'T0',
    'G1 E-5 F2400',
    'L803;此处使喷嘴降温',
    'S[AUTO] F42000',
    'M104 S0',
  ].join('\n')
}

const TABS = [
  { id: 'wiping', label: '擦料', order: 1, sections: [
    { id: 'wipe', label: '擦料方式', order: 1 },
    { id: 'shell', label: '外围结构', order: 2 },
    /* C15 A2 的两张演示卡（见 PARAMS 里那一段注释） */
    { id: 'tower_position', label: '擦料塔位置与打印', order: 3 },
    { id: 'tower_structure', label: '塔结构加强', order: 4 },
  ] },
  { id: 'ironing', label: '熨烫', order: 2, sections: [{ id: 'ironing', label: '熨烫覆盖', order: 1 }] },
  { id: 'space', label: '偏移', order: 3, sections: [{ id: 'space', label: '空间偏移', order: 1 }] },
]

/** 分组自己的名字（**不含页签**）—— 与真后端 `row.sectionLabel` 同口径 */
const SECTION_LABEL = new Map(TABS.flatMap((t) => t.sections.map((s) => [s.id, s.label])))

/** 整块组件卡：真机认 `layout.component`，桩里只有这一张。重排时它留在原槽位 */
const COMPONENT_CARDS = new Set(['tower_position'])

/*
 * 「放弃 = 影子树整个拉回磁盘原状」在演示桩里的对应物（2026-11-01）。
 *
 * 真机里 `wb_set_*` / `wb_add_*` 那批命令写的是影子树里的 TOML，`wb_discard`
 * 一个 mirror 就全回去了。桩里这批夹具是模块级单例、命令直接改本体 ——
 * 不做快照的话，「分组换位 / 参数搬家 / 机器禁区 / 套餐……」点了放弃退不回去，
 * 就成了真机没有的 Bug。
 *
 * 做法：第一条改动前把会动的夹具深拷贝一份；`wb_discard` 整体还原；
 * `wb_save` 成功后把快照换成当前份（保存过的状态就是新基线，与真机
 * `txn::mirror(real → base)` 同一个意思）。标注（`wb_anno_*`）不进来 ——
 * 真机上标注有自己的落盘口径，不走影子树。
 */
type ShadowFixtures = {
  params: FixtureParam[]
  tabs: typeof TABS
  views: typeof MACHINE_VIEWS
  bundles: typeof BUNDLES
  groups: typeof GROUPS
  assets: typeof ASSETS
  brands: typeof BRANDS
  calib: typeof MOCK_CALIBRATION
}
let shadowSnap: ShadowFixtures | null = null
/** 结构类改动计几笔 —— `wb_txn_state` 用它把保存/放弃点亮（真机走 txn::record） */
let structDirty = 0
/**
 * 「改了什么」的假账 —— 桩里没有真事务，但界面不该因此永远显示空白。
 *
 * 每写一笔就把命令名记成一条 `structural` 字段变化。这不是"猜用户改了哪一格"
 * （桩里也没有影子文件可读），只是让**版式**能验收：归属 / 字段变化 / 来源三列。
 * 真机上这一格由 `Txn::field_changes()` 填 —— 桩只负责形状对得上。
 */
let mockFields: Array<{
  target: string
  level: string | null
  owner: string
  key: string | null
  label: string
  before: string
  after: string
  kind: string
  file: string
  why: string
}> = []
/** 会写「影子树」的命令名单 —— 桩里据此决定要不要先拍快照 */
const SHADOW_MUTATORS = new Set([
  'wb_set_brand_field', 'wb_add_brand', 'wb_move_machine_to_brand',
  'wb_set_machine_dimensions', 'wb_set_section_meta', 'wb_set_param_meta', 'wb_remove_section',
  'wb_set_section_order', 'wb_edit_group', 'wb_clear_stale_translations',
  'wb_add_tab', 'wb_set_tab_meta', 'wb_remove_tab',
  'wb_set_machine_zones', 'wb_set_bundle_refs', 'wb_add_bundle',
  'wb_rename_bundle', 'wb_copy_bundle', 'wb_assign_bundle_versions',
  'wb_remove_bundle', 'wb_set_calibration_identity', 'wb_set_asset_delivery',
  'wb_set_group', 'wb_remove_group', 'wb_remove_asset', 'wb_rename_assets',
])
function captureShadow(): ShadowFixtures {
  return structuredClone({
    params: PARAMS, tabs: TABS, views: MACHINE_VIEWS, bundles: BUNDLES,
    groups: GROUPS, assets: ASSETS, brands: BRANDS, calib: MOCK_CALIBRATION,
  })
}
function ensureShadowSnap(): void {
  if (shadowSnap === null) shadowSnap = captureShadow()
}
/** 把快照灌回夹具本体（数组原位重填，引用不动 —— 别处持有的旧引用照常有效） */
function refill<T>(arr: T[], snap: T[]): void {
  arr.length = 0
  for (const x of snap) arr.push(x)
}
function restoreShadow(): void {
  const s = shadowSnap
  if (s === null) return
  refill(PARAMS, s.params)
  refill(TABS, s.tabs)
  refill(MACHINE_VIEWS, s.views)
  refill(BUNDLES, s.bundles)
  refill(GROUPS, s.groups)
  refill(ASSETS, s.assets)
  refill(BRANDS, s.brands)
  for (const k of Object.keys(MOCK_CALIBRATION)) delete MOCK_CALIBRATION[k]
  Object.assign(MOCK_CALIBRATION, s.calib)
  /* SECTION_LABEL 是从 TABS 派生的，跟着重建 */
  SECTION_LABEL.clear()
  for (const t of TABS) for (const sec of t.sections) SECTION_LABEL.set(sec.id, sec.label)
  shadowSnap = null
}

/**
 * 这个分组挂在哪个页签 —— 真后端由 `sectionId` 反查（`tab_of_section`），
 * 不是读参数自己那一格。桩里也必须按分组算：把参数搬进别的页签的组之后，
 * 它就该出现在那个页签下（否则"改了位置页面没跟过去"是桩在骗人）。
 */
function tabIdOfSection(sectionId: string): string | null {
  return TABS.find((t) => t.sections.some((s) => s.id === sectionId))?.id ?? null
}

/** 桌面卡片头那一行「领域 · 分组」—— 与真后端 `DeskGroup.label` 同一拼法 */
function groupLabelOf(sectionId: string): string {
  const tab = TABS.find((t) => t.sections.some((s) => s.id === sectionId))
  const label = SECTION_LABEL.get(sectionId) ?? sectionId
  return tab === undefined ? label : `${tab.label} · ${label}`
}

/* ---------- 三层取值（夹具自己的值域；判定规则照后端文档，不算前端业务） ---------- */

const MACHINES = [
  { id: 'A1', display: 'A1', versions: [
    { uid: 'A1/STANDARD', versionId: 'STANDARD', name: '标准版', tag: '推荐' },
    { uid: 'A1/FAST', versionId: 'FAST', name: '高速版', tag: null },
  ] },
]

/** 盘上那一份：机型基底与各版本钉着的键（save 之后这里跟着变） */
const atRest: { base: Record<string, Json>; over: Record<string, Json> } = {
  base: { A1: { 'wiping.speed': 45 } },
  over: {
    'A1/STANDARD': { 'wiping.speed': 70 },
    'A1/FAST': {},
  },
}

/** 草稿里还没保存的改动（level|owner|key → value；null = 删键） */
const pending = new Map<string, unknown>()

/* ---------- 套餐 / 资产 / 回退夹具（P4 三页的形状镜像；判定照后端文档现算） ---------- */

/**
 * 品牌夹具（2026-10-03：品牌升成一等条目 —— 机型与版本页可编辑显示名与品牌图）。
 * 与真数据同形：机型的 `brand` 字段写着品牌的 **id**（`Bambu Lab` 这个字符串既是 id
 * 也是真数据里那份 id），`logo` 是**资产 id**（不是文件名）。
 */
const BRANDS: { id: string; name: string; logo: string | null }[] = [
  { id: 'Bambu Lab', name: '拓竹 (Bambu Lab)', logo: 'bambu-lab-logo' },
]

/** 机型清单（含品牌反查 —— 与真机同一条口径，前端不复算关系） */
const machineListOf = () => ({
  brands: BRANDS.map((b) => ({
    ...b,
    machines: MACHINE_VIEWS.filter((m) => m.brand.toLowerCase() === b.id.toLowerCase()).map((m) => m.id),
  })),
  machines: MACHINE_VIEWS,
  root: 'C:\\dev\\MKPSupportEase\\presets',
})

/**
 * 尺寸六组夹具（与真数据 A1 逐格同形 —— 探针要拿它跟界面上的读数对）。
 *
 * 六组**一个不少**：文件里 `[dimensions]` 是全有或全无，这里照同一口径造。
 */
const A1_DIMENSIONS = {
  bedSize: { width: 260, depth: 255 },
  movementRange: { minX: -40, maxX: 260, minY: 0, maxY: 255, maxZ: 999 },
  edgeZone: 10,
  glueArea: { glueMinX: -40, glueMaxX: 260, glueMinY: 0, glueMaxY: 255, wipeX: 252 },
  calibration: {
    lShapeBaseX: 68.21, lShapeBaseY: 126.373,
    xLineX: 114.523, xLineY: 104.83, xLineYEnd: 114.83,
    yLineX: 104.53, yLineXEnd: 114.53, yLineY: 114.83,
    zStartX: 68.21, zStartY: 126.373,
  },
  flags: { gcodeMarker: ';===== machine: A1', hasSecondFan: false },
}

/** P1S 的尺寸（床身 256×256 —— 禁区画布的 viewBox 就是它） */
const P1S_DIMENSIONS = {
  bedSize: { width: 256, depth: 256 },
  movementRange: { minX: 0, maxX: 255, minY: 0, maxY: 265, maxZ: 999 },
  edgeZone: 10,
  glueArea: { glueMinX: 0, glueMaxX: 255, glueMinY: 0, glueMaxY: 265, wipeX: 20 },
  calibration: {
    lShapeBaseX: 68.21, lShapeBaseY: 126.373,
    xLineX: 114.523, xLineY: 104.83, xLineYEnd: 114.83,
    yLineX: 104.53, yLineXEnd: 114.53, yLineY: 112.83,
    zStartX: 68.21, zStartY: 126.373,
  },
  flags: { gcodeMarker: ';===== machine: P1', hasSecondFan: true },
}

/** P1S 的两块禁区（点序与真数据 `forbidden_zones/P1S.toml` 同形：6 点 + 4 点） */
const P1S_ZONES: { points: [number, number][] }[] = [
  {
    points: [
      [0, 0], [240, 0], [240, 14], [238, 14], [238, 5], [0, 5],
    ],
  },
  {
    points: [
      [0, 0], [18, 0], [18, 28], [0, 28],
    ],
  },
]

/** 机型夹具带上一版一套的指向（MachinesPage 也要用） */
const MACHINE_VIEWS: {
  id: string; display: string; name: string; brand: string;
  defaultBundle: string | null; externalAliases: string[]; image: string | null;
  icon: string | null; enabled: boolean; hasDimensions: boolean;
  dimensions: typeof A1_DIMENSIONS | null;
  zoneCount: number; zones: { points: [number, number][] }[]; file: string;
  versions: { id: string; name: string; recommendedBundle: string | null; tag: string | null; description: string | null; image: string | null; hasRecipe: boolean }[];
}[] = [
  {
    id: 'A1', display: 'A1', name: 'A1', brand: 'Bambu Lab',
    defaultBundle: 'A1_default', externalAliases: ['A1C'], image: null, icon: 'a1-icon', enabled: true,
    hasDimensions: true, dimensions: A1_DIMENSIONS, zoneCount: 0, zones: [], file: 'A1.toml',
    versions: [
      // `image` = 这一版专属的外观图（资产 id）。`null` = 回落机型图（第三刀的默认）
      { id: 'STANDARD', name: '标准版', recommendedBundle: 'A1_default', tag: '推荐', description: null, image: null, hasRecipe: true },
      { id: 'FAST', name: '高速版', recommendedBundle: 'A1_FAST', tag: null, description: null, image: 'a1_mini-variant-image', hasRecipe: true },
    ],
  },
  {
    // 第二台（有禁区）—— 禁区编辑器与「移到品牌…」都要有第二条才量得出来
    id: 'P1S', display: 'P1S', name: 'P1S', brand: 'Bambu Lab',
    defaultBundle: 'P1S_default', externalAliases: ['P1'], image: 'p1s-image', icon: null, enabled: true,
    hasDimensions: true, dimensions: P1S_DIMENSIONS, zoneCount: 2, zones: P1S_ZONES, file: 'P1S.toml',
    versions: [
      { id: 'STANDARD', name: '标准版', recommendedBundle: 'P1S_default', tag: '推荐', description: null, image: null, hasRecipe: true },
    ],
  },
  {
    // 占位机型（没尺寸）—— 「尺寸卡显示说明而不是报错」那一档
    id: 'A2L', display: 'A2L', name: 'A2L', brand: 'Bambu Lab',
    defaultBundle: null, externalAliases: [], image: null, icon: null, enabled: true,
    hasDimensions: false, dimensions: null, zoneCount: 0, zones: [], file: 'A2L.toml',
    versions: [
      { id: 'STANDARD', name: '标准版', recommendedBundle: null, tag: null, description: null, image: null, hasRecipe: false },
    ],
  },
]

type FixtureRef = {
  id: string
  kind: string
  slicer: string | null
  profile: string | null
  name: string
  path: string
  delivery?: 'download' | 'bundled'
  /** 台账声明的预期校准身份（2026-10-19）；只有 model 类可能非空 */
  calibration?: string
}

/* ---------- 「标注池」（2026-12-06）：演示后端的内存版 ----------
   真机上它落在 `presets/assets/annotations/<id>.anno.json`（随仓库走、不进交付目录）。
   浏览器里没有文件系统 ⇒ 存这张内存表；**口径照抄后端**：一份标注自己记"谁在用"、
   被多张共用时保存**另存一份新的**、坏值拒绝、`updatedAt` 由"后端"盖。 */
type MockAnnoStyle = { radius?: number; stroke?: number; badge?: number }
type MockAnnoMark = { step: number; at: { left: number; top: number; width: number; height: number }; note?: string; style?: MockAnnoStyle }
type MockAnnoDoc = {
  annoSchema: number
  id: string
  name: string
  /** 谁在用（资产 id） */
  assetIds: string[]
  size: { w: number; h: number }
  marks: MockAnnoMark[]
  updatedAt: string
}

/** id → 一份标注（池子） */
const MOCK_ANNO = new Map<string, MockAnnoDoc>()

const mockPoolRel = (id: string) => `annotations/${id}.anno.json`

/** 这张图当前用的那份 */
function mockAnnoFor(assetId: string): MockAnnoDoc | undefined {
  for (const d of MOCK_ANNO.values()) {
    if (d.assetIds.some((x) => x.toLowerCase() === assetId.toLowerCase())) return d
  }
  return undefined
}

/**
 * 标注台该显示的**原图**（相对资产根）—— 与后端 `annotation::source_image_rel_of` 同一条：
 * 台账那条是成品 `guides/open-with-light.rendered.webp` ⇒ 原图在同层 `source/` 下、
 * 同干名、`.png`。
 *
 * ★ 桩里**无条件给原图**：后端还要先看一眼源稿记的是不是原图（跳过成品），
 *   而这里算出来的就是"原图应该在哪"—— 结果一致。（2026-10-16 作者点名的 bug：
 *   标注台显示了烧好框的成品 ⇒ 关掉眼睛也没用。）
 */
function mockSourceImageOf(assetPath: string): string {
  const at = assetPath.lastIndexOf('/')
  const dir = at < 0 ? '' : assetPath.slice(0, at + 1)
  const base = at < 0 ? assetPath : assetPath.slice(at + 1)
  const stem = base.replace(/\.rendered\.webp$/i, '').replace(/\.[^.]+$/, '')
  return `${dir}source/${stem}.png`
}

/**
 * 成品图落在哪（与后端 `render::rendered_rel_of` 同一条：`source/` 那一层要掀掉）。
 * `guides/source/x.png` ⇒ `guides/x.rendered.webp`
 */
function mockRenderedOf(assetPath: string): string {
  const at = assetPath.lastIndexOf('/')
  const dir = at < 0 ? '' : assetPath.slice(0, at + 1)
  const base = at < 0 ? assetPath : assetPath.slice(at + 1)
  const stem = base.replace(/\.rendered\.webp$/i, '').replace(/\.[^.]+$/, '')
  const outer = dir.endsWith('/source/') ? dir.slice(0, -'source/'.length) : dir
  return `${outer}${stem}.rendered.webp`
}

/** 写之前过一遍（与后端 `annotation::check` 同一条口径：坏值拒绝，不写下去） */
function mockAnnoCheck(doc: MockAnnoDoc | undefined, needIdentity = true): string | null {
  if (!doc) return '标注是空的'
  if (doc.annoSchema !== 2) return `标注格式代次不认：${doc.annoSchema}`
  /* 预览的临时标注还没入库、不会写盘 ⇒ 不查池子身份（id / 名字由保存分配） */
  if (needIdentity && (!doc.id?.trim() || !doc.name?.trim())) return '标注没写 id 或名字'
  if (!doc.size?.w || !doc.size?.h) return '标注没记图的尺寸'
  if (!Array.isArray(doc.assetIds) || doc.assetIds.some((p) => typeof p !== 'string' || p.trim() === '')) {
    return '标注里有一条引用没写资产 id'
  }
  const seen: number[] = []
  for (const [i, m] of (doc.marks ?? []).entries()) {
    if (m.step < 1 || m.step > 99) return `第 ${i + 1} 个框的编号不在 1..99`
    if (seen.includes(m.step)) return `第 ${i + 1} 个框的编号和别的框重了`
    seen.push(m.step)
    if (m.at.width <= 0 || m.at.height <= 0) return `第 ${i + 1} 个框宽或高不是正数`
    if (m.at.left < 0 || m.at.top < 0) return `第 ${i + 1} 个框跑到图外面去了`
    if (m.at.left + m.at.width > 100.5 || m.at.top + m.at.height > 100.5) return `第 ${i + 1} 个框跑到图外面去了`
    for (const v of [m.style?.radius, m.style?.stroke, m.style?.badge]) {
      if (v !== undefined && (!Number.isFinite(v) || v <= 0 || v > 400)) return `第 ${i + 1} 个框的样式值不在 0~400 之间`
    }
  }
  return null
}

/** 资产域夹具。喷嘴 / 层高不存（doc §12.5 同一条），从路径与文件名现算。
 *  **image 类回来了**（2026-10-03，撤销第三刀的剥离）：整机图在台账里，用
 *  `delivery: 'bundled'` 表达「随包不下载」—— 台账可管可换图，客户端不下载。 */
const ASSETS: FixtureRef[] = [
  /* 品牌字标（2026-10-03 品牌图正式进台账）：**公共素材**，不写 machineId */
  { id: 'bambu-lab-logo', kind: 'image', slicer: null, profile: null, name: 'Bambu Lab 字标', path: 'brands/bambu-lab-logo.svg', delivery: 'bundled' },
  { id: 'a1-image', kind: 'image', slicer: null, profile: null, name: 'A1 外观图', path: 'printers/a1.webp', delivery: 'bundled' },
  { id: 'a1_mini-image', kind: 'image', slicer: null, profile: null, name: 'A1 mini 外观图', path: 'printers/a1mini.webp', delivery: 'bundled' },
  { id: 'p1s-image', kind: 'image', slicer: null, profile: null, name: 'P1S 外观图', path: 'printers/p1s.webp', delivery: 'bundled' },
  { id: 'a1-icon', kind: 'icon', slicer: null, profile: null, name: 'A1 图标', path: 'icons/a1.svg' },
  { id: 'a1-standard', kind: 'mkPreset', slicer: null, profile: null, name: 'A1 标准版预设', path: '' },
  { id: 'a1-fast', kind: 'mkPreset', slicer: null, profile: null, name: 'A1 高速版预设', path: '' },
  { id: 'p1s-icon', kind: 'icon', slicer: null, profile: null, name: 'P1S 图标', path: 'icons/p1s.svg' },
  { id: 'mkp-support-models', kind: 'model', slicer: null, profile: null, name: '支撑测试模型', path: 'models/support-test.3mf' },
  /* 演示校准素材（2026-10-19）：一份已被识别、一份故意没打标记 —— 好让工作台那一段两种形态都看得见 */
  { id: 'zoffset-calibration', kind: 'model', slicer: null, profile: null, name: 'Z 轴偏移校准模型', path: 'models/ZOffset_Calibration.3mf', calibration: 'ZOffset' },
  { id: 'precise-calibration', kind: 'model', slicer: null, profile: null, name: '精密校准模型', path: 'models/Precise_Calibration.3mf', calibration: 'Precise' },
  { id: 'precise-calibration-ext', kind: 'model', slicer: null, profile: null, name: '精密校准模型（加长版）', path: 'models/Precise_Calibration_ext.3mf' },
  { id: 'calibration-combined', kind: 'model', slicer: null, profile: null, name: '校准模型（多合一）', path: 'models/Calibration_Combined.3mf' },
  { id: 'a1-bbs-02-010', kind: 'slicerProfile', slicer: 'bbs', profile: 'process', name: 'A1：0.2 喷头 0.10 层高', path: 'bbs/Process/0.2mm/MKPProcess A1 0.2 0.10.json' },
  { id: 'a1-bbs-04-020', kind: 'slicerProfile', slicer: 'bbs', profile: 'process', name: 'A1：0.4 喷头 0.20 层高', path: 'bbs/Process/0.4mm/MKPProcess A1 0.4 0.20.json' },
  { id: 'a1-mini-bbs-02-010', kind: 'slicerProfile', slicer: 'bbs', profile: 'process', name: 'A1 mini：0.2 喷头 0.10 层高', path: 'bbs/Process/0.2mm/MKPProcess A1 mini 0.2 0.10.json' },
  { id: 'p1s-bbs-04-024', kind: 'slicerProfile', slicer: 'bbs', profile: 'process', name: 'P1S：0.4 喷头 0.24 层高', path: 'bbs/Process/0.4mm/MKPProcess P1S 0.4 0.24.json' },
  { id: 'a1-orca-02-010', kind: 'slicerProfile', slicer: 'orca', profile: 'process', name: 'A1：Orca 0.2 喷头 0.10 层高（可选）', path: 'orca/Process/0.2mm/OrcaProcess A1 0.2 0.10.json' },
  /* 引导图（2026-10-16，第五类资产）—— 真 id + 真 path、`delivery: 'bundled'`。
     ★ 这一份是**浏览器里的演示后端**：真机上 Rust 侧 `AssetKind::Guide` 早就认了，
     而夹具这一格当时漏了 ⇒ 浏览器里"资产库筛 guide 一条都没有"、
     标注台在 mock 下也取不到那两张图（探针就是这么发现的）。 */
  /* ★ 2026-10-16 方案 A：台账 `path` 指**成品图**（框已烧进像素），原图在 `guides/source/` 下
     （标注台显示原图、客户端读成品图）。 */
  { id: 'guide-open-with-light', kind: 'guide', slicer: null, profile: null, name: '「改 .3mf 默认打开方式」引导图（浅色）', path: 'guides/open-with-light.rendered.webp', delivery: 'bundled' },
  { id: 'guide-open-with-dark', kind: 'guide', slicer: null, profile: null, name: '「改 .3mf 默认打开方式」引导图（深色）', path: 'guides/open-with-dark.rendered.webp', delivery: 'bundled' },
]

/** 套餐域夹具。真源关系是**一版一套**：A1 两版各指一份（A1_default / A1_FAST）。
 *  `presets` = 套餐挂的 MKP 预设（**版本 uid 直引，文件可不存在** —— 作者 2026-10-03） */
const BUNDLES: { id: string; display: string; machineId: string; assetRefs: string[]; updatedAt: string | null }[] = [
  { id: 'A1_default', display: 'A1 标准版', machineId: 'A1', assetRefs: ['a1-standard', 'a1-bbs-04-020'], updatedAt: '2026-07-12' },
  { id: 'A1_FAST', display: 'A1 快拆版', machineId: 'A1', assetRefs: ['a1-fast', 'a1-bbs-02-010', 'a1-orca-02-010'], updatedAt: '2026-07-12' },
  { id: 'P1S_default', display: 'P1S lite版', machineId: 'P1S', assetRefs: ['p1s-bbs-04-024'], updatedAt: '2026-07-12' },
]

/** 可见性（含草稿态）：fileId → 'archiveOnly'。写路径与 save 都落这里 */
const pendingVis = new Map<string, string>()

/** 切片器三根轴之二三 —— 判据与后端 slicer_axes 同一条（路径 mm 段 + 文件名尾数） */
function slicerAxes(path: string): { nozzle: string | null; layer: string | null } {
  const numeric = (s: string) => s !== '' && /\d/.test(s) && /^[0-9.]+$/.test(s)
  const nozzle = path.split('/').find((seg) => seg.endsWith('mm'))?.slice(0, -2) ?? null
  const file = path.split('/').pop() ?? path
  const stem = /\.json$/i.test(file) ? file.replace(/\.json$/i, '') : file
  const tail = stem.split(' ').pop() ?? null
  return { nozzle: nozzle && numeric(nozzle) ? nozzle : null, layer: tail && numeric(tail) ? tail : null }
}

const inBundleSet = () =>
  new Set(BUNDLES.flatMap((b) => b.assetRefs.map((r) => r.toLowerCase())))

/**
 * **分组夹具**（2026-10-16）—— 与真台账 `presets/assets.toml` 的 `[[groups]]` 同形。
 * ★ 这是"浏览器里那套管理器"的演示数据：增删改都在这一份上跑。
 */
type MockGroup = { id: string; name: string; members: { asset: string; role: string }[] }
const GROUPS: MockGroup[] = [
  {
    id: 'open-with',
    name: '「改 .3mf 默认打开方式」引导图',
    members: [
      { asset: 'guide-open-with-light', role: 'light' },
      { asset: 'guide-open-with-dark', role: 'dark' },
    ],
  },
]

/* ---------- 「待使用」拖入（2026-12-31）：内存版演示 ----------
   真机把文件复制进 `presets/assets/guides/source/`；浏览器里没有源档案目录，
   这里用一张内存表模拟待使用区。url 借一张真图当缩略图，只为界面看得见。 */
type MockPending = {
  rel: string
  url: string
  name: string
  width: number
  height: number
  bytes: number
  format: string
  modified: number
}
let MOCK_PENDING: MockPending[] = []
let mockPendingClock = 1000
const MOCK_PENDING_IMG = '/assets/printers/a1.webp'

function mockImportOne(rawName: string): Record<string, unknown> {
  const name = rawName.split(/[\\/]/).pop()?.trim() ?? ''
  const ext = name.includes('.') ? (name.split('.').pop() ?? '').toLowerCase() : ''
  if (!name || !['png', 'jpg', 'jpeg', 'webp'].includes(ext)) {
    return { sourceName: name || rawName, savedRel: null, status: 'rejected', reason: '只收 png / jpg / jpeg / webp 图片' }
  }
  if (MOCK_PENDING.some((p) => p.name === name)) {
    return { sourceName: name, savedRel: `guides/source/${name}`, status: 'duplicate', reason: null }
  }
  const rel = `guides/source/${name}`
  MOCK_PENDING.push({
    rel,
    url: MOCK_PENDING_IMG,
    name,
    width: 1200,
    height: 800,
    bytes: 91234,
    format: ext === 'jpeg' ? 'jpg' : ext,
    modified: mockPendingClock++,
  })
  return { sourceName: name, savedRel: rel, status: 'imported', reason: null }
}

function mockAdoptPending(rels: string[], groupId: string | null, groupName: string): Record<string, unknown> {
  const want = new Set(rels.map((r) => r.trim().toLowerCase()))
  const picked = MOCK_PENDING.filter((p) => want.has(p.rel.toLowerCase()))
  if (picked.length === 0) throw { code: 'INVALID', message: '先选至少一张待使用图片', traceId: 'mock' }
  if (picked.length !== want.size) throw { code: 'INVALID', message: '所选图片不在待使用区', traceId: 'mock' }
  MOCK_PENDING = MOCK_PENDING.filter((p) => !want.has(p.rel.toLowerCase()))
  const usedIds = new Set(ASSETS.map((a) => a.id.toLowerCase()))
  const newIds: string[] = []
  for (const p of picked) {
    const stem = p.name.replace(/\.[^.]+$/, '')
    const slug = stem.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '') || 'img'
    let id = `guide-${slug}`
    let n = 2
    while (usedIds.has(id)) {
      id = `guide-${slug}-${n}`
      n += 1
    }
    usedIds.add(id)
    newIds.push(id)
    ASSETS.push({ id, kind: 'guide', slicer: null, profile: null, name: stem, path: 'printers/a1.webp' })
  }
  if (groupId !== null && groupId.trim() !== '') {
    const g = GROUPS.find((x) => x.id.toLowerCase() === groupId.trim().toLowerCase())
    if (!g) throw { code: 'NOT_FOUND', message: `查无此分组：${groupId}`, traceId: 'mock' }
    for (const id of newIds) g.members.push({ asset: id, role: '' })
  } else {
    const name = groupName.trim()
    if (!name) throw { code: 'INVALID', message: '给新分组起个名字', traceId: 'mock' }
    const slug = name.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '') || 'group'
    let id = `group-${slug}`
    let n = 2
    while (GROUPS.some((g) => g.id.toLowerCase() === id.toLowerCase())) {
      id = `group-${slug}-${n}`
      n += 1
    }
    GROUPS.push({ id, name, members: newIds.map((asset) => ({ asset, role: '' })) })
  }
  return assetListOf(null, null, null, null, null, null, null, null)
}

/** 这条资产属于哪一组（与后端 `Assets::group_of` 同一条：大小写不敏感） */
function groupOf(assetId: string): MockGroup | null {
  const want = assetId.trim().toLowerCase()
  return GROUPS.find((g) => g.members.some((m) => m.asset.trim().toLowerCase() === want)) ?? null
}

/**
 * MKP 产物名（`A1-standard.toml`）—— **真机那条规则的桩**：
 * `{机型 id}-{版本 id 小写}.toml`（权威实现在 `crates/preset/src/generate.rs` 的 `file_name`；
 * 后端经 `build::preset_file_name` 现算，台账里不存）。
 *
 * ★ 桩里必须**照规则算**而不是写死字面量 —— 写死就是在这个文件里养第二份规则，
 * 真机那份改了这里不会跟着红。`mkpPreset` 类资产的 `machineId` / `versionId` 在
 * 上面那层（`assetRowOf`）已经按 id 前缀推过一次，这里沿用同一对值。
 */
function presetFileNameOf(machineId: string, versionId: string): string {
  return `${machineId}-${versionId.toLowerCase()}.toml`
}

/** 夹具里按 id 前缀推归属机型（`a1-*` = A1、`p1s-*` = P1S）—— 与 `assetRowOf` 同一口径 */
function mockMachineIdOf(assetId: string): string {
  return assetId.startsWith('a1_') || assetId.startsWith('a1-')
    ? assetId.startsWith('a1_mini') || assetId.startsWith('a1-mini')
      ? 'A1_MINI'
      : 'A1'
    : assetId.startsWith('p1s-')
      ? 'P1S'
      : 'A1'
}

/** 分组那几条守卫（与后端 `Assets::check_groups` 同口径，简版） */
function mockGroupCheck(
  id: string,
  name: string,
  members: { asset: string; role: string }[],
  selfId: string | null,
): string | null {
  const gid = id.trim()
  if (gid === '') return '分组 id 不能为空'
  if (name.trim() === '') return `分组 ${gid} 没有 name`
  if (members.length === 0) return `分组 ${gid} 一个成员都没有`
  if (GROUPS.some((g) => g.id.toLowerCase() === gid.toLowerCase() && g.id !== selfId)) {
    return `分组 id 撞了：${gid}`
  }
  /* 2026-12-06 起：组只管归类 ⇒ 可以跨目录，id 也不再是源稿文件名（不再校验这两条） */
  const seen = new Set<string>()
  for (const m of members) {
    const a = ASSETS.find((x) => x.id.toLowerCase() === m.asset.trim().toLowerCase())
    if (!a) return `分组 ${gid} 的成员 ${m.asset} 不是一条资产`
    if (seen.has(a.id.toLowerCase())) return `分组 ${gid} 里 ${a.id} 写了两遍`
    seen.add(a.id.toLowerCase())
    const owner = groupOf(a.id)
    if (owner && owner.id.toLowerCase() !== gid.toLowerCase()) {
      return `资产 ${a.id} 同时属于两个组：${owner.id} 与 ${gid}`
    }
  }
  return null
}

/** 显示名（与后端 `display_name` 同一口径）：MKP 预设 = 版本名、切片器 = 文件名、其余 = 台账名 */
function displayOfAsset(a: FixtureRef): string {
  if (a.kind === 'mkPreset') {
    return (
      MACHINE_VIEWS.find((m) => m.id === 'A1')?.versions.find((v) => v.id === 'STANDARD')?.name ??
      a.name
    )
  }
  if (a.kind === 'slicerProfile') {
    return (a.path.split('/').pop() ?? a.path).replace(/\.json$/i, '')
  }
  return a.name
}

/** 切片器配置的「新名字 → 新路径」（桩版，与后端 `renamed_path` 同一条：只换末段干名） */
function mockRenamedPath(oldPath: string, raw: string): string | null {
  const stem = raw.replace(/[\\/:*?"<>|]/g, '').trim()
  if (stem === '' || stem === '.' || stem === '..') return null
  const file = oldPath.split('/').pop() ?? oldPath
  const ext = /\.json$/i.test(file) ? file.slice(file.lastIndexOf('.')) : ''
  const dir = oldPath.includes('/') ? oldPath.slice(0, oldPath.lastIndexOf('/')) : ''
  return `${dir === '' ? '' : `${dir}/`}${stem}${ext}`
}

/**
 * 改名计划（桩版）：与后端 `plan_renames` 同一套拦法 ——
 * 层高被改掉、同一批撞同一个文件名、只差大小写、MKP 预设（名字来自版本名）。
 */
function mockRenamePlan(items: { id: string; display: string }[]) {
  const rows = items.map((it) => {
    const a = ASSETS.find((x) => x.id.toLowerCase() === it.id.trim().toLowerCase())
    const row: {
      id: string
      kind: string | null
      old: string
      new: string
      oldPath: string | null
      newPath: string | null
      changed: boolean
      problem: string | null
    } = {
      id: it.id.trim(),
      kind: a?.kind ?? null,
      old: a ? displayOfAsset(a) : '',
      new: it.display.trim(),
      oldPath: null,
      newPath: null,
      changed: false,
      problem: null,
    }
    if (!a) {
      row.problem = '没有这条资产。'
      return row
    }
    if (row.new === row.old) return row
    if (a.kind === 'mkPreset') {
      row.problem = '名字来自版本名，去「机型与版本」页改。'
      return row
    }
    if (a.kind !== 'slicerProfile') {
      if (row.new === '') row.problem = '名字不能空。'
      else row.changed = true
      return row
    }
    row.oldPath = a.path
    const next = mockRenamedPath(a.path, row.new)
    if (next === null) {
      row.problem = '这个名字当不了文件名。'
      return row
    }
    row.newPath = next
    row.new = (next.split('/').pop() ?? next).replace(/\.json$/i, '')
    const oldLayer = slicerAxes(a.path).layer
    const newLayer = slicerAxes(next).layer
    if (oldLayer !== newLayer) {
      row.problem =
        oldLayer === null
          ? '这份没有层高后缀：新名字尾部别加数字。'
          : `层高从文件名尾部读出来：新名字要以 ${oldLayer} 结尾。`
    } else if (next === a.path) {
      row.newPath = null
    } else if (next.toLowerCase() === a.path.toLowerCase()) {
      row.problem = '只差大小写，改不动。'
    } else if (ASSETS.some((o) => o.id !== a.id && o.path.toLowerCase() === next.toLowerCase())) {
      row.problem = `台账里已经有一条登记在 ${next}。`
    } else {
      row.changed = true
    }
    return row
  })
  const seen = new Map<string, number>()
  for (const r of rows) {
    if (r.changed && r.newPath !== null) seen.set(r.newPath, (seen.get(r.newPath) ?? 0) + 1)
  }
  for (const r of rows) {
    if (r.changed && r.newPath !== null && (seen.get(r.newPath) ?? 0) > 1) {
      r.changed = false
      r.problem = '这一批里两条改成了同一个文件名。'
    }
  }
  return {
    rows,
    ok: rows.length > 0 && rows.every((r) => r.problem === null) && rows.some((r) => r.changed),
  }
}

function assetListOf(
  kind: string | null,
  slicer: string | null,
  nozzle: string | null,
  layer: string | null,
  identity: string | null,
  query: string | null,
  group: string | null,
  ungrouped: boolean | null,
) {
  const bundled = inBundleSet()
  const rows = ASSETS.map((a) => {
    const axes = slicerAxes(a.path)
    const vis = pendingVis.get(a.id) ?? 'menu'
    const delivery = a.delivery ?? 'download'
    // 四态身份，判定与真机同一优先级：归档 > 随包 > 进套餐 > 可选
    const idt =
      vis === 'archiveOnly' ? 'archiveOnly'
      : delivery === 'bundled' ? 'bundled'
      : bundled.has(a.id.toLowerCase()) ? 'inBundle'
      : 'optional'
    const g = groupOf(a.id)
    const role = g?.members.find((m) => m.asset.toLowerCase() === a.id.toLowerCase())?.role ?? ''
    return {
      id: a.id, kind: a.kind, machineId: a.id.startsWith('a1-') && a.kind !== 'model' ? 'A1' : a.id.startsWith('p1s-') ? 'P1S' : null,
      versionId: a.kind === 'mkPreset' ? 'STANDARD' : null,
      // 显示名一律真名：MKP 预设 = 版本名、切片器 = 文件名（与后端同一口径）
      display: displayOfAsset(a),
      name: a.name, path: a.path, url: `/assets/${a.path}`, slicer: a.slicer, profile: a.profile,
      variants: [],
      // 产物名（只 MKP 预设）—— 与真机同一条规则现算，不写死字面量
      productName:
        a.kind === 'mkPreset' ? presetFileNameOf(mockMachineIdOf(a.id), 'STANDARD') : '',
      // MKP 预存在资产库里恒有登记；「有没有生成」由生成页那套判据说（演示：一份已生成、
      // 一份待生成）—— 作者 2026-10-03：「文件在不在都能选，徽章说生成到哪一步了」
      present: a.kind === 'mkPreset' ? a.id === 'a1-standard' : true,
      buildState: a.kind === 'mkPreset' ? (a.id === 'a1-standard' ? 'built' : 'neverBuilt') : null,
      nozzle: axes.nozzle, layer: axes.layer, identity: idt,
      delivery,
      groupId: g?.id ?? null,
      groupName: g?.name ?? null,
      role: role === '' ? null : role,
      calibration: mockCalibrationOf(a),
    }
  })
  const q = (query ?? '').trim().toLowerCase()
  const all = rows
  const filtered = rows.filter((a) =>
    (kind === null || a.kind === kind) &&
    (slicer === null || a.slicer === slicer) &&
    (nozzle === null || a.nozzle === nozzle) &&
    (layer === null || a.layer === layer) &&
    (identity === null || a.identity === identity) &&
    (group === null || (a.groupId ?? '').toLowerCase() === group.trim().toLowerCase()) &&
    (ungrouped !== true || a.groupId === null) &&
    (q === '' || a.name.toLowerCase().includes(q) || a.id.toLowerCase().includes(q)),
  )
  const numeric = (xs: string[]) => [...new Set(xs)].sort((x, y) => parseFloat(x) - parseFloat(y))
  return {
    assets: filtered,
    groups: GROUPS.map((g) => ({
      id: g.id,
      name: g.name,
      members: g.members.map((m) => ({
        asset: m.asset,
        display: ASSETS.find((a) => a.id.toLowerCase() === m.asset.toLowerCase())?.name ?? m.asset,
        role: m.role,
      })),
    })),
    root: 'C:\\dev\\presets\\assets',
    nozzles: numeric(all.filter((a) => a.kind === 'slicerProfile' && a.nozzle).map((a) => a.nozzle as string)),
    layers: numeric(all.filter((a) => a.kind === 'slicerProfile' && a.layer).map((a) => a.layer as string)),
    total: all.length,
    optionalCount: all.filter((a) => a.identity === 'optional').length,
    archiveCount: all.filter((a) => a.identity === 'archiveOnly').length,
  }
}

/** 演示用的同族列表：真实同族靠文件名约定现算，这里给几份能点开的真图当样例 */
interface MockFamilyRow {
  rel: string
  url: string
  tag: string
  width: number
  height: number
  bytes: number
  format: string
  modified: number
}

const MOCK_FAMILY_EXTRA: Record<string, { rel: string; tag: string; w: number; h: number }[]> = {
  'guide-open-with-light': [{ rel: 'guides/source/open-with-light.png', tag: '原图', w: 1600, h: 940 }],
  'guide-open-with-dark': [{ rel: 'guides/source/open-with-dark.png', tag: '原图', w: 1600, h: 940 }],
  'a1-image': [{ rel: 'printers/a1mini.webp', tag: '派生', w: 1000, h: 700 }],
}

function mockFamilyRow(rel: string, tag: string, w: number, h: number): MockFamilyRow {
  const ext = rel.includes('.') ? (rel.split('.').pop() ?? '').toLowerCase() : ''
  return {
    rel,
    url: `/assets/${rel}`,
    tag,
    width: w,
    height: h,
    bytes: Math.round(w * h * 0.08),
    format: ext === 'jpeg' ? 'jpg' : ext,
    modified: 1767000000000,
  }
}

function mockAssetFamily(assetId: string): MockFamilyRow[] {
  const a = ASSETS.find((x) => x.id === assetId)
  if (!a || !a.path) return []
  const baseW = a.path.endsWith('.svg') ? 512 : 1200
  const baseH = a.path.endsWith('.svg') ? 512 : 800
  const cur = mockFamilyRow(a.path, '当前', baseW, baseH)
  const extras = MOCK_FAMILY_EXTRA[assetId] ?? []
  const orig = extras.filter((e) => e.tag === '原图').map((e) => mockFamilyRow(e.rel, e.tag, e.w, e.h))
  const derived = extras
    .filter((e) => e.tag !== '原图')
    .map((e) => mockFamilyRow(e.rel, e.tag, e.w, e.h))
  return [...orig, cur, ...derived]
}

/** 加投影预览的演示图：画布上画一个带柔和阴影的圆角块（仅浏览器桩用） */
function mockFramePreview(
  src: MockFamilyRow,
  params: Record<string, number | boolean>,
): { image: string; layout: Record<string, number> } {
  const num = (k: string, d: number): number =>
    typeof params[k] === 'number' ? (params[k] as number) : d
  const free = params.freeCanvas !== false
  const sw = src.width
  const sh = src.height
  const left = Math.round(sw * num('insetX', 0.07))
  const right = Math.round(sw * num('insetRight', 0.07))
  const top = Math.round(sh * num('insetTop', 0.04))
  const bottom = Math.round(sh * num('insetBottom', 0.13))
  const cw = free ? sw + left + right : sw
  const ch = free ? sh + top + bottom : sh
  const cwPx = Math.max(120, Math.min(420, cw))
  const chPx = Math.max(80, Math.min(300, Math.round((cwPx * ch) / Math.max(1, cw))))
  let image = ''
  if (typeof document !== 'undefined') {
    const cv = document.createElement('canvas')
    cv.width = cwPx
    cv.height = chPx
    const ctx = cv.getContext('2d')
    if (ctx) {
      const l = free ? Math.round(cwPx * (left / cw)) : 0
      const t = free ? Math.round(chPx * (top / ch)) : 0
      const r = free ? Math.round(cwPx * (right / cw)) : 0
      const b = free ? Math.round(chPx * (bottom / ch)) : 0
      const x = l
      const y = t
      const w = cwPx - l - r
      const h = chPx - t - b
      const rad = Math.max(0, Math.min(48, num('radius', 12) * (cwPx / Math.max(1, cw))))
      ctx.save()
      ctx.beginPath()
      ctx.roundRect(x, y, w, h, rad)
      ctx.shadowColor = `rgba(0,0,0,${Math.min(0.6, num('alpha', 0.34) + num('alphaAmbient', 0.2))})`
      ctx.shadowBlur = Math.min(40, num('blur', 12) + num('blurAmbient', 40) * 0.25)
      ctx.shadowOffsetY = num('offsetY', 4) + num('offsetAmbientY', 18) * 0.25
      ctx.fillStyle = src.rel.includes('light') ? '#e8eef5' : '#dfe7ef'
      ctx.fill()
      ctx.restore()
      ctx.fillStyle = 'rgba(60, 90, 130, 0.14)'
      ctx.font = '12px sans-serif'
      ctx.textAlign = 'center'
      ctx.textBaseline = 'middle'
      ctx.fillText(src.rel.split('/').pop() ?? src.rel, cwPx / 2, chPx / 2)
    }
    image = cv.toDataURL('image/png').split(',')[1] ?? ''
  }
  return {
    image,
    layout: {
      width: cw,
      height: ch,
      srcWidth: sw,
      srcHeight: sh,
      contentWidth: sw,
      contentHeight: sh,
      left,
      right,
      top,
      bottom,
      scale: 1,
      radius: num('radius', 12),
      smooth: num('smooth', 0.5),
    },
  }
}

/** 演示用的"源文件字节的 SHA-256"：真机上由后端读字节算 —— 这里只要形如 64 位 hex */
function mockSha(id: string): string {
  const hex = '0123456789abcdef'
  let out = ''
  for (let i = 0; i < 64; i += 1) out += hex[(id.charCodeAt(i % id.length) + i) % 16]
  return out
}

/**
 * `wb_asset_inspect` 的演示读数（第四刀）—— 与真机同形：
 * 普通资产指向**源文件**（`presets/assets/<path>`）、mkPreset 指向**产物**
 * （`preset-data/production/delivery/mkp/presets/A1-standard.toml`，一份已生成、一份还没）。
 * 文件不在的那一条给期望路径 + 空读数（照真机的口径）。
 */
/**
 * 演示用的校准身份账（2026-10-19）。
 *
 * 真机里这个值住在 3MF 内部，mock 拿不到 —— 所以在这里记一条"文件里有什么"，
 * 让界面两种形态（已标记 / 缺标记）都能演示到。**只在 mock 里存在**，
 * 生产走 `wb_set_calibration_identity` → Rust 的 `calibration_asset`。
 */
const MOCK_CALIBRATION: Record<string, string | null> = {
  'zoffset-calibration': 'ZOffset',
  'precise-calibration': null,
  'precise-calibration-ext': 'Precise',
}

/** 与后端 `calibration_status_of` 同一套判定（预期 vs 实值） */
function mockCalibrationOf(a: FixtureRef) {
  if (a.kind !== 'model' || !a.path) return null
  const expected = (a as { calibration?: string }).calibration ?? null
  const actual = MOCK_CALIBRATION[a.id] ?? null
  if (expected == null && actual == null) return null
  const LEGAL = ['ZOffset', 'Precise', 'Rough', 'Repetition']
  let problem: string | null = null
  if (actual == null) problem = '3MF 里没有 MKPSE:Calibration 这条 metadata'
  else if (!LEGAL.includes(actual)) problem = `「${actual}」不是合法身份`
  else if (expected != null && actual !== expected) problem = `文件里写的是「${actual}」，台账预期「${expected}」`
  return { expected, actual, ok: problem == null, problem }
}

function assetInspectOf(a: FixtureRef) {
  const toWin = (p: string) => p.replace(/\//g, '\\')
  // 演示时间戳：同一份固定值（浏览器里没有盘可 stat，不去编"现在"）
  const modified = '2026-10-19T11:48:41Z'
  const created = '2026-10-18T01:12:03Z'
  if (a.kind === 'mkPreset') {
    const versionId = a.id.endsWith('-fast') ? 'FAST' : 'STANDARD'
    const fileName = `A1-${versionId.toLowerCase()}.toml`
    // 演示：一份产物已生成、一份还没 —— 与列表里的 buildState 同一套演示事实
    const exists = a.id === 'a1-standard'
    const productPath = `preset-data/production/delivery/mkp/presets/${fileName}`
    return {
      id: a.id, fileName, absPath: `C:\\dev\\${toWin(productPath)}`, exists,
      bytes: exists ? 4312 : null, sha256: exists ? mockSha(a.id) : null,
      width: null, height: null, format: 'toml', productPath, calibration: null,
      created: exists ? created : null, modified: exists ? modified : null,
      // 目录登记的就是演示哈希；产物不在 ⇒ 没得比
      registeredSha256: mockSha(a.id), registeredSize: 4312,
      hashCheck: exists ? 'match' : 'missing',
    }
  }
  const fileName = a.path.split('/').pop() ?? a.path
  const format = fileName.includes('.') ? (fileName.split('.').pop() ?? '').toLowerCase() : null
  const image = a.kind === 'image'
  const icon = a.kind === 'icon'
  const sha = mockSha(a.id)
  const size = image ? 95232 : icon ? 1824 : a.kind === 'model' ? 3355443 : 12048
  /*
   * 核对演示：随包（整机图）不进目录 ⇒ notInDelivery；3MF 加长版演示"文件改过、
   * 目录还是旧的"（作者 2026-10-19 问的那个场景）；其余按一致演。
   */
  const hashCheck =
    image || a.kind === 'guide'
      ? 'notInDelivery'
      : a.id === 'zoffset-calibration-ext'
        ? 'mismatch'
        : 'match'
  return {
    id: a.id, fileName, absPath: `C:\\dev\\presets\\assets\\${toWin(a.path)}`, exists: true,
    bytes: size,
    sha256: sha, format,
    width: image ? 1024 : icon ? 24 : null,
    height: image ? 768 : icon ? 24 : null,
    productPath: null,
    calibration: mockCalibrationOf(a),
    created, modified,
    // 不一致那一条让登记值看起来是"上一版"（大小也不同），其余照当前值登记
    registeredSha256: hashCheck === 'mismatch' ? mockSha(`${a.id}-old`) : hashCheck === 'notInDelivery' ? null : sha,
    registeredSize: hashCheck === 'mismatch' ? size - 319 : hashCheck === 'notInDelivery' ? null : size,
    hashCheck,
    sourceSnapshot: null,
    calibrationTableLinks: [],
  }
}

function bundleListOf(query: string | null) {
  const q = (query ?? '').trim().toLowerCase()
  const versions = MACHINE_VIEWS.flatMap((m) => m.versions.map((v) => ({ machineId: m.id, defaultBundle: m.defaultBundle, ...v })))
  const listed = BUNDLES.filter((b) => q === '' || b.id.toLowerCase().includes(q) || b.display.toLowerCase().includes(q))
  return {
    bundles: listed.map((b) => ({
      id: b.id, display: b.display, machineId: b.machineId, updatedAt: b.updatedAt,
      assetRefs: b.assetRefs.map((r) => {
        const a = ASSETS.find((x) => x.id === r)
        return {
          id: r, kind: a?.kind ?? 'slicerProfile', resolvable: a !== undefined,
          isBbs: a?.kind === 'slicerProfile' && a.slicer === 'bbs',
          name: a?.name ?? '',
          // 产物文件名（只 MKP 预设）—— 与真机同一条命名规则 `{机型}-{版本小写}.toml`。
          // ★ 桩里**必须也现算**：写死一个字面量就等于在这个文件里养第二份规则。
          // ★ `FixtureRef` 上没有 `versionId`（夹具里 MKP 资产都算 STANDARD，
          //   与 `assetRowOf` 同一口径）—— 取它会让 tsc 红。
          productName:
            a?.kind === 'mkPreset' ? presetFileNameOf(mockMachineIdOf(a.id), 'STANDARD') : '',
          // MKP 预设的「在不在」按生成状态判（与真机同口径）；演示：一份已生成、一份待生成
          present: a !== undefined && (a.kind !== 'mkPreset' || a.id === 'a1-standard'),
          buildState: a?.kind === 'mkPreset' ? (a.id === 'a1-standard' ? 'built' : 'neverBuilt') : null,
          visibility: pendingVis.get(r) ?? 'menu',
        }
      }),
      users: versions.filter((v) => (v.recommendedBundle ?? '').toLowerCase() === b.id.toLowerCase())
        .map((v) => ({ machineId: v.machineId, versionId: v.id })),
      defaultFor: MACHINE_VIEWS.filter((m) => (m.defaultBundle ?? '').toLowerCase() === b.id.toLowerCase()).map((m) => m.id),
    })),
    total: BUNDLES.length,
  }
}

/**
 * **主题档位**（2026-10-16）：`get_theme` / `set_theme` 的桩。
 * `null` = 还没选过（= 跟随系统）—— 与真机同一个语义。浏览器里没有盘可落，
 * 刷一次页面就回到"没选过"。
 */
let mockTheme: 'light' | 'dark' | 'system' | null = null

/** `app::Boot` 的桩。**唯一的数据根是 presets/**（没有第二候选、不 fallback） */
function mockBoot(): Json {
  return {
    // 与真机同一个形状：`<仓库>/presets`（状态条上只摆最后两段，见 App.shortRoot）
    roots: {
      workbench: 'C:\\dev\\MKPSupportEase\\workbench',
      presets: 'C:\\dev\\MKPSupportEase\\presets',
      delivery: 'C:\\dev\\MKPSupportEase\\presets\\delivery',
    },
    problem: null,
    detail: null,
    storeDirs: STORE_DIRS,
  }
}

const STORE_DIRS = [
  { name: 'machines', role: '机型配方的真源（machineVariants 按机型一份）。机型页读写它' },
  { name: 'bbs', role: '零读写 —— BBS 预设今天不经工作台，占位' },
  { name: '.draft', role: '草稿与界面状态（book.json / ui.json）。只存「改了什么」，懒写' },
  { name: '.trash', role: '回收站：删除版本的生成快照、交付残留回收，都在这里' },
  { name: '.snapshots', role: '生成快照：生成时写入，恢复配方时只读 —— 不当编辑对象' },
]

/** 生成记录（MarkBuilt 的内存账）；wb_generate 往里记 */
const builtRecords = new Set<string>(['A1/STANDARD'])

const BASELINE = [
  { fileName: 'A1_standard_v3.3.toml', status: 'same', productSha: 'f444aeaf1a2b3c4d', baselineSha: 'f444aeaf1a2b3c4d' },
  { fileName: 'A1_fast_v3.3.toml', status: 'same', productSha: '9c8b7a6f5e4d3c2b', baselineSha: '9c8b7a6f5e4d3c2b' },
  { fileName: 'P1S_standard_v3.3.toml', status: 'changed', productSha: '0112233445566778', baselineSha: '9988776655443322' },
]

const TRASH = [
  { file: '20260928-T-10-12-45__A1__OLDVER', deletedStamp: '20260928-T-10-12-45', machineId: 'A1', versionId: 'OLDVER' },
]

/** delivery 面的残留（`wb_dist_strays` 读它、「清理残留」清它）—— 桩里可变，好让发布闸跟着动 */
let mockStrays: string[] = ['mkp/presets/old_file.toml']

/**
 * 交付检查里的「凭据落后」还算不算数。
 *
 * 桩里可变：点一次「更新发布凭据」就置 false，下一次检查回到「凭据匹配」——
 * 好让"修完 → 重新检查 → 就绪"这条链在浏览器里能真走一遍。
 */
let mockCredentialsStale = true

/**
 * 交付检查的桩（`wb_finalize_preview` 与「更新后重新检查」共用这一份，不写两处）。
 *
 * 演示两件不同的事：凭据落后（可在这里修）、P2S 产物未登记进 catalog（要去源里处理）。
 * 后者**不会**因为更新凭据而消失 —— 界面上就该看见"修完这个、那个还在"。
 */
function finalizeDemo() {
  const stale = mockCredentialsStale
  const oldSha = '4f0e8b31d2a5c8f1b4e7d0a3c6f9b2e5d8a1c4f7b0e3d6a9c2f5b8e1d4a7c0f3'
  const newSha = '9a41d2c7e8b05f36a1c4d7e0b2f5a8c1d4e7b0f3a6c9d2e5b8f1a4c7d0e3b6f9'
  const same = '0b3c9f2a5d47c1e8b6a0d3f4c5e7a9b1d2c3e4f5061728394a5b6c7d8e9f0a1b'

  const entries = [
    {
      relativePath: 'delivery/mkp/presets/A1-standard.toml',
      id: 'A1-standard.toml',
      sha256: same,
      size: 2048,
      beforeSha256: same,
      beforeSize: 2048,
    },
    {
      relativePath: 'delivery/mkp/presets/A1-fast.toml',
      id: 'A1-fast.toml',
      sha256: newSha,
      size: 2112,
      beforeSha256: stale ? oldSha : newSha,
      beforeSize: stale ? 2048 : 2112,
    },
  ]

  const diffLines = [
    { kind: 'context', text: '{', no: 1 },
    { kind: 'context', text: '  "manifestVersion": 3,', no: 2 },
    { kind: 'context', text: '  "channel": "stable",', no: 3 },
    { kind: 'context', text: '  "updated": "2026-10-19T00:00:00Z",', no: 4 },
    { kind: 'context', text: '  "assets": [', no: 5 },
    {
      kind: 'context',
      text: '      "relativePath": "delivery/mkp/presets/A1-fast.toml",',
      no: 6,
    },
    { kind: 'removed', text: `      "sha256": "${oldSha}",`, no: 7 },
    { kind: 'added', text: `      "sha256": "${newSha}",`, no: 7 },
    { kind: 'removed', text: '      "size": 2048', no: 8 },
    { kind: 'added', text: '      "size": 2112', no: 8 },
    { kind: 'context', text: '  ]', no: 9 },
    { kind: 'context', text: '}', no: 10 },
  ]
  const flatLines = diffLines
    .filter((l) => l.kind !== 'removed')
    .map((l) => (l.kind === 'added' ? { ...l, kind: 'context' } : l))

  const issues = [
    ...(stale
      ? [
          {
            id: 'credentials.stale',
            title: '1 份预设凭据',
            kind: 'fixable',
            detail:
              '文件内容已经变了，manifest 里记的还是上一代的 SHA / size。更新只重写 manifest.json —— 不动 source.json、不推进序号、不提交、不推送。',
            action: 'updateCredentials',
            files: ['delivery/mkp/presets/A1-fast.toml'],
            at: null,
          },
        ]
      : []),
    {
      id: 'collection.unregistered',
      title: '1 项交付集合需要处理',
      kind: 'source',
      detail:
        '产物已经在盘上，但 catalog.json 没登记它。先回①卡「生成」一次，让目录按当前源重算；如果它本来就不该发布，去源配置里确认这台机型 / 这一版的启用状态。不要直接把它塞进 manifest。',
      action: 'locateSource',
      files: ['delivery/mkp/presets/P2S-standard.toml'],
      at: { view: 'params', machineId: 'P2S', uid: 'P2S/STANDARD', key: null },
    },
    {
      id: 'info.manifest/correct',
      title: '3 项附属登记差异',
      kind: 'info',
      detail: '落后 3 处（上一版发布的账本）—— 定稿时重写对齐',
      action: 'none',
      files: [],
      at: null,
    },
  ]

  return {
    state: stale ? 'stale' : 'matched',
    ready: false, // 桩里 P2S 那一项一直需要人去源里处理
    issues,
    reasons: stale
      ? ['delivery/mkp/presets/A1-fast.toml：大小不符（登记 2048 B，盘上 2112 B）']
      : [],
    checks: [
      {
        id: 'source/correct',
        name: 'Source Manifest（source.json）正确',
        status: 'pass',
        severity: 'blocker',
        details:
          'v2 寻址规则声明认得出来（catalog=catalog.json，filesRoot=..），声明的东西都在交付根里',
        affectedFiles: [],
        fixHint: '重跑一次发布（`publish_into` 收尾会重写它）',
      },
      {
        id: 'manifest/correct',
        name: 'manifest 与交付集合一致',
        status: 'warn',
        severity: 'warning',
        details: '落后 3 处（上一版发布的账本）—— 定稿时重写对齐',
        affectedFiles: [
          'assets/icons/a1.svg（manifest 有、catalog 里没有）',
          'assets/printers/a1.webp（manifest 有、catalog 里没有）',
          'assets/bbs/A1/process.json（manifest 有、catalog 里没有）',
        ],
        fixHint: '无需手工处理 —— 点「确认发布」，发布事务定稿时会重写 manifest',
      },
    ],
    catalogId: 'support-ease',
    tagOnDisk: "preset-v0.0.1.7",
    tagNextPublish: "preset-v0.0.1.8",
    manifest: {
      rel: 'manifest.json',
      state: stale ? 'modified' : 'unchanged',
      entries,
      changedEntries: stale ? 1 : 0,
      lines: stale ? diffLines : flatLines,
      added: stale ? 2 : 0,
      removed: stale ? 2 : 0,
    },
    planError: null,
  }
}

/** 发布闸一行（`audit::AuditItem` 的桩形状） */
interface MockAuditItem {
  id: string
  name: string
  status: string
  severity: string
  details: string
  affectedFiles: string[]
  fixHint: string
}

/** 演示用的结构代次与签名（真值由 Rust 的 `runtime::structure` 从类型算出来） */
const MOCK_EPOCH = 1
const MOCK_SIGNATURE = 'cb1080919d39b2bd'

/** 十五项的编号与名字照 `docs/PUBLISH-ARCHITECTURE.md` §5.2（id 是契约） */
const AUDIT_ROWS: [string, string][] = [
  ['sources/complete', '源数据完整'],
  ['refs/resolve', '引用都能落地'],
  ['assets/exist', 'A 类资产的文件真在'],
  ['assets/path-unique', 'catalog.path 唯一且不越界'],
  ['presets/renderable', 'B 类预设能成功渲染'],
  ['presets/rendered', '渲染产物真在交付目录里'],
  ['catalog/matches-files', '登记的每一条都取得到'],
  ['catalog/sha-size', 'SHA / 大小对真字节算且一致'],
  ['catalog/no-phantoms', '没有幽灵条目'],
  ['delivery/no-strays', '交付目录里没有残留'],
  ['bundles/closure', '套餐引用闭包完整'],
  ['version/structure', '结构代次与最低客户端版本'],
  ['source/correct', 'Bootstrap（source.json）正确'],
  ['manifest/correct', 'manifest 与交付集合一致'],
  ['git/clean', 'Git 工作区干净'],
]

/**
 * 发布闸（第二刀）的桩。
 *
 * ★ **判定不在这一层**：真判据是 Rust 的 `audit::publish_audit`（界面与 `cargo test`
 * 调的是同一个函数）。这一份只是让浏览器里那个框能验收 —— 所以结论按桩自己那份数据给，
 * 至少 `delivery/no-strays` 要跟着 [`mockStrays`] 走，别让两项桩互相打脸。
 */
function mockAudit(): Json {
  const items: MockAuditItem[] = AUDIT_ROWS.map(([id, name]) => {
    if (id === 'version/structure') {
      // 第三刀之后这一项**真跑了**（不再是 Skipped）—— 桩照它的结论形态给一份
      return {
        id,
        name,
        status: 'pass',
        severity: 'blocker',
        details: `结构代次 ${MOCK_EPOCH} · 签名 ${MOCK_SIGNATURE} · 最低正式客户端版本 0.0.1（演示桩）`,
        affectedFiles: [],
        fixHint: '演示桩：这一项的真判据在 Rust（`runtime::structure` + 规则表）',
      }
    }
    if (id === 'delivery/no-strays' && mockStrays.length > 0) {
      return {
        id,
        name,
        status: 'fail',
        severity: 'blocker',
        details: `${mockStrays.length} 个残留文件`,
        affectedFiles: [...mockStrays],
        fixHint: '点「清理残留」（进 workbench/.trash/delivery/<时间戳>/，可还原）',
      }
    }
    return {
      id,
      name,
      status: 'pass',
      severity: 'blocker',
      details: '演示桩：这一项按「全过」给',
      affectedFiles: [],
      fixHint: '演示桩没有真判据 —— 真机由 Rust 的 audit::publish_audit 说了算',
    }
  })
  return {
    items,
    filesAdded: 12,
    filesChanged: 3,
    filesRemoved: 0,
    /* 演示桩：当前目录是 preset-v0.0.20.0，这次会写成 preset-v0.0.20.1 */
    catalogId: 'support-ease',
    publishTag: 'preset-v0.0.20.1',
    ledgerExists: true,
    identityNow: 'support-ease',
    tagNow: 'preset-v0.0.20.0',
    /* 桩里假装这次真有变化（noChange 那条路要真后端才验得到） */
    nothingToPublish: false,
    minVersion: '0.0.6',
    canPublish: !items.some((i) => i.severity === 'blocker' && i.status === 'fail'),
  }
}

const splitKey = (raw: string) => {
  const [level, owner, ...rest] = raw.split('|')
  return { level: level as 'machine' | 'version', owner, key: rest.join('|') }
}

function pinned(level: 'machine' | 'version', owner: string, key: string): { has: boolean; value: unknown } {
  if (pending.has(`${level}|${owner}|${key}`)) {
    const v = pending.get(`${level}|${owner}|${key}`)
    return { has: v !== null, value: v }
  }
  const table = level === 'machine' ? atRest.base[owner] : atRest.over[owner]
  if (table && key in table) return { has: true, value: table[key] }
  return { has: false, value: undefined }
}

function effective(machineId: string, uid: string | null, key: string) {
  if (uid !== null) {
    const hit = pinned('version', uid, key)
    if (hit.has) return { value: hit.value, origin: 'version', own: true }
  }
  const hit = pinned('machine', machineId, key)
  if (hit.has) return { value: hit.value, origin: 'machine', own: true }
  const pdef = PARAMS.find((x) => x.key === key)
  return pdef ? { value: pdef.defaultValue, origin: 'factory', own: false } : null
}

function valueText(pdef: FixtureParam, v: unknown): string {
  if (pdef.uiComponent === 'switch') return v === true || v === 'true' ? '开启' : '关闭'
  if (pdef.uiComponent === 'gcode') {
    const s = String(v ?? '')
    return s === '' ? '空' : `${s.split('\n').length} 行 · 点开`
  }
  const hit = pdef.choices.find((c) => String(c.value) === String(v))
  if (hit) return hit.label
  const text = v === '' || v === null || v === undefined ? '空' : String(v)
  return pdef.unit ? `${text} ${pdef.unit}` : text
}

/* ---------- Desk / Book / Registry 的现算（照 DTO 形状） ---------- */

/**
 * 这一项被哪些条件关着。**根在前** —— 与后端的 `Gate::blocked` 同一个口径：
 * 段（section）级的条件排在字段自己的条件前面（那是更靠上的根）。
 *
 * 真后端 `visibility.rs` 的 `walk` 一段不落：字段自己的 `showWhen` +
 * 它所在 section 的 `showWhen`（`Registry::section_show_when`），
 * 命中时给 `scope` 标 `field` / `section` —— 后者是「整组收起」那句
 * （`derive.rs` 的 `group_off_note`）唯一的判据。
 */
function blockedOf(machineId: string, uid: string | null, pdef: FixtureParam): Json[] {
  const blocked: Json[] = []
  const describe = (sw: { key: string; op: string; value: unknown }, scope: string): Json => {
    const depP = PARAMS.find((x) => x.key === sw.key)
    return {
      key: sw.key,
      label: depP?.label ?? sw.key,
      need: `${sw.op === 'eq' ? '等于' : sw.op === 'neq' ? '不等于' : '大于'} ${depP ? valueText(depP, sw.value) : String(sw.value)}`,
      scope,
    }
  }
  const holds = (sw: { key: string; value: unknown }): boolean => {
    const dep = effective(machineId, uid, sw.key)
    return String(dep?.value) === String(sw.value)
  }
  const section = SECTION_SHOW_WHEN[pdef.sectionId]
  if (section && !holds(section)) blocked.push(describe(section, 'section'))
  if (pdef.showWhen && !holds(pdef.showWhen)) blocked.push(describe(pdef.showWhen, 'field'))
  return blocked
}

function cellOf(machineId: string, uid: string | null, pdef: FixtureParam): Json {
  const hit = effective(machineId, uid, pdef.key)
  const raw = hit?.value
  const blocked = blockedOf(machineId, uid, pdef)
  /* 弃用按**这一列这台机型**判（与后端 `ParamDef::deprecated_for` 同一口径） */
  const deprecated =
    pdef.deprecated || (pdef.deprecatedMachines ?? []).includes(machineId)
  const deadChoices = pdef.choices
    .filter((c) => c.deprecated || (c.deprecatedMachines ?? []).includes(machineId))
    .map((c) => String(c.value))
  const editable = blocked.length === 0 && !deprecated
  const originExplain =
    hit ? ((WORDS.origin as Json)[hit.origin] as Json | undefined)?.explain ?? null : null
  return {
    kind: blocked.length > 0 ? 'notApplicable' : pdef.uiComponent === 'gcode' ? 'gcode' : 'value',
    text: valueText(pdef, raw),
    lines: pdef.uiComponent === 'gcode' ? String(raw ?? '').split('\n').length : null,
    origin: hit?.origin ?? null,
    originLabel: hit ? ({ factory: '出厂', machine: '机型', version: '版本' } as Record<string, string>)[hit.origin] : null,
    originExplain,
    own: hit?.own ?? false,
    dirty: pending.has(`${uid !== null ? 'version' : 'machine'}|${uid ?? machineId}|${pdef.key}`),
    editable,
    reason: blocked.length > 0 ? '上一项没打开，这一项现在不生效，所以不让改'
      : deprecated ? '上游已标记这一项不再使用 —— 值照旧读得到（老配方里可能还写着它），但不要再改它'
      : null,
    blocked,
    blockedNote: blocked.length > 0 ? `改不动：由「${(blocked[0] as Json).label}」控制，需${(blocked[0] as Json).need}` : null,
    blockedHint: blocked.length > 0 ? `要 ${(blocked[0] as Json).label} ${(blocked[0] as Json).need} 才可改` : null,
    jumpTo: blocked.length > 0 ? (blocked[0] as Json).key : null,
    raw: raw ?? null,
    /* 盘上钉着的那个值（草稿不算）—— 「恢复修改前的」据此写回，没钉着就写 null 删键 */
    rest: atRestOf(uid !== null ? 'version' : 'machine', uid ?? machineId, pdef.key),
    /* 徽章两档：版本列按"有没有自己的一行"；基底列不挂（`null`） */
    badge: uid === null ? null : hit?.own ? 'own' : 'follow',
    deprecated,
    deadChoices,
  }
}

/** 这一层在 `atRest` 表里钉着的值（`pending` 一概不看） */
function atRestOf(level: 'machine' | 'version', owner: string, key: string): unknown {
  const table = level === 'machine' ? atRest.base[owner] : atRest.over[owner]
  return table && key in table ? table[key] : null
}

/* origin explain 已在 cellOf 里从词表现取。 */

function impactOf(machineId: string, uid: string | null, key: string): Json {
  const label = (v: { name: string }) => `${machineId} / ${v.name}`
  const pins = (v: { uid: string }) => atRest.over[v.uid]?.[key] !== undefined
  const versions = MACHINES[0]!.versions
  if (uid !== null) {
    return {
      targets: versions.filter((v) => v.uid === uid).map((v) => label(v)),
      followers: versions.filter((v) => v.uid !== uid && !pins(v)).map((v) => label(v)),
    }
  }
  return { targets: versions.filter((v) => !pins(v)).map((v) => label(v)), followers: [] }
}

function rowOf(machineId: string, uid: string | null, pdef: FixtureParam): Json {
  const parent = pdef.parentKey ? PARAMS.find((x) => x.key === pdef.parentKey) : null
  return {
    key: pdef.key,
    label: pdef.label,
    desc: pdef.desc,
    unit: pdef.unit,
    sectionId: pdef.sectionId,
    sectionLabel: SECTION_LABEL.get(pdef.sectionId) ?? pdef.sectionId,
    tabId: tabIdOfSection(pdef.sectionId) ?? pdef.tabId,
    depth: pdef.depth,
    parentKey: pdef.parentKey,
    parentLabel: parent?.label ?? null,
    parentNote: parent ? `属于：${parent.label}` : null,
    controlNote: pdef.showWhen ? `受「${PARAMS.find((x) => x.key === pdef.showWhen?.key)?.label}」控制` : null,
    gcode: pdef.uiComponent === 'gcode',
    deprecated: pdef.deprecated,
    impact: impactOf(machineId, uid, pdef.key),
    cells: [null, 'A1/STANDARD', 'A1/FAST'].map((u) => cellOf(machineId, u, pdef)),
  }
}

function buildDesk(machineId: string, uid: string | null, tab: string | null, query: string): Json {
  const cols = [
    { key: machineId, machineId, versionUid: null, level: 'machine', machine: 'A1', label: '机型基线', items: Object.keys(atRest.base[machineId] ?? {}).length },
    ...MACHINES[0]!.versions.map((v) => ({
      key: v.uid, machineId, versionUid: v.uid, level: 'version', machine: 'A1',
      label: v.name, items: Object.keys(atRest.over[v.uid] ?? {}).length,
    })),
  ]
  const cur = cols.findIndex((c) => (c.versionUid ?? null) === uid)
  const q = query.trim().toLowerCase()
  const params = PARAMS.filter((pdef) => {
    if (q) return `${pdef.label} ${pdef.key}`.toLowerCase().includes(q)
    /* 页签按**分组**算（真机 `tab_of_section`）：搬进别的页签的组之后它就该在那一边 */
    return tab === null || tabIdOfSection(pdef.sectionId) === tab
  })
  const groups: { sectionId: string; label: string; count: number; offNote: string | null; items: Json[] }[] = []
  for (const pdef of params) {
    const row = rowOf(machineId, uid, pdef)
    let group = groups[groups.length - 1]
    if (!group || group.sectionId !== pdef.sectionId) {
      group = { sectionId: pdef.sectionId, label: groupLabelOf(pdef.sectionId), count: 0, offNote: null, items: [] }
      groups.push(group)
    }
    group.count += 1
    if (pdef.parentKey !== null && !q) {
      const parentRow = group.items.find((it) => ((it as Json).row as Json).key === pdef.parentKey)
      if (parentRow) {
        ;((parentRow as Json).children as Json[]).push(row)
        continue
      }
    }
    group.items.push({ row, children: [], offNote: null })
  }
  /*
   * 卡片次序跟着**分组自己的位置**走（真后端排的是注册表里的 `SectionMeta.order`；
   * 桩里没有那一列，就用 `TABS` 里分组的次序）。不排的话卡片头那两颗上下箭头
   * 挪完什么也看不出来 —— 假后端就骗人了。
   */
  const secAt = new Map(
    TABS.flatMap((t) => t.sections.map((s, i) => [s.id, [t.order, i] as const] as const)),
  )
  const secKey = (id: string) => secAt.get(id) ?? [Number.MAX_SAFE_INTEGER, 0]
  groups.sort((a, b) => {
    const x = secKey(a.sectionId)
    const y = secKey(b.sectionId)
    return x[0] - y[0] || x[1] - y[1]
  })
  /*
   * 空组也占一张卡（与真后端 `derive::desk` 同口径）：只在限定了页签、且没在
   * 搜索时补 —— 「全部」下塞一堆空卡会撑满页面，搜索结果里也不该混进空组。
   */
  if (tab !== null && !q) {
    const order = TABS.find((t) => t.id === tab)?.sections.map((sec) => sec.id) ?? []
    const at = (id: string) => {
      const i = order.indexOf(id)
      return i < 0 ? Number.MAX_SAFE_INTEGER : i
    }
    for (const id of order) {
      if (groups.some((g) => g.sectionId === id)) continue
      const here = at(id)
      const idx = groups.findIndex((g) => at(g.sectionId) > here)
      groups.splice(idx < 0 ? groups.length : idx, 0, {
        sectionId: id,
        label: groupLabelOf(id),
        count: 0,
        offNote: null,
        items: [],
      })
    }
  }
  const nav = TABS.map((t) => ({
    id: t.id,
    label: t.label,
    count: PARAMS.filter((pdef) => tabIdOfSection(pdef.sectionId) === t.id).length,
    sections: t.sections.map((s) => ({
      id: s.id,
      label: s.label,
      count: PARAMS.filter((pdef) => pdef.sectionId === s.id).length,
    })),
  }))
  const curIdx = cur >= 0 ? cur : 0
  /* 整组被 section 级条件关掉的那一句（见 groupOffNoteOf） */
  for (const g of groups) g.offNote = groupOffNoteOf(g, curIdx)
  return { nav, cols, cur: curIdx, groups, total: PARAMS.length, note: q ? '搜索跨全部分类' : null, emptyReason: null }
}

/**
 * **整组被 section 级条件关掉了吗**（照 `derive.rs` 的 `group_off_note` 逐条搬）：
 * 组里每一项的当前格子都有一条 `scope: 'section'` 的 blocked，**且是同一个 key** ——
 * 是的话就回那一句（界面据此把整组收起来），不是就 null。
 *
 * 措辞照抄 `wording.rs` 的 `relate::group_off`，**连它那个空值也一起抄**：
 * 真后端传的是 `group_off(label, "", count)`（`derive.rs`），所以那句话在界面与
 * 真机上一样读作「「X」选了，这一组 N 项现在不生效」。夹具不替后端把话说圆 ——
 * 说圆了，浏览器里验收的就不是真后端会给的那一句了。
 */
function groupOffNoteOf(g: Json, cur: number): string | null {
  let who: { key: string; label: string } | null = null
  for (const it of g.items as Json[]) {
    const cell = ((it.row as Json).cells as Json[])[cur] as Json | undefined
    if (!cell) return null
    const hit = (cell.blocked as Json[]).find((b) => b.scope === 'section')
    if (!hit) return null
    const key = String(hit.key)
    const label = String(hit.label)
    if (who === null) who = { key, label }
    else if (who.key !== key) return null
  }
  if (who === null) return null
  return `「${who.label}」选了，这一组 ${String(g.count)} 项现在不生效`
}

/** 对照矩阵（C14 第四轮）：基准机型判差异、行序跟基准走 —— 照真后端的规矩 */
function buildMatrix(
  cols: { machineId: string; versionUid: string | null }[],
  tab: string | null,
  query: string,
  baseMachineId: string | null,
): Json {
  const q = query.trim().toLowerCase()
  const colDefs = cols.map((c) => {
    const m = MACHINES.find((x) => x.id === c.machineId)
    const v = m?.versions.find((x) => x.uid === c.versionUid) ?? null
    const uid = c.versionUid
    return {
      key: uid ?? c.machineId,
      machineId: c.machineId,
      versionUid: uid,
      level: uid === null ? 'machine' : 'version',
      machine: m?.display ?? c.machineId,
      label: uid === null ? '机型基线' : (v?.name ?? uid),
      items: Object.keys(uid === null ? (atRest.base[c.machineId] ?? {}) : (atRest.over[uid] ?? {})).length,
    }
  })
  const params = PARAMS.filter((pdef) => {
    if (q) return `${pdef.label} ${pdef.key}`.toLowerCase().includes(q)
    return tab === null || pdef.tabId === tab
  })
  const baseTextOf = (key: string): string | null => {
    if (!baseMachineId) return null
    const pdef = PARAMS.find((x) => x.key === key)
    if (!pdef) return null
    const hit = effective(baseMachineId, null, key)
    return hit ? valueText(pdef, hit.value) : null
  }
  const rows: Json[] = []
  const diffKeys: string[] = []
  const notOwnKeys: string[] = []
  for (const pdef of params) {
    const row = rowOf(baseMachineId ?? 'A1', null, pdef)
    ;(row as Json).impact = null
    const cells = colDefs.map((c) => {
      const cell = cellOf(c.machineId, c.versionUid, pdef)
      const isBaseCol = c.machineId === baseMachineId && c.level === 'machine'
      const bt = baseTextOf(pdef.key)
      const differs = bt !== null && !isBaseCol && cell.text !== bt
      if (differs) {
        cell.differs = true
        cell.diffTip = `机型基线是 ${bt}`
      }
      return cell
    })
    if (cells.some((c) => c.differs === true)) diffKeys.push(pdef.key)
    rows.push(row)
    ;(row as Json).cells = cells
  }
  void notOwnKeys
  return {
    cols: colDefs,
    rows,
    totalRows: PARAMS.length,
    note: q ? '搜索跨全部分类' : null,
    emptyReason: null,
    diffKeys,
    notOwnKeys,
  }
}

/** 批量预览（C14 批量 + 产品纪律「先看后写」）：每一列的前后值与跳过原因 */
function previewBulkOf(key: string, value: unknown, cols: { machineId: string; versionUid: string | null }[]): Json {
  const pdef = PARAMS.find((x) => x.key === key)
  if (!pdef) {
    return { key, label: key, allowed: false, blockedReason: '字段定义里没有这一项', effects: [], skipped: [] }
  }
  const out: Json = {
    key,
    label: pdef.label,
    allowed: pdef.uiComponent !== 'gcode',
    blockedReason: pdef.uiComponent === 'gcode' ? 'G-code 不做批量' : null,
    effects: [] as Json[],
    skipped: [] as Json[],
  }
  if (!out.allowed) return out
  /* 这一批里**基线也会被写**的机型 —— 它们的版本列改成跟随基线 */
  const baseWritten = new Set(
    cols
      .filter((c) => c.versionUid === null && blockedOf(c.machineId, null, pdef).length === 0)
      .map((c) => c.machineId),
  )
  for (const c of cols) {
    const m = MACHINES.find((x) => x.id === c.machineId)
    const v = m?.versions.find((x) => x.uid === c.versionUid) ?? null
    const label = v ? v.name : '机型基线'
    const blocked = blockedOf(c.machineId, c.versionUid, pdef)
    if (blocked.length > 0) {
      ;(out.skipped as Json[]).push({
        col: c.versionUid ?? c.machineId, machine: m?.display ?? c.machineId, label,
        reason: '上一项没打开，这一项现在不生效，所以不让改', blocked,
      })
      continue
    }
    const hit = effective(c.machineId, c.versionUid, key)
    const hadOwn = hit?.origin === (c.versionUid === null ? 'machine' : 'version')
    const kind = hit && String(hit.value) === String(value) ? 'noChange' : hadOwn ? 'changing' : 'detaching'
    /* 基线 = 该机型基线当前的值；与要写的值相同 ⇒ 跟随基线不写死 */
    const baseHit = effective(c.machineId, null, key)
    const sameAsBase =
      c.versionUid !== null && baseHit != null && String(baseHit.value) === String(value)
    const followsBase = c.versionUid !== null && baseWritten.has(c.machineId)
    ;(out.effects as Json[]).push({
      col: c.versionUid ?? c.machineId, machine: m?.display ?? c.machineId, label,
      level: c.versionUid === null ? 'machine' : 'version',
      before: hit ? valueText(pdef, hit.value) : '不适用',
      after: valueText(pdef, value),
      kind,
      base: baseHit ? valueText(pdef, baseHit.value) : '不适用',
      sameAsBase,
      followsBase,
    })
  }
  return out
}

/** 「挂回跟随」的预览（与后端 `preview_attach` 同一套判据） */
function previewAttachOf(key: string, cols: { machineId: string; versionUid: string | null }[]): Json {
  const pdef = PARAMS.find((x) => x.key === key)
  if (!pdef) {
    return { key, label: key, allowed: false, blockedReason: '字段定义里没有这一项', effects: [], skipped: [] }
  }
  const out: Json = {
    key,
    label: pdef.label,
    allowed: pdef.uiComponent !== 'gcode',
    blockedReason: pdef.uiComponent === 'gcode' ? 'G-code 不做批量' : null,
    effects: [] as Json[],
    skipped: [] as Json[],
  }
  if (!out.allowed) return out
  for (const c of cols) {
    const m = MACHINES.find((x) => x.id === c.machineId)
    const v = m?.versions.find((x) => x.uid === c.versionUid) ?? null
    const label = v ? v.name : '机型基线'
    const blocked = blockedOf(c.machineId, c.versionUid, pdef)
    if (blocked.length > 0) {
      ;(out.skipped as Json[]).push({
        col: c.versionUid ?? c.machineId, machine: m?.display ?? c.machineId, label,
        reason: '上一项没打开，这一项现在不生效，所以不让改', blocked,
      })
      continue
    }
    /* 机型基线是这条链的根 —— 它没有「跟随」可言 */
    if (c.versionUid === null) {
      ;(out.skipped as Json[]).push({
        col: c.machineId, machine: m?.display ?? c.machineId, label,
        reason: '机型基线是这条链的根，没有「跟随」可言', blocked: [],
      })
      continue
    }
    const hit = effective(c.machineId, c.versionUid, key)
    const following = hit?.origin !== 'version'
    /* 挂回之后拿到的是基线（该机型基线的值，基线也没有就是出厂默认）——
       与 `previewBulkOf` 的 `base` 同一处，两个预览不能各说一个数 */
    const baseHit = effective(c.machineId, null, key)
    const inherited = baseHit?.value ?? pdef.defaultValue
    /* 已在跟随的列**也列出来**：要让人看见基线值是多少（作者 2026-11-09） */
    ;(out.effects as Json[]).push({
      col: c.versionUid, machine: m?.display ?? c.machineId, label,
      level: 'version',
      before: hit ? valueText(pdef, hit.value) : '不适用',
      after: valueText(pdef, inherited),
      following,
      changes: !following && (hit == null || String(hit.value) !== String(inherited)),
    })
  }
  return out
}

function buildBook(): Json {
  const dirtyCount = pending.size + pendingVis.size
  return {
    machines: MACHINES.map((m) => ({
      id: m.id, display: m.display, icon: null, items: Object.keys(atRest.base[m.id] ?? {}).length,
      build: 'built', dimensionsMissing: false,
      versions: m.versions.map((v) => ({
        uid: v.uid, versionId: v.versionId, name: v.name, tag: v.tag,
        items: Object.keys(atRest.over[v.uid] ?? {}).length,
        build: 'stale', bbsSource: 'own', bbsCount: 2, recipeEmpty: false,
        lastBuild: '2026-09-20 10:00:00', orphanKeys: [],
      })),
    })),
    badges: { machines: 1, versions: 2, baseItems: 2, overrideItems: 1 },
    dirtyCount,
    save: dirtyCount > 0 ? 'dirty' : 'saved',
    artifact: 'stale',
    lastBuild: '2026-09-20 10:00:00',
    buildRows: MACHINE_VIEWS.flatMap((m) =>
      m.versions.map((v) => {
        const uid = `${m.id}/${v.id}`
        const built = builtRecords.has(uid)
        return {
          uid,
          machineId: m.id,
          machine: m.id,
          name: v.name,
          state: built ? 'built' : 'neverBuilt',
          reason: '',
          buildable: m.hasDimensions,
          disabledReason: m.hasDimensions ? null : '这台机型还没配尺寸（占位），不参与交付',
          mkpFile: built ? `MKPProcess_${m.id}_${v.id}.toml` : null,
          bbsCount: 1,
          bbsSource: 'own',
          lastBuild: built ? '2026-09-30 12:00:00（演示）' : null,
        }
      }),
    ),
    notices: [],
    snapshot: dirtyCount > 0 ? 'pending' : 'current',
  }
}

function buildRegistry(): Json {
  return {
    updated: '2026-09-01 08:00:00',
    tabs: TABS,
    params: PARAMS.map((pdef) => ({
      key: pdef.key, label: pdef.label, desc: pdef.desc, tomlKey: pdef.key,
      /* 夹具不带译文：三册给空串（真数据里它们是可选册，空 = 回落中文） */
      labelEn: '', labelJa: '', labelTw: '', descEn: '', descJa: '', descTw: '',
      sectionId: pdef.sectionId, tabId: tabIdOfSection(pdef.sectionId) ?? pdef.tabId, order: pdef.order,
      valueType: pdef.valueType, uiComponent: pdef.uiComponent,
      defaultValue: pdef.defaultValue, defaultText: valueText(pdef, pdef.defaultValue),
      min: pdef.min, max: pdef.max, step: pdef.step, unit: pdef.unit,
      choices: pdef.choices.map((c) => ({
        label: c.label,
        labelEn: '', labelJa: '', labelTw: '',
        value: c.value,
        deprecated: c.deprecated,
        deprecatedMachines: c.deprecatedMachines ?? [],
        derived: false,
      })),
      showWhen: pdef.showWhen, parentKey: pdef.parentKey,
      machineFilter: pdef.machineFilter ?? [],
      deprecated: pdef.deprecated,
      deprecatedMachines: pdef.deprecatedMachines ?? [],
      /*
       * ★ 这一格**必须给**（2026-11-14）：`ParamView.staleTranslations` 是必填，
       * 真机那边总有（没有就是 `[]`）。桩里漏了它，浏览器一开「编辑定义」
       * 就 `Cannot read properties of undefined (reading 'length')` ——
       * 桩不像真后端，探针就测不到真的东西。
       */
      staleTranslations: pdef.staleTranslations ?? [],
    })),
    sections: TABS.flatMap((t) =>
      t.sections.map((sec) => ({
        id: sec.id,
        label: sec.label,
        tabId: t.id,
        tabLabel: t.label,
        /* 桩里只有塔位那一组是真的组件卡（真数据里它带 component = 'tower-map'） */
        component: COMPONENT_CARDS.has(sec.id) ? 'tower-map' : null,
        standalone: false,
      })),
    ),
  }
}

/* ---------- 命令分发 ---------- */

export function installMockBackend() {
  const dispatch = (cmd: string, args?: Json) => {
    const machineId = 'A1'
    switch (cmd) {
      case 'wb_boot':
        return Promise.resolve(mockBoot())
      /* 「软件版本」展示位：桩里报与真机同源的那个演示版本号 */
      case 'wb_app_version':
        return Promise.resolve('0.0.1')
      /*
       * 主题档位（2026-10-16）：桩里没有盘可落 —— **只记在这一次会话的内存里**，
       * 于是"设置 → 外观"能点、能立刻翻色；重开页面回到"没选过"（= 跟随系统）。
       * ★ `null` 就是那一档，不是"读失败"。
       */
      case 'get_theme':
        return Promise.resolve(mockTheme)
      case 'set_theme': {
        const next = (args as { theme?: string } | undefined)?.theme
        if (next !== 'light' && next !== 'dark' && next !== 'system') {
          return Promise.reject(new Error(`认不出的主题档位：${String(next)}`))
        }
        mockTheme = next
        return Promise.resolve(mockTheme)
      }
      case 'wb_words':
        return Promise.resolve(WORDS)
      case 'wb_book':
        return Promise.resolve(buildBook())
      case 'wb_registry':
        return Promise.resolve(buildRegistry())
      /* 工作台 ui.log 搬运：演示桩不写文件，收下就行 */
      case 'log_ui_events':
        return Promise.resolve(null)
      case 'wb_desk':
        return Promise.resolve(buildDesk(machineId, (args?.uid as string | null) ?? null, (args?.tab as string | null) ?? null, (args?.query as string) ?? ''))
      case 'wb_matrix':
        return Promise.resolve(
          buildMatrix(
            (args?.cols as { machineId: string; versionUid: string | null }[]) ?? [],
            (args?.tab as string | null) ?? null,
            (args?.query as string) ?? '',
            (args?.baseMachineId as string | null) ?? null,
          ),
        )
      case 'wb_preview_bulk':
        return Promise.resolve(
          previewBulkOf(
            args?.key as string,
            args?.value,
            (args?.cols as { machineId: string; versionUid: string | null }[]) ?? [],
          ),
        )
      case 'wb_preview_attach':
        return Promise.resolve(
          previewAttachOf(
            args?.key as string,
            (args?.cols as { machineId: string; versionUid: string | null }[]) ?? [],
          ),
        )
      /* 内嵌目录重算：浏览器里没有仓库、没有文件可写 —— 只回报一次"已重算"，
         让按钮的交互（禁用 / toast / 重取报告）可以照着点 */
      case 'wb_regen_embedded_catalog':
        return Promise.resolve({ changed: true, files: 26, revision: 'mock' })
      case 'wb_preflight': {
        const issues = [
          {
            id: 'bundle.orphan_files',
            severity: 'hint',
            title: '有 2 个文件没进任何套餐',
            detail:
              'a1-mini-bbs-02-010、a1-orca-02-010 —— 客户看得到它们，只是没有套餐推荐。仓库里放一个不分配给谁的 profile 是正常的交付身份，不是待修的事。',
            at: { view: 'stock', machineId: null, uid: null, key: 'optional' },
            action: 'goto',
          },
        ]
        /* 三个数字一律由条目现算 —— 手写就会漂（这里曾经列表 1 条 hint、却报"待办 1"） */
        return Promise.resolve({
          issues,
          blocks: issues.filter((i) => i.severity === 'block').length,
          todos: issues.filter((i) => i.severity === 'todo').length,
          hints: issues.filter((i) => i.severity === 'hint').length,
          emptyHint: '都过了 —— 没有阻断、没有待办、没有提示',
        })
      }
      case 'wb_machines':
        return Promise.resolve(machineListOf())
      case 'wb_set_brand_field': {
        const brandId = args?.brandId as string
        const field = args?.field as 'name' | 'logo'
        const value = (args?.value as string | null) ?? null
        const b = BRANDS.find((x) => x.id.toLowerCase() === brandId.trim().toLowerCase())
        if (!b) return Promise.reject({ code: 'NOT_FOUND', message: `没有品牌 ${brandId}`, traceId: 'mock' })
        if (field === 'name') {
          if (!value || !value.trim()) {
            return Promise.reject({ code: 'INVALID', message: '显示名 不能清空', traceId: 'mock' })
          }
          b.name = value.trim()
        } else {
          b.logo = value && value.trim() !== '' ? value.trim() : null
        }
        return Promise.resolve(machineListOf())
      }
      case 'wb_add_brand': {
        const id = (args?.id as string).trim()
        const name = (args?.name as string).trim()
        if (id === '') return Promise.reject({ code: 'INVALID', message: '品牌 id 不能为空', traceId: 'mock' })
        if (name === '') return Promise.reject({ code: 'INVALID', message: '显示名不能为空', traceId: 'mock' })
        if (BRANDS.some((x) => x.id.toLowerCase() === id.toLowerCase())) {
          return Promise.reject({ code: 'INVALID', message: `已经有一个叫 ${id} 的品牌`, traceId: 'mock' })
        }
        BRANDS.push({ id, name, logo: null })
        return Promise.resolve(machineListOf())
      }
      case 'wb_move_machine_to_brand': {
        const machineId = args?.machineId as string
        const brandId = (args?.brandId as string).trim()
        const m = MACHINE_VIEWS.find((x) => x.id === machineId)
        if (!m) return Promise.reject({ code: 'NOT_FOUND', message: `没有机型 ${machineId}`, traceId: 'mock' })
        // 目标品牌必须真的存在 —— 与真机同一条校验（打错一个字会留下悬空归属）
        const b = BRANDS.find((x) => x.id.toLowerCase() === brandId.toLowerCase())
        if (!b) return Promise.reject({ code: 'NOT_FOUND', message: `没有品牌 ${brandId}`, traceId: 'mock' })
        m.brand = b.id
        return Promise.resolve(machineListOf())
      }
      case 'wb_set_machine_dimensions': {
        const machineId = args?.machineId as string
        const dims = args?.dimensions as typeof A1_DIMENSIONS
        const m = MACHINE_VIEWS.find((x) => x.id === machineId)
        if (!m) return Promise.reject({ code: 'NOT_FOUND', message: `没有机型 ${machineId}`, traceId: 'mock' })
        if (!(dims?.bedSize?.width > 0) || !(dims?.bedSize?.depth > 0)) {
          return Promise.reject({ code: 'INVALID', message: '床身宽与深都必须大于 0 —— 一台没有可打印面积的机器画不出床身图', traceId: 'mock' })
        }
        m.dimensions = dims
        m.hasDimensions = true
        return Promise.resolve(machineListOf())
      }
      case 'wb_add_tab': {
        /*
         * 新建页签（真机 `ensure_tab`）：`TABS` 末尾追加一段，顺手在它下面建一个
         * 空分组 —— 一个页签没有任何分组时点进去是一屏空白，参数没处放。
         */
        const tabId = args?.tabId as string
        const label = ((args?.label as string) ?? '').trim()
        if (TABS.some((t) => t.id === tabId)) return Promise.resolve(buildRegistry())
        if (label === '') {
          return Promise.reject({ code: 'INVALID', message: '页签名不能为空', traceId: 'mock' })
        }
        const order = TABS.reduce((n, t) => Math.max(n, t.order), 0) + 10
        const secId = `${tabId}_g1`
        TABS.push({
          id: tabId,
          label,
          order,
          sections: [{ id: secId, label: '未分组', order: 0 }],
        })
        SECTION_LABEL.set(secId, '未分组')
        return Promise.resolve(buildRegistry())
      }
      case 'wb_set_tab_meta': {
        /* 页签自己的那一笔：名字 / 上下位置（次序与 `order` 一起换，与真机同一条） */
        const e = args?.edit as { label?: string | null; move?: 'up' | 'down' | null }
        const tabId = args?.tabId as string
        const at = TABS.findIndex((t) => t.id === tabId)
        if (at < 0) {
          return Promise.reject({ code: 'NOT_FOUND', message: `演示桩里没有页签 ${tabId}`, traceId: 'mock' })
        }
        if (e.label !== null && e.label !== undefined) {
          const name = e.label.trim()
          if (name === '') {
            return Promise.reject({ code: 'INVALID', message: '页签名不能为空', traceId: 'mock' })
          }
          TABS[at]!.label = name
        }
        const dir = e.move ?? null
        if (dir !== null) {
          const to = dir === 'up' ? at - 1 : at + 1
          if (to < 0 || to >= TABS.length) {
            return Promise.reject({ code: 'INVALID', message: '页签已经在这一排的边上了', traceId: 'mock' })
          }
          const moved = TABS[at]!
          TABS[at] = TABS[to]!
          TABS[to] = moved
          const o = TABS[at]!.order
          TABS[at]!.order = TABS[to]!.order
          TABS[to]!.order = o
        }
        return Promise.resolve(buildRegistry())
      }
      case 'wb_remove_tab': {
        /* 只有空页签能删：参数没有第二个去处（页签之间没有「未归类页签」） */
        const tabId = args?.tabId as string
        const at = TABS.findIndex((t) => t.id === tabId)
        if (at < 0) {
          return Promise.reject({ code: 'NOT_FOUND', message: `演示桩里没有页签 ${tabId}`, traceId: 'mock' })
        }
        const secs = new Set(TABS[at]!.sections.map((x) => x.id))
        const used = PARAMS.filter((p) => secs.has(p.sectionId))
        if (used.length > 0) {
          return Promise.reject({
            code: 'INVALID',
            message: `页签「${TABS[at]!.label}」里还有 ${used.length} 条参数，先把它们搬到别的页签再删`,
            traceId: 'mock',
          })
        }
        TABS.splice(at, 1)
        for (const id of secs) SECTION_LABEL.delete(id)
        return Promise.resolve(buildRegistry())
      }
      case 'wb_set_section_meta': {
        /*
         * 分组自己的那一笔（名字 / 上下位置）。真机里位置有两个真理（注册表数组次序
         * 给客户端、`order` 给卡片），由后端一次写完；桩里只有 `TABS` 一份，两样都动。
         */
        const id = args?.sectionId as string
        const e = args?.edit as {
          label?: string | null
          move?: 'up' | 'down' | null
          newSection?: { id: string; tabId: string; label: string } | null
        }
        /*
         * 「＋ 新增分组」：先确保它在（真机 `ensure_section` 同语义，幂等 ——
         * 撤销 / 重做重放同一笔时它已经在了，不能报错）。
         */
        if (e.newSection != null) {
          const fresh = e.newSection
          const tab = TABS.find((t) => t.id === fresh.tabId)
          if (tab === undefined) {
            return Promise.reject({ code: 'INVALID', message: `没有页签 ${fresh.tabId}`, traceId: 'mock' })
          }
          if (!tab.sections.some((x) => x.id === fresh.id)) {
            /* 桩里 `TABS` 那份是「注册表侧的 section 元数据」（id / label / order），
               不是 `SectionTarget` —— 后者由 `buildRegistry()` 拼出来 */
            tab.sections.push({
              id: fresh.id,
              label: fresh.label,
              order: tab.sections.length,
            })
            SECTION_LABEL.set(fresh.id, fresh.label)
          }
        }
        let hit: { tab: (typeof TABS)[number]; at: number } | null = null
        for (const tab of TABS) {
          const at = tab.sections.findIndex((s) => s.id === id)
          if (at >= 0) {
            hit = { tab, at }
            break
          }
        }
        if (hit === null) {
          return Promise.reject({ code: 'NOT_FOUND', message: `演示桩里没有分组 ${id}`, traceId: 'mock' })
        }
        if (e.label !== null && e.label !== undefined) {
          const label = e.label.trim()
          if (label === '') {
            return Promise.reject({ code: 'INVALID', message: '分组名不能为空', traceId: 'mock' })
          }
          hit.tab.sections[hit.at] = { ...hit.tab.sections[hit.at]!, label }
          SECTION_LABEL.set(id, label)
        }
        const dir = e.move ?? null
        if (dir !== null) {
          const to = dir === 'up' ? hit.at - 1 : hit.at + 1
          const arr = hit.tab.sections
          if (to < 0 || to >= arr.length) {
            return Promise.reject({ code: 'INVALID', message: '分组已经在边上了', traceId: 'mock' })
          }
          const moved = arr[hit.at]!
          arr[hit.at] = arr[to]!
          arr[to] = moved
          arr.forEach((sec, i) => {
            sec.order = i + 1
          })
        }
        return Promise.resolve(buildRegistry())
      }
      case 'wb_remove_section': {
        /*
         * 删一个分组。真机的两道门（组件卡 / 带 showWhen）这堆夹具里没有对应数据；
         * 组里的参数不跟着删 —— 先落到同一页签末尾的「未归类」（与真机
         * `ensure_section` 同语义，幂等），再删组。
         */
        const id = args?.sectionId as string
        let hit: { tab: (typeof TABS)[number]; at: number } | null = null
        for (const tab of TABS) {
          const at = tab.sections.findIndex((s) => s.id === id)
          if (at >= 0) {
            hit = { tab, at }
            break
          }
        }
        if (hit === null) {
          return Promise.reject({ code: 'NOT_FOUND', message: `演示桩里没有分组 ${id}`, traceId: 'mock' })
        }
        const fid = `uncategorized_${hit.tab.id}`
        const used = PARAMS.filter((p) => p.sectionId === id)
        if (used.length > 0) {
          if (fid === id) {
            return Promise.reject({ code: 'INVALID', message: '「未归类」里的参数没有第二个去处', traceId: 'mock' })
          }
          if (!hit.tab.sections.some((s) => s.id === fid)) {
            hit.tab.sections.push({ id: fid, label: '未归类', order: hit.tab.sections.length })
            SECTION_LABEL.set(fid, '未归类')
          }
          for (const pdef of used) pdef.sectionId = fid
        }
        const at = hit.tab.sections.findIndex((s) => s.id === id)
        hit.tab.sections.splice(at, 1)
        SECTION_LABEL.delete(id)
        hit.tab.sections.forEach((sec, i) => {
          sec.order = i + 1
        })
        return Promise.resolve(buildRegistry())
      }
      case 'wb_clear_stale_translations': {
        /*
         * 逃生通道（2026-11-02）：点名清译文台账的几格。真机在
         * `ParamRegistry::clear_stale_translations`（只摘键名、不碰译文、
         * 名字写错整笔拒收）；桩里照同一条走，别再写第二套判据。
         */
        const key = args?.key as string
        const keys = (args?.keys as string[] | undefined) ?? []
        const target = PARAMS.find((x) => x.key === key)
        if (!target) {
          return Promise.reject({ code: 'NOT_FOUND', message: `字段定义里没有 ${key}`, traceId: 'mock' })
        }
        const NAMES = ['labelEn', 'labelJa', 'labelTw', 'descEn', 'descJa', 'descTw']
        for (const k of keys) {
          if (!NAMES.includes(k)) {
            return Promise.reject({ code: 'INVALID', message: `译文台账里没有「${k}」这一格`, traceId: 'mock' })
          }
        }
        target.staleTranslations = (target.staleTranslations ?? []).filter((x) => !keys.includes(x))
        return Promise.resolve(buildRegistry())
      }
      case 'wb_set_param_meta': {
        /* 演示桩：同名的那条改掉就回。真机的校验（类型门 / 两级层级 / 枚举默认）
           在 registry::set_param_meta —— 桩里不做第二套 */
        const key = args?.key as string
        const e = args?.edit as Partial<FixtureParam> & {
          newSection?: { id: string; tabId: string; label: string } | null
        }
        const target = PARAMS.find((x) => x.key === key)
        if (!target) return Promise.reject({ code: 'NOT_FOUND', message: `字段定义里没有 ${key}`, traceId: 'mock' })
        /*
         * 「保存这一趟顺手新建分组」：真机写进两份 TOML，桩里往夹具的页签上挂一条 ——
         * 不然刷新出来的下拉里没有它，「新建完选不中」会看着像界面坏了。
         */
        const fresh = e.newSection ?? null
        if (fresh !== null) {
          const tab = TABS.find((t) => t.id === fresh.tabId)
          if (!tab) {
            return Promise.reject({ code: 'INVALID', message: `演示桩里没有页签 ${fresh.tabId}`, traceId: 'mock' })
          }
          if (!tab.sections.some((sec) => sec.id === fresh.id)) {
            tab.sections.push({ id: fresh.id, label: fresh.label, order: tab.sections.length + 1 })
            SECTION_LABEL.set(fresh.id, fresh.label)
          }
        }
        Object.assign(target, e)
        /* 新分组是这一笔的目标：真机把参数搬进去，桩里也照办（`sectionId: null` 别盖上去） */
        if (fresh !== null) target.sectionId = fresh.id
        return Promise.resolve(buildRegistry())
      }
      case 'wb_edit_group': {
        /*
         * 成员编辑的演示桩：与真机同一套「交最终成员序列、后端算差集」，
         * 移出的落到同一页签下懒建的「未归类」组，没移出就不多添一张卡。
         */
        const e = args?.edit as {
          scope?: 'section' | 'tab'
          id?: string
          label?: string | null
          sectionId?: string
          keys?: string[]
          newSections?: { id: string; tabId: string; label: string }[]
          sectionOrder?: string[]
        } | undefined
        /* 新建分组先落地：目标 sectionId 可能正指向其中一个 */
        for (const ns of e?.newSections ?? []) {
          const t = TABS.find((x) => x.id === ns.tabId)
          if (t === undefined) {
            return Promise.reject({ code: 'INVALID', message: `演示桩里没有页签 ${ns.tabId}`, traceId: 'mock' })
          }
          if (!t.sections.some((s) => s.id === ns.id)) {
            t.sections.push({ id: ns.id, label: ns.label, order: t.sections.length + 1 })
            SECTION_LABEL.set(ns.id, ns.label)
          }
        }
        const sectionId = e?.sectionId ?? ''
        const keys = e?.keys ?? []
        const tab = TABS.find((t) => t.sections.some((s) => s.id === sectionId))
        if (tab === undefined) {
          return Promise.reject({ code: 'INVALID', message: `演示桩里没有分组 ${sectionId}`, traceId: 'mock' })
        }
        const seen = new Set<string>()
        for (const k of keys) {
          if (seen.has(k) || !PARAMS.some((p) => p.key === k)) {
            return Promise.reject({ code: 'INVALID', message: `成员清单对不上：${k}`, traceId: 'mock' })
          }
          seen.add(k)
        }
        const want = new Set(keys)
        const here = PARAMS.filter((p) => p.sectionId === sectionId).map((p) => p.key)
        const joined = keys.filter((k) => !here.includes(k))
        const left = here.filter((k) => !want.has(k))
        const label = e?.label ?? null
        if (label !== null && e?.scope === 'section') {
          const sec = tab.sections.find((s) => s.id === sectionId)
          if (sec !== undefined) sec.label = label
          SECTION_LABEL.set(sectionId, label)
        } else if (label !== null && e?.scope === 'tab') {
          tab.label = label
        }
        let dest = sectionId
        if (left.length > 0) {
          dest = `uncategorized_${tab.id}`
          if (!tab.sections.some((s) => s.id === dest)) {
            tab.sections.push({ id: dest, label: '未归类', order: tab.sections.length + 1 })
            SECTION_LABEL.set(dest, '未归类')
          }
        }
        const maxOrder = (sid: string) =>
          PARAMS.filter((p) => p.sectionId === sid).reduce((m, p) => Math.max(m, p.order), 0)
        for (const k of joined) {
          const p = PARAMS.find((x) => x.key === k)
          if (p !== undefined) {
            p.sectionId = sectionId
            p.tabId = tab.id
            p.order = maxOrder(sectionId) + 1
          }
        }
        for (const k of left) {
          const p = PARAMS.find((x) => x.key === k)
          if (p !== undefined) {
            p.sectionId = dest
            p.tabId = tab.id
            p.order = maxOrder(dest) + 1
          }
        }
        /* 最终次序就是提交的那一串：位次按它重排 */
        keys.forEach((k, i) => {
          const p = PARAMS.find((x) => x.key === k)
          if (p !== undefined) p.order = i + 1
        })
        /* 分组最终次序：忽略查不到的 id、缺的按原序补齐，组件卡留原槽位，与真机同一套规范化 */
        const order = e?.sectionOrder ?? []
        if (order.length > 0) {
          const t = TABS.find((x) => x.sections.some((s) => s.id === sectionId))
          if (t !== undefined) {
            const cur = t.sections.map((s) => s.id)
            const sortable = cur.filter((id) => !COMPONENT_CARDS.has(id))
            const known = new Set(sortable)
            const norm = order.filter((id, i) => known.has(id) && order.indexOf(id) === i)
            for (const id of sortable) if (!norm.includes(id)) norm.push(id)
            let slot = 0
            const target = cur.map((id) =>
              COMPONENT_CARDS.has(id) ? id : (norm[slot++] ?? id),
            )
            const byId = new Map(t.sections.map((s) => [s.id, s]))
            t.sections.length = 0
            for (const id of target) {
              const sec = byId.get(id)
              if (sec !== undefined) t.sections.push(sec)
            }
            t.sections.forEach((sec, i) => { sec.order = i + 1 })
          }
        }
        return Promise.resolve(buildRegistry())
      }
      case 'wb_set_section_order': {
        /*
         * 整组重排的演示桩：只改 `order`（与真机同一套「沿用旧槽位」几何），
         * 校验只做「集合必须完全相等」那一条 —— 真机的其余判据在 registry::set_section_order。
         */
        const sectionId = args?.sectionId as string
        const keys = (args?.keys as string[]) ?? []
        const here = PARAMS.filter((p) => p.sectionId === sectionId)
        if (here.length === 0) {
          return Promise.reject({ code: 'INVALID', message: `分组 ${sectionId} 里一个参数都没有`, traceId: 'mock' })
        }
        const hereKeys = here.map((p) => p.key)
        const missing = hereKeys.filter((k) => !keys.includes(k))
        const extra = keys.filter((k) => !hereKeys.includes(k))
        const dup = keys.filter((k, i) => keys.indexOf(k) !== i)
        if (missing.length > 0 || extra.length > 0 || dup.length > 0) {
          const why = [
            dup.length > 0 ? `重复：${dup.join(', ')}` : '',
            missing.length > 0 ? `缺：${missing.join(', ')}` : '',
            extra.length > 0 ? `多：${extra.join(', ')}` : '',
          ]
            .filter((s) => s !== '')
            .join('；')
          return Promise.reject({ code: 'INVALID', message: `排序清单与分组 ${sectionId} 的参数对不上（${why}）`, traceId: 'mock' })
        }
        const slots = here.map((p) => p.order).sort((a, b) => a - b)
        const distinct = slots.every((v, i) => i === 0 || slots[i - 1] < v)
        const use = distinct ? slots : slots.map((_, i) => i + 1)
        keys.forEach((k, i) => {
          const p = PARAMS.find((x) => x.key === k)
          if (p) p.order = use[i]
        })
        return Promise.resolve(buildRegistry())
      }
      case 'wb_set_machine_zones': {
        const machineId = args?.machineId as string
        const zones = (args?.zones as { points: [number, number][] }[]) ?? []
        const m = MACHINE_VIEWS.find((x) => x.id === machineId)
        if (!m) return Promise.reject({ code: 'NOT_FOUND', message: `没有机型 ${machineId}`, traceId: 'mock' })
        for (const [i, z] of zones.entries()) {
          if (z.points.length < 3) {
            return Promise.reject({ code: 'INVALID', message: `第 ${i + 1} 块禁区只有 ${z.points.length} 个点 —— 少于 3 个围不出面`, traceId: 'mock' })
          }
        }
        // 空数组 = 删掉禁区文件（真机口径：清空是删文件，不是留个空文件）
        m.zones = zones
        m.zoneCount = zones.length
        return Promise.resolve(machineListOf())
      }
      case 'wb_bundles':
        return Promise.resolve(bundleListOf((args?.query as string | null) ?? null))
      case 'wb_set_bundle_refs': {
        const bundleId = args?.bundleId as string
        const ids = (args?.assetIds as string[]) ?? []
        const b = BUNDLES.find((x) => x.id.toLowerCase() === bundleId.toLowerCase())
        if (!b) return Promise.reject({ code: 'NOT_FOUND', message: `查无此套餐：${bundleId}`, traceId: 'mock' })
        if (!ids.some((id) => ASSETS.find((x) => x.id === id)?.kind === 'slicerProfile')) {
          return Promise.reject({ code: 'INVALID', message: `套餐 ${bundleId} 的 assetRefs 里没有一条 BBS 预设`, traceId: 'mock' })
        }
        b.assetRefs = ids
        b.updatedAt = '今天（演示）'
        return Promise.resolve(bundleListOf(null))
      }
      case 'wb_add_bundle': {
        const id = (args?.id as string)?.trim() ?? ''
        const machineId = args?.machineId as string
        const display = args?.display as string
        const ids = (args?.assetIds as string[]) ?? []
        if (!id || /\s|[/]/.test(id)) return Promise.reject({ code: 'INVALID', message: '套餐 id 不能为空、不能含空白或 /', traceId: 'mock' })
        if (BUNDLES.some((x) => x.id.toLowerCase() === id.toLowerCase())) {
          return Promise.reject({ code: 'INVALID', message: `套餐 id 已经存在：${id}`, traceId: 'mock' })
        }
        if (!ids.some((x) => ASSETS.find((a) => a.id === x)?.kind === 'slicerProfile')) {
          return Promise.reject({ code: 'INVALID', message: '套餐的 assetRefs 里没有一条 BBS 预设', traceId: 'mock' })
        }
        BUNDLES.push({ id, display: display || fallbackDisplay(id), machineId, assetRefs: ids, updatedAt: '今天（演示）' })
        return Promise.resolve(bundleListOf(null))
      }
      case 'wb_rename_bundle': {
        const bundleId = args?.bundleId as string
        const newId = (args?.newId as string)?.trim() ?? ''
        const display = args?.display as string | null
        const b = BUNDLES.find((x) => x.id.toLowerCase() === bundleId.toLowerCase())
        if (!b) return Promise.reject({ code: 'NOT_FOUND', message: `查无此套餐：${bundleId}`, traceId: 'mock' })
        if (!newId || /\s|[/]/.test(newId)) return Promise.reject({ code: 'INVALID', message: '套餐 id 不能为空、不能含空白或 /', traceId: 'mock' })
        if (BUNDLES.some((x) => x.id.toLowerCase() === newId.toLowerCase() && x !== b)) {
          return Promise.reject({ code: 'INVALID', message: `套餐 id 已经存在：${newId}`, traceId: 'mock' })
        }
        b.id = newId
        if (display) b.display = display
        b.updatedAt = '今天（演示）'
        // 演示桩里的机型指向也跟着重指（真机由 Presets::rename_bundle 连带改机型文件）
        for (const m of MACHINE_VIEWS) {
          if (m.defaultBundle?.toLowerCase() === bundleId.toLowerCase()) m.defaultBundle = newId
          for (const v of m.versions) {
            if ((v.recommendedBundle ?? '').toLowerCase() === bundleId.toLowerCase()) v.recommendedBundle = newId
          }
        }
        return Promise.resolve(bundleListOf(null))
      }
      case 'wb_copy_bundle': {
        const bundleId = args?.bundleId as string
        const newId = (args?.newId as string)?.trim() ?? ''
        const display = args?.display as string | null
        const b = BUNDLES.find((x) => x.id.toLowerCase() === bundleId.toLowerCase())
        if (!b) return Promise.reject({ code: 'NOT_FOUND', message: `查无此套餐：${bundleId}`, traceId: 'mock' })
        if (BUNDLES.some((x) => x.id.toLowerCase() === newId.toLowerCase())) {
          return Promise.reject({ code: 'INVALID', message: `套餐 id 已经存在：${newId}`, traceId: 'mock' })
        }
        BUNDLES.push({ id: newId, display: display || b.display, machineId: b.machineId, assetRefs: [...b.assetRefs], updatedAt: '今天（演示）' })
        return Promise.resolve(bundleListOf(null))
      }
      case 'wb_assign_bundle_versions': {
        const bundleId = args?.bundleId as string
        const uids = (args?.uids as string[]) ?? []
        const b = BUNDLES.find((x) => x.id.toLowerCase() === bundleId.toLowerCase())
        if (!b) return Promise.reject({ code: 'NOT_FOUND', message: `查无此套餐：${bundleId}`, traceId: 'mock' })
        for (const uid of uids) {
          const [mid, vid] = uid.split('/')
          const m = MACHINE_VIEWS.find((x) => x.id.toLowerCase() === mid?.toLowerCase())
          const v = m?.versions.find((x) => x.id.toLowerCase() === vid?.toLowerCase())
          if (!m || !v) {
            return Promise.reject({ code: 'NOT_FOUND', message: `没有这个版本：${uid}`, traceId: 'mock' })
          }
          v.recommendedBundle = bundleId
        }
        return Promise.resolve(bundleListOf(null))
      }
      case 'wb_remove_bundle': {
        const bundleId = args?.bundleId as string
        const versions = MACHINE_VIEWS.flatMap((m) => m.versions.map((v) => ({ m, v })))
        const holders = [
          ...MACHINE_VIEWS.filter((m) => (m.defaultBundle ?? '').toLowerCase() === bundleId.toLowerCase()).map((m) => `机型 ${m.id} 的 defaultBundle`),
          ...versions.filter(({ v }) => (v.recommendedBundle ?? '').toLowerCase() === bundleId.toLowerCase()).map(({ m, v }) => `版本 ${m.id}/${v.id}`),
        ]
        if (holders.length) {
          return Promise.reject({ code: 'INVALID', message: `套餐 ${bundleId} 还被引用着，不能删`, detail: holders.join('、'), traceId: 'mock' })
        }
        const at = BUNDLES.findIndex((x) => x.id.toLowerCase() === bundleId.toLowerCase())
        if (at >= 0) BUNDLES.splice(at, 1)
        return Promise.resolve(bundleListOf(null))
      }
      case 'wb_assets':
        return Promise.resolve(
          assetListOf(
            (args?.kind as string | null) ?? null,
            (args?.slicer as string | null) ?? null,
            (args?.nozzle as string | null) ?? null,
            (args?.layer as string | null) ?? null,
            (args?.identity as string | null) ?? null,
            (args?.query as string | null) ?? null,
            (args?.group as string | null) ?? null,
            (args?.ungrouped as boolean | null) ?? null,
          ),
        )
      /* 补标 / 改写 / 移除校准身份（2026-10-19）—— 与后端同一套守卫：
         只认四个身份、只有模型类有身份 */
      case 'wb_set_calibration_identity': {
        const assetId = args?.assetId as string
        const value = (args?.value as string | null) ?? null
        const a = ASSETS.find((x) => x.id === assetId)
        if (!a) return Promise.reject({ code: 'NOT_FOUND', message: `没有资产 ${assetId}`, traceId: 'mock' })
        if (a.kind !== 'model') {
          return Promise.reject({ code: 'INVALID', message: `资产 ${assetId} 不是模型，没有校准身份`, traceId: 'mock' })
        }
        if (value != null && !['ZOffset', 'Precise', 'Rough', 'Repetition'].includes(value)) {
          return Promise.reject({ code: 'INVALID', message: `「${value}」不是合法身份`, traceId: 'mock' })
        }
        MOCK_CALIBRATION[assetId] = value
        return Promise.resolve(assetListOf(null, null, null, null, null, null, null, null))
      }
      case 'wb_set_asset_delivery': {
        const assetId = args?.assetId as string
        const delivery = args?.delivery as 'download' | 'bundled'
        const a = ASSETS.find((x) => x.id === assetId)
        if (!a) return Promise.reject({ code: 'NOT_FOUND', message: `没有资产 ${assetId}`, traceId: 'mock' })
        if (a.kind === 'mkPreset' && delivery === 'bundled') {
          return Promise.reject({ code: 'INVALID', message: `资产 ${assetId} 是 MKP 预设登记，不能设成随包`, traceId: 'mock' })
        }
        a.delivery = delivery
        return Promise.resolve(assetListOf(null, null, null, null, null, null, null, null))
      }
      /* 「分组」（2026-10-16）—— 与后端 `wb_set_group` / `wb_remove_group` 同一套守卫：
         成员同一个目录、一张资产至多属一组、id 得能当文件名 */
      case 'wb_set_group': {
        const id = (args?.id as string) ?? ''
        const name = (args?.name as string) ?? ''
        const members = (args?.members as { asset: string; role: string }[]) ?? []
        /* 编辑已有的组时，撞上的那条就是它自己 —— 把自己排除掉再判 */
        const bad = mockGroupCheck(id, name, members, id.trim())
        if (bad !== null) return Promise.reject({ code: 'INVALID', message: bad, traceId: 'mock' })
        const next: MockGroup = { id: id.trim(), name: name.trim(), members: members.map((m) => ({ asset: m.asset.trim(), role: (m.role ?? '').trim() })) }
        const at = GROUPS.findIndex((g) => g.id.toLowerCase() === id.trim().toLowerCase())
        if (at >= 0) GROUPS[at] = next
        else GROUPS.push(next)
        return Promise.resolve(assetListOf(null, null, null, null, null, null, null, null))
      }
      case 'wb_remove_group': {
        const id = ((args?.id as string) ?? '').trim().toLowerCase()
        const at = GROUPS.findIndex((g) => g.id.toLowerCase() === id)
        if (at < 0) return Promise.reject({ code: 'NOT_FOUND', message: `没有分组 ${args?.id}`, traceId: 'mock' })
        GROUPS.splice(at, 1)
        return Promise.resolve(assetListOf(null, null, null, null, null, null, null, null))
      }
      /* 写剪贴板：真机走 Rust `copy_text`；浏览器桩记到 window 上便于探针断言 */
      case 'copy_text': {
        ;(window as unknown as { __MOCK_CLIPBOARD__?: string }).__MOCK_CLIPBOARD__ = String(
          args?.text ?? '',
        )
        return Promise.resolve(undefined)
      }
      /* 「待使用」拖入 / 列表 / 多选设组（内存版演示） */
      case 'wb_asset_import': {
        const paths = (args?.paths as string[] | undefined) ?? []
        return Promise.resolve(paths.map((p) => mockImportOne(p)))
      }
      case 'wb_asset_import_bytes': {
        const items = (args?.items as { name: string }[] | undefined) ?? []
        return Promise.resolve(items.map((it) => mockImportOne(it.name)))
      }
      case 'wb_pending_images':
        return Promise.resolve([...MOCK_PENDING].sort((a, b) => b.modified - a.modified))
      case 'wb_pending_adopt_group': {
        try {
          return Promise.resolve(
            mockAdoptPending(
              (args?.rels as string[] | undefined) ?? [],
              (args?.groupId as string | null | undefined) ?? null,
              (args?.groupName as string | undefined) ?? '',
            ),
          )
        } catch (e) {
          return Promise.reject(e)
        }
      }
      /* 「加投影」与同族列表：浏览器演示桩（真实像素处理在 Rust 侧，这里只出占位图） */
      case 'wb_asset_family': {
        const assetId = String(args?.assetId ?? '')
        return Promise.resolve(mockAssetFamily(assetId))
      }
      case 'wb_frame_preview': {
        const assetId = String(args?.assetId ?? '')
        const params = (args?.params ?? {}) as Record<string, number | boolean>
        const sourceRel = (args?.sourceRel as string | undefined) ?? ''
        const src = mockAssetFamily(assetId).find((e) => e.rel === sourceRel) ?? mockAssetFamily(assetId)[0]
        if (!src) return Promise.reject({ code: 'NOT_FOUND', message: `没有资产 ${assetId}`, traceId: 'mock' })
        return Promise.resolve(mockFramePreview(src, params))
      }
      case 'wb_frame_apply': {
        const assetId = String(args?.assetId ?? '')
        const a = ASSETS.find((x) => x.id === assetId)
        if (!a) return Promise.reject({ code: 'NOT_FOUND', message: `没有资产 ${assetId}`, traceId: 'mock' })
        return Promise.resolve(assetListOf(null, null, null, null, null, null, null, null))
      }
      /* 「图片教程」：桩只记内存里的整份条目，不校验、不落盘 */
      case 'wb_tutorials_read':
        return Promise.resolve({ path: 'presets/tutorials.toml', tutorials: MOCK_TUTORIALS_STATE })
      case 'wb_tutorials_write': {
        const next = args?.tutorials
        if (Array.isArray(next)) MOCK_TUTORIALS_STATE = next as Json[]
        return Promise.resolve({ path: 'presets/tutorials.toml', tutorials: MOCK_TUTORIALS_STATE })
      }
      /* 「校准路径」草稿：桩只记内存里的整份文档，不校验、不落盘 */
      case 'wb_calib_strokes_read':
        return Promise.resolve({ path: 'presets/calib-strokes.toml', doc: MOCK_CALIB_STROKES_STATE })
      case 'wb_calib_strokes_write': {
        const next = args?.doc
        if (next && typeof next === 'object') MOCK_CALIB_STROKES_STATE = next as Json
        MOCK_CALIB_DRAFT_SHA = mockCalibSha(`d${Date.now().toString(16)}`)
        return Promise.resolve({ path: 'presets/calib-strokes.toml', doc: MOCK_CALIB_STROKES_STATE })
      }
      case 'wb_calib_state':
        return Promise.resolve(mockCalibState())
      case 'wb_calib_apply_preview': {
        try {
          return Promise.resolve(mockCalibPreview(String(args?.boardKey ?? '')))
        } catch (e) {
          return Promise.reject(e)
        }
      }
      case 'wb_calib_apply_confirm': {
        if (
          args?.draftSha256 !== MOCK_CALIB_DRAFT_SHA ||
          args?.formalSha256 !== MOCK_CALIB_FORMAL.sha256
        ) {
          return Promise.reject({
            code: 'SHA_MISMATCH',
            message: '草稿或正式配置在预演之后变了：请重新预演并确认',
            traceId: 'mock',
          })
        }
        const preview = mockCalibPreview(String(args?.boardKey ?? '')) as Json
        if (!preview.valid) {
          return Promise.reject({
            code: 'INVALID_ARGUMENT',
            message: String(preview.validationError ?? '候选正式档表校验不过'),
            traceId: 'mock',
          })
        }
        if (preview.unchanged) {
          return Promise.reject({
            code: 'INVALID_ARGUMENT',
            message: '草稿与当前正式配置一致，没有需要应用的改动',
            traceId: 'mock',
          })
        }
        const boardKey = String(args?.boardKey ?? '')
        const isRing = boardKey === MOCK_CALIB_RING_BOARD
        const isRect = boardKey === MOCK_CALIB_RECT_BOARD
        const candidate = String(preview.candidateFormalSha256)
        const nextStrokes = (preview.nextStrokes as Json[]).map((s) => ({ ...s }))
        const nextRing = preview.nextRingGrid && typeof preview.nextRingGrid === 'object' ? { ...(preview.nextRingGrid as Json) } : null
        const nextRect = preview.nextRectGlue && typeof preview.nextRectGlue === 'object' ? { ...(preview.nextRectGlue as Json) } : null
        const nextWalk = preview.nextWalk as MockCalibWalk
        const previous = MOCK_CALIB_FORMAL.sha256
        const appliedAt = new Date().toISOString().slice(0, 19).replace('T', ' ')
        const record: Json = {
          appliedAt,
          source: {
            draftPath: 'presets/calib-strokes.toml',
            draftSha256: MOCK_CALIB_DRAFT_SHA,
            assetId: 'calibration-combined',
            plate: isRing ? '校准模型-wPlane.005.stl' : isRect ? '校准模型-wPlane.005.stl#p7' : '校准模型-Precise EASE.stl',
            profileId: isRing ? 'xy-ring' : isRect ? 'xoffset-rect' : 'xy-ease',
          },
          target: {
            formalPath: 'presets/calibration_models.toml',
            previousSha256: previous,
            sha256: candidate,
            otaPath: 'presets/assets/calibration/calibration_models.toml',
            otaSha256: candidate,
          },
          strokeCount: nextStrokes.length,
          changedStrokeCount: (preview.changes as Json[]).length,
          changes: preview.changes,
          walkChanges: preview.walkChanges,
          kind: isRing ? 'ringGrid' : isRect ? 'rectGlue' : 'strokes',
          ringChanges: preview.ringChanges,
          rectChanges: preview.rectChanges,
        }
        MOCK_CALIB_FORMAL.sha256 = candidate
        if (isRing && nextRing) MOCK_RING_FORMAL.ringGrid = nextRing
        else if (isRect && nextRect) MOCK_RECT_FORMAL.rectGlue = nextRect
        else {
          MOCK_CALIB_FORMAL.strokes = nextStrokes
          MOCK_CALIB_FORMAL.walk = nextWalk
        }
        MOCK_CALIB_OTA_SHA = candidate
        MOCK_CALIB_LEDGER.push(record)
        MOCK_CALIB_VERSIONS.set(candidate, {
          strokes: nextStrokes,
          walk: nextWalk as unknown as Json,
          ringGrid: nextRing ?? undefined,
          rectGlue: nextRect ?? undefined,
          kind: isRing ? 'ringGrid' : isRect ? 'rectGlue' : 'strokes',
          profileId: isRing ? 'xy-ring' : isRect ? 'xoffset-rect' : 'xy-ease',
        })
        return Promise.resolve({
          recordIndex: MOCK_CALIB_LEDGER.length - 1,
          appliedAt,
          draftSha256: MOCK_CALIB_DRAFT_SHA,
          previousFormalSha256: previous,
          formalSha256: candidate,
          otaSha256: candidate,
          kind: isRing ? 'ringGrid' : isRect ? 'rectGlue' : 'strokes',
          changes: preview.changes,
          walkChanges: preview.walkChanges,
          ringChanges: preview.ringChanges,
          rectChanges: preview.rectChanges,
          warnings: [],
          state: mockCalibState(),
        })
      }
      case 'wb_calib_apply_history': {
        const entries = MOCK_CALIB_LEDGER.map((record, index) => ({
          index,
          isCurrent: (record.target as Json).sha256 === MOCK_CALIB_FORMAL.sha256,
          inGit: true,
          gitCommit: 'mock001',
          record,
        })).reverse()
        return Promise.resolve({
          formalPath: 'presets/calibration_models.toml',
          currentFormalSha256: MOCK_CALIB_FORMAL.sha256,
          entries,
        })
      }
      case 'wb_calib_history_version': {
        const index = Number(args?.index ?? -1)
        const record = MOCK_CALIB_LEDGER[index] as Json | undefined
        if (!record) {
          return Promise.reject({ code: 'NOT_FOUND', message: `应用台账里没有第 ${index} 条记录`, traceId: 'mock' })
        }
        const sha = String((record.target as Json).sha256)
        const ver = MOCK_CALIB_VERSIONS.get(sha)
        return Promise.resolve({
          index,
          formalSha256: sha,
          found: Boolean(ver),
          inGit: Boolean(ver),
          fromWorkingTree: sha === MOCK_CALIB_FORMAL.sha256,
          gitCommit: ver ? 'mock001' : null,
          profileId: ver?.profileId ?? 'xy-ease',
          kind: ver?.kind ?? 'strokes',
          strokes: ver?.strokes ?? [],
          ringGrid: ver?.ringGrid ?? null,
          rectGlue: ver?.rectGlue ?? null,
          walk: ver?.walk ?? null,
          note: ver ? null : '这一版在 git 历史里找不到（mock）',
        })
      }
      /* 「标注台」的源稿（2026-10-16）。演示后端没有文件系统 ⇒ 存在这一份内存表里，
         行为与后端对齐：读不到就是 `null`（合法）、坏值整次拒绝、落点从资产路径派生 */
      case 'wb_anno_read': {
        const assetId = args?.assetId as string
        const a = ASSETS.find((x) => x.id === assetId)
        if (!a) return Promise.reject({ code: 'NOT_FOUND', message: `没有资产 ${assetId}`, traceId: 'mock' })
        const doc = mockAnnoFor(a.id) ?? null
        return Promise.resolve({
          doc,
          path: doc === null ? '' : mockPoolRel(doc.id),
          sourceImage: mockSourceImageOf(a.path),
          renderedImage: mockRenderedOf(a.path),
        })
      }
      case 'wb_anno_write': {
        const assetId = args?.assetId as string
        const a = ASSETS.find((x) => x.id === assetId)
        if (!a) return Promise.reject({ code: 'NOT_FOUND', message: `没有资产 ${assetId}`, traceId: 'mock' })
        const doc = args?.doc as MockAnnoDoc
        const cur = mockAnnoFor(a.id)
        const next: MockAnnoDoc = {
          ...doc,
          assetIds: [a.id],
          updatedAt: new Date().toISOString().replace(/\.\d+Z$/, 'Z'),
        }
        if (cur === undefined) {
          next.id = doc.id?.trim() !== '' && doc.id !== undefined ? doc.id : `anno-${MOCK_ANNO.size + 1}`
          next.name = doc.name?.trim() !== '' ? doc.name : a.name
        } else if (cur.assetIds.length > 1) {
          /* 共用 ⇒ 另存一份新的（只挂这张图），原来那份划掉这张 */
          next.id = `${cur.id}-${a.id}`
          next.name = doc.name?.trim() !== '' && doc.name !== cur.name ? doc.name : `${cur.name} · ${a.name}`
          MOCK_ANNO.set(cur.id, { ...cur, assetIds: cur.assetIds.filter((x) => x !== a.id) })
        } else {
          next.id = cur.id
          next.name = doc.name?.trim() !== '' ? doc.name : cur.name
        }
        const bad = mockAnnoCheck(next)
        if (bad !== null) return Promise.reject({ code: 'INVALID', message: bad, traceId: 'mock' })
        MOCK_ANNO.set(next.id, next)
        return Promise.resolve({
          doc: next,
          path: mockPoolRel(next.id),
          sourceImage: mockSourceImageOf(a.path),
          renderedImage: mockRenderedOf(a.path),
        })
      }
      case 'wb_anno_pool': {
        const rows = [...MOCK_ANNO.values()].map((d) => {
          const assets = d.assetIds
            .map((id) => ASSETS.find((x) => x.id === id))
            .filter((x) => x !== undefined)
            .map((x) => ({ id: x.id, display: x.name }))
          return {
            id: d.id,
            name: d.name,
            size: d.size,
            markCount: d.marks.length,
            updatedAt: d.updatedAt,
            assets,
            missing: d.assetIds.length - assets.length,
            orphan: assets.length === 0,
          }
        })
        return Promise.resolve(rows)
      }
      case 'wb_anno_use': {
        const assetId = args?.assetId as string
        const annoId = args?.annoId as string
        const a = ASSETS.find((x) => x.id === assetId)
        const target = MOCK_ANNO.get(annoId)
        if (!a || target === undefined) {
          return Promise.reject({ code: 'NOT_FOUND', message: '没有这张图或这份标注', traceId: 'mock' })
        }
        const old = mockAnnoFor(a.id)
        if (old !== undefined && old.id !== target.id) {
          MOCK_ANNO.set(old.id, { ...old, assetIds: old.assetIds.filter((x) => x !== a.id) })
        }
        if (!target.assetIds.includes(a.id)) target.assetIds.push(a.id)
        MOCK_ANNO.set(target.id, target)
        return Promise.resolve({
          doc: target,
          path: mockPoolRel(target.id),
          sourceImage: mockSourceImageOf(a.path),
          renderedImage: mockRenderedOf(a.path),
        })
      }
      case 'wb_anno_rename': {
        const d = MOCK_ANNO.get(args?.annoId as string)
        if (d === undefined) return Promise.reject({ code: 'NOT_FOUND', message: '没有这份标注', traceId: 'mock' })
        d.name = String(args?.name ?? '').trim()
        MOCK_ANNO.set(d.id, d)
        return Promise.resolve(null)
      }
      case 'wb_anno_remove': {
        const id = args?.annoId as string
        const d = MOCK_ANNO.get(id)
        if (d === undefined) return Promise.reject({ code: 'NOT_FOUND', message: '没有这份标注', traceId: 'mock' })
        const alive = d.assetIds.filter((x) => ASSETS.some((a) => a.id === x)).length
        if (alive > 0) {
          return Promise.reject({ code: 'INVALID', message: `这份标注还有 ${alive} 张图在用，不能删`, traceId: 'mock' })
        }
        MOCK_ANNO.delete(id)
        return Promise.resolve(null)
      }
      /* 「生成预览」= 拍一张不存相册（2026-10-16）。桩里给一张**占位 webp**（真内容在真机上由
         `render.rs` 烧）—— 探针只验"有没有回一张能显示的图 + 落点对不对"。 */
      case 'wb_anno_render': {
        const assetId = args?.assetId as string
        const a = ASSETS.find((x) => x.id === assetId)
        if (!a) return Promise.reject({ code: 'NOT_FOUND', message: `没有资产 ${assetId}`, traceId: 'mock' })
        const doc = args?.doc as MockAnnoDoc
        const bad = mockAnnoCheck(doc, false)
        if (bad !== null) return Promise.reject({ code: 'INVALID', message: bad, traceId: 'mock' })
        const original = mockSourceImageOf(a.path)
        const out = original
          .replace('/source/', '/')
          .replace(/\.[^.]+$/, '.rendered.webp')
        return Promise.resolve([{ original, out, bytesB64: MOCK_SHOT_B64 }])
      }
      case 'wb_remove_asset': {
        const assetId = args?.assetId as string
        const used = BUNDLES.some((b) => b.assetRefs.includes(assetId)) || assetId === 'a1-icon'
        if (used) {
          return Promise.reject({ code: 'INVALID', message: `资产 ${assetId} 还被引用着，不能删`, traceId: 'mock' })
        }
        const at = ASSETS.findIndex((a) => a.id === assetId)
        if (at >= 0) ASSETS.splice(at, 1)
        return Promise.resolve(assetListOf(null, null, null, null, null, null, null, null))
      }
      /* 改名（2026-11-19）：预览与落盘共用 `mockRenamePlan` —— 与后端同一条纪律，
         预览说能改，落盘就不会被同一件事拒 */
      case 'wb_rename_assets_preview': {
        const items = (args?.items as { id: string; display: string }[]) ?? []
        return Promise.resolve(mockRenamePlan(items))
      }
      case 'wb_rename_assets': {
        const items = (args?.items as { id: string; display: string }[]) ?? []
        const plan = mockRenamePlan(items)
        const bad = plan.rows.find((r) => r.problem !== null)
        if (bad) {
          return Promise.reject({
            code: 'INVALID',
            message: `「${bad.new}」改不了名`,
            detail: bad.problem,
            traceId: 'mock',
          })
        }
        for (const r of plan.rows) {
          if (!r.changed) continue
          const a = ASSETS.find((x) => x.id === r.id)
          if (!a) continue
          if (a.kind === 'slicerProfile' && r.newPath !== null) a.path = r.newPath
          else a.name = r.new
        }
        return Promise.resolve(assetListOf(null, null, null, null, null, null, null, null))
      }
      case 'wb_generate_preview': {
        /*
         * 生成前预演（2026-10-02）。真机由 Rust 的 `build::preview_one` 逐份与磁盘比；
         * 这里按 `builtRecords`（"这台之前生成过没有"）造一份同形的报告，好让确认框在
         * 浏览器里能验收。**演示数据不冒充真渲染器**：正文头一行写着这是开发桩。
         *
         *   · 没生成过 → added（正文全绿）
         *   · 生成过   → unchanged（只占清单一行）
         */
        const scope = args?.scope as string | { picked: string[] }
        const rows = buildBook().buildRows as { uid: string; buildable: boolean; state: string }[]
        const picked =
          typeof scope === 'string'
            ? rows.filter((r) => r.buildable && (scope === 'all' || r.state === 'stale')).map((r) => r.uid)
            : (scope?.picked ?? [])
        const files: unknown[] = []
        const skipped: [string, string][] = []
        let toWrite = 0
        let unchangedN = 0
        for (const uid of picked) {
          const row = rows.find((r) => r.uid === uid)
          if (!row || !row.buildable) {
            skipped.push([uid, '这台机型还没配尺寸（占位），不参与交付'])
            continue
          }
          // 与真机同一处命名规则（`A1-standard.toml`）—— 明细右侧按 rel 匹配产物名
          const [machineId, versionId] = uid.split('/')
          const fileName = presetFileNameOf(machineId, versionId)
          const text = [
            '# 开发桩渲染的演示产物 —— 真产物由 Rust 的 build::render() 出',
            `# machine: ${uid.split('/')[0]}`,
            '',
            '[demo]',
          ]
          if (uid === 'A1/FAST' && builtRecords.has(uid)) {
            /*
             * 演示「模板变化」：配方没变、目录也登记着，但重新渲染的文本少一行
             * `#胶笔配置` —— 真机由 `delivery_status` 的渲染比对判成待更新。
             */
            toWrite += 1
            files.push({
              uid,
              fileName,
              state: 'modified',
              lines: [
                { kind: 'context', text: '# 开发桩渲染的演示产物', no: 1 },
                { kind: 'context', text: '# machine: A1', no: 2 },
                { kind: 'removed', text: '#胶笔配置', no: 4 },
                { kind: 'context', text: '[toolhead]', no: 6 },
              ],
              added: 0,
              removed: 1,
              stage: 'generate',
            })
          } else if (builtRecords.has(uid)) {
            unchangedN += 1
            /*
             * 无变化也带回整份正文（真机 `preview_one` 同款，作者 2026-10-07）：
             * 「完整」视图要看原文，「对比」视图才说"不会重写"
             */
            files.push({
              uid,
              fileName,
              state: 'unchanged',
              lines: text.map((t, i) => ({ kind: 'context', text: t, no: i + 1 })),
              added: 0,
              removed: 0,
              stage: 'generate',
            })
          } else {
            toWrite += 1
            files.push({
              uid,
              fileName,
              state: 'added',
              lines: text.map((t, i) => ({ kind: 'added', text: t, no: i + 1 })),
              added: text.length,
              removed: 0,
              stage: 'generate',
            })
          }
        }
        /*
         * 附属文件（目录与清单）—— 真机由 Rust 的 `content_json_texts` /
         * `built_catalog` 算出正文再与盘上那份比；桩里照形状造一份：
         * 改了备注 → 机型目录要变；目录的 `publishedAt` 每次生成都会换 →
         * `catalog.json` 也总是「修改」（真机同款，不是桩编的）。
         *
         * 后面三份 `stage` 不是 `generate`：生成**不动**它们，只列出来看得见
         * （真机同款，见 `build::preview_frozen`）。
         */
        const ctx = (text: string[]) =>
          text.map((t, i) => ({ kind: 'context', text: t, no: i + 1 }))
        const aux = [
          {
            uid: 'content/machine_catalog.json',
            fileName: 'content/machine_catalog.json',
            state: 'modified',
            added: 2,
            removed: 1,
            stage: 'generate',
            lines: [
              { kind: 'context', text: '{', no: 1 },
              { kind: 'removed', text: '    "name": "标准版",', no: 2 },
              { kind: 'added', text: '    "name": "标准版",', no: 2 },
              { kind: 'added', text: '    "remark": "演示：改过的备注",', no: 3 },
              { kind: 'context', text: '}', no: 4 },
            ],
          },
          {
            uid: 'content/bundles.json',
            fileName: 'content/bundles.json',
            state: 'unchanged',
            added: 0,
            removed: 0,
            stage: 'generate',
            lines: ctx(['{', '  "bundles": []', '}']),
          },
          {
            uid: 'content/assets_index.json',
            fileName: 'content/assets_index.json',
            state: 'unchanged',
            added: 0,
            removed: 0,
            stage: 'generate',
            lines: ctx(['{', '  "assets": []', '}']),
          },
          {
            uid: 'catalog.json',
            fileName: 'catalog.json',
            state: 'modified',
            added: 1,
            removed: 1,
            stage: 'generate',
            lines: [
              { kind: 'removed', text: '    "publishedAt": "2026-10-06T05:46:36Z",', no: 2 },
              { kind: 'added', text: '    "publishedAt": "2026-10-07T06:37:12Z",', no: 2 },
              { kind: 'context', text: '    "files": []', no: 3 },
            ],
          },
          {
            uid: 'manifest.json',
            fileName: 'manifest.json',
            state: 'unchanged',
            added: 0,
            removed: 0,
            stage: 'publish',
            lines: ctx(['{', '  "manifestSchema": 3,', '  "assets": []', '}']),
          },
          {
            uid: 'source.json',
            fileName: 'source.json',
            state: 'unchanged',
            added: 0,
            removed: 0,
            stage: 'publish',
            lines: ctx(['{', '  "sourceSchema": 1,', '  "catalog": "catalog.json"', '}']),
          },
          {
            uid: 'release.json',
            fileName: 'release.json',
            state: 'unchanged',
            added: 0,
            removed: 0,
            stage: 'software',
            lines: ctx(['{', '  "releaseSchema": 1,', '  "version": "0.0.6"', '}']),
          },
        ]
        return Promise.resolve({ files, aux, skipped, toWrite, unchanged: unchangedN, blocked: null })
      }
      case 'wb_generate': {
        const scope = args?.scope as string | { picked: string[] }
        const rows = buildBook().buildRows as { uid: string; buildable: boolean; state: string }[]
        const picked =
          typeof scope === 'string'
            ? rows.filter((r) => r.buildable && (scope === 'all' || r.state === 'stale')).map((r) => r.uid)
            : (scope?.picked ?? [])
        const written: string[] = []
        const unchanged: string[] = []
        const skipped: [string, string][] = []
        for (const uid of picked) {
          const row = rows.find((r) => r.uid === uid)
          if (!row || !row.buildable) {
            skipped.push([uid, '这台机型还没配尺寸（占位），不参与交付'])
            continue
          }
          if (builtRecords.has(uid)) unchanged.push(uid)
          else written.push(uid)
          builtRecords.add(uid)
        }
        return Promise.resolve({
          stamp: '2026-09-30 12:00:00（演示）',
          written,
          unchanged,
          skipped,
          mark: {
            kind: 'markBuilt',
            uids: [...written, ...unchanged],
            stamp: '2026-09-30 12:00:00（演示）',
            fingerprints: {},
          },
        })
      }
      case 'wb_publish_audit':
        return Promise.resolve(mockAudit())
      /*
       * 发布事务（第三刀下半）：一次调用走完审计 → 生成 → 定稿 → 本地 git → 平台 PR。
       * 桩走向**成功那一路**（演示"一条龙"是什么样）。真机由 Rust 的
       * `publish_tx::run` 跑；平台方言在那个模块里被收敛成统一的 ReviewState / ChecksSummary。
       */
      case 'wb_publish':
        return Promise.resolve({
          stage: 'reviewOpened',
          auditPassed: 15,
          auditFailed: 0,
          generated: 9,
          unchanged: 0,
          committedPaths: ['preset-data/production/delivery/', 'presets/structure-signatures.toml', 'presets/assets.toml'],
          review: {
            platform: 'github',
            number: 128,
            url: 'https://github.com/MuCoreBenC/MKPSupportEase/pull/128',
            state: 'open',
            checks: 'pending',
            title: '发布：交付产物 21 份',
            head: 'publish/0.0.2',
            base: 'main',
          },
          branch: 'publish/0.0.2',
          commit: '08ec040',
          files: 21,
          summary: '已生成 9 份、定稿 21 份产物。已提交并推送到 `publish/0.0.2`。已建 PR !128。',
        })
      /* 发布账户现状（演示）：GitHub 配好了、Gitee 还没配（尾号提示不是原值） */
      case 'wb_publish_account':
        return Promise.resolve({
          platforms: [
            {
              platform: 'github',
              repositoryUrl: 'git@github.com:MuCoreBenC/MKPSupportEase.git',
              username: 'MuCoreBenC',
              hasToken: true,
              tokenHint: '…d4e5',
            },
            { platform: 'gitee', repositoryUrl: '', username: '', hasToken: false, tokenHint: null },
          ],
          remoteUrl: 'git@github.com:MuCoreBenC/MKPSupportEase.git',
          remoteMatchesConfig: true,
          branch: 'publish/0.0.2',
        })
      case 'wb_set_publish_account': {
        const platform = String(args?.platform ?? 'github')
        return Promise.resolve({
          platform,
          repositoryUrl: String(args?.repositoryUrl ?? ''),
          username: String(args?.username ?? ''),
          hasToken: false,
          tokenHint: null,
        })
      }
      case 'wb_set_publish_token': {
        const platform = String(args?.platform ?? 'github')
        return Promise.resolve({
          platform,
          repositoryUrl: '',
          username: '',
          hasToken: true,
          tokenHint: '…ab12',
        })
      }
      /* 设置页「眼睛」取明文（2026-10-07）：GitHub 有、Gitee 没配 —— 与上面的现状一致 */
      case 'wb_get_publish_token':
        return Promise.resolve(
          String(args?.platform ?? 'github') === 'gitee'
            ? null
            : 'ghp_demo_personal_access_token_1234',
        )
      case 'wb_clear_publish_account': {
        const platform = String(args?.platform ?? 'github')
        return Promise.resolve({
          platform,
          repositoryUrl: '',
          username: '',
          hasToken: false,
          tokenHint: null,
        })
      }
      case 'wb_publish_status': {
        // 演示脚本：#128 已经合了；别的编号回读一律"CI 已经跑完" —— 刷新看得出变化
        const n = Number(args?.number ?? 128)
        return Promise.resolve({
          platform: 'github',
          number: n,
          url: `https://github.com/MuCoreBenC/MKPSupportEase/pull/${n}`,
          state: n === 128 ? 'merged' : 'open',
          checks: 'passed',
          title: '发布：交付产物 21 份',
          head: 'publish/0.0.2',
          base: 'main',
        })
      }
      /* 合并（演示）：一律 squash，回读后落到 merged —— 与真机同一条口径。
       * ★ 返回 `MergeOutcome`（review + mirror），别只给裸 review —— 前端读 out.review / out.mirror。
       * 2026-11-05：正常合并的 mirror 是 `notSynced`（同步归 GitHub Actions），不是「已一致」。 */
      case 'wb_merge_review':
        return Promise.resolve({
          review: {
            platform: 'github',
            number: Number(args?.number ?? 128),
            url: `https://github.com/MuCoreBenC/MKPSupportEase/pull/${Number(args?.number ?? 128)}`,
            state: 'merged',
            checks: 'passed',
            title: '发布：交付产物 21 份',
            head: 'publish/0.0.2',
            base: 'main',
          },
          mirror: {
            platform: 'gitee',
            repositoryUrl: '',
            branch: 'main',
            status: 'notSynced',
            detail: '正常同步由 GitHub Actions 负责；如需立即补同步请点「手动补同步」',
          },
        })
      /* 手动补同步（演示）：浏览器里没有仓库也没有发布账户，如实回「未配置」，不假装成功 */
      case 'wb_sync_mirror':
        return Promise.resolve({
          platform: 'gitee',
          repositoryUrl: '',
          branch: 'main',
          status: 'skipped',
          detail: '演示环境未配置 Gitee 发布账户 —— 没有向任何远端写入',
        })
      /*
       * 发布历史（演示）：三条 —— 已合并 / 等待合并 / 停在发布检查。
       * 真机读 `<appDataDir>/publish-history.json`（`history::load`）。
       */
      case 'wb_publish_history':
        return Promise.resolve({
          historySchema: 1,
          roots: [
            '/Users/demo/Library/Application Support/SupportEase-Workbench',
            '/Users/demo/Library/Application Support/SupportEase',
          ],
          records: [
            {
              at: '2026-10-04T14:02:00+08:00',
              stage: 'statusRead',
              branch: 'publish/0.0.2',
              commit: '08ec040',
              review: {
                platform: 'github',
                number: 128,
                url: 'https://github.com/MuCoreBenC/MKPSupportEase/pull/128',
                state: 'merged',
                checks: 'passed',
                title: '发布：交付产物 21 份',
                head: 'publish/0.0.2',
                base: 'main',
              },
              files: 21,
              generated: 0,
              auditPassed: 15,
              auditFailed: 0,
              summary: '已生成 0 份、定稿 21 份产物。已提交并推送到 `publish/0.0.2`。已建 PR !128。',
            },
            {
              at: '2026-10-04T11:20:00+08:00',
              stage: 'reviewOpened',
              branch: 'feat/demo',
              commit: '1a2b3c4',
              review: {
                platform: 'github',
                number: 127,
                url: 'https://github.com/MuCoreBenC/MKPSupportEase/pull/127',
                state: 'open',
                checks: 'pending',
                title: '发布：交付产物 18 份',
                head: 'feat/demo',
                base: 'main',
              },
              files: 18,
              generated: 9,
              auditPassed: 15,
              auditFailed: 0,
              summary: '已生成 9 份、定稿 18 份产物。已提交并推送到 `feat/demo`。已建 PR !127。',
            },
            {
              at: '2026-10-03T18:44:00+08:00',
              stage: 'blockedAudit',
              branch: null,
              commit: null,
              review: null,
              files: 0,
              generated: 0,
              auditPassed: 14,
              auditFailed: 1,
              summary: '发布闸没全绿 —— 一个字节都没写。先照「去修」把红项处理掉',
            },
          ],
        })
      /* 软件版本发布历史（演示）：真机读两棵数据根下的 `release-history.json` 并合并 */
      case 'wb_release_history':
        return Promise.resolve({
          historySchema: 1,
          roots: [
            '/Users/demo/Library/Application Support/SupportEase-Workbench',
            '/Users/demo/Library/Application Support/SupportEase',
          ],
          records: [
            {
              at: '2026-10-31T20:17:00+08:00',
              stage: 'infoPushed',
              version: '0.0.9',
              tag: 'v0.0.9',
              branch: 'release/0.0.9',
              commit: 'c03b530',
              review: null,
              release: null,
              artifact: { name: 'SupportEase_0.0.9_aarch64.dmg', size: 42_000_000 },
              infoBranch: 'release/0.0.9-info',
              infoReview: null,
              summary: '已打 tag、已建 Release、已写 release.json，等信息那笔 PR 合并。',
              source: 'workbench',
            },
            {
              at: '2026-10-30T09:12:00+08:00',
              stage: 'pushed',
              version: '0.0.8',
              tag: 'v0.0.8',
              branch: 'feat/release-0.0.8',
              commit: '9ad1120',
              review: null,
              release: null,
              artifact: null,
              infoBranch: null,
              infoReview: null,
              summary: '命令行发布：已提交并推送，未配置发布账户所以没建 PR。',
              source: 'cli',
            },
          ],
        })
      /* 版本身份四格（演示）：四个号刻意各不相同 —— 这正是真机常见的形状 */
      case 'wb_version_identity':
        return Promise.resolve({
          build: '0.0.10-preview.8',
          installed: {
            value: '0.0.10-preview.3',
            at: '/Applications/SupportEase.app',
            open: { key: 'installed', label: '在访达中显示' },
          },
          packaged: {
            value: '0.0.10-preview.7',
            at: 'target/local-release',
            open: { key: 'packaged', label: '打开打包目录' },
          },
          published: {
            value: '0.0.10-preview.7',
            at: '这一版（v0.0.10-preview.7）的 Release 地址不在本机记录里',
          },
          developing: { value: '0.0.10-preview.8' },
        })
      /* 「打开位置」（演示）：真机打开访达 / 浏览器，桩里只说不做 */
      case 'wb_open_version_location':
        return Promise.resolve(undefined)
      /* 发布对账（演示）：一版缺回执、一版缺 tag，正好把两种缺口都摆出来 */
      case 'wb_release_ledger':
        return Promise.resolve({
          developing: '0.0.10-preview.8',
          developingFrozen: false,
          latestTag: 'v0.0.10-preview.7',
          receipts: 2,
          rows: [
            {
              version: '0.0.10-preview.7',
              tag: 'v0.0.10-preview.7',
              at: '2026-11-06',
              commit: '0a88f70',
              receiptAt: '2026-11-06T06:12:58Z',
              receiptStage: 'infoPushed',
              status: 'both',
            },
            {
              version: '0.0.10-preview.2',
              tag: 'v0.0.10-preview.2',
              at: '2026-11-06',
              commit: '45f0e70',
              receiptAt: null,
              receiptStage: null,
              status: 'tagOnly',
            },
            {
              version: '0.0.8',
              tag: null,
              at: '2026-10-30T09:12:00+08:00',
              commit: null,
              receiptAt: '2026-10-30T09:12:00+08:00',
              receiptStage: 'pushed',
              status: 'recordOnly',
            },
          ],
        })
      /* 本分支最近提交（演示）：真机读 `git log`，这里给两条样子货 */
      case 'wb_recent_commits':
        return Promise.resolve([
          { short: '6894f33', author: 'wzy', at: '2026-11-05T11:57:00+08:00', subject: '发布：交付产物 17 份' },
          { short: '919c632', author: 'wzy', at: '2026-11-05T10:31:00+08:00', subject: 'feat(glue/report): 预涂胶 8 格参数可调' },
        ])
      /* 打开系统浏览器（演示）：桩里只记一笔，不真开 */
      case 'wb_open_external':
        console.info('[mock] openExternal', args?.url)
        return Promise.resolve(undefined)
      case 'wb_baseline_diff':
        return Promise.resolve(BASELINE)
      case 'wb_sync_baseline': {
        const n = BASELINE.filter((b) => b.status !== 'same').length
        for (const b of BASELINE) {
          b.baselineSha = b.productSha
          b.status = 'same'
        }
        return Promise.resolve(n)
      }
      case 'wb_dist_strays':
        return Promise.resolve([...mockStrays])  // dist 面的残留（dist 相对）
      case 'wb_clean_dist_strays': {
        const n = mockStrays.length
        mockStrays = []
        return Promise.resolve(n)
      }
      /*
       * 交付文件清单 / 读一份（2026-10-07）。真机名单 = Rust 的 `delivery_expected_set`
       * （与发布闸判残留同一份）；桩里照它的形状造一份，好让「交付预设」卡在浏览器里
       * 能验收。产物按 `builtRecords` 判在不在，附属文件按下表。
       */
      case 'wb_delivery_files': {
        const rows = buildBook().buildRows as {
          uid: string
          mkpFile: string | null
          state: 'built' | 'stale' | 'neverBuilt' | 'noResources'
        }[]
        /*
         * 演示「模板变化」：`A1/FAST` 在版本树上还是 built（配方没改），但渲染器
         * 的输出与盘上那份差一行 —— 与作者截图里的 `A1-fast.toml` 同一个形状。
         */
        const templateStale = (uid: string) => uid === 'A1/FAST'
        const presets = rows
          .filter((r) => r.mkpFile !== null)
          .map((r) => {
            // 与版本行同一套演示事实：已生成 / 待更新 / 还没生成
            const diff =
              templateStale(r.uid) || r.state === 'stale'
                ? 'modified'
                : r.state === 'built'
                  ? 'same'
                  : 'added'
            return {
              rel: `mkp/presets/${r.mkpFile}`,
              exist: r.state !== 'neverBuilt',
              size: 2048,
              stage: 'generate',
              state: diff === 'modified' ? 'pending' : diff === 'added' ? 'missing' : 'upToDate',
              diff,
              group: 'presets',
              registeredSize: r.state === 'neverBuilt' ? null : 2048,
              pendingReason: diff === 'modified' ? 'content' : null,
            }
          })
        const pendingUids = rows
          .filter(
            (r) =>
              r.mkpFile !== null &&
              (templateStale(r.uid) || r.state === 'stale' || r.state === 'neverBuilt'),
          )
          .map((r) => r.uid)
        /*
         * 演示漂移：作者 2026-10-19 改过的那三份 3MF（与真机上 `audit_catalog` 报的
         * 三处一一对应）—— 让「N 份资产字节变了」在浏览器里也看得到。
         */
        const drift = [
          {
            path: 'assets/models/Precise_Calibration.3mf',
            registeredSize: 385735,
            actualSize: 387352,
            reason: 'size',
          },
          {
            path: 'assets/models/ZOffset_Calibration.3mf',
            registeredSize: 290079,
            actualSize: 290340,
            reason: 'size',
          },
          {
            path: 'assets/models/ZOffset_Calibration_ext.3mf',
            registeredSize: 158883,
            actualSize: 159202,
            reason: 'size',
          },
        ]
        /* 演示真实状态：目录待更新、发布凭据失效、一份待删除、一份未纳管 */
        const others = [
          { rel: 'content/machine_catalog.json', exist: true, size: 6421, stage: 'generate', state: 'upToDate', diff: 'same', group: 'catalog', pendingReason: null },
          { rel: 'content/bundles.json', exist: true, size: 1204, stage: 'generate', state: 'upToDate', diff: 'same', group: 'catalog', pendingReason: null },
          { rel: 'content/assets_index.json', exist: true, size: 3480, stage: 'generate', state: 'upToDate', diff: 'same', group: 'catalog', pendingReason: null },
          { rel: 'catalog.json', exist: true, size: 9004, stage: 'generate', state: 'pending', diff: 'modified', group: 'catalog', pendingReason: 'content' },
          { rel: 'source.json', exist: builtRecords.size > 1, size: 256, stage: 'publish', state: builtRecords.size > 1 ? 'upToDate' : 'missing', diff: 'frozen', group: 'frozen', pendingReason: null },
          { rel: 'manifest.json', exist: builtRecords.size > 1, size: 512, stage: 'publish', state: 'upToDate', diff: 'frozen', group: 'frozen', pendingReason: null },
          { rel: 'publish-tag.json', exist: builtRecords.size > 1, size: 192, stage: 'publish', state: 'upToDate', diff: 'frozen', group: 'frozen', pendingReason: null },
          { rel: 'release.json', exist: true, size: 340, stage: 'software', state: 'upToDate', diff: 'frozen', group: 'frozen', pendingReason: null },
          { rel: 'release-preview.json', exist: true, size: 318, stage: 'software', state: 'upToDate', diff: 'frozen', group: 'frozen', pendingReason: null },
          { rel: 'mkp/presets/A2L-standard.toml', exist: true, size: 812, stage: 'generate', state: 'removed', diff: 'removed', group: 'presets', pendingReason: 'content' },
          { rel: 'notes.txt', exist: true, size: 64, stage: 'generate', state: 'unmanaged', diff: 'unmanaged', group: 'other', pendingReason: null },
        ].map((o) => ({ ...o, registeredSize: null }))
        const files = [...presets, ...others]
        const diffs = files.map((f) => ({
          rel: f.rel,
          kind: f.diff,
          beforeSize: f.exist ? f.size : null,
          afterSize: f.diff === 'removed' || f.diff === 'unmanaged' ? null : f.size,
          firstDiff: f.diff === 'same' || f.diff === 'frozen' ? null : '演示：与当前源重算结果不同',
          group: f.group,
        }))
        const groupDefs = [
          { id: 'presets', label: 'MKP 预设' },
          { id: 'catalog', label: '目录与清单' },
          { id: 'frozen', label: '发布定稿' },
          { id: 'other', label: '范围外文件' },
        ]
        const groups = groupDefs
          .map((g) => {
            const rowsInGroup = diffs.filter((d) => d.group === g.id)
            const modified = rowsInGroup.filter((d) => d.kind === 'modified').length
            const added = rowsInGroup.filter((d) => d.kind === 'added').length
            const removed = rowsInGroup.filter((d) => d.kind === 'removed').length
            const unmanaged = rowsInGroup.filter((d) => d.kind === 'unmanaged').length
            return {
              ...g,
              total: rowsInGroup.length,
              modified,
              added,
              removed,
              unmanaged,
              allSame: modified + added + removed + unmanaged === 0,
            }
          })
          .filter((g) => g.total > 0)
        return Promise.resolve({
          files,
          drift,
          pendingUids,
          catalogModified: '2026-10-06T03:34:00Z',
          manifestModified: builtRecords.size > 1 ? '2026-10-06T03:41:00Z' : null,
          catalogError: null,
          diffs,
          groups,
          manifestStale: true,
          manifestReasons: ['delivery/mkp/presets/A1-fast.toml：字节不符（SHA-256 对不上）'],
        })
      }
      case 'wb_delivery_file': {
        const rel = String(args?.rel ?? '')
        const demos: Record<string, string> = {
          'content/machine_catalog.json': '{\n  "brands": [],\n  "machines": []\n}\n',
          'content/bundles.json': '{\n  "bundles": []\n}\n',
          'content/assets_index.json': '{\n  "assets": []\n}\n',
          'catalog.json': '{\n  "catalogSchema": 1,\n  "files": []\n}\n',
          'manifest.json': '{\n  "manifestSchema": 3,\n  "assets": []\n}\n',
          'source.json': '{\n  "sourceSchema": 1,\n  "catalog": "catalog.json"\n}\n',
        }
        // 预设产物也给一段演示正文 —— 交付明细里每一份的「查看」都能点开
        const text =
          demos[rel] ??
          (rel.startsWith('mkp/presets/')
            ? '# 演示产物（mock）\nrelease_time = "2026-10-19 00:00:00"\n'
            : undefined)
        if (text === undefined) {
          return Promise.reject({
            code: 'NOT_FOUND',
            message: `盘上还没有这一份：${rel}`,
            traceId: 'mock',
          })
        }
        return Promise.resolve(text)
      }
      /*
       * 交付检查（②）：桩里两件事分开 —— 凭据落后（可在这里修）、P2S 未登记（去源里处理）。
       * 点「更新发布凭据」后 `mockCredentialsStale` 置 false，下一次检查回到「凭据匹配」。
       */
      case 'wb_finalize_preview':
        return Promise.resolve(finalizeDemo())
      case 'wb_update_publish_credentials': {
        const before = finalizeDemo()
        mockCredentialsStale = false
        return Promise.resolve({
          written: before.state === 'stale',
          entries: before.manifest.entries.length,
          changed: before.state === 'stale' ? 1 : 0,
          preview: finalizeDemo(),
        })
      }
      case 'wb_trash':
        return Promise.resolve(TRASH)
      case 'wb_asset_usage': {
        const assetId = args?.assetId as string
        const machines = MACHINE_VIEWS.filter(
          (m) => m.image === assetId || m.icon === assetId,
        ).map((m) => m.id)
        const bundles = BUNDLES.filter((b) => b.assetRefs.includes(assetId)).map((b) => b.id)
        return Promise.resolve({ id: assetId, machines, bundles })
      }
      case 'wb_asset_inspect': {
        const assetId = args?.assetId as string
        const a = ASSETS.find((x) => x.id === assetId)
        if (!a) return Promise.reject({ code: 'NOT_FOUND', message: `没有资产 ${assetId}`, traceId: 'mock' })
        return Promise.resolve(assetInspectOf(a))
      }
      case 'wb_reveal_asset': {
        // 演示后端没有系统文件管理器 —— 如实说（真机上这一条会打开它并选中文件）。
        // 探针断言的就是「演示里点它要说实话」，不是静默成功
        return Promise.reject({
          code: 'NOT_IMPLEMENTED',
          message: '浏览器演示里没有系统文件管理器 —— 真机上会打开它并选中这个文件',
          traceId: 'mock',
        })
      }
      case 'wb_apply_draft': {
        const patches = (args?.patches as Json[]) ?? []
        const inverse: Json[] = []
        const atRestOf = (level: 'machine' | 'version', owner: string, key: string) => {
          const table = level === 'machine' ? atRest.base[owner] : atRest.over[owner]
          return table && key in table ? table[key] : null
        }
        for (const patch of patches) {
          if (patch.kind === 'setVisibility') {
            const { fileId, visibility } = patch as never as { fileId: string; visibility: string }
            const before = pendingVis.get(fileId) ?? 'menu'
            if (before === visibility) continue
            inverse.push({ kind: 'setVisibility', fileId, visibility: before })
            // 改回「在菜单」= 拿掉草稿（与后端 draft 的口径一致：Menu 是缺省）
            if (visibility === 'menu') pendingVis.delete(fileId)
            else pendingVis.set(fileId, visibility)
            continue
          }
          if (patch.kind !== 'setValue') continue
          const { level, owner, key, value } = patch as never as { level: 'machine' | 'version'; owner: string; key: string; value: unknown }
          const vk = `${level}|${owner}|${key}`
          const before = pending.has(vk) ? pending.get(vk) : atRestOf(level, owner, key)
          if (before === value) continue
          inverse.push({ kind: 'setValue', level, owner, key, value: before })
          /*
           * 只有**删键**才算"回到跟随"（2026-11-02 两档口径）。
           * 写一个与盘上相同的值**也要留在草稿里**：那一层从"没有"变成"有"了，
           * 界面显示「不跟随」—— 旧的"同值就删"会让这一笔凭空消失。
           */
          if (value === null) pending.delete(vk)
          else pending.set(vk, value)
        }
        inverse.reverse()
        const refresh = args?.refresh as Json | null
        const desk = refresh && refresh.page === 'desk'
          ? buildDesk(machineId, (refresh.uid as string | null) ?? null, (refresh.tab as string | null) ?? null, (refresh.query as string) ?? '')
          : null
        return Promise.resolve({ view: buildBook(), inverse, undoable: true, desk, matrix: null })
      }
      case 'wb_save': {
        for (const [vk, value] of pending) {
          const { level, owner, key } = splitKey(vk)
          const table = level === 'machine' ? atRest.base[owner] : atRest.over[owner]
          if (table) {
            if (value === null) delete table[key]
            else table[key] = value
          }
        }
        pending.clear()
        /* 保存过的状态就是新基线：快照换成当前份（真机是 mirror real → base） */
        shadowSnap = captureShadow()
        structDirty = 0
        mockFields = []
        return Promise.resolve({ view: buildBook(), remap: {} })
      }
      case 'wb_discard':
        pending.clear()
        restoreShadow()
        structDirty = 0
        mockFields = []
        return Promise.resolve(buildBook())
      case 'wb_txn_undo':
      case 'wb_txn_redo':
        /*
         * 浏览器桩**没有撤销栈**（结构改动在桩里是 pending 覆盖表，没有逐条 op）。
         * 如实回「什么都没撤」，不编一个假的 done 出来 —— 真机才有那条栈。
         * 形状与 `app::UndoOutcome` 对齐，免得 UI 在浏览器里读到 undefined。
         */
        return Promise.resolve({
          state: {
            dirty: structDirty > 0,
            dirtyCount: structDirty,
            canUndo: false,
            canRedo: false,
            ops: [],
            topOp: null,
            receipt: null,
          },
          done: null,
          refused: null,
        })
      case 'wb_txn_state':
        /*
         * 结构类改动（分组 / 参数定义 / 机器档案 / 套餐…）桩里没有逐条撤销栈，
         * 只如实报「有没有脏、脏几笔」—— 保存/放弃按钮据此点亮；撤销/重做
         * 两颗保持不可用（canUndo/canRedo = false，与桩里没实现 undo 一致）。
         */
        return Promise.resolve({
          dirty: structDirty > 0,
          dirtyCount: structDirty,
          canUndo: false,
          canRedo: false,
          ops: [],
          /* 桩里没有撤销栈 ⇒ 没有"这一笔" */
          topOp: null,
          receipt: null,
        })
      case 'wb_diff_draft':
        return Promise.resolve(mockFields)
      /*
       * 未保存改动的逐行 diff：桩里**没有两棵树**（影子是内存里的 `pending` 覆盖表，
       * 不是真的文件），所以老老实实给一份空清单 —— 界面会说「没有未保存的改动」。
       * 不造的假 diff 比造一份"看着有改动"的假数据安全：后者会让人以为保存能改盘。
       */
      case 'wb_shadow_diff':
        return Promise.resolve({ files: [], shadowRoot: '', realRoot: '' })
      case 'wb_ui':
        return Promise.resolve({})
      case 'wb_save_ui':
        return Promise.resolve(null)
      /*
       * 「本地测试源（开发）」：演示后端**不真起进程**（浏览器里没有那个仓库、也没有 npm）。
       * 状态如实报"没在跑"；起 / 停如实拒绝，理由写在消息里 —— 照 `wb_reveal_asset`
       * 那条口径：演示里点它要说实话，不是静默成功。
       */
      case 'wb_dev_source_status':
        return Promise.resolve({
          running: false,
          pid: null,
          url: 'http://127.0.0.1:8787',
          /* 从没起过：不谎报"端的是哪一份"（界面据此把默认那一行选上） */
          source: null,
          sourceRoot: '',
          repoRoot: 'C:\\dev\\MKPSupportEase',
          command: 'npm run preset-source:dev',
          note: null,
          /* 桩里没有端口可探（没有那个仓库、也没有 npm）—— 冲突那一块在浏览器里恒为空 */
          conflicts: [],
          /* 三行单选：桩里**照后端那套说法**摆出来（名字 / 说法 / 根 / 地址 / 齐没齐）——
             名字与措辞由后端给，这边只当它是个数据源，不许自己另编一套 */
          sources: [
            {
              kind: 'v1',
              label: '夹具 v1',
              note: '模拟「云端源，还没有新版本」—— 客户端那边该显示「已下载、没有新版」',
              root: 'C:\\dev\\MKPSupportEase\\scripts\\preset-test-server\\fixtures\\v1',
              url: 'http://127.0.0.1:8787',
              ready: true,
              missing: null,
            },
            {
              kind: 'v2',
              label: '夹具 v2',
              note: '模拟「云端发了新版」—— 同一份预设的下一版（revision 变了）',
              root: 'C:\\dev\\MKPSupportEase\\scripts\\preset-test-server\\fixtures\\v2',
              url: 'http://127.0.0.1:8787',
              ready: true,
              missing: null,
            },
            {
              kind: 'delivery',
              label: '当前交付',
              note: '端你生成出来的那一份 —— 验「我改的东西客户端拿不拿得到」',
              root: 'C:\\dev\\MKPSupportEase\\presets',
              url: 'http://127.0.0.1:8787/delivery',
              ready: true,
              missing: null,
            },
          ],
        })
      case 'wb_dev_source_start':
      case 'wb_dev_source_stop':
      case 'wb_dev_source_clear_conflict':
        return Promise.reject({
          code: 'NOT_IMPLEMENTED',
          message:
            '浏览器演示里起不了本地测试源 —— 真机上这颗会跑 npm run preset-source:dev，把选中的那一份交给它',
          traceId: 'mock',
        })
      case 'wb_reload':
        return Promise.resolve(mockBoot())
      /* 演示桩没有"盘"可看：永远说没变 */
      case 'wb_presets_changed':
        return Promise.resolve(false)
      default:
        return Promise.reject({ code: 'NOT_IMPLEMENTED', message: `开发桩没有实现 ${cmd}`, traceId: 'mock' })
    }
  }
  const invoke = (cmd: string, args?: Json) => {
    /* 会写影子树的第一笔：先拍快照，「放弃」才有东西可退（真机是 mirror 现成文件） */
    const mutator = SHADOW_MUTATORS.has(cmd)
    if (mutator) ensureShadowSnap()
    const out = dispatch(cmd, args)
    if (!mutator) return out
    /* 成功一条记一笔「结构脏」；失败不记 —— 命令没写成，影子树没变 */
    return out.then((v) => {
      structDirty += 1
      mockFields = [
        ...mockFields,
        {
          target: cmd,
          level: null,
          owner: cmd,
          key: null,
          label: cmd,
          before: '',
          after: '（演示桩不记录具体值）',
          kind: '改定义',
          file: 'registry/param_registry.toml',
          why: 'structural',
        },
      ]
      return v
    })
  }
  ;(window as unknown as Json).__TAURI_INTERNALS__ = { invoke }
  console.info('[workbench] dev mock backend installed —— 没有 Tauri，写路径只落在内存里')
}

