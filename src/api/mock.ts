import {
  POSTPROCESS_FACTS,
  POSTPROCESS_FINISHED,
  POSTPROCESS_PROGRESS,
  POSTPROCESS_QUESTION,
  POSTPROCESS_STARTED,
} from '../app/postprocess/events'
import { resolvePpScene } from '../dev/ppScenes'
import { t } from '../i18n'
import { shiftedCompactFacts } from '../app/report/towerTxn'
import { NotImplementedError } from './errors'
import type {
  CatalogTutorial,
  CompactTowerCollisionFacts,
  CompactTowerRecord,
  MaterialFacts,
  ReportBoundary,
  SupportSettingsFacts,
  TowerTxnRecord,
} from './contract'

/**
 * 演示环境里"已经落过的导出落点"（2026-11-04）。
 *
 * 真机上"位置里已经有那一份"是一次真实的 `Path::exists`；假后端没有盘，
 * 只能记在内存里 —— 同一个落点第二次导出就回一条撞名错，让「重新导出」那条路
 * 在浏览器里也点得到。刷新页面即清空（演示不 pretending 盘上有东西）。
 */
const demoLanded = new Set<string>()

/**
 * 演示用执行记录占用（设置页「清理数据」框预览）：日期相对今天生成，
 * 最近 3 天里三条 + 更早两条 —— 开关切来切去时能看出保留 / 清理的分界。
 * 清理从这份内存表里删，刷新页面回到初始。
 */
const demoHistorySeed = (): { day: string; records: number; bytes: number }[] => {
  const dayOf = (back: number) => {
    const d = new Date()
    d.setDate(d.getDate() - back)
    const p = (n: number) => String(n).padStart(2, '0')
    return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`
  }
  const rows: [number, number, number][] = [
    [0, 8, 162 * 1024 * 1024],
    [1, 5, 121 * 1024 * 1024],
    [2, 3, 74 * 1024 * 1024],
    [5, 9, 198 * 1024 * 1024],
    [9, 4, 86 * 1024 * 1024],
  ]
  return rows.map(([back, records, bytes]) => ({ day: dayOf(back), records, bytes }))
}
const DEMO_KEEP_DAYS = 3
let demoHistoryDays: { day: string; records: number; bytes: number }[] | null = null
const demoHistory = () => (demoHistoryDays ??= demoHistorySeed())
const demoHistoryUsage = () => {
  const now = new Date()
  const today = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime()
  const days = demoHistory()
    .map((row) => {
      const diff = Math.round((today - new Date(`${row.day}T00:00:00`).getTime()) / 86_400_000)
      return { ...row, keep: diff >= 0 && diff <= DEMO_KEEP_DAYS - 1 }
    })
    .sort((a, b) => (a.day < b.day ? 1 : -1))
  return {
    records: days.reduce((sum, d) => sum + d.records, 0),
    bytes: days.reduce((sum, d) => sum + d.bytes, 0),
    keepDays: DEMO_KEEP_DAYS,
    days,
  }
}

/*
 * **探针用的假后处理快照**（2026-10-18）。
 *
 * 为什么要有：作者连着两轮说「模态框尺寸变化了」，而那一屏在浏览器里**根本到不了**
 * （钩子那一趟是切片器带参数把桌面版拉起来的）。于是给 dev 开一个口子：
 * 打开 `/?pp=result` 或 `/?pp=relocate`（还有 `warn` / `glue` / `vh` / `debug` / `mismatch`），
 * 快照就返回一份假的那一趟 —— 探针据此
 * 量两屏的 `.box` 高度，判"换一屏框就长大"（`scripts/probes/pp-modal-height.mjs`）。
 *
 * ★ 只在 `import.meta.env.DEV` 下生效；生产构建里整段被摇掉，`getPostProcessRun`
 *   仍如实答 `null`。快照 `preview: true` ⇒ 标题标「预览模式」。
 */
/**
 * **预览那一趟的"活"状态**（`?pp=`，dev-only）。
 *
 * 浏览器里没有钩子那条回写线，`listen` 本来是空订阅。预览既然要能点按钮，这里补一条
 * **内存事件总线**：答复 / 停止改这一格，再把它当事件发回去 —— 界面那一侧走的仍是
 * 同一套 `usePostProcessRun`，一行都不用加。
 */
const previewListeners = new Map<string, Set<(payload: unknown) => void>>()

/** 浏览器里的 `listen`（`api/index.ts` 非 Tauri 分支接它）：事件从这份总线来 */
export function listenMock<T>(event: string, onEvent: (payload: T) => void): () => void {
  let set = previewListeners.get(event)
  if (set === undefined) {
    set = new Set()
    previewListeners.set(event, set)
  }
  const cb = onEvent as (payload: unknown) => void
  set.add(cb)
  return () => {
    set?.delete(cb)
  }
}

function previewEmit(event: string, payload: unknown): void {
  previewListeners.get(event)?.forEach((cb) => cb(payload))
}

/** dev-only：让 `?devscene=` 预览入口把一格界面事件推进内存总线（正式构建里没人调） */
export function emitMockEvent(event: string, payload: unknown): void {
  previewEmit(event, payload)
}

/** 这一屏现在的样子（`getPostProcessRun` 的答案；答复 / 停止之后换的也是它） */
let previewRun: PostProcessRun | null = null
let previewTimer = 0
/** `ask-error` 那一档：下一次答复要失败，才能看到问句的报错逃生 */
let previewAnswerFails = false

/** 调试那一趟的动作参数（问句与结果两屏共用一份） */
const PREVIEW_DEBUG_PLAN: DebugPlan = {
  wait_x: 20,
  wait_y: 0,
  mount_wait_x: 20,
  mount_x: 267,
  unmount_wait_x: 20,
  unmount_x: 276,
  speed: 10_000,
  test_mount: true,
  test_unmount: true,
  repeat: 1,
  move_y: false,
  custom_gcode: null,
}

/** 假进度：`[阶段, 步内比例, 停多久再走下一步]` —— 阶段名认 `steps.ts` 那张表 */
const PREVIEW_STEPS: Array<[string, number, number]> = [
  ['input', 0.85, 260],
  ['write', 1, 300],
]

/** 答复"继续"之后的结论：按那一问的种类补齐它自己的那几格 */
function previewOkFinished(questionKind: string | null, choiceId: string): PostProcessFinished {
  const finished: PostProcessFinished = {
    ok: true,
    cancelled: false,
    message: t('mock.ask.done'),
    code: null,
    stage: null,
    exitCode: 0,
    elapsedMs: 11_840,
    output: null,
    warnings: [],
    result: { penX: -1, penY: 18.6, penZ: 3.8, glueSpeed: 70 },
  }
  if (questionKind === 'calibration-mode') {
    finished.calibChoice = choiceId === 'direct' ? 'direct' : 'print'
  }
  /* 调试那一趟跑完还是"调试结果"：动作 / 测试范围那两栏得跟着出来 */
  if (questionKind === 'debug-plan') {
    finished.result = { ...finished.result, debug: PREVIEW_DEBUG_PLAN }
  }
  const geo = previewRun?.question?.geo ?? null
  if (questionKind === 'tower-relocation' && choiceId === 'relocate' && geo !== null) {
    const to = geo.candidate ?? geo.current
    finished.relocation = {
      choice: 'relocate',
      from: geo.current,
      to,
      movedMm: Math.hypot(to[0] - geo.current[0], to[1] - geo.current[1]),
      beforeConflictCount: geo.collision?.conflictCount ?? 0,
      afterConflictCount: 0,
      verified: true,
      towerHeightMm: 60,
      before: geo.collision ?? null,
    }
  }
  return finished
}

/** 把进度走一遍（几百毫秒），末尾给结论 —— 与真钩子那条"进度 → 结论"同形 */
function previewPlay(finished: PostProcessFinished): void {
  window.clearTimeout(previewTimer)
  let i = 0
  const tick = (): void => {
    const next = PREVIEW_STEPS[i]
    if (next === undefined) {
      if (previewRun !== null) previewRun = { ...previewRun, progress: null, finished }
      previewEmit(POSTPROCESS_FINISHED, finished)
      return
    }
    const progress: PostProcessProgress = { step: next[0], fractionInStep: next[1], message: '' }
    if (previewRun !== null) previewRun = { ...previewRun, progress, question: null }
    previewEmit(POSTPROCESS_PROGRESS, progress)
    i += 1
    previewTimer = window.setTimeout(tick, next[2])
  }
  tick()
}

/** 这一趟收成"已停止"（那颗「停止」/「终止」按下来的样子） */
function previewStop(message: string): void {
  const finished: PostProcessFinished = {
    ok: false,
    cancelled: true,
    message,
    code: null,
    stage: null,
    exitCode: 1,
    elapsedMs: 4_210,
    output: null,
    warnings: [],
    result: null,
  }
  window.clearTimeout(previewTimer)
  if (previewRun !== null) previewRun = { ...previewRun, question: null, progress: null, finished }
  previewEmit(POSTPROCESS_FINISHED, finished)
}

function devPostProcessRun(raw?: string): PostProcessRun | null {
  if (!import.meta.env.DEV) return null
  /* 名字或序号都认（`?pp=relocate` / `?pp=5`），清单住在 `src/dev/ppScenes.ts` */
  const which = resolvePpScene(
    raw ?? new URLSearchParams(window.location.search).get('pp'),
  )
  if (which === null) return null
  previewAnswerFails = which === 'ask-error'

  const facts = {
    gcodeMachine: 'A1',
    presetMachine: 'A1',
    filamentType: 'PETG',
    fileSizeBytes: 754_000,
    nozzleDiameter: 0.4,
    layerHeight: 0.2,
    glueSpeed: 70,
    slicer: 'BambuStudio 02.08.02.60',
    slicerPrintTimeSeconds: 7800,
  }
  /** 耗材提醒的两档事实：预览里只造事实，界面不重新判材料 */
  const mixedSlots = [
    { slot: 1, materialType: 'PLA', profileName: 'Bambu PLA Matte @BBL A1M' },
    { slot: 8, materialType: 'PETG', profileName: 'Bambu PETG Basic @BBL A1M' },
  ]
  const mixedFacts: MaterialFacts = {
    slots: mixedSlots,
    bodySlot: 1,
    interfaceSlot: 1,
    effectiveMaterial: 'PLA',
    notice: 'Mixed',
  }
  const raftFacts: MaterialFacts = {
    slots: mixedSlots,
    bodySlot: 1,
    interfaceSlot: 8,
    effectiveMaterial: 'PLA',
    notice: 'RaftMismatch',
  }
  /** 点位测试那一趟：开场事实里就带动作参数（下方「说明」页要摆全） */
  const debugFacts = { ...facts, debug: PREVIEW_DEBUG_PLAN }
  const base = {
    presetName: 'A1-standard.toml',
    gcodeName: '.5926.0.gcode',
    facts,
    progress: null,
    preview: true,
    /* 假快照里那句问话算"已经推过"（界面据此不再补推一次） */
    questionEmitted: true,
  }

  /** 撞塔那两屏共用一份几何（问句里 / 失败结论里形状是同一份） */
  const relocateGeo: RelocateGeo = {
    current: [78, 91],
    candidate: [16.4, 90],
    collision: {
      kind: 'model',
      target: 'model',
      direction: '',
      requiredMoveX: 0,
      requiredMoveY: 0,
      conflictCount: 97,
      conflictPoints: [
        [74.2, 88.4],
        [75.1, 89.2],
        [73.8, 87.6],
        [76.4, 90.1],
        [74.9, 88.9],
      ],
      /* 判据框含外围结构（brim 4mm×2 + 塔身 19.58 = 27.58，与报告页 `TowerPlate` 的
         `boxAt` 同口径）—— 给小了会令 `expand=0`，塔的 brim / 斜肋外墙被压没 */
      towerBbox: { xMin: 70, xMax: 97.58, yMin: 84, yMax: 111.58 },
      modelBbox: { xMin: 40, xMax: 96, yMin: 26, yMax: 88 },
      /* 一个模型一个框（真机那趟是内核按占用格切出来的，这里给预览两件） */
      modelBoxes: [
        { xMin: 40, xMax: 96, yMin: 26, yMax: 58 },
        { xMin: 52, xMax: 90, yMin: 62, yMax: 88 },
      ],
      /* 俯视图画轮廓（真机由内核算凸包；这里演两件不规则的） */
      modelPolygons: [
        [
          [40, 26],
          [70, 22],
          [96, 30],
          [94, 58],
          [56, 58],
          [40, 44],
        ],
        [
          [52, 62],
          [72, 60],
          [90, 64],
          [90, 88],
          [52, 88],
        ],
      ],
      printable: { xMin: 0, xMax: 256, yMin: 0, yMax: 256 },
      tower: {
        outerStructure: 'brim',
        bodyMm: 19.58,
        ribWidth: 3,
        ribExtraLength: 4,
        ribFilletWall: false,
        sheathBaseExpand: 5,
      },
      forbiddenZones: [],
      adviceCode: 'E_GCODE_COLLISION_002',
      adviceText: t('mock.advice.collision'),
    },
  }

  /** 无稀疏层碰撞（2026-12-21）：独立于旧撞塔的几何与记录，只用于 `?pp=compact-*` 预览 */
  const compactFacts: CompactTowerCollisionFacts = {
    towerBbox: { xMin: 20, xMax: 54.08, yMin: 20, yMax: 54.08 },
    towerHull: [
      [17.57, 17.57],
      [56.51, 17.57],
      [56.51, 56.51],
      [17.57, 56.51],
    ],
    nozzleRing: [
      [15.67, 15.67],
      [58.41, 15.67],
      [58.41, 58.41],
      [15.67, 58.41],
    ],
    bodyRing: [
      [-11.43, -22.93],
      [84.01, -22.93],
      [84.01, 127.51],
      [-11.43, 127.51],
    ],
    rodBand: { xMin: 0, xMax: 256, yMin: 52.77, yMax: 113.61 },
    headLayers: [
      { id: 'hotend', part: 'nozzle', fromZ: 1.9, sweep: { xMin: 13.07, xMax: 61.01, yMin: 13.07, yMax: 66.01 } },
      { id: 'shroud', part: 'toolhead', fromZ: 4.0, sweep: { xMin: -11.43, xMax: 84.01, yMin: -22.93, yMax: 127.51 } },
      { id: 'body', part: 'toolhead', fromZ: 23.6, sweep: { xMin: -10.33, xMax: 82.21, yMin: -21.03, yMax: 121.21 } },
      { id: 'beam', part: 'rod', fromZ: 20, sweep: { xMin: 0, xMax: 256, yMin: 52.77, yMax: 113.61 } },
    ],
    frontProfile: [
      [0, 0],
      [34, 0],
      [40, 74],
      [52, 104],
      [64, 141],
      [80, 141],
      [92, 122],
      [104, 100],
      [110, 0],
      [256, 0],
    ],
    sideProfile: [
      [0, 0],
      [26, 0],
      [32, 58],
      [44, 96],
      [58, 141],
      [74, 141],
      [88, 112],
      [100, 82],
      [108, 0],
      [256, 0],
    ],
    towerShape: {
      outerStructure: 'rib',
      bodyMm: 19.58,
      ribWidth: 8,
      ribExtraLength: 0,
      ribFilletWall: true,
      sheathBaseExpand: 5,
    },
    printable: { xMin: 0, xMax: 256, yMin: 0, yMax: 256 },
    clearance: {
      nozzleConeRadius: 4,
      bodyRadius: 73,
      rodHeight: 20,
      rodDistance: 56.5,
      lidHeight: 256,
      nozzleHeight: 4.76,
      spiralReach: 2.434,
      zHop: 0.4,
      frontExtra: 23,
      collisionMargin: 5,
      penOffsetX: -1,
      penOffsetY: 23,
      penOffsetZ: 4,
    },
    collisionMargin: 5,
    modelRaster: {
      xMin: 26,
      yMin: 24,
      cellMm: 1,
      width: 84,
      height: 78,
      pngBase64:
        'iVBORw0KGgoAAAANSUhEUgAAAFQAAABOCAYAAAC+JjE8AAAA3klEQVR42u3auw2DMABFUTZlA2rEVEzDPEDhBoFkvjb2uZJLIuUkL0WgaSRJkiSFhnFqw6Hxni3j/xsvr92tp7a9P2Uc/LbHdzHu2iO/Uj2/ME7tGfuZ3jin3uvONXeuLdHzDaez15bqmYWxvdu7vdu7vdu7vdu7vdu7vdu7vdu7vdu7vdv7lb1/9P94sXtPdL+hy/Bc/l1MfS86U88oY3fbPR/h+R6pit30qQ5Pnjx58uTJkydPnjx58uTJkydPnjx58uTJkydPnjx58uTJkydPnjzr9pQkSZIkSc81A8W7V+83vaR9AAAAAElFTkSuQmCC',
    },
    frontRaster: {
      xMin: 34,
      yMin: 0,
      cellMm: 0.5,
      width: 153,
      height: 283,
      pngBase64:
        'iVBORw0KGgoAAAANSUhEUgAAAJkAAAEbCAYAAADJUybdAAAGHElEQVR42u3dQU7dQBCEYU78rsENss6GfY7BsbLJIkFIBHC1p2a+kqKoJBKN7e6/222PeXo6Sz9+/nq9+88TnRBjz3/9ebnBi7ON4+uTP/+48ue+ug7aN8ZOWQtF6uTL3fVSnGEYllFpr/+eF2c4hmX039dxIXZhGYZZI41cv8/Ovb76b8TYNnVytfr4jxdnZ9bJSY7hWf3MYtVe/z0vxg7q9b/RW2GZGLNuSvT7TfVSzcQCx0CNvT6WYYDjoPc49rwBy7ybLfcdjxj7zv/zuPPfi7OKOvm8Ub10D7BhXbmCQ1im12/y4gzHsEx8OU7S63ufUX47VvG19N4j7zPKa8dNn+nFsIzksuN3jjOzrYcYq66TJ9VH7zNuVCcaOIZnYzOLZywTY6dzDMvEl/NCev2PvRiTr85NHcOwy14meeoc7cIx7MIy+elcOW/Ds6z0nEyMXVYn1UN7marzcgeOiTG9vj3mONb8/+OZc+T8rXuO1D/v/8tD57CcYVhkj7n8cy6bZxZYpC+Te86n87Hg/Gp6TibOPuz31Tv1EsdKOIZlev0JL87uPf7hdyOwzPE7z/vWSfXNdwzklvO9C8ewBsvklPPeyjCswTL55Nw7xqKZ1Z1zstNiTP3yHQMc25dju/PMvhAsOyl3bnyvC8sck3vM/jqpXvkmi5zBsuZ5BZb4JotcwbId5q7YgWVyBMusvXxGtdKMrD3OzPXNMU7NCxzbi2NY4RkmhuFYK8fcT7o/0+vzze/7YxiO6fX55u9JYRiWDTEMG3wXG8Oo8hquvL5VZlKrzsaaYkz98Y7PwfGPY/21SK9f7leOMQzDMfeTtEOMqTeeWWIYtV5Pvb5nlhhGzddUH2YGi2PUfE2L3jUyGyuOMfXF3iQMW4sbDRxb5fr63blYhmM41nx93Uu6t9Tr882/HxrDcMxcn29/ZoljODY4r5DrnlliGFVd68LvUj2sqS/G1A9zfhxbmxc4ZubK37dvRC92FsOmr7l7SfeVwzMx9US9xDGquvZ6fd9TxDBqvv5mrvxEjMlkHBNjPTOotvlYOga8w8Onn1liGIYl48DMlU/PLlp7fRzr4xhRMsbUCz45H8MxGuKYXOZxjHbox+Qy/4ph1May5hgzH+uJMfWBT876cQzHpmqlXOZTc1gcwzE9P23U86sXvJ6fdphdyGVez09msLxnlhhGg3FhNmY+NhVj6gOfmvPjGI5NcEzu8sl9IziGY+nYcF9JUzGmPvCpeoljNMExucu/9foxKuSY3OUjzywxjNLx0R5jDfOn02f95hZ8+pkljlnjBMfkKp+cweKYNer5aZNaqT7wsb1JOEaDHJO7fIRlOEbpGLGvkk9/6w7HKBkjZmPWORFj6gGffGaJY9Y5VSvlKp96Zolj1qnnp416fvWAj+xNwjEa4pjc5WN7k3CMzGB5M1jCsb3jy3ysI8bUA/4j/9U4wzHrTMeLuQWf/v1cOGadExxzx0QTMaYe8Km9SThGQz2/XOVje5NwjIY5Jnf5y59Z4hgl42WX+DIfWz/G8J9P7U3CMeuc4Jjc5JMzWByzTj0/bVYr1QP+8n2WOEZplnk/kU/vs8QxGuKY3ORj+0ZwjCY4ZjZmrakYM7fg088szfitdYJjf/6Wm3zkmSWOWesUx4gGen785yNzfhyj4dmF3OQv35uEY2QGy7ezDMcozTLzMWtNxph9lXz6e4o71UkcW5djcpNPPrPEMWud6seIBnp+/OcjzyxxjIZ6frnIx+b8OEaDswu5yUf2jeAYmV2YjzXHmLkFn57z71YncayCY3KTv/Rbd3ox602zzD0lTcQY3vPJ3wGHYzRVK+Uin3pmiWM02I/JRT6ybwTHyOzCfGyTWon3fOSZpWeV1pvmmLkFn943gmPWPMUxomSM4TufnPPjGA1xTC7ysd8Bh2OUZpl3x/j0PkscowmOmY9Z81CtxHv+8r1JO9ZJHFuLY+YWfPqZJY5Z8wTH3AXRRIzhO596ZoljNNTzyz0+NufHMRrmmFzkL983gmNkdnHGnGm3+dibmYU5Px+rl2b81p3mmH2VfPpbdzhm3VMcI0rGGL7zyWeWOEZqJbXH2G/KQ4rlHQsVYQAAAABJRU5ErkJggg==',
    },
    sideRaster: {
      xMin: 26,
      yMin: 0,
      cellMm: 0.5,
      width: 165,
      height: 283,
      pngBase64:
        'iVBORw0KGgoAAAANSUhEUgAAAKUAAAEbCAYAAAC7nERrAAAGS0lEQVR42u3dQW4bMQxG4Zx4rpEbdN2N9z1GjtVVgbRNbMfxzDxJ3w9kQSALjUQ+iqTHfnlZWz9+/no7+++F6H+ffH33dznY5pP0lz9+8f+3Z/7fo+sgPrnKOiiVty9n5m9+SUUf4JMUqG0+svklTloT1Th5wUrCI6yk5537A33HjV/SA/WN/E3D5sajOImVahuspFU4iZU02xnzyXV8MpyvP7L5JU5aM53ByNdRWMkvMdLa6eAe0Ej3SPdKjPQMNNR5frPPuPFLulHfyN+0NCexkiarbbASI9OcxEo+6Zlop7z9OlP+5pd44tnoyZy8zMhKPokjnpGefJfESsIQz0k7n9MT5zAbn1TbTJ6/5XCcTHESK8fxxwXYiJWL3/mfPK/GSj7p2ens+maVfC1/44Q9oEcZecFKwgj7QFd7QFhJ2GA/6OAz2GFOvfHJJfL2yvn6L5tfzp+ndpq9YOX8PaBXrPT74Kvc5UfkJFaqL+0R/VPfyNfyNwbYJ1Lb6AuJfftF3+EkNrpXinn7Rift7QHzlo1PTpW35Wf5e7n8MxMnsVJtg5U4iZNYaS/to71U28jf4tte0q09xDqsFNf2lK7eJbEOK8W0PaXY3h303szGL4ftAcm38vfSnDz4MztYOW4PCNuw0l0SJ8l+2ecx8rZ8691GsWu/6XoPCNvUOmLWntPHd0ksw0oxa98pui8nvFO42X+1DVtfCCf7rOSTn3ISu9Q6GImTWGkvnMV49Y18Kn+LS3Ieaht9IXFJzsQ90r1SPJKzmfC5T34/ZnM2jWeWL+VvcYiTWHmzvsEmfSHxF2UVVnpOclaf9CXlS/lb7JHz+rgHhEX6QmKOnNvtuyQWjWO/iTVyfms/U+idmM35HZ635UN9ITGGk1h5vQeEPWod8TUYn7DSM9CaPin/qXXEFTnTq4zEGrWOeCJnex8nsQYrxRE54wHXG30PZnPGu+Zt+W5CGydx0hmrbdh32W8YiZPOWc1NU9zPvJsof4sdct731zdYMrE9gk9iJE5GGYklviNDzJAzn8Afqz3AUXqTI/mkfOYza+IFJ537TUZih565WMFJ56/epvD5m9uwiz6JFDgZ5iR2rGnjJOHkbUZihZm3+CCc1Je0vrgfqG3Ytdw98HcYbdY2pz/4/C67xMrBv38QJyf0CfU2FX1SvmL/sc/2SYykml+obdi1mTdOUskvvAfGrs28MZKqnNSX1J8s+Id3E9m137yb4Df2cHJCTmIDuzTzxklrLPmIepuqPik/sSvveeMklfxEbcOuzbwxksKcxAL26TNvjKSaz8zgkwP9duHGJx/qAclP7FPzN05aZ5GTYp99r+0+OR9/ZmDlnj6j5qaiT8pH7NLMGyepmrvFPrsy88ZJqvmOPhD7EXtvnxTxVOPkJPujPzlf7paf2ImZN05aa8l39IHYtfe8Z6pvcHIuThKVfFL+YZdm3jhJNR/SB2LXfgcCJynOSbHPPv3zQThJRU7qTVpvxYfezXDkH3Zi5m2GY71FTop1dmnmjZPWW71PElV8yXeXs2v5GyepyEmxzi7NvHGSSpzUB2LXZt4YSUVOTrYn+pOT+KT8w67MvHHSeqM1jlhnZ3rmOGnNNVaqu6nok/INu5S/cZJKnNQHYte+EwMjqchJsc0uzbxxkqr3Sf1Ja47lbvmGnZl546Q111jp87zsGitx0pqLnFQlUsUn/fYIey/7uz5JVOKk2GaXZt44SfH7pNhmnz7zxkmqclJv0rorfum3R9h72o/6JE5ad4WT+kDs2sx71voGJ8fmpMqQij4pv7Ar73njJIVrHLHMTsy8cZKinBTL7MzvQOAk1VipP2ndJZ/UB2LXPrM2c97GyXE5KXbZR9hfzd04ae21+yRRLHfLL+zMzBsnKVzjiGV2YuaNk1Rjpe/3Y5dm3hhJNU7qTVp/0SflE3Zp5o2T1l/N3WKXXXnPGyetX41DdFeNI5+wMzNvnKQSK/WB2LXfgcBIKnJSH4hd+nwQTlKVk/qT1h+rceQTdmbmjZPWH+ek2GWfPvPGSetX4xB97oN6k+xa/sZIKnJSrLJLM2+cpDgnxS779Jk3TlK17taftP5Y7pY/2JmZN05af7jGEavs0+x3vrhEfYOT47BSzU1Fn5Q/2KWZN06S3E103Sd/AwXsUuxJ90ggAAAAAElFTkSuQmCC',
    },
    modelOutlines: [
      [
        [36, 34],
        [70, 34],
        [70, 50],
        [100, 30],
        [108, 70],
        [84, 100],
        [40, 96],
      ],
      [
        [59, 39],
        [73, 38],
        [74, 56],
        [60, 57],
      ],
    ],
    modelBoxes: [
      { xMin: 36, xMax: 108, yMin: 30, yMax: 100 },
      { xMin: 59, xMax: 74, yMin: 38, yMax: 57 },
    ],
    worst: {
      part: 'toolhead',
      layerIndex: 653,
      layerZ: 139.4,
      towerZ: 36.1,
      allowedRise: 4.0,
      maxRise: 103.3,
      excess: 99.3,
      cellCount: 14,
    },
    offenders: [
      {
        part: 'toolhead',
        layerIndex: 653,
        layerZ: 139.4,
        towerZ: 36.1,
        allowedRise: 4.0,
        maxRise: 103.3,
        excess: 99.3,
        cellCount: 14,
        outline: [
          [59, 39],
          [73, 38],
          [74, 56],
          [60, 57],
        ],
      },
    ],
    modelPolygons: [
      [
        [36, 34],
        [100, 30],
        [108, 70],
        [84, 100],
        [40, 96],
      ],
      [
        [59, 39],
        [73, 38],
        [74, 56],
        [60, 57],
      ],
    ],
    conflictPoints: [
      [60.5, 40.5],
      [62.5, 45.5],
      [64.5, 50.5],
      [60.5, 52.5],
    ],
    totalLayers: 705,
    modelMaxZ: 141,
    compactedTopZ: 36.1,
    layers: [
      { layerIndex: 300, layerZ: 60, towerZ: 18.2, towerTopZ: 18.4, modelTopZ: 60, collided: false, maxRise: 41.6 },
      { layerIndex: 653, layerZ: 139.4, towerZ: 36.1, towerTopZ: 36.3, modelTopZ: 139.4, collided: true, part: 'toolhead', allowedRise: 4.0, maxRise: 103.3 },
    ],
  }
  const compactRecord: CompactTowerRecord = {
    enabled: true,
    applied: true,
    skipReason: null,
    layersTotal: 705,
    layersRetained: 180,
    layersSkipped: 524,
    firstLayerZ: 0.2,
    compactedTopZ: 36.1,
    layers: compactFacts.layers,
    collision: compactFacts,
    relocation: null,
  }
  /** 超时未选（真机常见）：搜到了安全候选，但用户没选 ⇒ 失败屏要显示候选与红色超时原因 */
  const compactFailRecord: CompactTowerRecord = {
    ...compactRecord,
    relocation: {
      choice: 'timeout',
      from: [20, 20],
      to: null,
      movedMm: 0,
      verified: null,
      before: compactFacts,
      candidate: [180, 180],
    },
  }
  /** 板上确实没有安全塔位（与超时区分）：candidate 为 null */
  const compactUnavailableRecord: CompactTowerRecord = {
    ...compactRecord,
    relocation: {
      choice: 'unavailable',
      from: [20, 20],
      to: null,
      movedMm: 0,
      verified: null,
      before: compactFacts,
      candidate: null,
    },
  }
  /** 无稀疏层已自动挪塔（2026-12-22）：统一事务记录 + 挪后干净事实，供双图与说明页预览 */
  const compactMovedFacts = shiftedCompactFacts(compactFacts, 160, 160)
  const compactBeforeTxnCollision = {
    mode: 'compact',
    compact: compactFacts,
    legacy: null,
    candidate: [180, 180] as [number, number],
    current: [20, 20] as [number, number],
    towerHeight: 36.1,
    conflictCount: 14,
  }
  const compactMovedTxn: TowerTxnRecord = {
    enabled: true,
    applied: true,
    compression: true,
    skipReason: null,
    layersTotal: 705,
    layersRetained: 180,
    layersSkipped: 524,
    skippedTowerLayers: 0,
    firstLayerZ: 0.2,
    compactedTopZ: 36.1,
    layers: compactFacts.layers,
    collision: compactBeforeTxnCollision,
    relocation: {
      choice: 'auto',
      from: [20, 20],
      to: [180, 180],
      movedMm: Math.hypot(160, 160),
      verified: true,
      before: compactBeforeTxnCollision,
    },
    finalFacts: compactMovedFacts,
    finalCollision: null,
    verified: true,
  }

  /** 一份成功的结论（各屏只在 `result` / `warnings` 上不同） */
  const okFinished = (
    result: PostProcessResult,
    extra: Partial<PostProcessFinished> = {},
  ): PostProcessFinished => ({
    ok: true,
    cancelled: false,
    message: t('mock.ask.done'),
    code: null,
    stage: null,
    exitCode: 0,
    elapsedMs: 11_840,
    output: null,
    warnings: [],
    result,
    ...extra,
  })

  /** 一份没成的结论（失败 / 取消共用；`ok` 恒假） */
  const failedFinished = (
    message: string,
    code: string | null,
    extra: Partial<PostProcessFinished> = {},
  ): PostProcessFinished => ({
    ok: false,
    cancelled: false,
    message,
    code,
    stage: 'pass1',
    exitCode: 1,
    elapsedMs: 4_210,
    output: null,
    warnings: [],
    result: null,
    ...extra,
  })

  if (which === 'run') {
    return {
      ...base,
      question: null,
      finished: null,
      progress: { step: 'pass1', fractionInStep: 0.42, message: '' },
    }
  }

  if (which === 'result') {
    return {
      ...base,
      question: null,
      finished: {
        ok: true,
        cancelled: false,
        message: t('mock.ask.done'),
        code: null,
        stage: null,
        exitCode: 0,
        elapsedMs: 11_840,
        output: null,
        warnings: [],
        result: { penX: -1, penY: 18.6, penZ: 3.8, glueSpeed: 70, filamentTotalGrams: 12.61 },
      },
    }
  }

  /*
   * **调试那一趟**的结果屏：`result.debug` 有值 ⇒ 左下角那颗钮在「信息 / 说明」之间翻
   * （默认信息）；涂胶速度 / 时间 / 胶总长摆「—」。
   */
  if (which === 'debug') {
    return {
      ...base,
      facts: debugFacts,
      question: null,
      finished: {
        ok: true,
        cancelled: false,
        message: t('mock.ask.done'),
        code: null,
        stage: null,
        exitCode: 0,
        elapsedMs: 29_480,
        output: null,
        warnings: [],
        result: {
          penX: -0.9,
          penY: 23,
          penZ: 4,
          glueSpeed: 70,
          debug: PREVIEW_DEBUG_PLAN,
        },
      },
    }
  }

  /*
   * 带警告的结果屏（2026-11-08）：警告住在**上面那张 hero 卡**里，框身里不再另起一块。
   * 这一屏就是探针拿来量"多了一页警告，框还是一样高"的那一屏
   * （`?pp=warn`；钮在左下角，警告 ↔ 信息）。
   */
  if (which === 'warn') {
    return {
      ...base,
      question: null,
      finished: {
        ok: true,
        cancelled: false,
        message: t('mock.ask.done'),
        code: null,
        stage: null,
        exitCode: 0,
        elapsedMs: 11_840,
        output: null,
        warnings: [
          /* 与内核那一条**逐字一致**（`messages.toml` 的 `postproc.scarf_joint_seam`）：
             这一屏就是量"那句话在这张卡里放不放得下"的，抄短了等于没量。
             四本字典里都要同步（真机上这句由内核按语言给，这里只是浏览器里没有后端）。 */
          t('mock.warn.scarf'),
        ],
        result: { penX: -1, penY: 18.6, penZ: 3.8, glueSpeed: 70 },
      },
    }
  }

  /*
   * **开了热床预涂胶**那一屏：结果屏默认落在警告页，卡片说"本次打印已开启热床预涂胶"。
   * 真机上这一格由钩子按那一趟的 IR 给（`ResultFacts::bed_glue`），这里只是浏览器里的样张。
   */
  if (which === 'glue') {
    return {
      ...base,
      question: null,
      finished: {
        ok: true,
        cancelled: false,
        message: t('mock.ask.done'),
        code: null,
        stage: null,
        exitCode: 0,
        elapsedMs: 11_840,
        output: null,
        warnings: [],
        result: { penX: -1, penY: 18.6, penZ: 3.8, glueSpeed: 70, bedGlue: true },
      },
    }
  }

  /*
   * **可变层高**那一屏（2026-11-08）：`result.layerHeightMin/Max` 两头不一样 ⇒
   * 「层高」那一格摆 `0.08 – 0.28 mm`；固定层高那几屏（`?pp=result` 等）不给这两格，
   * 摆的就是标称的 `0.20 mm`。真机上这两个数由 pass1 数 `; Z_HEIGHT:` 量出来。
   */
  if (which === 'vh') {
    return {
      ...base,
      question: null,
      finished: {
        ok: true,
        cancelled: false,
        message: t('mock.ask.done'),
        code: null,
        stage: null,
        exitCode: 0,
        elapsedMs: 11_840,
        output: null,
        warnings: [],
        result: {
          penX: -1,
          penY: 18.6,
          penZ: 3.8,
          glueSpeed: 70,
          layerHeightMin: 0.08,
          layerHeightMax: 0.28,
        },
      },
    }
  }

  if (which === 'mismatch') {
    return {
      ...base,
      finished: null,
      question: {
        questionKind: 'machine-mismatch',
        text: t('mock.ask.mismatch'),
        deadlineUnixMs: Date.now() + 110_000,
        choices: [],
      },
    }
  }

  if (which === 'material-mixed' || which === 'material-raft') {
    const danger = which === 'material-raft'
    return {
      ...base,
      facts: {
        ...facts,
        materialFacts: danger ? raftFacts : mixedFacts,
        filamentType: 'PLA',
      },
      finished: null,
      question: {
        questionKind: 'material-notice',
        text: t('mock.ask.material'),
        deadlineUnixMs: Date.now() + 110_000,
        choices: [
          { id: 'stop', label: t('postproc.choice.stop'), accent: false },
          { id: 'force-print', label: t('postproc.choice.keep'), accent: true },
        ],
      },
    }
  }

  if (which === 'support-layers-one' || which === 'support-settings-warn') {
    const danger = which === 'support-layers-one'
    const supportFacts: SupportSettingsFacts = danger
      ? {
          supportsEnabled: true,
          interfaceTopLayers: 0,
          topZDistance: 0,
          interfaceSpacing: 0,
          contactRegionOnly: true,
          notice: 'Danger',
        }
      : {
          supportsEnabled: true,
          interfaceTopLayers: 2,
          topZDistance: 0.2,
          interfaceSpacing: 0.5,
          contactRegionOnly: true,
          notice: 'Warn',
        }
    return {
      ...base,
      facts: { ...facts, supportSettings: supportFacts },
      finished: null,
      question: {
        questionKind: 'support-notice',
        text: t('mock.ask.support'),
        deadlineUnixMs: Date.now() + 110_000,
        choices: [
          { id: 'stop', label: t('postproc.choice.stop'), accent: false },
          { id: 'force-print', label: t('postproc.choice.keep'), accent: true },
        ],
      },
    }
  }

  if (which === 'calib') {
    return {
      ...base,
      finished: null,
      question: {
        questionKind: 'calibration-mode',
        text: t('mock.ask.calib'),
        deadlineUnixMs: Date.now() + 110_000,
        choices: [
          { id: 'print', label: t('mock.choice.print'), accent: true },
          { id: 'direct', label: t('mock.choice.direct'), accent: false },
        ],
      },
    }
  }

  if (which === 'debug-ask') {
    return {
      ...base,
      facts: debugFacts,
      finished: null,
      question: {
        questionKind: 'debug-plan',
        text: t('mock.ask.debug'),
        deadlineUnixMs: Date.now() + 110_000,
        choices: [],
      },
    }
  }

  if (which === 'relocate-done') {
    return {
      ...base,
      question: null,
      finished: okFinished(
        { penX: -1, penY: 18.6, penZ: 3.8, glueSpeed: 70 },
        {
          relocation: {
            choice: 'relocate',
            from: [20, 20],
            to: [18.2, 50.9],
            movedMm: 31,
            beforeConflictCount: 97,
            afterConflictCount: 0,
            verified: true,
            towerHeightMm: 60,
            before: relocateGeo.collision,
          },
        },
      ),
    }
  }

  /*
   * **挪了塔、但复检仍然撞**（`W_COLLISION_RELOCATE_001`）：`ok=false` + 有挪塔记录 ——
   * 说明页那句必须说"仍然有冲突"，不能再写"无冲突，已继续处理"。
   */
  if (which === 'relocate-fail') {
    return {
      ...base,
      question: null,
      finished: failedFinished(t('mock.pp.relocateFail'), 'W_COLLISION_RELOCATE_001', {
        geo: relocateGeo,
        relocation: {
          choice: 'relocate',
          from: [20, 20],
          to: [42.7, 50.9],
          movedMm: 38.4,
          beforeConflictCount: 97,
          afterConflictCount: 3,
          verified: false,
          towerHeightMm: 60,
          before: relocateGeo.collision,
        },
      }),
    }
  }

  if (which === 'fail') {
    return {
      ...base,
      question: null,
      finished: failedFinished(t('mock.pp.fail'), 'E_GCODE_BOUNDARY_001'),
    }
  }

  if (which === 'boundary-fail') {
    const boundary: ReportBoundary = {
      limit: { xMin: 0, xMax: 180, yMin: 0, yMax: 180 },
      pen: [-0.4, 0.4],
      pieces: [
        {
          bbox: { xMin: 168, xMax: 186, yMin: 120, yMax: 140 },
          polygon: [[168, 120], [186, 120], [186, 140], [168, 140]],
          shift: [-6.8, 0],
        },
        {
          bbox: { xMin: 150, xMax: 170, yMin: 80, yMax: 100 },
          polygon: [[150, 80], [170, 80], [170, 100], [150, 100]],
          shift: [0, -11],
        },
      ],
    }
    return {
      ...base,
      question: null,
      finished: failedFinished(t('mock.pp.boundary'), 'E_GCODE_BOUNDARY_001', { boundary }),
    }
  }

  if (which === 'calib-not-model') {
    return {
      ...base,
      finished: null,
      question: {
        questionKind: 'calibration-not-a-model',
        text: t('mock.ask.calibNotModel'),
        deadlineUnixMs: Date.now() + 110_000,
        choices: [
          { id: 'force-print', label: t('mock.choice.forcePrint'), accent: true },
        ],
      },
    }
  }

  if (which === 'ask-error') {
    return {
      ...base,
      finished: null,
      question: {
        questionKind: 'calibration-mode',
        text: t('mock.ask.calib'),
        deadlineUnixMs: Date.now() + 110_000,
        choices: [
          { id: 'print', label: t('mock.choice.print'), accent: true },
          { id: 'direct', label: t('mock.choice.direct'), accent: false },
        ],
      },
    }
  }

  if (which === 'fail-warn') {
    return {
      ...base,
      question: null,
      finished: failedFinished(t('mock.pp.failWarn'), 'E_GCODE_BOUNDARY_001', {
        warnings: [t('mock.warn.scarf')],
      }),
    }
  }

  if (which === 'warn-multi') {
    return {
      ...base,
      question: null,
      finished: okFinished(
        { penX: -1, penY: 18.6, penZ: 3.8, glueSpeed: 70 },
        { warnings: [t('mock.warn.scarf'), t('mock.warn.second')] },
      ),
    }
  }

  if (which === 'debug-custom') {
    const customPlan: DebugPlan = {
      ...PREVIEW_DEBUG_PLAN,
      custom_gcode: 'G1 X20 Y0\nG1 Z5\nG1 X267 Y276',
    }
    return {
      ...base,
      facts: { ...debugFacts, debug: customPlan },
      question: null,
      finished: okFinished({
        penX: -1, penY: 18.6, penZ: 3.8, glueSpeed: 70, debug: customPlan,
      }),
    }
  }

  if (which === 'calib-unknown') {
    return {
      ...base,
      question: null,
      finished: failedFinished(t('mock.pp.calibUnknown'), 'E_CALIB_UNRECOGNIZED_001'),
    }
  }

  if (which === 'relocate-warn') {
    return {
      ...base,
      question: null,
      finished: okFinished(
        { penX: -1, penY: 18.6, penZ: 3.8, glueSpeed: 70 },
        {
          geo: relocateGeo,
          relocation: {
            choice: 'relocate',
            from: [20, 20],
            to: [18.2, 50.9],
            movedMm: 31,
            beforeConflictCount: 97,
            afterConflictCount: 0,
            verified: true,
            towerHeightMm: 60,
            before: relocateGeo.collision,
          },
          warnings: [t('mock.warn.scarf')],
        },
      ),
    }
  }

  if (which === 'replay') {
    return {
      ...base,
      preview: false,
      replay: true,
      question: null,
      finished: okFinished({ penX: -1, penY: 18.6, penZ: 3.8, glueSpeed: 70 }),
    }
  }

  /* 校准件较旧：这一趟处理成功，但命中的是本机历史 / 出厂旧档表，
   * 信息页默认，点左下角「说明」看纯文字提示（与真钩子 calibTableNotice 同形）。 */
  if (which === 'calib-old') {
    return {
      ...base,
      question: null,
      finished: okFinished(
        { penX: -0.9, penY: 23.0, penZ: 3.6, glueSpeed: 50 },
        {
          calibTableNotice: {
            isLatest: false,
            matchedSha256: 'da8b14e72f2377c58e404e1de623d87c13f2bcb93dc4e26862201bb00da7156c',
            matchedDateLabel: '2026-12-24 18:21:47',
          },
        },
      ),
    }
  }

  if (which === 'stop') {
    return {
      ...base,
      question: null,
      finished: failedFinished(t('mock.report.stopped'), null, { cancelled: true }),
    }
  }

  if (which === 'collision') {
    return {
      ...base,
      question: null,
      finished: failedFinished(t('mock.pp.collision'), 'E_GCODE_COLLISION_001', {
        geo: relocateGeo,
      }),
    }
  }

  /* 无稀疏层（2026-12-21）：独立问句类型与独立图示，不与旧撞塔混 */
  if (which === 'compact-ask') {
    return {
      ...base,
      finished: null,
      question: {
        questionKind: 'no-sparse-tower',
        text: t('mock.ask.compact'),
        deadlineUnixMs: Date.now() + 110_000,
        choices: [
          {
            id: 'relocate',
            label: t('mock.ask.relocate'),
            hint: t('mock.ask.relocateHint'),
            accent: true,
          },
          {
            id: 'model',
            label: t('mock.ask.stopModel'),
            hint: t('mock.ask.stopModelHint'),
            accent: false,
          },
        ],
        compact: { collision: compactFacts, candidate: [180, 180], current: [20, 20] },
      },
    }
  }
  if (which === 'compact-fail') {
    return {
      ...base,
      question: null,
      finished: failedFinished(
        '等待选择塔位超时，未调整擦料塔位置：已停止本趟处理（详见报告页图示）',
        'W_NO_SPARSE_TOWER_004',
        { noSparseTower: compactFailRecord },
      ),
    }
  }
  if (which === 'compact-unavailable') {
    return {
      ...base,
      question: null,
      finished: failedFinished(
        '无稀疏层压缩后的擦料塔撞了模型，且板上找不到安全的新塔位：已停止（详见报告页图示）',
        'W_NO_SPARSE_TOWER_002',
        { noSparseTower: compactUnavailableRecord },
      ),
    }
  }
  if (which === 'compact-moved') {
    return {
      ...base,
      question: null,
      finished: okFinished(
        { penX: -1, penY: 18.6, penZ: 3.8, glueSpeed: 70 },
        { towerTxn: compactMovedTxn },
      ),
    }
  }

  /* 剩下的都是"撞塔那一问"（清单里没登记的名字也落到这一屏） */
  return {
    ...base,
    finished: null,
    question: {
      questionKind: 'tower-relocation',
      text: t('mock.ask.tower'),
      deadlineUnixMs: Date.now() + 110_000,
      choices: [
        {
          id: 'relocate',
          label: t('mock.ask.relocate'),
          hint: t('mock.ask.relocateHint'),
          accent: true,
        },
        {
          id: 'model',
          label: t('mock.ask.stopModel'),
          hint: t('mock.ask.stopModelHint'),
          accent: false,
        },
      ],
      geo: relocateGeo,
    },
  }
}

/**
 * 调参台用：不刷新页面换一个预览场景。
 * 事件按开场的顺序重放一遍，`usePostProcessRun` 会把它当成新的一趟顶掉旧的。
 */
export function switchPpScene(raw: string): void {
  if (!import.meta.env.DEV) return
  const which = resolvePpScene(raw)
  if (which === null) return
  const run = devPostProcessRun(which)
  if (run === null) return
  previewRun = run
  previewEmit(POSTPROCESS_STARTED, {
    presetName: run.presetName,
    gcodeName: run.gcodeName,
    preview: run.preview,
  })
  if (run.facts !== null) previewEmit(POSTPROCESS_FACTS, run.facts)
  if (run.progress !== null) previewEmit(POSTPROCESS_PROGRESS, run.progress)
  if (run.question !== null) previewEmit(POSTPROCESS_QUESTION, run.question)
  if (run.finished !== null) previewEmit(POSTPROCESS_FINISHED, run.finished)
}

import type {
  ActiveOrigin,
  ActivePreset,
  ArchivedFile,
  AssetState,
  Axes,
  BasedOnFacts,
  CalibModel,
  DebugPlan,
  MkpApi,
  CloudVersion,
  DownloadOutcome,
  DownloadReceipt,
  DownloadTick,
  LocalePref,
  OnDiskFile,
  ParamDecision,
  ParamDecisionKind,
  ParamEdit,
  ParamSyncEntry,
  PresetParamSync,
  PresetParamValues,
  PresetHistory,
  PersonalParamLayout,
  ParamUsageStats,
  PresetSource,
  PinPref,
  PostProcessFinished,
  PostProcessProgress,
  PostProcessResult,
  PostProcessRun,
  PostprocPrefsWire,
  RelocateGeo,
  ResolvedPostprocPrefs,
  ThemePref,
  LocalPresetFile,
  UpdateCandidate,
  UpdateInfo,
  UpdateResult,
  UpdateState,
} from './contract'
import {
  allMachines,
  allPlates,
  allPresetFiles,
  catalogRegistry,
  copyToSlicerIn,
  localFileIds,
  menuEntries,
  MOCK_GUIDE_ASSETS,
  MOCK_TUTORIALS,
  mockCatalogFiles,
  mockGuideSha,
  paramMeta,
  reportDetail,
  reportExportPaths,
  reportExportPlan,
  reportSummaries,
  resolveParams,
  resolveVersionFiles,
  removeSlicerCopiesIn,
  slicerCopied,
  slicerPlacements,
  slicerPresetText,
} from './mockServer'

/**
 * mock 实现：同一套契约，浏览器预览时由它作答。
 *
 * **这个文件是接线处，不是数据层。** 真机上换的是 `src/api/bridge.ts`（Rust 侧注入的那一份），
 * 页面一行不动 —— 所以业务假数据不散在页面或 `src/app/constants/` 里。
 * 界面结构数据（页签、品牌/机型/版本三级选项）是另一回事，那些属于应用本身，在 `src/app/constants/`。
 *
 * 数据分两处，别混：
 *
 * - **本文件里**：校准页那几个方法（校准板清单、三轴偏移）用的那几份手写常量。
 * - **`src/api/mockServer/`**：预设页 / 参数页要读的那十二个方法，
 *   由 `data/*.json` 的六份上游快照解析而来。那一整个目录是搬过来的假后端，
 *   真机上由 Rust 侧接管，`mockServer/` 整个不再被引用。
 *
 * 刻意**不加延迟**。真实情况是「连接慢、下载快」，而这里连接这一步根本不存在 ——
 * 凭空塞一个 300ms 只会让每次选机型都闪一下骨架屏，那是假的慢，不是真的慢。
 * 保留 async 只为形状一致：调用方必须按"这是个 Promise"来写，将来换成 IPC 才不用改。
 */

/*
 * **v023 那份「按打印件版本索引的预设」夹具（`presetIndex`）随 `getPreset` 一起删了**
 * （2026-10-02 清扫）：三份全是 A1 mini 的、键来自已被替换掉的旧常量表；客户端换成
 * 文件体系之后页面就不再调它（见 `src/app/calib/usePreset.ts` 文件头），只剩这条死契约
 * 在引用。这里保留一笔记录，不再留夹具 —— 留一份没人读的假数据，下一次盘点又要猜它能不能删。
 */

/**
 * 校准板清单。
 *
 * 契约里没有对应的"预设目录"方法，而旧版校准页的预设下拉需要一份候选表 ——
 * 那时候这里以同步常量的形式导出过 `presetCatalog`。新版（A40）的预设候选走
 * `getPresetFiles()` / `getMachines()`，所以那份常量已经退场（见 `presetIndex` 上面那段）。
 */
const calibModels: CalibModel[] = [
  {
    /* `combined` 是「模型版本」下拉的默认档（`DEFAULT_VERSION_ID`）—— 少了它，
     * 浏览器预览里那个框永远查不到缓存，只能停在「正在检查缓存…」 */
    id: 'combined',
    name: 'Z / XY 校准（多合一）',
    desc: '一块文件装下 Z、XY 与 EASE 校准板；切哪一盘就按那一盘校准',
    fileName: 'Calibration_Combined.3mf',
    size: '491 KB',
    ready: true,
    cachedSize: 503485,
    cachedSha256: '490d588cb96d60d1dc32410b00e08bd3d7fb0902893db43cc6d9be0e9ad51805',
    cloudSize: 503485,
    cloudSha256: '490d588cb96d60d1dc32410b00e08bd3d7fb0902893db43cc6d9be0e9ad51805',
    cacheState: 'same',
  },
  {
    id: 'z',
    name: 'Z 轴校准',
    desc: '校准喷嘴高度与第一层，先打这个',
    fileName: 'ZOffset_Calibration.3mf',
    size: '284 KB',
    ready: true,
    cachedSize: 290816,
    cachedSha256: null,
    cloudSize: 290816,
    cloudSha256: null,
    cacheState: 'same',
  },
  {
    id: 'z-ext',
    name: 'Z 轴校准（加长版）',
    desc: '打印区加长 3mm 的那一版，校准流程与旧版完全一样',
    fileName: 'ZOffset_Calibration_ext.3mf',
    size: '284 KB',
    ready: true,
    cachedSize: 160242,
    cachedSha256: null,
    cloudSize: 160242,
    cloudSha256: null,
    cacheState: 'same',
  },
  {
    id: 'xy',
    name: 'XY 校准',
    desc: '校准平面内的偏移，Z 轴之后打',
    fileName: 'Precise_Calibration.3mf',
    size: '377 KB',
    ready: true,
    cachedSize: 386048,
    cachedSha256: null,
    cloudSize: 386048,
    cloudSha256: null,
    cacheState: 'same',
  },
  {
    id: 'xy-ext',
    name: 'XY 校准（加长版）',
    desc: '板子右侧 / 上侧各多 5mm 留白的那一版，校准流程与旧版完全一样',
    fileName: 'Precise_Calibration_ext.3mf',
    size: '178 KB',
    ready: true,
    cachedSize: 182272,
    cachedSha256: null,
    cloudSize: 182272,
    cloudSha256: null,
    cacheState: 'same',
  },
  {
    id: 'test-models',
    name: '支撑测试',
    desc: '校准完打这个看支撑效果',
    fileName: 'MKP_support_test_models.3mf',
    size: '3.2 MB',
    ready: true,
    cachedSize: 2975059,
    cachedSha256: null,
    cloudSize: 2975059,
    cloudSha256: null,
    cacheState: 'same',
  },
]

/** 真机用户根里那一格的相对前缀（后端 `runtime::local` 的 `LOCAL_DIR` 同一个值） */
const LOCAL_PREFIX = 'presets-local/'

/**
 * 浏览器演示用的使用中指针（内存态，刷新即还原；真数据在 Rust 侧 run/ 状态文件里）。
 *
 * ★★ 2026-10-14（作者）：**初值必须是 `null`** —— 它只能由真实的「使用 / 应用」动作改。
 *
 * 原来这里写死指向某一份，后果有两条，都是"演示不像真机"：
 *   ① 用户点别的份之前，"在用"已经在某一份上了 —— 而真机首次打开是**没有**在用的；
 *   ② 探针复现路径不稳定（上一轮探针反复翻车就是这个：`mockActive` 被前面的动作改过，
 *      下一次跑就落在别的状态上）。**初值 null ⇒ 每次启动都是同一个起点**。
 */
let mockActive: ActivePreset | null = null

/** 浏览器演示用的数据源覆盖（内存态，刷新即还原；真数据在 Rust 侧 run/preset-source.json） */
let mockSource: PresetSource | null = null

/*
 * 浏览器演示用的主题档（**内存态，刷新即还原**；真数据在 Rust 侧 run/app-state.json）。
 * `null` = 还没选过 ⇒ 界面按"跟随系统"——与真机同一个口径，别在这里另立一套默认。
 */
let mockTheme: ThemePref | null = null

/*
 * 浏览器演示用的自动清理开关（**内存态，刷新即还原**；真数据在 Rust 侧 run/app-state.json）。
 * 演示里给"开着"——与真机同一个出厂默认（没选过 = 开），别在这里另立一套。
 */
let mockAutoClean = true
/** 自动检查软件更新（2026-11-05）：出厂 = 开，与真机 app_state 同一档 */
let mockAutoCheckUpdate = true
let mockOnline = true
/** 更新渠道（2026-11-20）：没选过 = 正式版，与真机 app_state 同一档 */
let mockUpdateChannel = 'stable'

/** 后处理偏好（2026-10-17）：内存镜像，形状就是盘上那一格 */
let mockPostproc: PostprocPrefsWire = {}

/*
 * 「复制出来的也跟着云端更新」那一档（2026-10-20）：内存镜像，出厂 = 关
 * （真数据在 Rust 侧 `run/app-state.json` 的 `presets.copiesFollowCloud`）。
 */
let mockCopiesFollowCloud = false

/*
 * 「使用之后自动复制后处理脚本」那一档（2026-11-01）：内存镜像，出厂 = 开
 * （真数据在 Rust 侧 `run/app-state.json` 的 `presets.autoCopyScript`，
 * 出厂值来自 `presets/client-defaults.toml` 的 `[Client]` 段）。
 */
let mockAutoCopyScript = true

/*
 * 「下载之后自动设为使用中」那一档（2026-11-18）：内存镜像，出厂 = 开
 * （真数据在 Rust 侧 `run/app-state.json` 的 `presets.autoUseAfterDownload`）。
 */
let mockAutoUseAfterDownload = true

/*
 * **出处账**（2026-10-20）：真机那一本在用户根 `provenance.json`（`runtime::provenance`），
 * 这里用内存里的一个集合代替 —— 只记"哪几份是复制出来的"（`kind: copy` 的 `to` 那一头）。
 * 演示也要能看出"复制件不认云端"，否则浏览器里看到的样子与真机不同。
 */
const mockCopyTargets = new Set<string>()

/*
 * 浏览器演示用的窗口两格（**内存态，刷新即还原**；真数据在 Rust 侧 run/app-state.json）。
 * 与真机同一个出厂默认：不置顶、不在窄窗。
 *
 * ★ 真窗口那半（`set_always_on_top` / `set_size` / `set_position`）在浏览器里**空转**——
 *   没有窗口可摆。但这两格照常记账：探针要验"点两下文字换了、盒子没变宽"。
 */
let mockPin: PinPref = 'page'
let mockCompact = false
/* 界面语言（2026-10-25）：`null` = 还没选过 ⇒ 跟随系统，与真后端同一个出厂档 */
let mockLocale: LocalePref | null = null
/* 进小窗之前用户自己选的那一档（退出时还原）—— 与 Rust 侧 `pinBeforeCompact` 同一格 */
let mockPinBeforeCompact: PinPref | null = null

/*
 * 浏览器里的「用户目录」：**内存态**（刷新还原）—— 与 `mockActive` 同一套做法。
 *
 * 为什么让它在内存里真的能走通：编辑那条链（改 → 临时文件 → 另存）是这一层最需要被看见的
 * 东西；只抛"未实现"的话，浏览器里连编辑器长什么样、保存之后表格怎么变都验不了。
 * 真机上它是 `<appDataDir>/user/presets-local/`，盘就是底账。
 */
/*
 * 「版本来源」那几格（2026-10-27）：浏览器里没有真源，也没有账本 —— **一律未知**。
 * 照实留空，不在演示数据里编一个 `github#…` 出来（那会让人以为判据在跑）。
 */
const MOCK_FACTS: BasedOnFacts = {
  sourceKind: null,
  sourceRef: null,
  sourceRelease: null,
  sourceVersionAt: null,
  sourceSha256: null,
  downloadSha256: null,
  cloudSource: null,
  cloudPublishedAt: null,
  cloudSha256: null,
  /* 发布线 / 序号：演示数据里也没有真目录身份 —— 照样留空（老目录那种"说不清"） */
  sourceCatalog: null,
  sourceTag: null,
  sourceReleaseVersion: null,
  cloudCatalog: null,
  cloudTag: null,
  identityKind: null,
  devRev: null,
  publishedAt: null,
  needsDevIdentityRebind: false,
  unverifiedReason: null,
}

/** 演示里那一版云端原文的摘要（这一档没更新过 ⇒ 下载那一刻与来源那一版同值） */
const MOCK_DOWNLOAD_SHA = 'a2'.padEnd(64, '0')

/** 演示里的"从 main 下载"那一档：源身份 + 对应版本的发布时间都定格在下载那一刻 */
const MOCK_DOWNLOAD_FACTS: BasedOnFacts = {
  ...MOCK_FACTS,
  sourceKind: 'download',
  sourceRef: 'github#MuCoreBenC/MKPSupportEase@main',
  sourceVersionAt: '2026-10-15T05:46:00Z',
  sourceSha256: MOCK_DOWNLOAD_SHA,
  downloadSha256: MOCK_DOWNLOAD_SHA,
  cloudSource: 'github#MuCoreBenC/MKPSupportEase@main',
  cloudPublishedAt: '2026-10-15T05:46:00Z',
  sourceCatalog: 'support-ease',
  sourceTag: 1,
  cloudCatalog: 'support-ease',
  cloudTag: 1,
}

const mockLocal: LocalPresetFile[] = [
  /*
   * ★★ 2026-10-14 与 catalog 那 9 份 MKP **对齐**（作者：「连本地表也照 catalog 铺」）。
   *
   * 改动前这里是一批**与目录毫无关系**的名字（`A1 涂胶.toml` 之类），而云端表列的是
   * `A1-standard.toml` / `A1-fast.toml` —— 于是浏览器演示里"我下过的那份"与"云端那一份"
   * 看不出是同一份，来源记录还写着早就过时的 `delivery/mkp/presets/…`。
   *
   * 现在：本地表 = 目录那 9 份的**一份镜像**（名字 / 机型 / 版本 / 来源记录与目录逐条对上），
   * 外加两份**用户自己造的**（`A1 涂胶.toml` = 另存改名、`Process_0.2mm.json` = 手工导入的
   * 认不出类别的那份）—— 镜像的那几份才是"云端下载来的"，那两份才是"我自己的"。
   *
   * 为什么"照铺"而不是"只改来源记录"：真机上 `presets-local/` 里**确实**躺着下载来的那几份
   * （下载 / 另存都落在这一格），演示要与真机同形 —— 数字（云端 9 · 本地 N）也才对得上。
   */
  {
    /*
     * 云端那份下载到本机（来源记录 = 它自己那一版，`current`）。
     * 这条是所有后续操作的基准：参数页 / 校准页都从它读。
     */
    path: 'presets-local/A1-standard.toml',
    fileName: 'A1-standard.toml',
    size: 2048,
    modifiedUnix: 1780000000,
    sha256: 'demo0000000000000000000000000000000000000000000000000000000000ff',
    generatedAt: '2026-10-15T05:46:00Z',
    kind: 'mkp_preset',
    state: 'ok',
    stateDetail: null,
    basedOn: 'current',
    ownAttribution: false,
    sourceMachineId: null,
    sourceVersionId: null,
    basedOnFacts: MOCK_DOWNLOAD_FACTS,
    basedOnLabel: 'delivery/mkp/presets/A1-standard.toml',
    basedOnRelease: '2026-10-05 08:00:00',
    basedOnMachineId: 'A1',
    basedOnVersionId: 'STANDARD',
    machineId: 'A1',
    versionId: 'STANDARD',
    provenanceKind: 'download',
    originPath: null,
    originName: null,
    cloudFile: 'A1-standard.toml',
    versionPublishedAt: '2026-10-15T05:46:00Z',
    obtainedUnix: 1780000000,
  },
  {
    /* 云端新版落下来的那一份（`current`，带 2026-10-15 那一版的发布时间） */
    path: 'presets-local/A1-fast.toml',
    fileName: 'A1-fast.toml',
    size: 2048,
    modifiedUnix: 1780900000,
    sha256: 'demo0000000000000000000000000000000000000000000000000000000000ff',
    generatedAt: '2026-10-15T05:46:00Z',
    kind: 'mkp_preset',
    state: 'ok',
    stateDetail: null,
    basedOn: 'current',
    ownAttribution: false,
    sourceMachineId: null,
    sourceVersionId: null,
    basedOnFacts: MOCK_DOWNLOAD_FACTS,
    basedOnLabel: 'delivery/mkp/presets/A1-fast.toml',
    basedOnRelease: '2026-10-15 09:00:00',
    basedOnMachineId: 'A1',
    basedOnVersionId: 'FAST',
    machineId: 'A1',
    versionId: 'FAST',
    provenanceKind: 'download',
    originPath: null,
    originName: null,
    cloudFile: 'A1-fast.toml',
    versionPublishedAt: '2026-10-15T05:46:00Z',
    obtainedUnix: 1780900000,
  },
  {
    /*
     * 用户自己那一份：**从 `A1-fast.toml` 另存改名的**（来源记录指向目录里真有的那份，
     * 名字是用户自己起的）—— 演示"另存为一份新的"之后长什么样。
     */
    path: 'presets-local/A1 涂胶.toml',
    fileName: 'A1 涂胶.toml',
    size: 2048,
    modifiedUnix: 1780500000,
    sha256: 'demo0000000000000000000000000000000000000000000000000000000000ff',
    generatedAt: '2026-10-15T05:46:00Z',
    kind: 'mkp_preset',
    state: 'ok',
    stateDetail: null,
    basedOn: 'outdated',
    ownAttribution: false,
    sourceMachineId: null,
    sourceVersionId: null,
    basedOnFacts: MOCK_DOWNLOAD_FACTS,
    basedOnLabel: 'delivery/mkp/presets/A1-fast.toml',
    basedOnRelease: '2026-05-29 04:26:12',
    basedOnMachineId: 'A1',
    basedOnVersionId: 'FAST',
    machineId: 'A1',
    versionId: 'FAST',
    provenanceKind: 'copy',
    originPath: 'presets-local/A1-fast.toml',
    originName: 'A1-fast.toml',
    cloudFile: 'A1-fast.toml',
    versionPublishedAt: '2026-10-15T05:46:00Z',
    obtainedUnix: 1780500000,
  },
  {
    /*
     * 改过归属的那一份：版本从 `FAST` 改成用户自己写的 `test`，永久脱离云端。
     * 即使把版本改回 `FAST`，标记也不会清 —— 列表上一直挂「已改归属」。
     */
    path: 'presets-local/A1-test.toml',
    fileName: 'A1-test.toml',
    size: 2048,
    modifiedUnix: 1780500100,
    sha256: 'demo0000000000000000000000000000000000000000000000000000000001',
    generatedAt: '2026-10-15T05:46:00Z',
    kind: 'mkp_preset',
    state: 'ok',
    stateDetail: null,
    basedOn: 'own_attribution',
    ownAttribution: true,
    sourceMachineId: 'A1',
    sourceVersionId: 'FAST',
    basedOnFacts: MOCK_DOWNLOAD_FACTS,
    basedOnLabel: 'delivery/mkp/presets/A1-fast.toml',
    basedOnRelease: '2026-10-15 09:00:00',
    basedOnMachineId: 'A1',
    basedOnVersionId: 'FAST',
    machineId: 'A1',
    versionId: 'test',
    provenanceKind: 'download',
    originPath: null,
    originName: null,
    cloudFile: null,
    versionPublishedAt: '2026-10-15T05:46:00Z',
    obtainedUnix: 1780500100,
  },
  {
    /* 手工放进来的、认不出是哪一类的（`kind: null`：合法状态，详情里照实写"认不出"） */
    path: 'presets-local/Process_0.2mm.json',
    fileName: 'Process_0.2mm.json',
    size: 1024,
    modifiedUnix: 1780003600,
    sha256: 'demo0000000000000000000000000000000000000000000000000000000000ff',
    generatedAt: null,
    kind: null,
    state: null,
    stateDetail: null,
    basedOn: 'unverified',
    ownAttribution: false,
    sourceMachineId: null,
    sourceVersionId: null,
    basedOnFacts: MOCK_FACTS,
    basedOnLabel: null,
    basedOnRelease: null,
    basedOnMachineId: null,
    basedOnVersionId: null,
    machineId: null,
    versionId: null,
    provenanceKind: 'import',
    originPath: null,
    originName: null,
    cloudFile: null,
    versionPublishedAt: null,
    obtainedUnix: 1780003600,
  },
  {
    /*
     * 第九层的演示：**TOML 语法坏了** → 行上画「文件无法读取」，并且**不给**
     * 「应用」与「改这份」（真机上后端的文件级检查同样会把这两条拒掉）。
     * 注意它照常列在表里 —— 藏起来等于对用户说他没这份文件。
     */
    path: 'presets-local/坏了的涂胶.toml',
    fileName: '坏了的涂胶.toml',
    size: 1536,
    modifiedUnix: 1780007200,
    sha256: 'demo0000000000000000000000000000000000000000000000000000000000ff',
    generatedAt: '2026-10-15T05:46:00Z',
    kind: 'mkp_preset',
    state: 'unreadable',
    stateDetail: t('mock.err.tomlLine'),
    basedOn: 'unverified',
    ownAttribution: false,
    sourceMachineId: null,
    sourceVersionId: null,
    basedOnFacts: MOCK_FACTS,
    basedOnLabel: null,
    basedOnRelease: null,
    basedOnMachineId: null,
    basedOnVersionId: null,
    machineId: null,
    versionId: null,
    provenanceKind: null,
    originPath: null,
    originName: null,
    cloudFile: null,
    versionPublishedAt: null,
    obtainedUnix: null,
  },
]
/** 正文库。键 = 相对用户根的路径。真机上每一份都能读；假后端里先把演示那份种上 */
const mockLocalText = new Map<string, string>()

/**
 * **备注覆盖账**（假后端版）：键 = 文件身份，值 = 用户改过的备注。
 * 与真机同语义（`runtime::remarks`）：`null` = 删键（恢复默认，回到工作台那句 /
 * 空着）；**空串也是覆盖**（存进去，副标题就空着）—— 只有删除才删键。
 */
const mockRemarks = new Map<string, string>()

/**
 * 改文件头的 `# machine:` / `# variant:` 两行（假后端版，与 Rust
 * `provenance::rewrite_machine_variant` 同一套规矩：原位换值，缺哪行补哪行，
 * 正文一个字节不动）。
 */
function rewriteMockMachineVariant(text: string, machineId: string, versionId: string): string {
  const isMachine = (l: string) => /^#\s*machine:/.test(l)
  const isVariant = (l: string) => /^#\s*variant:/.test(l)
  const hasMachine = text.split('\n').some(isMachine)
  const hasVariant = text.split('\n').some(isVariant)
  const out: string[] = []
  let machineDone = false
  let variantDone = false
  for (const line of text.split('\n')) {
    if (isMachine(line)) {
      out.push(`# machine: ${machineId}`)
      machineDone = true
      if (!hasVariant) {
        out.push(`# variant: ${versionId}`)
        variantDone = true
      }
      continue
    }
    if (isVariant(line)) {
      if (!hasMachine && !machineDone) {
        out.push(`# machine: ${machineId}`)
        machineDone = true
      }
      out.push(`# variant: ${versionId}`)
      variantDone = true
      continue
    }
    out.push(line)
  }
  if (!machineDone) out.push(`# machine: ${machineId}`)
  if (!variantDone) out.push(`# variant: ${versionId}`)
  return out.join('\n')
}

/** 文件名的字节上限（与 Rust 侧 `local::NAME_MAX_BYTES` 同一个数：APFS / NTFS 都是 255） */
const NAME_MAX_BYTES = 255

const mockUtf8 = new TextEncoder()

/** 一串字的 UTF-8 字节数（中文一个字 3 字节 —— 上限是按字节算的，不是按"几个字"） */
function mockUtf8Len(text: string): number {
  return mockUtf8.encode(text).length
}

/** 掰成「主名 + 后缀」（后缀**含点**，保留用户写的那个大小写）—— 与 Rust 侧 `split_ext` 同形 */
function mockSplitExt(name: string): [string, string] {
  const i = name.lastIndexOf('.')
  return i > 0 ? [name.slice(0, i), name.slice(i)] : [name, '']
}

/**
 * 用户文件新名字的门槛（与 Rust 侧 `local::normalize_new_name` 同一套）：
 * **能修的修好**，修不了的才给一句人话原因。改名（第十层）与另存为一份新的（第十一层）
 * 共用这一处。
 *
 * ★ 与真机同一条口径（2026-10-20 作者：「改名有限制…… 不要失败，可以自动截断」）：
 *   名字太长**不是问题** —— 截到上限是唯一有答案的那一档（真的报了，用户就得自己数字节）。
 *   · 修好：剔掉路径分隔符与控制字符；超过 [`NAME_MAX_BYTES`] 就按**字符边界**截主名，
 *     后缀一个字节不动（后缀决定它是哪一类）。
 *   · 仍拒：空名字、`.` / `..`、后缀与原来不一致（那两档没有可修的东西）。
 */
function mockNormalizeName(
  oldName: string,
  newName: string,
): { ok: true; name: string; adjusted: boolean } | { ok: false; problem: string } {
  const trimmed = newName.trim()
  if (trimmed === '') return { ok: false, problem: t('mock.name.empty') }
  const cleaned = Array.from(trimmed)
    .filter((c) => {
      const code = c.charCodeAt(0)
      return c !== '/' && c !== '\\' && code >= 0x20 && code !== 0x7f
    })
    .join('')
    .trim()
  if (cleaned === '') return { ok: false, problem: t('mock.name.empty') }
  if (cleaned === '.' || cleaned === '..') return { ok: false, problem: t('mock.name.notFile') }
  const ext = (n: string): string => mockSplitExt(n)[1].toLowerCase()
  if (ext(cleaned) !== ext(oldName)) {
    return {
      ok: false,
      problem: t('mock.name.extChanged'),
    }
  }
  if (mockUtf8Len(cleaned) <= NAME_MAX_BYTES) {
    return { ok: true, name: cleaned, adjusted: cleaned !== trimmed }
  }
  const [stem, extText] = mockSplitExt(cleaned)
  const budget = NAME_MAX_BYTES - mockUtf8Len(extText)
  let keep = ''
  let used = 0
  for (const ch of stem) {
    const w = mockUtf8Len(ch)
    if (used + w > budget) break
    keep += ch
    used += w
  }
  keep = keep.trimEnd()
  if (keep === '') {
    return {
      ok: false,
      problem: t('mock.name.tooLong'),
    }
  }
  return { ok: true, name: `${keep}${extText}`, adjusted: true }
}

/** 外部路径取文件名（与 Rust 侧 `runtime::import::base_name` 同一件事） */
function mockBaseName(source: string): string {
  const parts = source.split(/[/\\]/)
  return parts[parts.length - 1] ?? source
}

/** 一个没被占的名字：`A1-fast.toml` → `A1-fast-2.toml` → `A1-fast-3.toml`…… */
function mockUntakenName(wanted: string): string {
  const dot = wanted.lastIndexOf('.')
  const stem = dot > 0 ? wanted.slice(0, dot) : wanted
  const ext = dot > 0 ? wanted.slice(dot) : ''
  for (let n = 2; n <= 999; n++) {
    const candidate = `${stem}-${n}${ext}`
    if (!mockLocal.some((f) => f.path === `presets-local/${candidate}`)) return candidate
  }
  return wanted
}
/**
 * **修改历史账本**（假后端版，2026-10-17）：键 = "哪条线 + 身份"，
 * 与真机 `runtime::history::key_of` 同形状（真机是 sha256、这里直接拼字符串 ——
 * 假后端不需要那一层），值 = 整本账。
 */
const mockHistory = new Map<string, PresetHistory>()
const mockPersonalLayout: PersonalParamLayout = {
  schema: 1,
  tabOrder: [],
  sectionOrder: {},
  itemOrder: {},
  movedItems: {},
}

/**
 * **学习账**（2026-10-17）：真机在 `<appDataDir>/run/usage.json`（**不进备份**）。
 *
 * 计数点是**后处理那一趟**（钩子载入 IR 之后），不是"点了使用" ——
 * 浏览器里没有钩子进程，所以这一档在预览里**永远是空的**（如实为假，不铺假数据）。
 */
const mockUsage = new Map<string, { count: number; lastUnix: number }>()

/** 一本账认一份文件：同一条线 + 同一个身份 = 同一本（两份同名文件各有一本） */
function historyKeyOf(origin: string, id: string): string {
  return `${origin}:${id}`
}

/*
 * 「编辑文件」那条链的草稿（2026-10-10：与上面 `mockDraft` **分开存**）——
 * 两侧互相作废：任一侧保存都把另一侧丢掉（编辑器手上那份就成了孤儿）。
 */
let mockTextDraft: { fileName: string; path: string; text: string; updatedUnix: number } | null =
  null

/** 编辑中的那一份（真机上是 `run/draft-preset.json`）。`path` 只有用户线才有 */
let mockDraft: {
  origin: ActiveOrigin
  sourceFileName: string
  path: string | null
  text: string
  updatedUnix: number
} | null = null

/** 演示正文。真机上它是云端原件（`mkp/…`）的字节 —— 假后端没有文件系统，只能给一段 */
const MOCK_PRESET_TEXT =
  [
    '# 假后端的演示正文 —— 真机上这里是云端原件（mkp/…）的字节',
    '[toolhead]',
    'speed_limit = 70 # 速度上限(mm/s)',
    'offset_x = -1 # 笔尖偏移',
    'offset_y = 18.6 # 笔尖偏移',
    'offset_z = 4 # 笔尖偏移',
    '',
    '[wiping]',
    'mode = "tower"',
    '',
  ].join('\n')

/** 假后端给"导入进来的那份"种的演示正文：**没有来源记录** —— 外部文件没有来源记录，也不编造 */
const MOCK_IMPORTED_TEXT = '# 从外部导进来的（假后端演示正文）\n"涂胶宽度" = 1.0\n'

/*
 * 来源记录（真机上由 `runtime::provenance` 管：另存时写 origin、合并时追加 history）。
 * 假后端没有那一套，只做**文本形状上的同一件事**：记录住在**文件尾部**、形状是
 * `[mkp_source]` 表 —— 正文里一个字都不掺。
 */
const ORIGIN_HEADER = '# ===== 来源记录（程序维护；用户编辑不会改动它） ====='

/** 从全文里切出尾部那段记录（`[mkp_source]` 起、到文末） */
const provenanceBlockOf = (text: string): string => {
  const at = text.indexOf(ORIGIN_HEADER)
  return at < 0 ? '' : text.slice(at).replace(/\n+$/, '')
}
/** 只留正文（剥掉尾部记录），与真机 `preset::provenance::strip` 同义 */
const withoutProvenance = (text: string): string => {
  const at = text.indexOf(ORIGIN_HEADER)
  const body = at < 0 ? text : text.slice(0, at)
  return body.replace(/\n+$/, '')
}
/** 正文 + 尾部记录（记录为空 ⇒ 只有正文） */
const withProvenance = (body: string, block: string): string =>
  block === '' ? body : `${body.replace(/\n+$/, '')}\n\n${block}\n`

/** 一条来源身份渲染成 TOML 行（缩进留着，好读） */
const sourceRefLines = (
  indent: string,
  r: { file?: string; platform?: string; repo?: string; branch?: string; at?: string; sha256?: string },
): string[] =>
  [
    `${indent}file = ${JSON.stringify(r.file ?? '')}`,
    `${indent}platform = ${JSON.stringify(r.platform ?? 'github')}`,
    `${indent}repo = ${JSON.stringify(r.repo ?? 'mock/mkpsupportease')}`,
    `${indent}branch = ${JSON.stringify(r.branch ?? 'main')}`,
    `${indent}at = ${JSON.stringify(r.at ?? '')}`,
    `${indent}sha256 = ${JSON.stringify(r.sha256 ?? '')}`,
  ].filter((line) => !line.endsWith(': ""'))

/** 尾部记录：origin（我从哪来）+ history（接受过哪几版，可空） */
const provenanceBlock = (
  r: { file?: string; platform?: string; repo?: string; branch?: string; at?: string; sha256?: string },
  history: string[] = [],
): string =>
  [
    ORIGIN_HEADER,
    '[mkp_source]',
    'schema = 1',
    '',
    '[mkp_source.origin]',
    'kind = "download"',
    ...sourceRefLines('', r),
    ...history.flatMap((h) => ['', '[[mkp_source.history]]', ...sourceRefLines('', h ? { at: h } : {})]),
  ].join('\n')

/* 演示那份 `.toml` 种一份正文（带来源记录，与它条目里 `basedOnLabel` 说的那份对上）。
   键带引号是因为它得**真的是 TOML** —— 它那条 state 说 `ok`，演示也要自洽 */
/* 来源记录那几行的落点写**真实目录形状**（`delivery/mkp/presets/…`），与 catalog 的 path 同形 ——
   老板本写的是 `delivery/mkp/presets/…`（那是更早一代的发布根） */
mockLocalText.set(
  'presets-local/A1-standard.toml',
  withProvenance(
    [
      '# 云端那份下载到本机（假后端演示正文）',
      '# machine: A1',
      '# variant: standard',
      /* 键用**注册表里的真名字**（`[toolhead]` + `offset_y`）：对比台按注册表认参数，
         编一套假键的话那一列会全是"—"，等于把要验的东西绕开了 */
      '[toolhead]',
      'offset_y = 20.0 # 笔尖偏移',
      'speed_limit = 60 # 涂胶速度限制 (mm/s)',
      '',
    ].join('\n'),
    provenanceBlock(
      {
        file: 'delivery/mkp/presets/A1-standard.toml',
        at: '2026-10-05T08:00:00Z',
        sha256: '0'.repeat(64),
      },
      ['2026-10-05T08:00:00Z'],
    ),
  ),
)
mockLocalText.set(
  'presets-local/A1-fast.toml',
  withProvenance(
    [
      '# 云端新版落下来的那一份（假后端演示正文）',
      '# machine: A1',
      '# variant: fast',
      '[toolhead]',
      'offset_y = 26.8 # 笔尖偏移',
      'speed_limit = 70 # 涂胶速度限制 (mm/s)',
      '',
    ].join('\n'),
    provenanceBlock(
      {
        file: 'delivery/mkp/presets/A1-fast.toml',
        at: '2026-10-15T09:00:00Z',
        sha256: '1'.repeat(64),
      },
      ['2026-10-15T09:00:00Z'],
    ),
  ),
)
/* 用户从 `A1-fast.toml` 另存改名出来的那一份：来源记录照抄来源，名字是用户起的 */
mockLocalText.set(
  'presets-local/A1 涂胶.toml',
  withProvenance(
    [
      '# 我另存出来的一份（假后端演示正文）',
      '# machine: A1',
      '# variant: fast',
      /* ★ 来源版本是**旧版**那一档（`SHA_BASED_OLD`）：云端当前版（基准那版改过两项）比它新 ——
         于是这一份真的挂两条待处理（上面「真有两条待处理」那一句就是它），
         演示里才能看见「选择要更新的参数」那一屏。 */
      '[toolhead]',
      'offset_y = 22.4 # 笔尖偏移',
      'speed_limit = 64 # 涂胶速度限制 (mm/s)',
      '',
    ].join('\n'),
    /* 另存件：`kind = "duplicate"` + `mother` 指向母本；履历是**母本那一刻的快照**，
       另存本身**不新增**履历（2026-11-04 裁定） */
    provenanceBlock(
      {
        file: 'delivery/mkp/presets/A1-fast.toml',
        at: '2026-05-29T04:26:12Z',
        sha256: '0'.repeat(64),
      },
      ['2026-05-29T04:26:12Z'],
    ).replace('kind = "download"', 'kind = "duplicate"\nmother = "presets-local/A1-fast.toml"'),
  ),
)
/* 坏了那份也种一份正文：**看正文照旧读得出来**（用户要能看着它去修）——
   只有「应用 / 改这份」被拦（真机上是后端的文件级检查拦的） */
mockLocalText.set(
  'presets-local/坏了的涂胶.toml',
  ['# 坏了的演示（假后端演示正文）', '[toolhead]', 'offset_x = (1', ''].join('\n'),
)

/**
 * **原文镜像（假后端版）**：这份文件"最初落到盘上时"的字节 —— 把上面种好的那份抄一遍就是它。
 *
 * 与真机同语义（Rust `runtime::baseline` 的原文镜像一段）：下载 / 导入 / 复制 / 另存
 * 在**落盘那一刻**存一份、老文件在**第一次被我们改写**（保存 / 写回 / 校准 / 归属）
 * **之前**补上；「编辑文件」模态框那颗「恢复默认值」读的就是它。
 *
 * 往后每次"诞生一份新文件"（复制 / 导入 / 另存）都要在这张表里同步落一份 ——
 * 保存 / 改名这些**改写**动作则不碰它（改名只搬家）。
 */
const mockLocalOrigin = new Map<string, string>(mockLocalText)

/* 回收站（演示）：删掉的条目连同正文 / 镜像一起收着，恢复时原样放回 */
const mockRecovery: {
  id: string
  path: string
  fileName: string
  deletedAt: number
  hasOrigin: boolean
  cloudFile: string | null
  pid?: string | null
  logicalKey?: string | null
  platform?: string | null
  updateBinding?: 'following' | 'paused' | 'detached' | null
  machine?: string | null
  version?: string | null
  hasDraft?: boolean
  hasTextDraft?: boolean
  historyEntries?: number
  canCompare?: boolean
}[] = []
const mockDeletedPresets: import('./contract').DeletedPresetRecord[] = []
const mockRecoveryFiles = new Map<string, LocalPresetFile>()
const mockRecoveryTexts = new Map<string, string>()
const mockRecoveryOrigins = new Map<string, string>()

/* ---------- 逐参数「云端更新」（2026-10-09）----------
 *
 * 真机上这件事由三份东西凑出来：
 *
 *   我那份文件      `presets-local/…`（盘上，用户唯一可见的那一份）
 *   云端旧值        隐藏 baseline（`<appDataDir>/baseline/<sha>.toml`，按内容摘要寻址）
 *   云端当前版      目录里那一版的字节（`<appDataDir>/<catalog.path>`）
 *
 * 假后端没有文件系统，用**同一形状的内存夹具**顶上（不是另编一套形状）：
 *
 *   基准区   `mockParamBaseline`：sha → 那一版云端正文
 *   当前版   `mockParamCurrent`：文件名 → 云端当前版（sha + 正文）
 *   决定账   `mockParamDecisions`：路径 → 参数 key → { sha, kind }（真机 run/app-state.json）
 *
 * 「云端当前版」那段正文比基准那版**真改了两个值**（`speed_limit` 70→65、
 * `offset_y` 18.6→19.0）—— 于是演示那份 `A1 涂胶.toml` 真有两条待处理。
 */

/** 与演示正文尾部记录里那几个 `sha256` 对上（`A1 涂胶.toml` / `…-2026-10-15.toml`） */
const SHA_BASED_OLD = '0'.repeat(64)
const SHA_BASED_NEW = '1'.repeat(64)

/** 云端**当前版**的演示正文（与 `MOCK_PRESET_TEXT` 差两项） */
const MOCK_PRESET_NEXT = [
  '# 假后端的演示正文 —— 云端当前版（比基准那版改了两个值）',
  '# release_time: 2026-10-15 09:00:00',
  '[toolhead]',
  'speed_limit = 65 # 速度上限(mm/s)',
  'offset_x = -1 # 笔尖偏移',
  'offset_y = 19.0 # 笔尖偏移',
  'offset_z = 4 # 笔尖偏移',
  '',
  '[wiping]',
  'mode = "tower"',
  '',
].join('\n')

const mockParamBaseline = new Map<string, string>([
  [SHA_BASED_OLD, MOCK_PRESET_TEXT],
  [SHA_BASED_NEW, MOCK_PRESET_NEXT],
])

const mockParamCurrent = new Map<string, { sha256: string; text: string }>([
  /* sha 与 `MOCK_PRESET_VERSIONS` 里 A1-fast 的「当前版」那一条是同一个值 */
  ['A1-fast.toml', { sha256: 'f2'.padEnd(64, '0'), text: MOCK_PRESET_NEXT }],
])

const mockParamDecisions = new Map<
  string,
  Map<string, { sha256: string; kind: ParamDecisionKind }>
>()

/** 尾部来源记录里的某一格（origin / 履历末条），与真机 `preset::provenance` 同一份解析口径 */
function mockSourceField(text: string, key: string): string | null {
  const block = provenanceBlockOf(text)
  if (block === '') return null
  const all = [...block.matchAll(new RegExp(`^${key}\\s*=\\s*"(.*)"$`, 'gm'))]
  /* 履历末条优先（`file` / `sha256` / `at` 三格在 origin 与 history 里同名） */
  const hit = all.length > 0 ? all[all.length - 1] : null
  if (hit === null) {
    const num = new RegExp(`^${key}\\s*=\\s*(\\d+)$`, 'm').exec(block)
    return num === null ? null : num[1]!
  }
  const v = hit[1]!.trim()
  return v === '' ? null : v
}

/** 这一版云端的发布时刻（演示里就是那一版登记的时间；**不是**文件的写盘时间） */
function mockCloudPublishedAt(): string {
  return '2026-10-20T02:15:00Z'
}

/** 文件头 `# <key>: <值>`（与真机 `runtime::provenance` 同一条解析规矩：键后必须是冒号） */
function mockHeaderOf(text: string, key: string): string | null {
  const re = new RegExp(`^#\\s*${key}\\s*:\\s*(.+)$`)
  for (const line of text.split('\n')) {
    const hit = re.exec(line.trim())
    if (hit !== null) {
      const value = hit[1]!.trim()
      if (value !== '') return value
    }
  }
  return null
}

/** 一份用户预设现在的云端更新账（真机：`ipc::param_sync::sync_of`） */
function mockSyncOf(path: string): PresetParamSync {
  const text = mockLocalText.get(path)
  if (text === undefined) throw new Error(t('mock.err.notFound', { path }))
  const fileName = path.split('/').pop() ?? path
  const basedOn = mockSourceField(text, 'file')
  const cloudFileName = basedOn === null ? null : (basedOn.split('/').pop() ?? null)
  const current = cloudFileName === null ? undefined : mockParamCurrent.get(cloudFileName)
  const basedSha = mockSourceField(text, 'sha256')
  const localValues = readMockParams(text)
  const currentValues = current === undefined ? undefined : readMockParams(current.text)
  const book = mockParamDecisions.get(path)

  const entries: ParamSyncEntry[] = []
  let pendingCount = 0
  for (const d of rawParamDefs()) {
    const decision = book?.get(d.key)
    const refSha = decision?.sha256 ?? basedSha
    const refText = refSha === null || refSha === undefined ? undefined : mockParamBaseline.get(refSha)
    const old = refText === undefined ? undefined : readMockParams(refText)[d.key]
    const neu = currentValues?.[d.key]
    const pending = old !== undefined && neu !== undefined && old !== neu
    if (pending) pendingCount += 1
    const localValue = localValues[d.key] ?? null
    entries.push({
      key: d.key,
      local: localValue,
      baselineOld: old ?? null,
      cloudNew: neu ?? null,
      /* mock 不做「上次云端」的滚动记账，和旧档一样走 baselineOld 回退 */
      origin: null,
      pending,
      /* 冲突：云端改过它、**我也改过它**，两边的值还不一样（与 Rust 同一式子） */
      conflict:
        localValue !== null &&
        old !== undefined &&
        neu !== undefined &&
        old !== neu &&
        localValue !== old &&
        localValue !== neu,
      decided:
        decision !== undefined && current !== undefined && decision.sha256 === current.sha256
          ? decision.kind
          : null,
    })
  }

  return {
    path,
    fileName,
    machineId: mockHeaderOf(text, 'machine'),
    versionId: mockHeaderOf(text, 'variant'),
    cloudFileName,
    /* 「我这份来源版本」= 尾部记录里履历末条的时间；「云端当前版」= 目录发布时刻。
       两者都不读文件头 `# release_time`（那是配方自己的标记） */
    basedOnReleaseTime: mockSourceField(text, 'at'),
    basedOnReleaseVersion: mockSourceField(text, 'release_version') ?? '0.0.20.7',
    currentReleaseTime: current === undefined ? null : mockCloudPublishedAt(),
    currentReleaseVersion: current === undefined ? null : '0.0.20.8',
    cloudReady: current !== undefined,
    ownAttribution: text.includes('own_attribution = true'),
    versionAdvanced: basedSha !== null && current !== undefined && basedSha !== current.sha256,
    pendingCount,
    entries,
  }
}

const nowSec = () => Math.floor(Date.now() / 1000)

/**
 * 演示口径的交付预设集合与它们的可信档（与 `getDownloadedFiles` / `getDeliveryTrust` /
 * `getStaleFiles` 同一套演示账）。下载即得工作副本那条链要按它判"这份能不能到你手里"。
 *
 * ★★ 2026-10-14：**从 `mockCatalogFiles()` 派生**，不再手抄一份。
 *   原来这里手写三条（standard/fast/mini-standard），而目录（`mockCatalogFiles`）后来
 *   加了 `A1mini-fast.toml` —— **同一份"目录"两本账**：预设页判"这份在不在目录里"用
 *   这张表（⇒ 新份被判"目录里没有"），下载那条用目录（⇒ 能下）—— 撕裂了。
 *   可信档（trust）是**演示**性质，单独一张小表挂上去；名单本身以目录为唯一出处。
 */
const MOCK_TRUST: Record<string, 'ok' | 'old' | 'tampered'> = {
  'A1-standard.toml': 'ok',
  'A1-fast.toml': 'old',
  'A1mini-standard.toml': 'tampered',
}

const MOCK_RELEASE_FILES = mockCatalogFiles()
  .filter((f) => f.kind === 'mkp_preset')
  .map((f) => ({
    fileName: f.fileName,
    machineId: f.machineId,
    versionId: f.versionId,
    /* 没挂演示档的那几份照实算 ok（新加的份默认"与目录一致"） */
    trust: MOCK_TRUST[f.fileName] ?? ('ok' as const),
  }))

const mockPresetFile = (fileName: string) =>
  MOCK_RELEASE_FILES.find((f) => f.fileName === fileName)

/**
 * 改演示正文里的三轴偏移（真机上是 `presetdata::patch` 按注册表定位：只换那个值，
 * 注释、键序、来源记录一个字节不动）。行尾注释保留。
 */
const patchMockOffsets = (text: string, axes: Axes): string =>
  text
    .split('\n')
    .map((line) => {
      const hit = /^(\s*offset_([xyz])\s*=\s*)(-?[\d.]+)(.*)$/.exec(line)
      if (hit === null) return line
      const value = hit[2] === 'x' ? axes.x : hit[2] === 'y' ? axes.y : axes.z
      return `${hit[1]}${value}${hit[4]}`
    })
    .join('\n')

/** 从演示正文里读一个数字（真机上是 `local::calibration_of` 按注册表读） */
const readMockNumber = (text: string, key: string): number | null => {
  const hit = new RegExp(`^\\s*${key}\\s*=\\s*(-?[\\d.]+)`, 'm').exec(text)
  if (hit === null) return null
  const n = Number(hit[1])
  return Number.isFinite(n) ? n : null
}

/** 从演示正文里读三轴偏移；缺一个轴就是 `null`（与真机同一口径，不拿半个基准充数） */
const readMockAxes = (text: string): Axes | null => {
  const x = readMockNumber(text, 'offset_x')
  const y = readMockNumber(text, 'offset_y')
  const z = readMockNumber(text, 'offset_z')
  return x === null || y === null || z === null ? null : { x, y, z }
}

/* ---------- baseline + 对比台（2026-10-08）----------
 *
 * 真机上 baseline 是**隐藏的内部存储**（按内容摘要寻址）、云端版本来自目录 + 版本链，
 * 假后端两样都没有 —— 用一份**固定的演示版本账**顶上，形状与真后端一致：
 * 每个演示预设给两版（旧的一版算「已下载」、新的一版算「新版本」）。
 *
 * 它**不是"过时判定"**：这里不读用户预设的字节、也不给任何一行挂"该更新了"。
 */
const MOCK_PRESET_VERSIONS: CloudVersion[] = [
  {
    fileName: 'A1-standard.toml',
    sha256: 'a1'.padEnd(64, '0'),
    releaseTime: '2026-09-30 05:46:00',
    publishedAt: '2026-10-06T05:46:00Z',
    downloaded: true,
    current: false,
  },
  {
    fileName: 'A1-standard.toml',
    sha256: 'a2'.padEnd(64, '0'),
    releaseTime: null,
    publishedAt: '2026-10-15T05:46:00Z',
    downloaded: false,
    current: true,
  },
  {
    fileName: 'A1-fast.toml',
    sha256: 'f1'.padEnd(64, '0'),
    releaseTime: '2026-05-29 04:26:12',
    publishedAt: null,
    downloaded: true,
    current: false,
  },
  {
    fileName: 'A1-fast.toml',
    sha256: 'f2'.padEnd(64, '0'),
    releaseTime: null,
    publishedAt: '2026-10-15T05:46:00Z',
    downloaded: false,
    current: true,
  },
]

/** 注册表里那三格（`CatalogParamDef` 的 TS 声明只长到消费面，假后端这里要 tomlKey） */
type RawParamDef = { key: string; section: string; tomlKey: string; valueType: string }

const rawParamDefs = (): RawParamDef[] => catalogRegistry().params as unknown as RawParamDef[]

/** 去掉行尾注释（引号里的 `#` 不算；演示数据够用） */
function stripMockComment(raw: string): string {
  let quote: string | null = null
  for (let i = 0; i < raw.length; i += 1) {
    const c = raw[i]!
    if (quote !== null) {
      if (c === quote) quote = null
      continue
    }
    if (c === '"' || c === "'") {
      quote = c
      continue
    }
    if (c === '#') return raw.slice(0, i)
  }
  return raw
}

/** 引号去掉（`"tower"` / `'tower'` → `tower`）；裸值原样 */
function unquoteMock(raw: string): string {
  const t = raw.trim()
  if (t.length >= 2 && ((t.startsWith('"') && t.endsWith('"')) || (t.startsWith("'") && t.endsWith("'")))) {
    return t.slice(1, -1)
  }
  return t
}

/**
 * 极简 TOML 读取（**只为假后端**）：`[section]` + `key = value` →
 * `section\0key` 映射到**控件看得懂的值**（与真机 `presetdata::params` 同一口径）。
 */
function parseMockToml(text: string): Map<string, string> {
  const out = new Map<string, string>()
  const lines = text.split('\n')
  let section = ''
  for (let i = 0; i < lines.length; i += 1) {
    const trimmed = lines[i]!.trim()
    if (trimmed === '' || trimmed.startsWith('#')) continue
    const sec = /^\[([^\]]+)\]$/.exec(trimmed)
    if (sec !== null) {
      section = sec[1]!
      continue
    }
    const kv = /^([\w"'-]+)\s*=\s*(.*)$/.exec(trimmed)
    if (kv === null) continue
    const key = unquoteMock(kv[1]!)
    const raw = kv[2]!.trim()
    if (raw.startsWith('"""')) {
      const body: string[] = [raw.slice(3)]
      while (!body[body.length - 1]!.includes('"""') && i + 1 < lines.length) {
        i += 1
        body.push(lines[i]!)
      }
      const joined = body.join('\n')
      const end = joined.indexOf('"""')
      out.set(`${section}\u0000${key}`, end < 0 ? joined : joined.slice(0, end))
      continue
    }
    out.set(`${section}\u0000${key}`, unquoteMock(stripMockComment(raw)))
  }
  return out
}

/** 按注册表把一份演示正文里的参数抽出来（真机：`presetdata::params::read_param_values`） */
function readMockParams(text: string): Record<string, string> {
  const sections = parseMockToml(text)
  const out: Record<string, string> = {}
  for (const d of rawParamDefs()) {
    const hit = sections.get(`${d.section}\u0000${d.tomlKey}`)
    if (hit !== undefined) out[d.key] = hit
  }
  return out
}

/** 只换那一行里的值（真机：`presetdata::patch` 保真写回）；行尾注释留着 */
function patchMockParam(text: string, def: RawParamDef, value: string): string {
  const literal = literalFor(value, def.valueType)
  const lines = text.split('\n')
  let section = ''
  for (let i = 0; i < lines.length; i += 1) {
    const trimmed = lines[i]!.trim()
    const sec = /^\[([^\]]+)\]$/.exec(trimmed)
    if (sec !== null) {
      section = sec[1]!
      continue
    }
    if (section !== def.section) continue
    const hit = /^(\s*)([\w"'-]+)(\s*=\s*)(.*)$/.exec(lines[i]!)
    if (hit === null || unquoteMock(hit[2]!) !== def.tomlKey) continue
    /* 行尾注释留着（`# 速度上限(mm/s)` 这类）—— 只换值 */
    const comment = hit[4]!.slice(stripMockComment(hit[4]!).length).trimEnd()
    lines[i] = `${hit[1]}${hit[2]}${hit[3]}${literal}${comment === '' ? '' : ` ${comment}`}`
    return lines.join('\n')
  }
  throw new Error(t('mock.edit.noSectionItem', { section: def.section, key: def.tomlKey }))
}

/**
 * 把一个控件值写成 TOML 字面量（假后端版）。
 *
 * 与真后端 `presetdata::patch::to_toml_value` **同一条规则**：形态由 `valueType` 定，
 * 不由"有没有 choices"定（`prime_enabled` 选项写 off/on，但 TOML 里是布尔）。
 */
function literalFor(raw: string, valueType: string): string {
  const t = raw.trim()
  switch (valueType) {
    case 'int':
    case 'float':
      return t
    case 'bool':
      return ['true', '1', 'on', 'yes'].includes(t.toLowerCase()) ? 'true' : 'false'
    default:
      /* 文本 / G-code：带换行就写多行字面量，否则普通串 */
      return t.includes('\n') ? `"""\n${t}"""` : `"${t.replace(/"/g, '\\"')}"`
  }
}

/**
 * 按参数 key 改草稿里的一个值（假后端版；真机在 `ipc::local::patch_preset_draft_batch`）。
 *
 * 与真后端**同一件事**：查字段定义拿 `(section, toml_key)`，把那一行换掉。
 * 但**不做保真**（注释 / 键序）—— 那是 `toml_edit` 的活，浏览器里没有；
 * 这里按行替换已经很够探针用（探针量的是"改值这条路通不通"，不是格式保真）。
 *
 * ★ 单条与批量共用这一份（2026-10-21）：两条路径的语义必须一致，分开写迟早漂。
 */
function patchMockDraft(paramKey: string, value: string, allowInsert = false): void {
  if (mockDraft === null) throw new Error(t('mock.edit.noneForParams'))
  const def = paramMeta().find((p) => p.key === paramKey)
  if (def === undefined) throw new Error(t('mock.params.unknown', { param: paramKey }))
  const { section, tomlKey, valueType } = def
  const literal = literalFor(value, valueType)
  /* 找 `[section]` 那一段，在段内替换 `<tomlKey> = …` 那一行 */
  const lines = mockDraft.text.split('\n')
  let inSection = false
  let sawSection = false
  let sectionEnd = -1
  let done = false
  for (let i = 0; i < lines.length; i++) {
    const t = lines[i].trim()
    if (t.startsWith('[')) {
      if (inSection && sectionEnd === -1) sectionEnd = i
      inSection = t === `[${section}]`
      if (inSection) sawSection = true
      continue
    }
    if (inSection && t.startsWith(`${tomlKey} =`)) {
      const hash = lines[i].indexOf('#')
      const comment = hash >= 0 ? ` ${lines[i].slice(hash).trim()}` : ''
      lines[i] = `${tomlKey} = ${literal}${comment}`
      done = true
      break
    }
  }
  if (!done && allowInsert && sawSection) {
    if (sectionEnd === -1) sectionEnd = lines.length
    /* 插在段尾最后一个非空行之后，保持其它行不动 */
    let at = sectionEnd
    while (at > 0 && lines[at - 1].trim() === '') at -= 1
    lines.splice(at, 0, `${tomlKey} = ${literal}`)
    done = true
  }
  if (!done) {
    throw new Error(t('mock.draft.noItem', { section, key: tomlKey }))
  }
  mockDraft = { ...mockDraft, text: lines.join('\n'), updatedUnix: nowSec() }
}

/** 撤掉草稿里某个字段那一行（假后端版；真机在 `ipc::local::patch_preset_draft_batch`）。 */
function removeMockDraftKey(paramKey: string): void {
  if (mockDraft === null) throw new Error(t('mock.edit.noneForParams'))
  const def = paramMeta().find((p) => p.key === paramKey)
  if (def === undefined) throw new Error(t('mock.params.unknown', { param: paramKey }))
  const { section, tomlKey } = def
  const lines = mockDraft.text.split('\n')
  let inSection = false
  for (let i = 0; i < lines.length; i++) {
    const t = lines[i].trim()
    if (t.startsWith('[')) {
      inSection = t === `[${section}]`
      continue
    }
    if (inSection && t.startsWith(`${tomlKey} =`)) {
      lines.splice(i, 1)
      mockDraft = { ...mockDraft, text: lines.join('\n'), updatedUnix: nowSec() }
      return
    }
  }
}

/*
 * 浏览器里的「下载区」：四份，**固定演示集合**（真机上是盘 `mkp/` + `assets/`，盘就是底账）。
 *
 * 为什么不是一份：预设页的交付行有四种状态（未下载 / 已下载 / 旧版本 / 内容异常），
 * 只给"未下载"一种的话，另外三种在浏览器里**根本画不出来** —— 而它们正是这一层
 * 最需要被看见的东西（"内容异常"尤其：那一档以前会被显示成"需更新"）。
 *
 * 前三份各占一档，**同一档里的两份不存在**：交付构造上每个 (机型, 版本) 只有一份 **MKP 产物**，
 * 再塞一份同版本的 MKP 条目就是**编形状**了。「未下载」那一档在浏览器里由云端行的「下载」
 * 按钮覆盖（同一套动作列），真机上则由"目录里登记了、下载区还没有"的那些行覆盖。
 *
 * 第四份是**套餐的另一半**（`A1_STANDARD` 这个 bundle 配的切片器配置），2026-10-06 补：
 * 首页那颗「下载并应用」消费的是**整个套餐**（MKP + 配套 BBS），少了这一条，
 * 浏览器里就画不出「全齐且全新 → 应用」那一态（永远显示「缺」）。它不违反上面那条 ——
 * 它是**另一种 kind**，不是同一 (机型, 版本) 的第二份 MKP。
 *
 * 哪一档都能看见（首页那颗按钮的四态就靠这几份编排）：
 *   A1/STANDARD       MKP 已下载 + BBS 已下载          → 「应用」
 *   A1/FAST           MKP 在盘上是旧的 + BBS 已下载     → 「更新并应用」
 *   A1_MINI/STANDARD  MKP 在盘上是旧的 + 配套 BBS 不在盘上 → 「下载并应用」（缺优先于漂）
 *   目录里没登记的机型（P1S…）                          → 「套餐未配置」
 *
 * ★ 两张单子是**互斥**的、都只收盘上真有的文件（漂移 = 盘上有但字节对不上），
 *   所以判「在不在盘上」要 `已下载 ∪ 漂移`（见 `PageHome` 的 `bundleState`）。
 *
 * 这四份都**不是真的能下**：点「下载」/「更新」/「重新下载」仍如实抛"浏览器里没有下载区"，
 * 见 `downloadCatalogFile`。
 *
 * `downloadedUnix / replacedUnix / publishedAt` 是固定演示值（真机上来自事件账与
 * 版本身份反查）：形状不编（`number | null` / `string | null`），数字编 ——
 * 界面按它们把「下载时间 / 替换时间 / 本机这份发布于」画出来。
 */
/*
 * ★★ 2026-10-14：下载区从**固定演示集合**改成**可变内存态** —— 数据可以是假的，
 * 但**逻辑必须是真的**（作者：「它数据是假，但是它那个逻辑那些要真的呀」）。
 *
 * 「下载 / 更新 / 删除」在浏览器里现在走的是与真机**同一条状态机**：
 * 下载会把一份加进来（还带水位事件）、删除会把一份拿走、重新下载会把 `stale` 洗成 `ok`。
 * 上一版这些都是写死的数组 ⇒ 界面上"下载成功了"，底账永远不变 —— 那不是演示，是撒谎。
 */
let mockDownloaded: OnDiskFile[] = [
  {
    fileName: 'A1-standard.toml',
    downloadedUnix: 1780000000,
    replacedUnix: null,
    publishedAt: '2026-10-06T05:46:00Z',
    sha256: 'a1f0000000000000000000000000000000000000000000000000000000000001',
    localModifiedUnix: 1780000120,
  },
  {
    /** 套餐的另一半：`A1_STANDARD` 的切片器配置（见上面那段说明） */
    fileName: 'MKPProcess A1 0.4 0.20.json',
    downloadedUnix: 1780000000,
    replacedUnix: null,
    publishedAt: '2026-10-06T05:46:00Z',
    sha256: 'a1f0000000000000000000000000000000000000000000000000000000000002',
    localModifiedUnix: 1780000120,
  },
]
let mockStale: OnDiskFile[] = [
  {
    fileName: 'A1-fast.toml',
    downloadedUnix: 1777000000,
    replacedUnix: null,
    publishedAt: null,
    sha256: 'a1f0000000000000000000000000000000000000000000000000000000000003',
    localModifiedUnix: 1777000060,
  },
  {
    fileName: 'A1mini-standard.toml',
    downloadedUnix: null,
    replacedUnix: 1777000000,
    publishedAt: null,
    sha256: 'a1f0000000000000000000000000000000000000000000000000000000000004',
    localModifiedUnix: 1777000060,
  },
]

/** 下载区里 MKP toml 的**演示正文**（下载时种下，`readDownloadedText` 读它） */
const mockDeliveredText = new Map<string, string>()

/** 归档区（内存态）：`deleteArchivedFile` 真的会从这里拿走一条 */
let mockArchived: ArchivedFile[] = [
  {
    path: 'archive/delivery/mkp/presets/A1-fast.toml',
    fileName: 'A1-fast.toml',
    size: 2048,
    sha256: 'demo0000000000000000000000000000000000000000000000000000000000',
    publishedAt: '2026-10-06T05:46:00Z',
    replacedUnix: 1780000000,
    machineId: 'A1',
    versionId: 'FAST',
    kind: 'mkp_preset',
  },
]

/** 模拟网络节奏的一拍（真机的水位由下载进度推，这里按时间推 —— 形状一致） */
const tickWait = (ms: number) => new Promise((r) => setTimeout(r, ms))

/**
 * **把一份交付文件"下载"进内存下载区**（浏览器版 `runtime::delivery::deliver`）。
 *
 * 与真机同一条状态机：
 *   connecting → transferring（有总长度就报百分比）→ done；
 *   落盘 = 加进 `mockDownloaded`、把 `mockStale` 里同一份洗掉（重新下载 = 换成干净的）、
 *   MKP toml 顺手种一份演示正文（`readDownloadedText` 读它）。
 * `onTick` 不给就不发（与真机 Channel 可选同一个口径）。
 */
/**
 * 演示用的下载回执：形状与真机逐字段一致。
 *
 * 浏览器里没有真字节，摘要是固定的展示值；身份用演示源（Gitee / main），
 * 完整性按类型分档 —— `.toml`（MKP 预设）视为目录登记过，其余如实标「未登记」。
 */
function mockDownloadReceipt(fileName: string): DownloadReceipt {
  const preset = fileName.toLowerCase().endsWith('.toml')
  return {
    fileName,
    path: preset ? `delivery/mkp/presets/${fileName}` : `assets/bbs/${fileName}`,
    sha256: '0'.repeat(64),
    integrity: preset ? 'verified' : 'notRecorded',
    context: {
      source: { platform: 'gitee', repo: 'mucorebenc/mkpsupportease', gitRef: 'main' },
      release: { catalogId: 'support-ease', serial: '0', publishedAt: null },
      catalogRevision: 'demo',
    },
    indexed: true,
    /* 切片器配置在演示里也走「下完就放入」那一手：一个账号目录，全部成功 */
    ...(preset
      ? {}
      : {
          placed: {
            fileName,
            targets: 1,
            written: 1,
            replaced: false,
            failed: [],
          },
        }),
  }
}

async function mockDeliver(
  fileName: string,
  onTick?: (tick: DownloadTick) => void,
  place = true,
): Promise<void> {
  const file = mockPresetFile(fileName)
  if (file === undefined) throw new Error(t('mock.catalog.noFile', { file: fileName }))
  /* 总长度从目录拿（真机是 Content-Length / 目录登记的 expected_size） */
  const total = mockCatalogFiles().find((f) => f.fileName === fileName)?.size ?? 4096
  const send = (stage: DownloadTick['stage'], received: number) =>
    onTick?.({ fileName, stage, received, total })

  send('connecting', 0)
  await tickWait(180)
  const steps = 3
  for (let i = 1; i <= steps; i++) {
    send('transferring', Math.round((total * i) / steps))
    await tickWait(160)
  }
  send('done', total)

  mockStale = mockStale.filter((f) => f.fileName !== fileName)
  mockDownloaded = [
    ...mockDownloaded.filter((f) => f.fileName !== fileName),
    {
      fileName,
      downloadedUnix: Math.floor(Date.now() / 1000),
      replacedUnix: null,
      publishedAt: '2026-10-06T05:46:00Z',
      sha256: 'a1f0000000000000000000000000000000000000000000000000000000000005',
      localModifiedUnix: Math.floor(Date.now() / 1000),
    },
  ]
  /* MKP toml 种一份演示正文（与 `fetchCloudPreset` 落本地那份同源）；别的类型没有正文可种 */
  if (fileName.toLowerCase().endsWith('.toml') && !mockDeliveredText.has(fileName)) {
    mockDeliveredText.set(
      fileName,
      [
        `# ${fileName}（假后端演示正文 —— 下载区那份云端原件）`,
        `# machine: ${file.machineId}`,
        `# variant: ${file.versionId.toLowerCase()}`,
        `[toolhead]`,
        `offset_y = 20.0`,
        '',
      ].join('\n'),
    )
  }
  /*
   * **下载即放入**（2026-11-18 作者：「就是在套餐里面一起下载的，就放入」）——
   * 与真机 `download_runtime_file` 末尾那一手同一条口径：切片器配置写进它自己那一档的
   * 每个账号目录；MKP 预设不进切片器（走「启用」），`copyToSlicerIn` 会抛，跳过就是。
   * `place: false`（「下载不放入」）= 这一手整段不做，已经放过的那份保持原样。
   */
  if (place) {
    try {
      copyToSlicerIn(fileName)
    } catch {
      /* 不是切片器配置 —— 与真机一样什么都不做 */
    }
  }
}

const MOCK_LQIP =
  'data:image/svg+xml;base64,' +
  'PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSIyNCIgaGVpZ2h0PSIyNCI+PHJlY3Qgd2lkdGg9IjI0IiBoZWlnaHQ9IjI0IiBmaWxsPSIjZTVlYmYzIi8+PC9zdmc+'

function mockAssetState(assetId: string): AssetState {
  const a = MOCK_GUIDE_ASSETS.find((x) => x.id === assetId)
  const local = a === undefined ? null : `/assets/${a.path}`
  return {
    assetId,
    fileName: a?.path.split('/').at(-1) ?? '',
    sha256: a === undefined ? null : mockGuideSha(a.id),
    dataUrl: local,
    lqip: a === undefined ? null : MOCK_LQIP,
    staleSha: null,
    staleDataUrl: null,
    bundledUrl: null,
  }
}

export const mockApi: MkpApi = {
  /*
   * 校准值写进「我的那一份」（2026-10-08 作者改判：不再是独立的 offsets.json）。
   * 落点带 path（`presets-local/…`），所以在浏览器里可以真的改那份演示正文 ——
   * 校准页保存后重进，`getLocalCopyFor` 读到的就是刚写的值（同一份内存文本）。
   * 真机上是 `local::save_preset_calibration`（按注册表定位、注释一个字节不动）。
   */
  async savePresetCalibration(path, axes) {
    const text = mockLocalText.get(path)
    if (text === undefined) {
      throw new Error(t('mock.calib.readFailed', { path }))
    }
    mockLocalText.set(path, patchMockOffsets(text, axes))
    const at = mockLocal.findIndex((f) => f.path === path)
    if (at >= 0) mockLocal[at] = { ...mockLocal[at], modifiedUnix: nowSec() }
  },

  async analyzeXyPhoto() { return { rejected: 'desktop' } },
  async measureXy() { return { rejected: 'desktop' } },

  async getCalibModels() {
    return calibModels
  },

  async openModel(modelId, opts) {
    /* 浏览器里没有壳、真开不了 —— 把「用哪个打开」照实说出来，真开由桌面版接 */
    console.info(
      '[mock] openModel',
      modelId,
      'slicer =',
      opts?.slicer ?? 'system',
      'slicerApp =',
      opts?.slicerApp ?? '',
    )
  },

  async revealModelFile(modelId) {
    /* 假后端没有文件系统：照实说一声，不假装开了一个窗 */
    console.info('[mock] revealModelFile', modelId)
  },

  async clearModelCache(modelId) {
    /* 假后端没有文件系统：只把动作记下来，状态不会真的变 */
    console.info('[mock] clearModelCache', modelId)
  },

  /*
   * 「其他应用…」—— 浏览器里没有系统选择器，给一份"从选择器来的"演示应用
   * （与 `pickImportFiles` 同一路数：只把流程走通，不装文件系统）。
   * 真机上由 Rust `pick_slicer_app` 给真路径（macOS 是 `.app`、Windows 是 `.exe`）。
   */
  async pickSlicerApp() {
    const mac = /Mac/i.test(navigator.userAgent)
    return mac
      ? { name: 'PrusaSlicer', path: '/Applications/PrusaSlicer.app' }
      : { name: 'PrusaSlicer', path: 'C:\\Program Files\\Prusa3D\\PrusaSlicer\\prusa-slicer.exe' }
  },

  /*
   * 「跟随系统默认」到底指谁 —— 浏览器里**没有系统关联这回事**（没有 LaunchServices、
   * 也没有注册表），所以如实答 `null`：界面回落原来那句话术（"用 .3mf 关联的程序打开"）。
   * 与 `getPostProcessCommand` 同一条口径：这一格是要显示给用户看的**名字**，
   * 编一个像模像样的出来比空着更坏（真机上由 Rust `get_system_slicer_app` 答）。
   */
  async getSystemSlicerApp() {
    return null
  },

  /*
   * 「去系统里改默认应用」：浏览器里一个系统窗口都开不了（没有访达、没有「打开方式」框），
   * **照实拒** —— 与 `getFileUrl` / `checkRemoteUpdate` 同一条口径：这一步是桌面版的事。
   */
  async openDefaultAppSettings() {
    throw new NotImplementedError(
      'openDefaultAppSettings',
      t('mock.preview.noDefaultApp'),
    )
  },

  /*
   * 「自动化」授权面板：浏览器里更没有系统设置可开 —— 照实拒（与上一条同口径）。
   */
  async openAutomationSettings() {
    throw new NotImplementedError(
      'openAutomationSettings',
      t('mock.preview.noSystemSettings'),
    )
  },

  /*
   * 「复制后处理脚本」那一整条命令 —— 浏览器里没有本机可执行物、也没有盘上真实落点，
   * 如实答 `ready: false` + 原因（真机那份由壳现拼：`current_exe()` + 预设绝对落点）。
   * **不编一条假命令**：编出来的东西贴进切片器只会让人以为"复制成功了"，其实指不到东西。
   * 按钮照摆（那是界面规则）—— 点它就显示这一句原因。
   */
  async getPostProcessCommand() {
    return {
      ready: false,
      reason: t('mock.preview.noCommand'),
    }
  },

  /*
   * 钩子那一趟：浏览器里**没有进程** —— 真快照如实答 `null`（模态框不出现），
   * 另两条点不到、真被调也只报"没有在跑"。
   *
   * ★ 只有 **dev 且 URL 带 `?pp=…`** 时给一份假快照 —— 那是给探针用的
   *   （`scripts/probes/pp-modal-height.mjs`：量「结果」与「挪塔那一问」两屏是不是一样高）。
   *   `?pp=result` / `?pp=warn` / `?pp=glue`（开了热床预涂胶）/ `?pp=vh`（可变层高）/
   *   `?pp=debug`（调试那一趟）/ `?pp=relocate` / `?pp=mismatch`。
   *   生产构建里这函数直接 `null`
   *   （`import.meta.env.DEV` 在 build 里是常量 false，整段被摇掉）。
   */
  async getPostProcessRun(): Promise<PostProcessRun | null> {
    if (!import.meta.env.DEV) return null
    /* 第一次问就定下这一屏；之后答复 / 停止换的是同一格（刷新页面即回到场景初始态） */
    if (previewRun === null) previewRun = devPostProcessRun()
    return previewRun
  },

  async cancelPostProcess() {
    if (previewRun === null) {
      throw new NotImplementedError('cancelPostProcess', t('mock.preview.noRun'))
    }
    previewStop(t('mock.report.stopped'))
  },

  async answerPostProcess(questionKind: string, id: string) {
    if (previewRun === null) {
      throw new NotImplementedError('answerPostProcess', t('mock.preview.noRun'))
    }
    if (previewAnswerFails) {
      previewAnswerFails = false
      throw new Error(t('mock.pp.answerLate'))
    }
    if (id === 'stop') {
      previewStop(t('mock.report.stopped'))
      return
    }
    /* 界面先让位给 hero（`answering`），这里把进度走一遍，末尾给结论 */
    previewRun = { ...previewRun, question: null }
    previewPlay(previewOkFinished(questionKind, id))
  },

  async replayPostProcessQuestion() {
    const question = previewRun?.question ?? null
    if (question !== null) previewEmit(POSTPROCESS_QUESTION, question)
  },

  async replayPostProcessRun() {
    const run = previewRun
    if (run === null) return
    previewEmit(POSTPROCESS_STARTED, {
      presetName: run.presetName,
      gcodeName: run.gcodeName,
      preview: run.preview,
    })
    if (run.facts !== null) previewEmit(POSTPROCESS_FACTS, run.facts)
    if (run.progress !== null) previewEmit(POSTPROCESS_PROGRESS, run.progress)
    if (run.question !== null) previewEmit(POSTPROCESS_QUESTION, run.question)
    if (run.finished !== null) previewEmit(POSTPROCESS_FINISHED, run.finished)
  },

  /* ——— 「客户端接发布包」这一轮（P1）新增的十二个 ———
   *
   * 数据来自 `src/api/mockServer/`：那份假后端把 `data/*.json` 的六份上游快照
   * （机型目录 / 参数注册表 / 布局表 / 资产清单 / 套餐 / 切片器文件事实）
   * 合成下面这些形状。6 台机型 / 10 个版本 / 74 条参数 / 43 条带条件。
   *
   * **只答产品仓契约里有的那十二个** —— 工作台那一侧的方法（配方本、套餐定义、
   * 发布检查…）没有搬，契约里没有它们。真机上换成 Rust 侧实现时，换掉的是
   * `mockServer/` 这一整个目录，下面这十二行一行不动。
   */
  async getMachines() {
    return allMachines()
  },

  async checkActivePresetSupport() {
    return true
  },

  async resolveAssetVersions(requests, client) {
    void client
    /* 浏览器 mock 没有后端发布索引：如实返回空结果，不编版本 */
    return requests.map((r) => ({
      assetKind: r.assetKind,
      assetKey: r.assetKey,
      version: null,
      tag: null,
      identity: null,
      publishedAt: null,
      sha256: null,
      compat: 'NoCandidate',
    }))
  },

  async getVersionFiles(machineId, versionId) {
    /* null 的语义是「后端没有这个组合」，不是「这个组合下没文件」 */
    return resolveVersionFiles(machineId, versionId)
  },

  async getLocalFiles() {
    /* 固定演示集合 —— 假后端没有文件系统，见 mockServer/localFiles.ts 文件头 */
    return localFileIds()
  },

  /* 用户线：两份**固定演示**（一份 `.toml` 认得出、一份 `.json` 认不出）+ 这份会话另存出来的 */
  async getLocalPresetFiles() {
    return mockLocal.map((f) => ({ ...f }))
  },

  async getPresetFileHistory() {
    return { summary: {}, entries: [] }
  },

  /* 备注覆盖账（副标题）：整本给 / 改一条。空串也是覆盖（不回退）；null = 恢复默认 */
  async getPresetRemarks() {
    return Object.fromEntries(mockRemarks)
  },

  async setPresetRemark(key, remark) {
    const k = key.trim()
    if (k === '') throw new Error(t('mock.attr.needIdentity'))
    if (remark === null) mockRemarks.delete(k)
    else mockRemarks.set(k, remark.trim())
  },

  /*
   * 改归属：改文件头的 `# machine:` / `# variant:` 两行（与真机同一个闸：
   * 机型与版本都允许自己写；正文一个字节不动）。
   */
  async setLocalPresetMachineVersion(path, machineId, versionId) {
    const mid = machineId.trim()
    const vid = versionId.trim()
    if (mid === '' || vid === '') {
      throw new Error(t('mock.attr.needMachineVersion'))
    }
    const hit = mockLocal.find((f) => f.path === path)
    if (hit === undefined) throw new Error(t('mock.err.movedAway', { path }))
    const text = mockLocalText.get(path)
    if (text !== undefined) {
      mockLocalText.set(path, rewriteMockMachineVariant(text, mid, vid))
    }
    /* 语义上另存：原始云端归属首次定格，之后改回原值也不清标记 */
    if (!hit.ownAttribution) {
      hit.sourceMachineId = hit.basedOnMachineId ?? hit.machineId
      hit.sourceVersionId = hit.basedOnVersionId ?? hit.versionId
    }
    hit.ownAttribution = true
    hit.basedOn = 'own_attribution'
    hit.machineId = mid
    hit.versionId = vid
  },

  async rebindDevSnapshot(path) {
    const hit = mockLocal.find((f) => f.path === path)
    if (hit === undefined) throw new Error(t('mock.err.movedAway', { path }))
    const facts = hit.basedOnFacts
    if (facts !== undefined) {
      facts.needsDevIdentityRebind = false
      facts.identityKind = 'mkp-dev'
    }
    hit.basedOn = 'current'
  },

  /** 只有这份会话另存出来的那份有正文可读（真机上每一份都能读） */
  async readLocalPresetText(path) {
    const text = mockLocalText.get(path)
    if (text === undefined) {
      throw new NotImplementedError(
        'readLocalPresetText',
        t('mock.preview.cannotReadBody'),
      )
    }
    return text
  },

  /*
   * 临时编辑那条链：内存里真的走一遍（改的是临时文件，云端原件一动不动）。
   * 与真机同一个形状 —— 直道里的分岔只有一条：正文来自演示常量而不是 `mkp/` 里的字节。
   */
  async beginPresetEdit(fileName, origin = 'preset', path) {
    /* 两条线的钥匙：云端线认文件名，用户线认路径（用户目录里同名很正常） */
    if (mockDraft !== null && mockDraft.origin === origin && mockDraft.sourceFileName === fileName) {
      if (origin === 'preset' || mockDraft.path === (path ?? null)) {
        return { ...mockDraft, reused: true }
      }
    }
    if (origin === 'local') {
      const rel = path ?? ''
      /* 第九层：读不出来的那份**不给改**（与真机同一个入口闸；消息形状也对齐后端） */
      const entry = mockLocal.find((f) => f.path === rel)
      if (entry?.state === 'unreadable') {
        throw new Error(
          t('mock.preset.unreadable', { file: rel, why: entry.stateDetail ?? t('mock.err.toml') }),
        )
      }
      const raw = mockLocalText.get(rel)
      if (raw === undefined) {
        throw new NotImplementedError(
          'beginPresetEdit',
          t('mock.preview.cannotEditBody', { file: rel }),
        )
      }
      /* 编辑器里给的是正文：那三行来源记录是程序的元数据，不是用户该改的内容 */
      mockDraft = {
        origin,
        sourceFileName: fileName,
        path: rel,
        text: withoutProvenance(raw),
        updatedUnix: nowSec(),
      }
      return { ...mockDraft, reused: false }
    }
    mockDraft = {
      origin,
      sourceFileName: fileName,
      path: null,
      text: MOCK_PRESET_TEXT,
      updatedUnix: nowSec(),
    }
    return { ...mockDraft, reused: false }
  },

  async putPresetDraft(text) {
    if (mockDraft === null) throw new Error(t('mock.edit.none'))
    mockDraft = { ...mockDraft, text, updatedUnix: nowSec() }
  },

  /**
   * 按参数 key 改草稿里的一个值（参数页底座）。
   *
   * 假后端做的与真后端**同一件事**：查字段定义拿 `(section, toml_key)`，把那一行换掉。
   * 但**不做保真**（注释 / 键序）—— 那是 `toml_edit` 的活，浏览器里没有；
   * 这里按行替换已经很够探针用（探针量的是"改值这条路通不通"，不是格式保真）。
   * 真机上的保真由 `presetdata::patch` 的 7 条单测钉着。
   */
  async patchPresetDraft(paramKey, value) {
    patchMockDraft(paramKey, value)
  },

  /* 一次手势的多项改动：逐项改同一份草稿（真后端也是"读一次、叠完、写一次"） */
  async patchPresetDraftBatch(edits, allowInsertKeys, removeKeys) {
    const allow = new Set(allowInsertKeys ?? [])
    for (const key of removeKeys ?? []) {
      if (!allow.has(key)) {
        const section = paramMeta().find((p) => p.key === key)?.section ?? ''
        throw new Error(t('mock.draft.noItem', { section, key }))
      }
    }
    for (const e of edits) patchMockDraft(e.paramKey, e.value, allow.has(e.paramKey))
    for (const key of removeKeys ?? []) removeMockDraftKey(key)
  },

  async discardPresetDraft() {
    mockDraft = null
  },

  /**
   * 草稿里改过的那几项（**冷启动接回草稿层**，2026-10-19）。
   *
   * 与真机 `ipc::local::read_preset_draft_changes` 同一条判据：按注册表把来源与草稿
   * 各抽一份参数值，**值不同才算改动**（注释 / 空行不算）。演示里"重启"就是刷新页面 ——
   * 内存全没了，这条路径正好走得通。
   */
  async readPresetDraftChanges() {
    if (mockDraft === null) return {}
    const base =
      mockDraft.origin === 'preset'
        ? MOCK_PRESET_TEXT
        : withoutProvenance(mockLocalText.get(mockDraft.path ?? '') ?? '')
    const before = readMockParams(base)
    const out: Record<string, string> = {}
    for (const [key, value] of Object.entries(readMockParams(mockDraft.text))) {
      if (before[key] !== value) out[key] = value
    }
    return out
  },

  /*
   * **修改历史账本**（2026-10-17）：浏览器预览里用内存顶替 —— 一份文件一本（钥匙同真机：
   * 哪条线 + 身份），于是"改过 → 关掉 → 再打开还在"这条在预览里也走得通，
   * 只是**退出浏览器就没了**（真机那份在盘上）。
   */
  async getPresetHistory(origin, id) {
    return mockHistory.get(historyKeyOf(origin, id)) ?? { batches: 0, prevSaved: {}, entries: [] }
  },

  async putPresetHistory(origin, id, history) {
    const key = historyKeyOf(origin, id)
    /* 空本 = 没有这一本（与后端"清空就删掉文件"同一条规矩） */
    if (history.entries.length === 0 && history.batches === 0)
      mockHistory.delete(key)
    else
      mockHistory.set(key, {
        batches: history.batches,
        prevSaved: history.prevSaved,
        entries: [...history.entries],
      })
  },

  async clearPresetHistory(origin, id) {
    mockHistory.delete(historyKeyOf(origin, id))
  },

  async getParamUsageStats(windowDays): Promise<ParamUsageStats> {
    const now = Math.floor(Date.now() / 1000)
    const cutoff = windowDays > 0 ? now - windowDays * 86400 : Number.NEGATIVE_INFINITY
    const acc = new Map<string, {
      label: string; tab: string; section: string; unit?: string | null
      keys: Set<string>; batches: number; rawChanges: number; firstTs: number; lastTs: number
      lastFrom: string; lastTo: string
    }>()
    for (const [fileKey, book] of mockHistory.entries()) {
      for (const entry of book.entries) {
        if (entry.state !== 'saved' || entry.fromSync === true) continue
        const ts = entry.tsUnix ?? 0
        if (ts > 0 && ts < cutoff) continue
        const batch = entry.batch ?? -entry.id
        for (const item of entry.items) {
          let cur = acc.get(item.key)
          if (cur === undefined) {
            cur = {
              label: item.label, tab: item.tab, section: item.section, unit: item.unit,
              keys: new Set(), batches: 0, rawChanges: 0, firstTs: ts, lastTs: ts,
              lastFrom: item.from, lastTo: item.to,
            }
            acc.set(item.key, cur)
          }
          cur.rawChanges += 1
          const batchKey = `${fileKey}:${batch}`
          if (!cur.keys.has(batchKey)) { cur.keys.add(batchKey); cur.batches += 1 }
          if (cur.firstTs === 0 || (ts > 0 && ts < cur.firstTs)) cur.firstTs = ts
          if (ts >= cur.lastTs) {
            cur.lastTs = ts; cur.lastFrom = item.from; cur.lastTo = item.to
            cur.label = item.label; cur.tab = item.tab; cur.section = item.section; cur.unit = item.unit
          }
        }
      }
    }
    return {
      windowDays,
      generatedAt: now,
      files: mockHistory.size,
      ignoredFiles: 0,
      totalEntries: [...acc.values()].reduce((n, v) => n + v.rawChanges, 0),
      params: [...acc.entries()].map(([key, v]) => ({
        key, label: v.label, tab: v.tab, tabId: '', section: v.section, sectionId: '',
        known: true, batches: v.batches, rawChanges: v.rawChanges,
        firstTs: v.firstTs, lastTs: v.lastTs, lastFrom: v.lastFrom, lastTo: v.lastTo,
        unit: v.unit ?? null,
      })),
    }
  },
  async getPersonalParamLayout() {
    return mockPersonalLayout
  },
  async savePersonalParamLayout(layout) {
    Object.assign(mockPersonalLayout, layout)
    return mockPersonalLayout
  },
  async resetPersonalParamLayout() {
    mockPersonalLayout.tabOrder = []
    mockPersonalLayout.sectionOrder = {}
    mockPersonalLayout.itemOrder = {}
    mockPersonalLayout.movedItems = {}
  },

  /* 排序面板的导入 / 导出（假后端没有文件系统：流程走通，落点给演示路径） */
  async pickLayoutJson() {
    return '/（文件选择器演示）/参数排序.json'
  },
  async exportPersonalLayout(destDir, json) {
    JSON.parse(json) // 与真机同一条：不是合法 JSON 当场报错
    return `${destDir}/mkpse-param-order-demo.json`
  },
  async importPersonalLayout() {
    /* 假后端读不到盘上那份：按"导入后与当前一致"处理，流程照常走完 */
    return { ...mockPersonalLayout }
  },
  async revealPersonalLayoutExport(path) {
    throw new Error(t('mock.reveal.finder', { path }))
  },

  /* 学习账：真机读 `run/usage.json`；浏览器里读内存（上面 `mockUsage`） */
  async getPresetUsage() {
    return [...mockUsage.entries()].map(([key, e]) => ({
      key,
      count: e.count,
      lastUnix: e.lastUnix,
    }))
  },

  /*
   * **备份**：浏览器预览里**没有家当可打包**（没有数据根），所以照实说没有 ——
   * 不假装打了一份（那会让用户以为自己有备份）。
   */
  async createBackup() {
    throw new NotImplementedError(
      'createBackup',
      t('mock.preview.noBackup'),
    )
  },

  async cancelBackup() {
    /* 浏览器里没有真在跑的备份：取消是幂等的空动作 */
  },

  async inspectBackup() {
    throw new NotImplementedError(
      'inspectBackup',
      t('mock.preview.noRestore'),
    )
  },

  async restoreBackupBlocks() {
    throw new NotImplementedError(
      'restoreBackupBlocks',
      t('mock.preview.noRestore'),
    )
  },

  async restoreBackup() {
    throw new NotImplementedError(
      'restoreBackup',
      t('mock.preview.noRestore'),
    )
  },

  /**
   * 备份框的默认落点。浏览器里没有"系统桌面"这回事：给一个**看得出来是演示**的位置，
   * 与导出计划里那个假桌面同住 `${HOME}/Desktop`。
   */
  async defaultBackupDir() {
    return '/Users/wzy/Desktop'
  },

  /** 「打开位置」在浏览器里没有系统文件管理器：照实说它在真机上会定位哪一份 */
  async revealBackup(path) {
    throw new Error(t('mock.reveal.finder', { path }))
  },

  /* ——— 交互记录 + 导出诊断包 + 打开日志目录 ———
     浏览器里没有 `ui.log`，也没有盘上的日志目录：清单给一份**看得出是演示**的
     假数据（最近三天、三条流各一份），导出照常走完流程，落点还是那个假桌面。 */
  async logUiEvents() {},

  async logExportPlan() {
    const day = (offset: number) => {
      const d = new Date(Date.now() - offset * 86_400_000)
      return d.toISOString().slice(0, 10)
    }
    const files = [2, 1, 0].flatMap((offset) =>
      (['app', 'ui', 'hook'] as const).map((stream) => ({
        name: `${stream === 'app' ? 'supportease.log' : `${stream}.log`}.${day(offset)}`,
        stream,
        day: day(offset),
        bytes: stream === 'hook' ? 4_096 : 18_432,
      })),
    )
    return {
      files,
      bytes: files.reduce((sum, f) => sum + f.bytes, 0),
      from: day(2),
      to: day(0),
      reportCount: 3,
    }
  },

  async defaultLogDir() {
    return '/Users/wzy/Desktop'
  },

  /* 浏览器里没有文件管理器：给一个像样的假日志目录，流程照常走完 */
  async openLogFolder() {
    return '/Users/you/Library/Application Support/MKPSupportEase/logs'
  },

  async exportLogs(dir) {
    return { path: `${dir}/MKP-Logs-demo.zip`, files: 9, bytes: 122_880 }
  },

  async revealLogExport(path) {
    throw new Error(t('mock.reveal.finder', { path }))
  },

  /** 云端线：另存成 `presets-local/<原名>（已修改）.toml`（与 Rust 侧 `local::edited_name` 同一条规则） */
  async commitPresetDraft() {
    if (mockDraft === null) throw new Error(t('mock.edit.noneToSave'))

    /*
     * 用户线（第八层）：**写回它自己** —— 同一个路径、同一份文件，不产生第二份；
     * 来源记录**照抄原来那一段**（出处没变）。与 Rust 侧 `local::save_back` 同一件事。
     */
    if (mockDraft.origin === 'local') {
      const rel = mockDraft.path ?? ''
      const old = mockLocalText.get(rel)
      if (old === undefined) {
        throw new NotImplementedError(
          'commitPresetDraft',
          t('mock.preview.cannotWriteBody', { file: rel }),
        )
      }
      const text = withProvenance(withoutProvenance(mockDraft.text), provenanceBlockOf(old))
      const fileName = rel.slice(rel.lastIndexOf('/') + 1)
      const at = mockLocal.findIndex((f) => f.path === rel)
      if (at >= 0) mockLocal[at] = { ...mockLocal[at], size: text.length, modifiedUnix: nowSec() }
      mockLocalText.set(rel, text)
      mockDraft = null
      return { path: rel, fileName, size: text.length, replaced: true }
    }

    const fileName = mockDraft.sourceFileName.replace(/\.toml$/i, '（已修改）.toml')
    const path = `presets-local/${fileName}`
    /* 与真机同形：写下去的 = 草稿正文 + 尾部来源记录。
       另存**只写 origin、不写履历**（真机 `preset::provenance::write_origin_only`） */
    const label = `delivery/mkp/presets/${mockDraft.sourceFileName}`
    const text = withProvenance(
      withoutProvenance(mockDraft.text),
      provenanceBlock({ file: label, sha256: '0'.repeat(64) }),
    )
    const size = text.length
    const replaced = mockLocal.some((f) => f.path === path)
    const entry: LocalPresetFile = {
      path,
      fileName,
      size,
      modifiedUnix: nowSec(),
      sha256: 'demo0000000000000000000000000000000000000000000000000000000000ff',
      generatedAt: '2026-10-15T05:46:00Z',
      kind: 'mkp_preset',
      /* 刚存出来的那份：假后端不解析 TOML，按演示口径记"能读"（真机上是后端算的） */
      state: 'ok',
      stateDetail: null,
      /* 刚存出来的这份就是基于**当前**目录那一版（演示里那份恰好对得上目录） */
      basedOn: 'current',
    ownAttribution: false,
    sourceMachineId: null,
    sourceVersionId: null,
      basedOnFacts: MOCK_FACTS,
      basedOnLabel: label,
      basedOnRelease: null,
      basedOnMachineId: 'A1',
      basedOnVersionId: 'STANDARD',
      /* 归属与来源那份一致（正文头里也是这两行） */
      machineId: 'A1',
      versionId: 'STANDARD',
      /* 云端另存出来的：出处走尾部来源记录（界面上显示"复制自云端 X"），账本不重复记 */
      provenanceKind: null,
      originPath: null,
      originName: null,
      cloudFile: null,
      versionPublishedAt: null,
      obtainedUnix: null,
    }
    if (replaced) {
      mockLocal[mockLocal.findIndex((f) => f.path === path)] = entry
    } else {
      mockLocal.push(entry)
      /* 另存出来的新文件：落盘那一刻就是它的原文（覆盖别人的分支不碰 —— 那份早就有原文了） */
      mockLocalOrigin.set(path, text)
    }
    mockLocalText.set(path, text)
    mockDraft = null
    /* 另一侧作废：盘上字节换了，「编辑文件」手上那份正文就成了孤儿 */
    mockTextDraft = null
    return { path, fileName, size, replaced }
  },

  /* ---------- 「编辑文件」那条链（2026-10-10：与参数草稿分开存） ---------- */

  /** 「恢复默认值」（编辑文件那颗）读的原文 —— 见 `mockLocalOrigin` 的注释 */
  async readLocalOriginText(path) {
    return mockLocalOrigin.get(path) ?? null
  },

  /**
   * 「恢复默认值」要回到的那一版。浏览器预览没有 `baseline-local`（那是桌面端的
   * 原文镜像），这里如实给 `null` —— 按钮禁用，不编一个"默认"出来。
   */
  async readPresetBaselineValues(path) {
    void path
    return null
  },

  /** 参数草稿的**摘要** —— 预设列表行上的「未保存」标记用。没有草稿就是 `null` */
  async getPresetDraftSummary() {
    if (mockDraft === null) return null
    /*
     * 「真改过才算」的比法**与真机同一口径**（`ipc/local.rs` 的 `get_preset_draft_summary`）：
     *
     *   用户线：草稿正文 vs **去掉来源记录之后**的盘上正文。
     *     ★ 直接拿盘上那份（带着尾部 `[mkp_source]`）去比会**恒判脏** —— `beginPresetEdit`
     *       给编辑器的就是去来源记录的正文（`withoutLineage`，与真机 `strip_for_compare` 同义），
     *       于是"只打开过、一个字没改"也会报未保存，行上那枚橙点当场误亮
     *       （2026-10-19 探针 `params-draft-dot.mjs` 抓到的就是这个）。
     *   云端线：草稿正文 vs 云端原件字节。
     */
    const base =
      mockDraft.origin === 'preset'
        ? MOCK_PRESET_TEXT
        : withoutProvenance(mockLocalText.get(mockDraft.path ?? '') ?? '')
    const clean = base === mockDraft.text
    /* 参数级改动处数（与真机 `draft_changes` 同一口径：值不同才算） */
    const before = readMockParams(base)
    const after = readMockParams(mockDraft.text)
    const changed = Object.keys(after).filter((k) => before[k] !== after[k]).length
    return {
      origin: mockDraft.origin,
      sourceFileName: mockDraft.sourceFileName,
      path: mockDraft.path,
      /* 比不出来（演示里读不到这一份）时保守算脏 */
      dirty: !clean,
      changed: clean ? 0 : Math.max(1, changed),
      /* 统一口径：值改了才算改过（与真机 `draft_edit_state` 同一档位） */
      state: changed > 0 ? ('changed' as const) : ('clean' as const),
      updatedUnix: mockDraft.updatedUnix,
    }
  },

  /** 开始改一份用户预设的正文。已经有同一份（同路径）的草稿就**接着改** */
  async beginTextEdit(fileName, path) {
    if (mockTextDraft !== null && mockTextDraft.path === path) {
      /* ★ `dirty`（2026-10-16）：与盘上字节**比过** —— "有草稿"≠"改过"
         （打开过又关掉也算有草稿）；比不了（演示里读不到这一份）保守算脏，
         与真机 `begin_text_edit` 同一句口径 */
      const raw = mockLocalText.get(path)
      return {
        ...mockTextDraft,
        reused: true,
        dirty: raw === undefined ? true : raw !== mockTextDraft.text,
        /* 浏览器里没有 TOML 解析器 ⇒ problem / missing 恒空（真机由 Rust 校） */
        problem: null,
        missing: [],
        changed: [],
      }
    }
    const raw = mockLocalText.get(path)
    if (raw === undefined) {
      throw new NotImplementedError(
        'beginTextEdit',
        t('mock.preview.cannotEditBody', { file: path }),
      )
    }
    /* 编辑器里这份**带着它自己的来源记录**（在这一份上有效，保存时照写回） */
    mockTextDraft = { fileName, path, text: raw, updatedUnix: nowSec() }
    /* 新建的草稿 = 盘上字节本身，不脏；浏览器里没有 TOML 解析器 ⇒ problem / missing 恒空 */
    return { ...mockTextDraft, reused: false, dirty: false, problem: null, missing: [], changed: [] }
  },

  async putTextDraft(text) {
    if (mockTextDraft === null) throw new Error(t('mock.edit.noBody'))
    mockTextDraft = { ...mockTextDraft, text, updatedUnix: nowSec() }
  },

  /**
   * 实时自检（真机由 Rust 算）：
   * 浏览器里没有 TOML 解析器，也没有原文镜像 ⇒ 一项都报不出来（如实：不是"检查通过"）。
   */
  async checkPresetText() {
    return { problem: null, missing: [], changed: [] }
  },

  /** 保存：正文原子写回同一份用户文件，然后丢草稿 + 作废另一侧 */
  async commitTextDraft() {
    if (mockTextDraft === null) throw new Error(t('mock.edit.noBodyToSave'))
    const rel = mockTextDraft.path
    const at = mockLocal.findIndex((f) => f.path === rel)
    if (at < 0) throw new Error(t('mock.err.movedAway', { path: rel }))
    mockLocalText.set(rel, mockTextDraft.text)
    mockLocal[at] = { ...mockLocal[at], size: mockTextDraft.text.length, modifiedUnix: nowSec() }
    const fileName = rel.slice(rel.lastIndexOf('/') + 1)
    const size = mockTextDraft.text.length
    mockTextDraft = null
    mockDraft = null
    return { path: rel, fileName, size, replaced: true }
  },

  async discardTextDraft() {
    mockTextDraft = null
  },

  /**
   * **身份账本**（派生视图）：只给**来源记录还指着目录里活着的那一版**的那几份 ——
   * 与后端同一条口径（不用持久化账本，"盘就是底账"）。
   */
  async getLocalPresetIndex() {
    return mockLocal
      /* 只有**来源记录还指着目录里活着的那一版**的那几份才进账 */
      .filter((f) => f.basedOn === 'current' || f.basedOn === 'outdated')
      /* 复制出来的那一份不认领（开关开着时才让它进 —— 与真机同一道闸） */
      .filter((f) => mockCopiesFollowCloud || !mockCopyTargets.has(f.path))
      .map((f) => ({
        id: f.path,
        path: f.path,
        fileName: f.fileName,
        cloudSource: mockBaseName(f.basedOnLabel ?? f.fileName),
      }))
  },

  /*
   * 第十层：用户文件管理（改名 / 删除）。与真机同一套规矩，在内存里走一遍 ——
   * 改名要看得见"使用中指针与草稿跟着走"，删除要看得见两道闸（正在使用的 / 还有草稿的）。
   */
  async renameLocalPreset(path, newName) {
    const hit = mockLocal.find((f) => f.path === path)
    if (hit === undefined) throw new Error(t('mock.err.movedAway', { path }))
    const got = mockNormalizeName(hit.fileName, newName)
    if (!got.ok) throw new Error(got.problem)
    const name = got.name
    const dir = path.slice(0, path.length - hit.fileName.length)
    const newPath = `${dir}${name}`
    if (newPath !== path && mockLocal.some((f) => f.path === newPath)) {
      throw new Error(t('mock.name.taken', { name }))
    }
    if (newPath !== path) {
      /* 使用中指针跟着改（指纹原样 —— 字节没动）；草稿跟着改（「接着上次改」不接丢） */
      if (mockActive?.origin === 'local' && mockActive.path === path) {
        mockActive = { ...mockActive, path: newPath, fileName: name }
      }
      if (mockDraft !== null && mockDraft.origin === 'local' && mockDraft.path === path) {
        mockDraft = { ...mockDraft, path: newPath, sourceFileName: name }
      }
      hit.path = newPath
      hit.fileName = name
      const text = mockLocalText.get(path)
      if (text !== undefined) {
        mockLocalText.delete(path)
        mockLocalText.set(newPath, text)
      }
      /* 原文镜像跟着搬家（改名只动名字，不动字节 —— 真机 `move_origin_copy`） */
      const origin = mockLocalOrigin.get(path)
      if (origin !== undefined) {
        mockLocalOrigin.delete(path)
        mockLocalOrigin.set(newPath, origin)
      }
      /* 逐参数「云端更新」决定账按**路径**认这一份 —— 改名之后它得跟到新路径上
         （不跟的话，云端下一次发布会把处理过的项全翻出来） */
      const book = mockParamDecisions.get(path)
      if (book !== undefined) {
        mockParamDecisions.delete(path)
        mockParamDecisions.set(newPath, book)
      }
      /* 出处账那一条跟着改名（`to` 那一头；真机 `provenance::repath`）——
         不跟的话，"这一份是复制来的"这件事改个名就丢了 */
      if (mockCopyTargets.delete(path)) mockCopyTargets.add(newPath)
    }
    return { path: newPath, fileName: name, adjusted: got.adjusted }
  },

  /*
   * 第十一层：另存为一份新的（本地文件 → 本地文件）。与真机同一套规矩：
   * **字节复制**（正文与来源记录原样带过去）→ 新的一份从诞生起就是独立的；
   * 名字由用户自己起（不自动改名）：和原来一样 / 已存在同名都拒；
   * **一个状态都不碰** —— 使用中指针与草稿都还留在原来那份上。
   */
  async copyLocalPreset(path, newName) {
    const hit = mockLocal.find((f) => f.path === path)
    if (hit === undefined) throw new Error(t('mock.err.movedAway', { path }))
    /* 名字太长也照样复制（截断到上限）—— 与真机同一套门槛（不再因长度失败） */
    const got = mockNormalizeName(hit.fileName, newName)
    if (!got.ok) throw new Error(got.problem)
    const name = got.name
    const dir = path.slice(0, path.length - hit.fileName.length)
    const newPath = `${dir}${name}`
    if (newPath === path) throw new Error(t('mock.copy.sameName'))
    if (mockLocal.some((f) => f.path === newPath)) {
      throw new Error(t('mock.name.taken', { name }))
    }
    const text = mockLocalText.get(path)
    if (text !== undefined) {
      mockLocalText.set(newPath, text)
      /* 副本诞生那一刻的字节就是它的原文（真机在 `copy_as_new` 落盘后写镜像） */
      mockLocalOrigin.set(newPath, text)
    }
    mockLocal.push({
      ...hit,
      path: newPath,
      fileName: name,
      modifiedUnix: nowSec(),
      /* 与真机同形：拷贝出来的那份在来路账里记着母本与继承的版本身份 */
      provenanceKind: 'copy' as const,
      originPath: path,
      originName: hit.fileName,
      cloudFile: hit.cloudFile,
      versionPublishedAt: hit.versionPublishedAt,
      obtainedUnix: nowSec(),
    })
    /* 出处账那一条：这份是复制出来的（真机 `copy_local_preset` 里 `provenance::record`） */
    mockCopyTargets.add(newPath)
    return { path: newPath, fileName: name, adjusted: got.adjusted }
  },

  /*
   * 这台机型 / 这个版本，「本地那份」在哪（校准页：初值从它读、保存写它）。
   * 与真机同一套匹配（归属优先、回落来源记录）—— 演示数据里 `A1 涂胶.toml` 就是
   * 来源记录指向 `A1-fast` 的那一份，所以选 A1/快拆版能读到它。
   */
  async getLocalCopyFor(machineId, versionId) {
    const owned = (f: LocalPresetFile) =>
      f.kind === 'mkp_preset' &&
      f.state === 'ok' &&
      (f.machineId ?? f.basedOnMachineId) === machineId &&
      (f.versionId ?? f.basedOnVersionId) === versionId
    /*
     * 与真机 `local_copy_for` 同一条次序（2026-10-20）：**底账正用着的那份**优先，
     * 其次才是第一份匹配的。同一版下有两份（原件 + 复制出来的那份）时，"哪一份在用"
     * 决定校准页读谁 —— 只按 combo 取第一份，切换过去数字不会跟着换。
     */
    const active = mockActive
    const hit =
      mockLocal.find(
        (f) => owned(f) && active !== null && active.origin === 'local' && active.path === f.path,
      ) ?? mockLocal.find(owned)
    if (hit === undefined) return null
    /* 浏览器里没有盘 —— 绝对路径那一件事不在这份数据里（真机上是
       `<appDataDir>/user/presets-local/…`，由 `getPostProcessCommand` 现拼）。 */
    const text = mockLocalText.get(hit.path)
    if (text === undefined) {
      return { fileName: hit.fileName, path: hit.path, axes: null, speed: null }
    }
    return {
      fileName: hit.fileName,
      path: hit.path,
      axes: readMockAxes(text),
      speed: readMockNumber(text, 'speed_limit'),
    }
  },

  /*
   * 第十二层：通用导入入口（假后端的演示）。
   * 真机上源是**真路径**（拖拽 / 系统选择器给的），复制的是它的字节；
   * 假后端里那些外部路径不是真文件 —— 给一份演示正文，其余规矩与真机一致：
   * 只收 .toml、重名不覆盖（改名由界面走）、**一个状态都不碰**。
   */
  async pickImportFiles() {
    /* 浏览器里没有系统选择器：给一份"从选择器来的"演示路径（不撞现有的那种） */
    return ['/（文件选择器演示）/从选择器导进来.toml']
  },
  async stageImport(sources) {
    const taken = new Set(mockLocal.map((f) => f.fileName))
    return sources.map((source) => {
      const fileName = mockBaseName(source)
      if (fileName === '') {
        return {
          source,
          fileName: source,
          state: 'rejected',
          reason: t('mock.import.noFileName'),
        }
      }
      if (!/\.toml$/i.test(fileName)) {
        return {
          source,
          fileName,
          state: 'rejected',
          reason:
            t('mock.import.onlyTomlLong'),
        }
      }
      if (taken.has(fileName)) return { source, fileName, state: 'collision', reason: null }
      taken.add(fileName)
      return { source, fileName, state: 'ready', reason: null }
    })
  },
  async commitImport(items) {
    const outcomes: {
      source: string
      ok: boolean
      path: string
      fileName: string
      message: string
    }[] = []
    for (const item of items) {
      const fileName = mockBaseName(item.source)
      if (!/\.toml$/i.test(fileName)) {
        outcomes.push({
          source: item.source,
          ok: false,
          path: '',
          fileName,
          message: t('mock.import.onlyToml'),
        })
        continue
      }
      let name = fileName
      if (item.newName !== undefined) {
        /* 与真机同形：名字能修的修好（超长截断），不在导入这里因长度失败 */
        const got = mockNormalizeName(fileName, item.newName)
        if (!got.ok) {
          outcomes.push({
            source: item.source,
            ok: false,
            path: '',
            fileName,
            message: got.problem,
          })
          continue
        }
        name = got.name
      }
      const path = `presets-local/${name}`
      if (mockLocal.some((f) => f.path === path)) {
        outcomes.push({
          source: item.source,
          ok: false,
          path: '',
          fileName: name,
          message: t('mock.name.taken', { name }),
        })
        continue
      }
      mockLocalText.set(path, MOCK_IMPORTED_TEXT)
      /* 导入落盘那一刻的字节就是它的原文（真机在 `commit_import` 写镜像） */
      mockLocalOrigin.set(path, MOCK_IMPORTED_TEXT)
      mockLocal.push({
        path,
        fileName: name,
        size: MOCK_IMPORTED_TEXT.length,
        modifiedUnix: nowSec(),
        sha256: 'demo0000000000000000000000000000000000000000000000000000000000ff',
        generatedAt: '2026-10-15T05:46:00Z',
        kind: 'mkp_preset',
        state: 'ok',
        stateDetail: null,
        basedOn: 'unverified',
    ownAttribution: false,
    sourceMachineId: null,
    sourceVersionId: null,
        basedOnFacts: MOCK_FACTS,
        basedOnLabel: null,
        basedOnRelease: null,
        basedOnMachineId: null,
        basedOnVersionId: null,
        /* 导入的裸文件没有归属（文件头里没有那两行）—— 照实 null */
        machineId: null,
        versionId: null,
        /* 与真机同形：导入进来的在来路账里记一档「导入」，没有源身份 / 目录四格 */
        provenanceKind: 'import' as const,
        originPath: null,
        originName: null,
        cloudFile: null,
        versionPublishedAt: null,
        obtainedUnix: nowSec(),
      })
      outcomes.push({ source: item.source, ok: true, path, fileName: name, message: '' })
    }
    return outcomes
  },

  /*
   * 第十三层：在文件管理器里显示。浏览器里没有 Finder / 资源管理器，假后端的"文件"
   * 也只是内存里一条记录 —— 前三步（只认本地文件 / 找得到 / 文件在不在）照真机走，
   * 最后一步如实说它在真机上的样子（不假装打开了）。
   */
  /*
   * 两个落点各自的「打开所在文件夹」（2026-10-13）：假后端没有文件系统，**照实说
   * 它在真机上的样子**，不假装打开了（假装的话浏览器里看着像成了）—— 与 `revealInFolder`
   * / `revealReportExport` 同一条口径。
   */
  async revealDeliveredFile(fileName) {
    throw new Error(
      t('mock.reveal.mkp', { file: fileName }),
    )
  },

  async revealSlicerFile(fileName) {
    throw new Error(
      t('mock.reveal.slicer', { file: fileName }),
    )
  },

  async revealInFolder(path) {
    if (!path.startsWith('presets-local/')) {
      throw new Error(t('mock.reveal.localOnly'))
    }
    if (!mockLocal.some((f) => f.path === path)) {
      throw new Error(t('mock.err.movedAwayRefresh', { path }))
    }
    throw new Error(
      t('mock.reveal.finder', { path }),
    )
  },

  async deleteLocalPreset(path) {
    const i = mockLocal.findIndex((f) => f.path === path)
    if (i === -1) throw new Error(t('mock.err.movedAway', { path }))
    /* 与真机同语义（2026-10-06 一切皆可删）：属于这一份的状态一并清掉，不再拦 */
    if (mockActive?.origin === 'local' && mockActive.path === path) mockActive = null
    if (mockDraft !== null && mockDraft.origin === 'local' && mockDraft.path === path) {
      mockDraft = null
    }
    const file = mockLocal[i]
    const id = `${Math.floor(Date.now() / 1000)}-${i}`
    mockRecovery.unshift({
      id,
      path,
      fileName: file.fileName,
      deletedAt: Math.floor(Date.now() / 1000),
      hasOrigin: mockLocalOrigin.has(path),
      cloudFile: file.cloudFile,
    })
    mockRecoveryFiles.set(id, file)
    const text = mockLocalText.get(path)
    if (text != null) mockRecoveryTexts.set(id, text)
    const origin = mockLocalOrigin.get(path)
    if (origin != null) mockRecoveryOrigins.set(id, origin)

    mockLocal.splice(i, 1)
    mockLocalText.delete(path)
    mockLocalOrigin.delete(path)
    mockRemarks.delete(path)
    mockParamDecisions.delete(path)
  },

  async listRecovery() {
    return [...mockRecovery]
  },

  async restoreLocalPreset(id) {
    const entry = mockRecovery.find((e) => e.id === id)
    const file = mockRecoveryFiles.get(id)
    if (entry === undefined || file === undefined) throw new Error(t('mock.trash.notFound'))
    if (mockLocal.some((f) => f.path === entry.path)) {
      throw new Error(t('mock.trash.nameTaken'))
    }
    mockLocal.push(file)
    const text = mockRecoveryTexts.get(id)
    if (text != null) mockLocalText.set(entry.path, text)
    const origin = mockRecoveryOrigins.get(id)
    if (origin != null) mockLocalOrigin.set(entry.path, origin)
    mockRecoveryFiles.delete(id)
    mockRecoveryTexts.delete(id)
    mockRecoveryOrigins.delete(id)
    const i = mockRecovery.findIndex((e) => e.id === id)
    if (i !== -1) mockRecovery.splice(i, 1)
    return entry.path
  },

  async purgeRecovery(id) {
    const entry = mockRecovery.find((e) => e.id === id)
    if (entry !== undefined) {
      mockDeletedPresets.push({
        id: `deleted_${id}`,
        pid: entry.pid ?? null,
        logicalKey: entry.logicalKey ?? null,
        name: entry.fileName,
        machine: entry.machine ?? null,
        version: entry.version ?? null,
        originalPath: entry.path,
        sha256: null,
        deletedAt: Math.floor(Date.now() / 1000),
        reason: 'permanent_delete',
      })
    }
    mockRecoveryFiles.delete(id)
    mockRecoveryTexts.delete(id)
    mockRecoveryOrigins.delete(id)
    const i = mockRecovery.findIndex((e) => e.id === id)
    if (i !== -1) mockRecovery.splice(i, 1)
  },

  async emptyRecovery() {
    const ids = mockRecovery.map((e) => e.id)
    for (const id of ids) await this.purgeRecovery(id)
    return ids.length
  },

  async readRecoveryText(id: string) {
    const text = mockRecoveryTexts.get(id)
    if (text === undefined) throw new Error(t('mock.trash.notFound'))
    return text
  },

  async readRecoveryParams(id: string) {
    const text = mockRecoveryTexts.get(id)
    const entry = mockRecovery.find((e) => e.id === id)
    if (text === undefined || entry === undefined) throw new Error(t('mock.trash.notFound'))
    return {
      path: `recovery:${id}`,
      fileName: entry.fileName,
      values: {},
      problem: null,
    }
  },

  async listDeletedPresets() {
    return mockDeletedPresets.map((e) => ({ ...e }))
  },

  async clearDeletedPresets() {
    const n = mockDeletedPresets.length
    mockDeletedPresets.length = 0
    return n
  },

  async removeDeletedPreset(id: string) {
    const i = mockDeletedPresets.findIndex((e) => e.id === id)
    if (i === -1) return false
    mockDeletedPresets.splice(i, 1)
    return true
  },

  async replaceLegacyPreset(path: string, cloudFile?: string | null) {
    const hit = mockLocal.find((f) => f.path === path)
    if (hit === undefined) throw new Error(t('mock.err.movedAway', { path }))
    return {
      oldRecoveryId: `mock-${Date.now()}`,
      oldModified: false,
      oldWasActive: false,
      newIdentityId: 'pid_mock_new',
      newPath: `presets-local/A1/STANDARD/main/${cloudFile ?? hit.fileName}`,
      newFileName: cloudFile ?? hit.fileName,
      newLayout: true,
    }
  },

  async getSlicerCopied() {
    return slicerCopied()
  },

  async getSlicerPlacements(fileName) {
    return slicerPlacements(fileName)
  },

  async copyToSlicer(fileName, slicer, account) {
    /* 只改内存，刷新还原。传错类型 / 认不出的切片器或账号会抛 —— 静默成功比报错难查得多。
       同一份再放一遍就是「替换」（真机上切片器目录里那份被换成我们这份） */
    return copyToSlicerIn(fileName, slicer, account)
  },

  async removeSlicerCopies(fileName) {
    /* 同上：只改内存；返回删了几份（真机上就是那几个账号目录里的同名文件） */
    return removeSlicerCopiesIn(fileName)
  },

  async getPresetFiles() {
    return allPresetFiles()
  },

  async getMenu() {
    return menuEntries()
  },

  async getParamMeta() {
    return paramMeta()
  },

  async getMachineParams(machineId, versionId) {
    /* 已按机器过滤掉 machineFilter 不适用的、并排除 deprecated / hidden 的字段 */
    return resolveParams(machineId, versionId)
  },

  /**
   * 「复制链接」要的是云端 URL，而云端地址在**真机的数据源设置**里 ——
   * 浏览器预览里没有它。**照实拒**，不编一个假 URL 让用户复制出去（那比报错糟得多）。
   */
  async getFileUrl() {
    throw new NotImplementedError(
      'getFileUrl',
      t('mock.preview.noSourceUrl'),
    )
  },

  /**
   * 报告页的数据是后处理钩子落在本机的执行账 —— 浏览器里没有那棵树。
   * **照真机 2026-10-10 的记录原样做了一份静态夹具**（`mockServer/reports.ts`）——
   * 报告页很少有人看，先原原本本搬进预览里，以后再改。
   */
  async getReportList() {
    return reportSummaries()
  },

  async getReportDetail(id) {
    return reportDetail(id)
  },

  /* 设置页「清理数据」框预览：演示用占用表（不碰真的 gcode_history） */
  async getReportHistoryUsage() {
    return demoHistoryUsage()
  },

  async clearReportHistory(keepRecentDays) {
    const usage = demoHistoryUsage()
    const keep = new Set(
      keepRecentDays !== null && keepRecentDays > 0
        ? usage.days.filter((d) => d.keep).map((d) => d.day)
        : [],
    )
    const all = demoHistory()
    const kept = all.filter((row) => keep.has(row.day))
    const removed = all.filter((row) => !keep.has(row.day))
    demoHistoryDays = kept
    return {
      keptRecords: kept.reduce((sum, r) => sum + r.records, 0),
      removedRecords: removed.reduce((sum, r) => sum + r.records, 0),
      removedBytes: removed.reduce((sum, r) => sum + r.bytes, 0),
    }
  },

  async getReportExportPlan(id) {
    return reportExportPlan(id)
  },

  /**
   * 演示导出：假后端没有文件系统 —— 把"会落到哪几个路径"原样报回来（页面据此说一句
   * 「已导出」）。真机上这一步是 [`crate::ipc::report::export_report_archive`] 的真复制，
   * 拒绝规则（不覆盖 / 不许指到归档自己）也都在那一侧。
   */
  /**
   * 演示导出。假后端没有文件系统，但**撞名这一条要能演**（2026-11-04）：
   * 同一个落点第二次导出时回一条带 `E_REPORT_EXPORT_EXISTS_001` 的错，
   * 界面上「重新导出」那条路才点得到；`overwrite = true` 时放行。
   *
   * 记的是"这次会话里已经落过的落点"（模块级 Set）：刷新页面就清空 —— 演示环境
   * 里没有必要 pretending 盘上有东西。
   */
  async exportReportArchive(id, dir, compress, overwrite) {
    const paths = reportExportPaths(id, dir, compress)
    const at = paths[0] ?? ''
    if (!overwrite && demoLanded.has(at)) {
      const name = at.split('/').pop() ?? at
      return Promise.reject({
        code: 'INVALID_ARGUMENT',
        /* 句子住字典（假后端也不写死中文），码挂在末尾 —— 与真机 `AppError::text` 同一个形状 */
        message: t('mock.report.exists', { name, code: 'E_REPORT_EXPORT_EXISTS_001' }),
        messageCode: 'E_REPORT_EXPORT_EXISTS_001',
        traceId: '-',
      })
    }
    demoLanded.add(at)
    return paths
  },

  /**
   * 「打开位置」（导出成功之后那一颗）。与 [`revealInFolder`] 同一条：假后端没有
   * 文件系统，**照实说它在真机上的样子**，不假装打开了（假装的话浏览器里看着像成了）。
   */
  async revealReportExport(_id, dir) {
    throw new Error(
      t('mock.reveal.folder', { dir: dir + '\\<基名>\\' }),
    )
  },

  /**
   * 导出**之前**那颗「打开位置」：开的是保存目录本身（落点那层还没建出来）。
   * 同上：假后端没有文件系统，照实说它在真机上会停在哪儿。
   */
  async revealReportExportDir(dir) {
    throw new Error(t('mock.reveal.folder', { dir }))
  },

  /**
   * 信息页那颗「定位」（归档里那一份）。同上：假后端没有文件系统，
   * **照实说它在真机上会选中哪一份** —— 不假装打开了文件管理器。
   */
  async revealReportSource(id, kind) {
    const file = reportExportPlan(id).files.find((f) => f.kind === kind)
    throw new Error(t('mock.reveal.finder', { path: file?.path ?? '' }))
  },

  /**
   * 报告页底部文件清单的拖出：假后端没有系统拖拽，**照实说真机上会拖哪一份**，
   * 不假装拖成功了。
   */
  async startReportFileDrag(id, kind) {
    const file = reportExportPlan(id).files.find((f) => f.kind === kind)
    throw new Error(t('mock.report.drag', { name: file?.name ?? '' }))
  },

  /**
   * 「文件与校验」三行那颗「打开位置」。同上：假后端没有文件系统，**照实说它在
   * 真机上会选中哪一份**（输入 / 输出 / 预设三种角色的路径来自同一份夹具）。
   */
  async revealReportPath(id, role) {
    const d = reportDetail(id)
    const path =
      role === 'input'
        ? (d.inputFile?.path ?? '')
        : role === 'output'
          ? (d.outputFile?.path ?? '')
          : (d.presetPath ?? '')
    throw new Error(t('mock.reveal.finder', { path }))
  },

  /**
   * 「更改位置」那一格。浏览器里没有 `tauri-plugin-dialog` 那套系统选择器：
   * Chromium 有 File System Access API 就真弹一个，没有就退回一个"演示位置" ——
   * 与 [`pickImportFiles`] 同一路数（假后端不装文件系统，只把流程走通）。
   */
  async pickExportDir(current) {
    const pick = (
      window as Window & { showDirectoryPicker?: () => Promise<{ name: string }> }
    ).showDirectoryPicker
    if (pick === undefined) return `${current}/换过的位置`
    try {
      const handle = await pick()
      return `${current.replace(/[\\/]+$/, '')}/${handle.name}`
    } catch {
      /* 用户在系统框里取消：保持原来那个位置（不是错误） */
      return null
    }
  },

  /**
   * 新数据世界的浏览器演示。真机上 Rust 读的是释放进数据根的 catalog.json
   * （真数据、真 SHA、真 definition）；浏览器里没有数据根，给一份同形状的最小演示 ——
   * 数字是编的，形状不编：页面按什么结构读，真机上就读得到。
   * definition（registry）用同一批快照摊，参数页的页签/分组树在两种模式下同源。
   */
  async getRuntimeCatalog() {
    return {
      catalogSchema: 1,
      revision: 'mock000000000000',
      /*
       * 发布时刻：真机上由发布侧写进目录（云端表的「时间」列显示它）。
       * 演示给一个固定值 —— 形状不编，数字编。
       */
      publishedAt: '2026-10-05T08:00:00Z',
      machines: [
        {
          id: 'A1',
          display: 'A1',
          brand: '拓竹 (Bambu Lab)',
          versions: [
            { id: 'STANDARD', name: '标准版' },
            { id: 'FAST', name: '快拆版6月以前' },
          ],
        },
        {
          id: 'A1_MINI',
          display: 'A1 mini',
          brand: '拓竹 (Bambu Lab)',
          versions: [{ id: 'STANDARD', name: '标准版' }],
        },
      ],
      /* 目录登记的**唯一一份**演示数据：另一支消费者是「这个 combo 的套餐」（见该文件头） */
      files: mockCatalogFiles(),
      /* 生成时间：演示也给真形状（交付产物不带这行，真机从内核产物继承） */
      generatedAtByFile: Object.fromEntries(
        mockCatalogFiles()
          .filter((f) => f.kind === 'mkp_preset')
          .map((f) => [f.fileName, '2026-12-06T00:20:39+08:00']),
      ),
      /*
       * 资产登记（真机那份来自 `presets/assets.toml`）。**图片这一档用真 id + 真 path**：
       * 首页大图按 id 查 path 再拼 `/assets/<path>`（2026-10-03 第二刀），
       * 而那几个文件在构建期真被装配进 dist（`tools/assets/plugin.mjs`）——
       * 所以浏览器演示里的大图是**真取到了**，不是画个占位。
       * 其余几档（MKP 产物 / 切片器配置）只登记、不在这里给文件。
       */
      assets: [
        /* 品牌字标（2026-10-03 品牌图正式进资产体系）：**不写 machineId** = 公共素材 */
        {
          id: 'bambu-lab-logo',
          type: 'image',
          name: 'Bambu Lab 字标',
          path: 'brands/bambu-lab-logo.svg',
          delivery: 'bundled',
        },
        {
          id: 'a1-image',
          type: 'image',
          machineId: 'A1',
          name: 'A1 外观图',
          path: 'printers/a1.webp',
          delivery: 'bundled',
        },
        {
          id: 'a1_mini-image',
          type: 'image',
          machineId: 'A1_MINI',
          name: 'A1 mini 外观图',
          path: 'printers/a1mini.webp',
          delivery: 'bundled',
        },
        {
          id: 'a1_mini-variant-image',
          type: 'image',
          machineId: 'A1_MINI',
          name: 'A1 mini 外观图（快拆版）',
          path: 'printers/a1mini-variant.webp',
          delivery: 'bundled',
        },
        {
          id: 'p1s-image',
          type: 'image',
          machineId: 'P1S',
          name: 'P1S 外观图',
          path: 'printers/p1s.webp',
          delivery: 'bundled',
        },
        /*
         * 引导图（2026-12-05）：真机走云端 + SHA 缓存；浏览器演示没有数据根，
         * 用同一批 id / path 指向 dist 装配出来的本地图，逻辑仍走云端描述符。
         */
        ...MOCK_GUIDE_ASSETS.map((a) => ({
          id: a.id,
          type: 'guide',
          name: a.id,
          path: a.path,
          delivery: 'download' as const,
        })),
      ],
      assetLqip: Object.fromEntries(MOCK_GUIDE_ASSETS.map((a) => [a.id, MOCK_LQIP])),
      registry: catalogRegistry(),
      /* 品牌（含品牌图的资产 id）—— 客户端在机型与版本都没图时回落到它 */
      brands: [{ id: 'Bambu Lab', name: '拓竹 (Bambu Lab)', logo: 'bambu-lab-logo' }],
      /*
       * **分组登记**（2026-10-16）—— 与 `presets/assets.toml` 的 `[[groups]]` 同形。
       * 引导图靠它挑"哪张是浅色那张"（从前写死两个资产 id）。
       * ★ 夹具要跟真台账同形：漏了组 ⇒ 那一处引导直接不出图（缺图一路往下落）。
       */
      groups: [
        {
          id: 'open-with',
          name: '「改 .3mf 默认打开方式」引导图',
          members: [
            { asset: 'guide-open-with-light', role: 'light' },
            { asset: 'guide-open-with-dark', role: 'dark' },
          ],
        },
      ],
      tutorials: MOCK_TUTORIALS.map((t): CatalogTutorial => {
        if ('profiles' in t) {
          return {
            ...t,
            steps: [...t.steps],
            pages: [...t.pages],
            profiles: t.profiles.map((p) => ({
              ...p,
              sections: p.sections.map((sc) => ({
                ...sc,
                items: sc.items.map((x) => ({ ...x })),
              })),
            })),
          }
        }
        return { ...t, steps: [...t.steps], pages: [...t.pages] }
      }),
      plates: allPlates(),
    }
  },

  async getAssetState(assetId) {
    return mockAssetState(assetId)
  },

  async loadGuideAsset(assetId) {
    return mockAssetState(assetId)
  },

  /*
   * ★★ 2026-10-14：下载不再是"如实拒" —— **逻辑要真**（作者：「数据假的，
   * 但是它那个逻辑那些要真的呀」）。浏览器里走**同一套状态机**的内存版：
   * `mockDeliver` 发水位、落下载区、洗掉 stale；删除把那份拿走。
   * 界面上「下载 / 更新 / 删除」从此在浏览器里也是**真的会变**的。
   */
  async downloadCatalogFile(fileName, onTick, place) {
    await mockDeliver(fileName, onTick, place ?? true)
    return mockDownloadReceipt(fileName)
  },

  async deleteDeliveryFile(fileName) {
    const before = mockDownloaded.length
    mockDownloaded = mockDownloaded.filter((f) => f.fileName !== fileName)
    if (mockDownloaded.length === before) {
      throw new Error(t('mock.downloads.noFile', { file: fileName }))
    }
    mockDeliveredText.delete(fileName)
  },

  /** 归档区同样是内存态（`mockArchived`，见 `getArchivedFiles`）：删掉对应那条 */
  async deleteArchivedFile(path) {
    const before = mockArchived.length
    mockArchived = mockArchived.filter((a) => a.path !== path)
    if (mockArchived.length === before) {
      throw new Error(t('mock.archive.noFile', { file: path }))
    }
  },

  /* 用回归档那一版：演示里只把这一份的"手上这一版"换回它的旧字节，归档条目留着 */
  async restoreArchivedFile(path) {
    const row = mockArchived.find((a) => a.path === path)
    if (row === undefined) {
      throw new Error(t('mock.archive.noFile', { file: path }))
    }
    mockDownloaded = [
      ...mockDownloaded.filter((f) => f.fileName !== row.fileName),
      {
        fileName: row.fileName,
        downloadedUnix: Math.floor(Date.now() / 1000),
        replacedUnix: null,
        publishedAt: null,
        sha256: row.sha256,
        localModifiedUnix: Math.floor(Date.now() / 1000),
      },
    ]
    mockStale = mockStale.filter((f) => f.fileName !== row.fileName)
  },

  async downloadCatalogFiles(fileNames, onTick, place) {
    /* 逐份走同一条 `mockDeliver`；**一份失败不拖累别人**（与真机同口径），按份给结局 */
    const outcomes: DownloadOutcome[] = []
    for (const fileName of fileNames) {
      try {
        await mockDeliver(fileName, onTick, place ?? true)
        outcomes.push({
          fileName,
          ok: true,
          message: '',
          receipt: mockDownloadReceipt(fileName),
        })
      } catch (e) {
        outcomes.push({ fileName, ok: false, message: String((e as Error)?.message ?? e) })
      }
    }
    return outcomes
  },

  /**
   * 浏览器里没有下载区，也就没有"已经下载的文件"可读 —— **一件一件照实说**：
   *
   * - **切片器配置那几份**（`bbs_config`）：有演示正文（`mockServer/slicerPreset.ts`）——
   *   工艺页左侧默认停在「MKP 工艺」那一档，那一档不给正文就是个空壳；
   * - 别的（MKP 的 toml 那些）：如实拒，不返回空串充数 —— 那是"云端原件"，
   *   造一份等于编造"云端发过这份字节"。
   */
  async readDownloadedText(fileName) {
    const demo = slicerPresetText(fileName)
    if (demo !== null) return demo
    throw new NotImplementedError(
      'readDownloadedText',
      t('mock.preview.noDownloads'),
    )
  },

  /*
   * 数据源（设置页那一格）：真机写 `run/preset-source.json`，浏览器里没有盘 ——
   * 这一档走**内存镜像**（与用户目录 / 使用中指针同一套口径：能走通的就真走，走不通的如实说）。
   * 演示口径：这个假后端**没有内置默认源**（真机的两个内置是构建期注进来的），
   * 所以「使用内置云端源」在这里 = 回到"没配"。
   */
  async getPresetSource() {
    /*
     * 名字**每次读的时候按当前语言现拼**（真机就是这样：`runtime::source::label()`
     * 现取文案表）。存成旧字符串的话，「切了界面语言、源的名字不跟着翻」这个毛病
     * 在浏览器里就演示不出来，也就验不了设置页那条重读。
     */
    if (mockSource === null) return null
    return mockSource.mode === 'custom'
      ? { ...mockSource, label: t('mock.settings.customUrl') }
      : mockSource
  },

  async setPresetSource(mode, customUrl) {
    /* 校验与真机 `runtime::source::normalize_base_url` 同一套（连消息也照抄）：
       只认 http(s)、砍尾斜杠、空地址拒绝 */
    if (mode === 'custom') {
      const url = (customUrl ?? '').trim().replace(/\/+$/, '')
      if (url === '') throw new Error(t('mock.settings.emptyUrl'))
      if (!url.startsWith('http://') && !url.startsWith('https://')) {
        throw new Error(t('mock.settings.badUrl', { url }))
      }
      mockSource = {
        mode: 'custom',
        label: t('mock.settings.customUrl'),
        address: url,
        fromUser: true,
        builtin: [],
        defaultMode: 'gitee',
        builtinDefault: null,
        /* 浏览器里不解析地址：照实说不知道（判据不在这里跑） */
        identity: null,
      }
      return mockSource
    }
    if (mode !== 'github' && mode !== 'gitee') {
      throw new Error(t('mock.settings.badSource', { value: mode }))
    }
    // 演示后端没有内置源：选了内置 = 回到"没配"（与上面那段注释同一口径）
    mockSource = null
    return mockSource as unknown as PresetSource
  },

  async clearPresetSource() {
    mockSource = null
    return null
  },

  async listPresetBranches() {
    return ['main', 'feat/preset-versioning-rework']
  },

  async setPresetBranch(branch: string | null) {
    const base = (mockSource ?? {
      mode: 'gitee',
      label: 'Gitee',
      address: '',
      fromUser: false,
      builtin: [],
      defaultMode: 'gitee',
      builtinDefault: null,
      identity: null,
    }) as unknown as Record<string, unknown>
    mockSource = { ...base, branch } as unknown as PresetSource
    return mockSource
  },

  /*
   * 前端那几格偏好的出厂档（2026-11-18）：浏览器里没有二进制，回的就是出厂那一档 ——
   * 与 `presets/client-defaults.toml` 的 `[Client]` 段同一个值（真机由壳递过来）。
   */
  async getClientDefaults() {
    return { slicer: 'system', guideShow: true, onboardShow: true }
  },

  /*
   * 主题（设置页「外观」那一格）：与数据源同一套口径 —— 内存镜像。
   * 认得出三个字面量才收（消息照抄真机那两条命令的说法），别的如实拒绝。
   */
  async getTheme() {
    return mockTheme
  },

  async setTheme(theme) {
    if (theme !== 'light' && theme !== 'dark' && theme !== 'system') {
      throw new Error(t('mock.settings.badTheme', { value: theme }))
    }
    mockTheme = theme
    return mockTheme
  },

  /* 原生窗口底色是**真窗口**的事，浏览器里没有这一层（演示后端照收不误、什么也不做） */
  async setWindowBackdrop() {
    return undefined
  },

  /*
   * 自动清理（2026-10-13）：与主题同一套口径 —— 内存镜像、回解析后的 boolean。
   * 演示后端不真清盘（浏览器里没有那棵 `gcode_history`），只把这一档记下来。
   */
  async getAutoCleanHistory() {
    return mockAutoClean
  },

  async setAutoCleanHistory(enabled) {
    mockAutoClean = enabled
    return mockAutoClean
  },

  /* 自动检查软件更新（2026-11-05）：与自动清理同一套口径 —— 内存镜像、回解析后的 boolean */
  async getAutoCheckUpdate() {
    return mockAutoCheckUpdate
  },

  async setAutoCheckUpdate(enabled) {
    mockAutoCheckUpdate = enabled
    return mockAutoCheckUpdate
  },

  /* 联网功能：与自动检查同一套口径 —— 内存镜像、回写进去的那一档 */
  async getOnline() {
    return mockOnline
  },

  async setOnline(enabled) {
    mockOnline = enabled
    return mockOnline
  },

  /* 更新渠道（2026-11-20）：与自动检查同一套口径 —— 内存镜像、回写进去的那一档 */
  async getUpdateChannel() {
    return mockUpdateChannel
  },

  async setUpdateChannel(channel) {
    mockUpdateChannel = channel
    return mockUpdateChannel
  },

  /*
   * 「复制出来的也跟着云端更新」（2026-10-20）：与自动清理同一套口径 —— 内存镜像，
   * 回解析后的 boolean。演示里照抄真机的出厂档（关）。
   */
  async getCopiesFollowCloud() {
    return mockCopiesFollowCloud
  },

  async setCopiesFollowCloud(enabled) {
    mockCopiesFollowCloud = enabled
    return mockCopiesFollowCloud
  },

  async setPresetUpdateBinding(
    identityId: string | null,
    path: string | null,
    binding: 'following' | 'paused' | 'detached',
  ) {
    const hit = mockLocal.find((f) => f.path === path || f.identityId === identityId)
    return {
      identityId: hit?.identityId ?? identityId ?? 'pid_mock',
      path: hit?.path ?? path ?? '',
      fileName: hit?.fileName ?? '',
      logicalKey: null,
      basedOn: null,
      upstream: null,
      updateBinding: binding,
      track: null,
    }
  },

  async rebindPresetUpstream(
    identityId: string | null,
    path: string | null,
    assetKey: string,
  ) {
    return {
      identityId: identityId ?? 'pid_mock',
      path: path ?? '',
      fileName: '',
      logicalKey: null,
      basedOn: null,
      upstream: { assetKey },
      updateBinding: 'following' as const,
      track: null,
    }
  },

  async setLogicalPresetName(_logicalKey: string, name: string | null) {
    return { displayName: name ?? null }
  },

  /*
   * 「使用之后自动复制后处理脚本」（2026-11-01）：与上面那条同一套口径 ——
   * 内存镜像、回解析后的 boolean、出厂 = 开。
   *
   * ★ 浏览器里它**真的会生效**（换「使用中」之后抄脚本那条链是前端的），
   *   但 preview 里没有本机可执行物与预设文件，`getPostProcessCommand` 会照实
   *   回 "抄不了" —— 与真机上"没下载就应用"同一条路，不假装抄到了。
   */
  async getAutoCopyScript() {
    return mockAutoCopyScript
  },

  async setAutoCopyScript(enabled) {
    mockAutoCopyScript = enabled
    return mockAutoCopyScript
  },

  /*
   * 「下载之后自动设为使用中」（2026-11-18）：同一套口径 —— 内存镜像、出厂 = 开。
   * 读者是预设页「云端 → MKP 配置」那颗「下载」（下载完接着走 `applyActivePreset`）。
   */
  async getAutoUseAfterDownload() {
    return mockAutoUseAfterDownload
  },

  async setAutoUseAfterDownload(enabled) {
    mockAutoUseAfterDownload = enabled
    return mockAutoUseAfterDownload
  },

  /*
   * 后处理偏好（2026-10-17）：与主题同一套口径 —— 内存镜像。
   * 出厂档**照抄后端那一份**（`runtime::app_state::PostprocPrefs::resolved`），
   * 量程也照抄；这里不另发明一套默认值，否则浏览器里看到的样子会与真机不同。
   */
  /**
   * 浏览器预览里的「默认点位」。
   *
   * 真机那份从随包预设解析（`ipc::prefs::get_debug_anchors`）；预览没有内核，
   * 这里给两台机器的样子，别让那张表空着。值取自随包预设，改预设时顺手同步。
   */
  /** 预览里没有真实偏好可读：两列都给同一份出厂档（点「恢复默认」看不出差别） */
  async getClientPrefsView() {
    const factory = {
      theme: 'system',
      locale: 'system',
      autoCleanHistory: true,
      autoCheckUpdate: true,
      copiesFollowCloud: false,
      autoCopyScript: true,
      autoUseAfterDownload: true,
      source: 'gitee',
    }
    return { current: factory, factory }
  },

  /* 预览里没有盘上状态要清：界面靠随后那次回读刷新 */
  async resetClientPrefs() {
    return { ok: true }
  },
  async getDebugAnchors() {
    return [
      { machine: 'A1', rows: [{ variant: 'fast261111', mountWaitX: 256, mountWaitY: null, mountX: 267, unmountWaitX: 256, unmountWaitY: null, unmountX: 274 }] },
      { machine: 'P1S', rows: [{ variant: 'lite', mountWaitX: 20, mountWaitY: 7, mountX: 1, unmountWaitX: 246, unmountWaitY: 0, unmountX: 256 }] },
    ]
  },
  async getPostprocPrefs() {
    /* 与后端 `resolved()` 同一个口径：没选过 = 2 秒，0 = 关了 */
    const dwell = mockPostproc.debugDwellSec
    const resolved: ResolvedPostprocPrefs = {
      notifyOnFinish: mockPostproc.notifyOnFinish ?? true,
      uiMode: mockPostproc.uiMode ?? 'gui',
      autoTopOnAsk: mockPostproc.autoTopOnAsk ?? true,
      glueBottomEnabled: mockPostproc.glueBottomEnabled ?? false,
      underSupportEnabled: mockPostproc.underSupportEnabled ?? false,
      underSupportMm: mockPostproc.underSupportMm ?? 0.5,
      skipVibrationCalibration: mockPostproc.skipVibrationCalibration ?? true,
      suppressAmsUnload: mockPostproc.suppressAmsUnload ?? true,
      directSkipLoad: mockPostproc.directSkipLoad ?? true,
      directSkipBedLeveling: mockPostproc.directSkipBedLeveling ?? true,
      endStageRetractEnabled: mockPostproc.endStageRetractEnabled ?? true,
      beginStageRetractEnabled: mockPostproc.beginStageRetractEnabled ?? true,
      beginStageRetractZLiftMm: mockPostproc.beginStageRetractZLiftMm ?? 5,
      calibrationSafeLiftMm: mockPostproc.calibrationSafeLiftMm ?? 10,
      debugModeEnabled: mockPostproc.debugModeEnabled ?? false,
      debugWaitX: mockPostproc.debugWaitX ?? 20,
      debugMountWaitX: mockPostproc.debugMountWaitX ?? null,
      debugMountX: mockPostproc.debugMountX ?? 267,
      debugUnmountWaitX: mockPostproc.debugUnmountWaitX ?? null,
      debugUnmountX: mockPostproc.debugUnmountX ?? 276,
      debugSpeed: mockPostproc.debugSpeed ?? 10000,
      debugWaitY: mockPostproc.debugWaitY ?? 0,
      debugMountWaitY: mockPostproc.debugMountWaitY ?? null,
      debugMountY: mockPostproc.debugMountY ?? null,
      debugUnmountWaitY: mockPostproc.debugUnmountWaitY ?? null,
      debugUnmountY: mockPostproc.debugUnmountY ?? null,
      debugMoveY: mockPostproc.debugMoveY ?? false,
      debugRepeat: mockPostproc.debugRepeat ?? 1,
      debugDwellSec: dwell === undefined || dwell === null ? 2 : dwell > 0 ? dwell : null,
      debugTravelSpeed: mockPostproc.debugTravelSpeed ?? 20000,
      debugUseTravelSpeed: mockPostproc.debugUseTravelSpeed ?? false,
      debugCustomGcode: mockPostproc.debugCustomGcode ?? null,
      zCalibrationDwellSec: mockPostproc.zCalibrationDwellSec ?? 2,
      xyCalibrationDwellSec: mockPostproc.xyCalibrationDwellSec ?? 3,
      bedGlueEnabled: mockPostproc.bedGlueEnabled ?? false,
      bedGlueAllModels: mockPostproc.bedGlueAllModels ?? false,
      bedGlueSpeedMmS: mockPostproc.bedGlueSpeedMmS ?? 30,
      bedGluePreheatTempC: mockPostproc.bedGluePreheatTempC ?? 30,
      bedGlueWaitSeconds: mockPostproc.bedGlueWaitSeconds ?? 0,
      forceCalibrationMode: mockPostproc.forceCalibrationMode ?? false,
      autoTowerPosition: mockPostproc.autoTowerPosition ?? 'ask',
      calibrationTowerWipeEnabled: mockPostproc.calibrationTowerWipeEnabled ?? true,
    }
    return {
      raw: mockPostproc,
      resolved,
      /*
       * 出厂档：**照抄 `presets/client-defaults.toml` 的 `[Prefs]`**。
       *
       * 浏览器预览没有内核，读不到那份文件 —— 改了默认值要同步这里，
       * 否则「恢复默认」的对比框在预览里显示的是旧值（真机不受影响）。
       */
      factory: {
        notifyOnFinish: true,
        uiMode: 'gui',
        autoTopOnAsk: true,
        forceCalibrationMode: false,
        skipVibrationCalibration: true,
        suppressAmsUnload: true,
        directSkipLoad: true,
        directSkipBedLeveling: true,
        endStageRetractEnabled: true,
        beginStageRetractEnabled: true,
        beginStageRetractZLiftMm: 5,
        calibrationSafeLiftMm: 10,
        zCalibrationDwellSec: 2,
        xyCalibrationDwellSec: 3,
        underSupportEnabled: true,
        underSupportMm: 0.5,
        glueBottomEnabled: false,
        bedGlueEnabled: false,
        bedGlueAllModels: false,
        bedGlueSpeedMmS: 30,
        bedGluePreheatTempC: 30,
        bedGlueWaitSeconds: 0,
        autoTowerPosition: 'ask',
        calibrationTowerWipeEnabled: true,
      },
      limits: {
        zDwell: { min: 1, max: 20 },
        xyDwell: { min: 1, max: 10 },
        zLift: { min: 5, max: 30 },
        calibLift: { min: 6, max: 20 },
        underSupport: { min: 0, max: 2 },
        bedGlueSpeedMmS: { min: 5, max: 100 },
        bedGluePreheatTempC: { min: 1, max: 70 },
        bedGlueWaitSeconds: { min: 0, max: 300 },
      },
    }
  },

  async setPostprocPrefs(prefs) {
    mockPostproc = prefs
    return { ok: true }
  },

  /* 浏览器里没有钩子，也就没有"残留状态"——照实说，不假装清掉了什么 */
  async resetPostProcessState() {
    return t('mock.preview.noRunning')
  },

  /*
   * 应用本体那三条（2026-10-17 两条 / 2026-11-01 加「清理数据」）。
   *
   * `openPresetFolder` 给一个**像样的假路径**：这一行要显示"东西放哪"，
   * 空字符串会让界面画出一个没有意义的空行。
   *
   * `clearAppData` 与 `uninstall` **都不许在浏览器里演成功** —— 那是不可逆动作，
   * 在预览里"假装清掉了 / 卸掉了"比报错更糟（用户会以为真清了）。
   * 照实抛 `NotImplementedError`。
   */
  async openPresetFolder() {
    return '/Users/you/Library/Application Support/MKPSupportEase/presets-local'
  },

  async getDataUsage() {
    return {
      root: '/Users/you/Library/Application Support/SupportEase',
      bytes: demoHistoryUsage().bytes + 12 * 1024 * 1024,
    }
  },

  async clearAppData() {
    throw new NotImplementedError(t('mock.preview.noClearData'))
  },

  async uninstall(cleanData: boolean) {
    void cleanData
    throw new NotImplementedError(t('mock.preview.noUninstall'))
  },

  /*
   * 界面语言（2026-10-25）：与主题同一套口径 —— 内存镜像、认档才收。
   * 浏览器演示里它也真的生效（字典是前端的，换档即换字），所以这一条不是空转。
   */
  async getLocale() {
    return mockLocale
  },

  async setLocale(locale: LocalePref) {
    /* 四本字典就四种语言（`LocalePref` 里的 `system` 另算）：演示里少一档就等于
       "切到日语没反应"，看着像产品坏了 —— 认档跟真机同一个集合 */
    if (
      locale !== 'system' &&
      locale !== 'zh-CN' &&
      locale !== 'zh-TW' &&
      locale !== 'ja' &&
      locale !== 'en'
    ) {
      throw new Error(t('mock.settings.badLocale', { value: locale }))
    }
    mockLocale = locale
    return mockLocale
  },

  /*
   * 主窗怎么摆（2026-10-17）：与主题同一套口径 —— 内存镜像、认档才收。
   * 窗口行为空转：浏览器里那扇窗不是我们能摆的，"置顶 / 窄窗"只在真机上有体感。
   */
  async getWindowPrefs() {
    return { pin: mockPin, compact: mockCompact }
  },

  /* 第二个参数（`onBbs`）在演示后端没有读者：浏览器里本来就没有"置顶"这件事 */
  async setPin(pin: PinPref) {
    if (pin !== 'off' && pin !== 'page' && pin !== 'always') {
      throw new Error(t('mock.settings.badPin', { value: pin }))
    }
    mockPin = pin
    return mockPin
  },

  /* 与真后端同一条算式（`ipc::window_layout::pin_window`）：临时置顶 或 档位那一层 */
  async applyPin(onBbs: boolean, askTop: boolean) {
    return askTop || mockPin === 'always' || (mockPin === 'page' && onBbs)
  },

  /* 与真后端同一套口径（2026-10-17 作者第二轮）：**小窗一开就置顶，还原时把置顶放回去** */
  async setCompact(compact: boolean) {
    if (compact === mockCompact) return mockCompact
    if (compact) {
      mockPinBeforeCompact = mockPin
      mockPin = 'always'
    } else if (mockPin === 'always' && mockPinBeforeCompact !== null) {
      mockPin = mockPinBeforeCompact
      mockPinBeforeCompact = null
    }
    mockCompact = compact
    return mockCompact
  },

  /* —— baseline + 对比台（2026-10-08）：固定演示版本账 + 从演示正文里读写参数 ——
     真机上第一条读目录 + 版本链、第二条读隐藏 baseline、后两条读写用户那份文件本身。 */
  async getCloudVersions(fileName?: string | null) {
    const want = fileName?.trim()
    return MOCK_PRESET_VERSIONS.filter((v) => !want || v.fileName === want).map((v) => ({ ...v }))
  },

  async readPresetParams(path: string): Promise<PresetParamValues> {
    const text = mockLocalText.get(path)
    const fileName = path.split('/').pop() ?? path
    if (text === undefined) {
      return { path, fileName, values: {}, problem: t('mock.err.notFound', { path }) }
    }
    return { path, fileName, values: readMockParams(text), problem: null }
  },

  async savePresetParams(path: string, edits: ParamEdit[]) {
    const text = mockLocalText.get(path)
    if (text === undefined) throw new Error(t('mock.err.notFoundUntouched', { path }))
    let next = text
    for (const e of edits) {
      const def = rawParamDefs().find((d) => d.key === e.paramKey)
      if (def === undefined) throw new Error(t('mock.params.unknown', { param: e.paramKey }))
      next = patchMockParam(next, def, e.value)
    }
    if (next === text) return
    mockLocalText.set(path, next)
    const at = mockLocal.findIndex((f) => f.path === path)
    if (at >= 0) mockLocal[at] = { ...mockLocal[at]!, size: next.length, modifiedUnix: nowSec() }
  },

  /* —— 逐参数「云端更新」（2026-10-09）：内存夹具里的三方账 + 采用·保持 ——
     真机上第一条读我那份文件 + 隐藏 baseline + 目录里那一版；第二条结构保真地写那几项。
     `fetchMissing` 在假后端里没有对应的动作（没有网络），形状照留。 */
  async getPresetParamSync(path: string, fetchMissing?: boolean) {
    /* 假后端没有网络可发：`fetchMissing` 在这里没有对应的动作，形状照留（真机上有） */
    void fetchMissing
    /* 复制件不认云端 ⇒ 整本账都不给它（与真机同一道闸、同一个开关） */
    if (!mockCopiesFollowCloud && mockCopyTargets.has(path)) return null
    return mockSyncOf(path)
  },

  async applyPresetParamDecisions(path: string, decisions: ParamDecision[]) {
    const text = mockLocalText.get(path)
    if (text === undefined) throw new Error(t('mock.err.notFound', { path }))
    const before = mockSyncOf(path)
    const current =
      before.cloudFileName === null ? undefined : mockParamCurrent.get(before.cloudFileName)
    if (current === undefined) {
      throw new Error(t('mock.cloud.bodyNotLocal'))
    }
    /*
     * 与真机同一条写规矩（2026-10-20）：**以云端当前版正文为骨架**重写这一份 ——
     * 注释 / 时间戳 / 云端新增的字段跟着新版进来，值按决定填（采用 = 云端新值，
     * 其余 = 我这份现在写着的值）。于是"应用 0 项"也真写：值一个不动，来源记录推进。
     */
    const kinds = new Map<string, ParamDecisionKind>()
    const book = mockParamDecisions.get(path) ?? new Map()
    for (const d of decisions) {
      if (d.kind !== 'adopt' && d.kind !== 'hold') {
        throw new Error(t('mock.adopt.badKind', { value: d.kind }))
      }
      if (d.kind === 'adopt') {
        const value = before.entries.find((e) => e.key === d.paramKey)?.cloudNew
        if (value === null || value === undefined) {
          throw new Error(t('mock.adopt.noValue', { param: d.paramKey }))
        }
      }
      kinds.set(d.paramKey, d.kind)
      book.set(d.paramKey, { sha256: current.sha256, kind: d.kind })
    }
    const localValues = readMockParams(text)
    const cloudValues = readMockParams(current.text)
    let skeleton = current.text
    for (const def of rawParamDefs()) {
      const want = kinds.get(def.key) === 'adopt' ? cloudValues[def.key] : localValues[def.key]
      if (want === undefined || cloudValues[def.key] === undefined) continue
      if (cloudValues[def.key] === want) continue
      skeleton = patchMockParam(skeleton, def, want)
    }
    /*
     * 来源记录：这一批之后**还有落下的待处理项**就不推（那几项还得挂着）；
     * 都处理了（包括"一项都没有"）⇒ 出处换成云端当前版，「有新版」收场。
     */
    const remaining = before.entries.filter((e) => e.pending && !kinds.has(e.key)).length
    /*
     * 整份接受这一版 ⇒ **追加一条履历**（真机 `apply_at` 那支）。
     * 履历的时间是**这一版云端发布时刻**；`generated_at` / mtime 一律不拿来顶。
     * 部分更新（还剩待处理项）⇒ 记录原样保留，序号不前进。
     */
    const block =
      remaining === 0
        ? ((): string => {
            const prev = provenanceBlockOf(text)
            const historyEntry = provenanceBlock(
              {
                file: `delivery/mkp/presets/${before.cloudFileName ?? ''}`,
                at: mockCloudPublishedAt(),
                sha256: current.sha256,
              },
              [mockCloudPublishedAt()],
            )
              .split('\n')
              .filter((line) => line.startsWith('[[mkp_source.history]]') || line.startsWith('at =') || line.startsWith('sha256 =') || line.startsWith('file ='))
              .filter((line) => !line.startsWith('[[mkp_source.history]]'))
              .join('\n')
            /* 同一版重复合并不重复记：末条摘要相同就原样保留 */
            return prev.includes(`sha256 = "${current.sha256}"`)
              ? prev
              : `${prev}\n[[mkp_source.history]]\n${historyEntry}`
          })()
        : provenanceBlockOf(text)
    const next = withProvenance(skeleton, block)
    const at = mockLocal.findIndex((f) => f.path === path)
    if (next !== text) {
      mockLocalText.set(path, next)
      if (at >= 0) mockLocal[at] = { ...mockLocal[at]!, size: next.length, modifiedUnix: nowSec() }
    }
    /* 清单上那一格「基于哪一版」跟着走（真机上它就是从文件头来源记录算出来的） */
    if (at >= 0 && remaining === 0) {
      mockLocal[at] = {
        ...mockLocal[at]!,
        basedOn: 'current',
    ownAttribution: false,
    sourceMachineId: null,
    sourceVersionId: null,
        basedOnFacts: MOCK_FACTS,
        basedOnLabel:
          before.cloudFileName === null
            ? mockLocal[at]!.basedOnLabel
            : `delivery/mkp/presets/${before.cloudFileName}`,
        basedOnRelease: mockHeaderOf(current.text, 'release_time'),
      }
    }
    mockParamDecisions.set(path, book)
    return mockSyncOf(path)
  },

  /* 盘就是底账 —— 浏览器没有盘，这里给的是**内存下载区**（可变，见 `mockDownloaded`）：
     两份对得上目录、一份对不上。三个读合起来才够预设页画三态，这是其中两个 */
  async getDownloadedFiles() {
    return [...mockDownloaded]
  },

  async getStaleFiles() {
    return [...mockStale]
  },

  /*
   * 第 6 层：认得出是哪一版吗。演示集合与上面两条对齐 ——
   *   `A1-fast.toml` 盘上那份**就是归档里那一版**（下面 `getArchivedFiles` 给的那条），
   *                所以它是「旧版本」，证据是那条归档路径；
   *   `A1mini-standard.toml` 与目录、归档都对不上 → 「内容异常」。
   * 真机上这两档都是算出来的（见 `runtime::delivery::trust_entries`），不记账本。
   */
  async getDeliveryTrust() {
    return [
      { fileName: 'A1-fast.toml', verdict: 'old' as const, archivedPath: 'archive/delivery/mkp/presets/A1-fast.toml' },
      { fileName: 'A1mini-standard.toml', verdict: 'tampered' as const, archivedPath: null },
    ]
  },

  /*
   * 归档区：浏览器里没有盘，给一条**固定演示** —— 让"这一份有旧版本"那一格画得出来。
   * 真机上它是扫 `archive/` 得到的（换版本时被换下来的那一份）。
   * 认人那三格（机型 / 版本 / kind）跟着演示的那条走 —— 形状不编，数字编。
   * 两个时间各是各：`publishedAt` 是这一版云端发布时刻、`replacedUnix` 是被换下的时刻。
   */
  async getArchivedFiles() {
    return [...mockArchived]
  },

  /** 读归档里的正文要真的盘（浏览器里没有）：与 downloadCatalogFile 同一条口径，不假装 */
  async readArchivedText() {
    throw new NotImplementedError(
      'readArchivedText',
      t('mock.preview.noArchive'),
    )
  },

  /* 使用中指针（新数据世界的第一个用户状态）：浏览器里记在内存，刷新即还原 */
  async getActivePreset() {
    if (mockActive === null || mockActive.origin !== 'local') return mockActive
    /* 真机那一份的身份由文件头派生：用户改过归属就得跟着变，浏览器演示同口径 */
    const hit = mockLocal.find((f) => f.path === mockActive?.path)
    if (hit === undefined) return mockActive
    return {
      ...mockActive,
      machineId: hit.machineId ?? hit.basedOnMachineId ?? '',
      versionId: hit.versionId ?? hit.basedOnVersionId ?? '',
    }
  },

  /*
   * 两条线一个入口，浏览器里**两条线的处境不一样**，照实分开：
   *
   *   用户线（`presets-local/…`）  假后端有一份**内存里的用户目录**（上面那两份演示），
   *                             所以这一档能真的走一遍：记指针、界面立刻变「已应用」
   *   云端线（`mkp/…`）           浏览器里没有下载区、也没有那份字节，**校验无从谈起** ——
   *                             与 downloadCatalogFile 同一条口径：如实拒，不假装成功
   */
  async applyActivePreset(fileName, origin, path) {
    if (origin !== 'local') {
      throw new NotImplementedError(
        'applyActivePreset',
        t('mock.preview.noBytes', { file: fileName }),
      )
    }
    /*
     * ★★ 2026-10-14：按**真实后端的三条闸**校验（`ipc/catalog.rs::apply_active_preset`
     * 的 `ActiveOrigin::Local` 那一支），不能再"存下来就完事" —— 假后端里能过、
     * 真机被拒，就会把"路不对"误判成"界面点不动"（作者 2026-10-14 那次正是如此）。
     *
     *   ① 必须给路径（后端 `path.ok_or_else`：用自己那份要给出它在用户根里的路径）
     *   ② 只认用户根那一格（后端 `check_local_prefix`：`presets-local/` 开头 + 不许穿越）
     *   ③ 必须是一份 MKP 预设（后端 `kind_of`：`.toml`）
     * 加上原来的"文件得在、内容得读得出来"。
     */
    if (path === undefined || path === '') {
      throw new Error(t('mock.user.pathRequired'))
    }
    /* ② 前缀闸：与后端同一句话的形状（`只读用户自己的预设（要 … 开头，给的是 …）`） */
    if (!path.startsWith(LOCAL_PREFIX)) {
      throw new Error(
        t('mock.user.onlyUserPresets', { prefix: LOCAL_PREFIX, path }),
      )
    }
    if (path.slice(LOCAL_PREFIX.length).split('/').includes('..')) {
      throw new Error(t('mock.user.noDotDot', { path }))
    }
    /* ③ 类型闸（后端 `kind_of`：只认 `.toml`；大小写不敏感，但用户文件里只认预设） */
    if (!fileName.toLowerCase().endsWith('.toml')) {
      throw new Error(
        t('mock.user.notPreset', { file: fileName }),
      )
    }
    const hit = mockLocal.find((f) => f.path === path)
    if (hit === undefined) throw new Error(t('mock.user.noSuchFile', { path }))
    /* 第九层：读不出来的那份**不许应用**（真机入口闸会拒；消息形状对齐后端） */
    if (hit.state === 'unreadable') {
      throw new Error(
        t('mock.preset.unreadable', { file: hit.path, why: hit.stateDetail ?? t('mock.err.toml') }),
      )
    }
    mockActive = {
      origin: 'local',
      fileName: hit.fileName,
      path: hit.path,
      /* 指纹是应用那一刻的字节摘要；浏览器里没有真字节，用路径占位（形状不编） */
      sha256: `mock:${hit.path}`,
      machineId: hit.machineId ?? hit.basedOnMachineId ?? '',
      versionId: hit.versionId ?? hit.basedOnVersionId ?? '',
      intact: true,
    }
    return mockActive
  },

  async clearActivePreset() {
    mockActive = null
  },

  /*
   * 云端表那两个动作（2026-10-09 改判）：下载 / 更新 = 取回交付预设 + 落一份我的工作副本。
   * **不改「当前使用」** —— 使用是本地表那颗按钮的事。
   *
   * 浏览器里**没有下载区**，所以照实分两档：
   *   演示集合里已有（`MOCK_DOWNLOADED`）→ 当成"本机已有当前版"，
   *                                        然后落 `presets-local/<原名>`（没有的话）；
   *   没有                              → 取不回来，如实抛（与 `downloadCatalogFile` 同一口径）。
   *
   * 与真机同一个形状：用户只面对 `presets-local/` 里那一份，云端原件留在内部。
   */
  async fetchCloudPreset(fileName, renameIfTaken = false) {
    const hit = mockPresetFile(fileName)
    if (hit === undefined) throw new Error(t('mock.catalog.noFile', { file: fileName }))
    /*
     * ★★ 2026-10-14：原来这里有个闸 —— 演示集合里没有的那份**直接拒**。
     * 现在**逻辑要真**：目录里登记的任何一份都能取回（内存里模拟一次交付，
     * 与 `downloadCatalogFile` 同一条 `mockDeliver`，只是不给水位 —— 真机这条路也没水位）。
     */
    await mockDeliver(fileName)
    const path = `presets-local/${fileName}`
    const existing = mockLocal.find((f) => f.path === path)
    const created = existing === undefined
    if (created) {
      const label = `delivery/mkp/presets/${fileName}`
      const text = withProvenance(
        [
          `# machine: ${hit.machineId}`,
          `# variant: ${hit.versionId.toLowerCase()}`,
          MOCK_PRESET_TEXT,
        ].join('\n'),
        provenanceBlock({ file: label, at: '2026-10-06T03:34:17Z', sha256: '0'.repeat(64) }),
      )
      mockLocalText.set(path, text)
      mockLocal.push({
        path,
        fileName,
        size: text.length,
        modifiedUnix: nowSec(),
        sha256: 'demo0000000000000000000000000000000000000000000000000000000000ff',
        generatedAt: '2026-10-15T05:46:00Z',
        kind: 'mkp_preset',
        state: 'ok',
        stateDetail: null,
        basedOn: 'current',
    ownAttribution: false,
    sourceMachineId: null,
    sourceVersionId: null,
        basedOnFacts: MOCK_FACTS,
        basedOnLabel: label,
        basedOnRelease: '2026-10-06 03:34:17',
        basedOnMachineId: hit.machineId,
        basedOnVersionId: hit.versionId,
        machineId: hit.machineId,
        versionId: hit.versionId,
        /* 它是从云端原件落下来的：来路记成「下载」，不是拷贝 */
        provenanceKind: 'download' as const,
        originPath: null,
        originName: null,
        cloudFile: fileName,
        versionPublishedAt:
          MOCK_PRESET_VERSIONS.find((v) => v.fileName === fileName && v.current)
            ?.publishedAt ?? null,
        obtainedUnix: nowSec(),
      })
    }
    /*
     * 撞名（2026-10-10）：本机已经有一份同名的 ——
     * 默认不动它（把"谁占了 + 会改成什么"交给界面问）；用户同意后的那次调用按
     * 没被占的名字再落一份新的，原来那份一个字节不动。
     */
    if (created) {
      return { fetched: false, created, fileName, path, receipt: mockDownloadReceipt(fileName) }
    }
    if (renameIfTaken) {
      const name = mockUntakenName(fileName)
      const newPath = `presets-local/${name}`
      const label = `delivery/mkp/presets/${fileName}`
      const text = withProvenance(
        [
          `# machine: ${hit.machineId}`,
          `# variant: ${hit.versionId.toLowerCase()}`,
          MOCK_PRESET_TEXT,
        ].join('\n'),
        provenanceBlock({ file: label, at: '2026-10-06T03:34:17Z', sha256: '0'.repeat(64) }),
      )
      mockLocalText.set(newPath, text)
      mockLocal.push({
        path: newPath,
        fileName: name,
        size: text.length,
        modifiedUnix: nowSec(),
        sha256: 'demo0000000000000000000000000000000000000000000000000000000000ff',
        generatedAt: '2026-10-15T05:46:00Z',
        kind: 'mkp_preset',
        state: 'ok',
        stateDetail: null,
        basedOn: 'current',
    ownAttribution: false,
    sourceMachineId: null,
    sourceVersionId: null,
        basedOnFacts: MOCK_FACTS,
        basedOnLabel: label,
        basedOnRelease: '2026-10-06 03:34:17',
        basedOnMachineId: hit.machineId,
        basedOnVersionId: hit.versionId,
        machineId: hit.machineId,
        versionId: hit.versionId,
        provenanceKind: 'download' as const,
        originPath: null,
        originName: null,
        cloudFile: fileName,
        versionPublishedAt:
          MOCK_PRESET_VERSIONS.find((v) => v.fileName === fileName && v.current)
            ?.publishedAt ?? null,
        obtainedUnix: nowSec(),
      })
      return {
        fetched: false,
        created: true,
        fileName: name,
        path: newPath,
        receipt: mockDownloadReceipt(fileName),
      }
    }
    return {
      fetched: false,
      created,
      fileName,
      path,
      takenBy: path,
      suggestedName: mockUntakenName(fileName),
      receipt: mockDownloadReceipt(fileName),
    }
  },

  /* 浏览器里没有远端（真远端 = 工作台发布的 dist，或将来的云端）：如实说没有 */
  async checkRemoteUpdate() {
    throw new NotImplementedError(
      'checkRemoteUpdate',
      t('mock.preview.noRemoteCatalog'),
    )
  },

  async applyRemoteUpdate() {
    throw new NotImplementedError(
      'applyRemoteUpdate',
      t('mock.preview.noRemoteCatalog'),
    )
  },

  /*
   * 软件更新（release.json）：与预设数据是**两条链**。
   * 浏览器里演示"当前版本"与一个固定的假发布状态 —— 形状不编（字段与真后端同形），
   * 值是演示值。真机上这两个口子住 Rust 侧（`ipc::catalog`）。
   */
  async getAppVersion() {
    return MOCK_APP_VERSION
  },

  async getClientIdentity() {
    return { version: MOCK_APP_VERSION, buildKind: 'installed', fingerprint: 'mock' } as const
  },

  async getAboutInfo() {
    return {
      version: MOCK_APP_VERSION,
      buildKind: 'installed',
      buildTier: 'client',
      commit: 'mock-commit',
      builtAt: 'unknown',
      os: 'mock',
      arch: 'mock',
    } as const
  },

  /** 演示：一次"检查成功"，返回整份快照（候选 + 检查记录）。 */
  async checkSoftwareUpdate(): Promise<UpdateInfo> {
    return mockSnapshot()
  },

  /* ---------- 应用内更新（第五刀）：内存里的假下载 ----------
     ★ 目的是**不用真发一版就能验界面**：标题栏的环、面板的暂停/继续/取消、
       完成后的「重启并安装」都在浏览器里点得到。真机上这些走 `ipc/update.rs`。 */

  async getUpdateSnapshot(): Promise<UpdateInfo> {
    return mockSnapshot()
  },

  async ignoreUpdate(version: string): Promise<UpdateInfo> {
    mockUpdate.ignored = version
    return mockSnapshot()
  },

  async migrateUpdateIgnored(value: string | null): Promise<UpdateInfo> {
    if (value !== null && value !== '' && mockUpdate.ignored === null) {
      mockUpdate.ignored = value
    }
    return mockSnapshot()
  },

  async startUpdate() {
    if (mockUpdate.state.state === 'downloading' || mockUpdate.state.state === 'paused') return
    const total = 7_260_510
    let received = 0
    mockUpdate.timer = setInterval(() => {
      if (mockUpdate.state.state === 'paused') return
      received = Math.min(total, received + Math.round(total / 24))
      if (received >= total) {
        mockUpdate.stopTimer()
        mockUpdate.state = {
          state: 'ready',
          path: '/tmp/SupportEase.app',
          size: total,
          version: MOCK_NEW_VERSION,
          channel: 'stable',
        }
        mockUpdate.lastResult = undefined
        return
      }
      mockUpdate.state = { state: 'downloading', received, total }
    }, 180)
  },

  async pauseUpdate() {
    if (mockUpdate.state.state !== 'downloading') return
    const { received, total } = mockUpdate.state
    mockUpdate.state = { state: 'paused', received, total }
  },

  async resumeUpdate() {
    if (mockUpdate.state.state !== 'paused') return
    const { received, total } = mockUpdate.state
    mockUpdate.state = { state: 'downloading', received, total }
  },

  async cancelUpdate() {
    mockUpdate.stopTimer()
    mockUpdate.state = { state: 'cancelled' }
  },

  async installUpdate() {
    // 真机上这一步会**退出进程**；演示里只把账记上（下次问 updateInfo 能看到）
    mockUpdate.lastResult = {
      version: MOCK_NEW_VERSION,
      ok: true,
      reason: '',
      at: new Date().toISOString(),
    }
    mockUpdate.state = { state: 'idle' }
  },

  async openUrl(url: string) {
    // 演示里不真的开浏览器；真机走 opener 插件
    mockUpdate.lastOpened = url
  },

  /*
   * 写剪贴板（2026-11-15）：真机上是 Rust 那条 `copy_text`（系统剪贴板）。
   * 浏览器预览里没有它，退回浏览器自己的 clipboard —— 拿不到就照实失败，
   * 不假装抄到了。
   */
  async copyText(text: string) {
    await navigator.clipboard.writeText(text)
  },
}

/** 演示用的更新会话（内存态，与其它 mock 同一套口径） */
const mockUpdate = {
  state: { state: 'idle' } as UpdateState,
  lastResult: undefined as UpdateResult | undefined,
  lastOpened: undefined as string | undefined,
  ignored: null as string | null,
  timer: undefined as ReturnType<typeof setInterval> | undefined,
  stopTimer() {
    if (this.timer !== undefined) {
      clearInterval(this.timer)
      this.timer = undefined
    }
  },
}

/**
 * 演示用的整份快照 —— 与后端 `UpdateSnapshotDto` 同形。
 *
 * 业务事实（候选 / 忽略 / 检查记录）与进程态（`state` / `install`）都在这里合成一次，
 * 界面只读这一份；想验「已是最新」就把 `MOCK_NEW_VERSION` 设成 `MOCK_APP_VERSION`。
 */
function mockSnapshot(): UpdateInfo {
  const hasUpdate = MOCK_NEW_VERSION !== MOCK_APP_VERSION
  const asset = {
    name: 'SupportEase_demo.app.zip',
    url: 'https://example.com/supportease/releases/download/demo/SupportEase_demo.app.zip',
    size: 7_260_510,
    sha256: '',
  }
  /* ★ 双通道演示：正式版排第一、预览版排第二，界面两条通道都能验。
     预览版只在这里（主动检查）出现，自动通知永远不读它。 */
  const candidates: UpdateCandidate[] = hasUpdate
    ? [
        {
          channel: 'stable',
          version: MOCK_NEW_VERSION,
          url: 'https://example.com/supportease/releases',
          asset,
        },
        {
          channel: 'preview',
          version: '0.0.11-preview.1',
          notes: t('mock.demo.previewHint'),
          url: 'https://example.com/supportease/releases',
          asset: {
            name: 'SupportEase_0.0.11-preview.1_aarch64.app.zip',
            url: 'https://example.com/supportease/releases/download/preview/SupportEase_preview.app.zip',
            size: 7_300_000,
            sha256: '',
          },
        },
      ]
    : []
  const chosen = candidates.find((c) => c.channel === 'stable')
  const ready = mockUpdate.state.state === 'ready' ? mockUpdate.state : null
  return {
    state: mockUpdate.state,
    install: ready === null ? { phase: 'idle' } : { phase: 'ready', version: ready.version },
    hasUpdate,
    pendingVersion:
      chosen !== undefined && mockUpdate.ignored !== chosen.version ? chosen.version : null,
    candidates,
    currentVersion: MOCK_APP_VERSION,
    latestVersion: chosen?.version ?? MOCK_APP_VERSION,
    notes: chosen?.notes,
    url: chosen?.url,
    asset: chosen?.asset,
    lastResult: mockUpdate.lastResult,
    installLog: '/mock/run/update-install.log',
    checked: {
      at: '2026-01-01T00:00:00Z',
      ok: true,
      reason: null,
      trigger: 'manual',
      channel: 'stable',
    },
    ignored: mockUpdate.ignored,
    schema: 1,
  }
}

/** mock 版的"当前版本"：与演示的"最新版本"配合出一个好看的对照 */
const MOCK_APP_VERSION: string = '0.0.1'

/**
 * 演示用的"最新版本"。★ **改成与 `MOCK_APP_VERSION` 相同就切到「已是最新版本」**
 * —— 想验哪一态改这一处，不用真发一版。
 */
const MOCK_NEW_VERSION: string = '0.0.2'
