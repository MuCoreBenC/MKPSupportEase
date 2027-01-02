/*
 * 报告页 —— **后处理执行报告与历史**（2026-10-09 接入，占位退场）。
 *
 * # 账在哪
 *
 * 后处理由本程序自己跑（首页「复制后处理脚本」贴进切片器的后处理栏，导出时触发）。
 * 每跑一次落三件套：`<用户根>/gcode_history/<日期>/<名>_{_original.gcode, .gcode, _meta.json}`，
 * 本页读的就是那棵树（Rust 侧 `ipc/report.rs`，只读）。**页面自己不造一个字的数据**。
 *
 * # 2026-10-11 改版：拆成「列表 + 详情」两块（抽卡定稿的那版）
 *
 *   之前    列表行内联展开 —— 内容一多就坏：展开一条 400~600px，把列表顶开、
 *           行位置跳、要来回滚（作者在 HTML 抽卡里判的）。
 *   现在    左窄列表常驻 + 右详情独占（master–detail），点下一条直接换右栏；
 *           详情按**分组**收成页签（默认「全部」：一组一条横线，从上往下铺）。
 *
 * # 2026-10-11 再改版：左栏是一块能筛的悬浮面板（V13 定稿）
 *
 *   左栏从"贴窗口边的灰条"改成**白面板**（细边 + 柔影 + 大圆角），里面加了三件
 *   工具（都是本页自己的 state，不问后端）：
 *
 *     搜索   文件名子串（大小写不敏感）。输入框是**受控的同一颗节点**（React 重渲染
 *            不重挂），所以打字时焦点不丢、光标不跳。
 *     筛选   全部 / 成功 / 失败 三颗胶囊带计数（计数看**全量**，不随搜索变 ——
 *            它回答的是"这批记录里有多少条失败"，不是"我现在看得见几条"）。
 *     折叠   日期组点一下就收起来（不记进任何地方，切页回来就是全展开）。
 *
 *   行是**两层**：第一层文件名 + 成功/失败（红绿由 `data-ok` 给），第二层
 *   时间 · 预设 · 机型 + 耗时；长文件名走「尾段保真」（`.fHead` / `.fTail`），
 *   `.gcode` 与末尾几个字永远看得见。
 *
 *   ★ 三条 V13 口径，与旧版刻意不同：
 *     · **失败原因不进列表**（整句错误原文只在详情「结论 → 原因」那一行）——
 *       列表里一行一句红字会把整栏顶得七零八落，而"有没有失败"这件事由红色
 *       状态字 + 失败计数胶囊说得很清楚。
 *     · **顶部没有大标题**：一行小灰字说明 + 刷新靠右，窄档也不收这行。
 *     · **「导出」在页头**（2026-10-11 接上）：三件套一起导（原始 / 处理后 / 元数据），
 *       落点默认 `<用户根>/exports/<基名>/`，可以改成任何地方（记着上一次）。框住
 *       `ExportModal.tsx` —— **文件名与默认落点都是后端算的**（命名规则只许一处），
 *       界面照单显示；缺哪几份也照实说（见那一份的文件头）。
 *       **导出成了不在这一页顶上报一句**（作者 2026-10-11）：框留着，落在哪 / 打开位置
 *       都在框里说完，这一页再通知一次只是吵。
 *
 * 窗口挤的时候（<880px 布局宽度）列表**滑盖化**：收起时露出的是那条 44px 窄轨
 * （与宽档「收起」后同一条），点它整块滑过来盖在详情上，点遮罩或往左拖滑回去 ——
 * 手机分屏那种手感。CSS 用容器查询（同一套 DOM 两档），JS 只管拖拽与"点了先滑开"。
 *
 * # 三态分得开
 *
 *   还没有记录   空列表 → 「还没有执行记录」+ 怎么才有记录的一句话
 *   读失败       命令抛错 → 整块错误态（带原因），**不装成空列表**
 *   记录本身坏了 照进列表（红标）—— 藏起失败就是替钩子瞒了一次事故；原因在
 *               详情「结论 → 原因」那一行等着（V13：那句话不进列表）
 *
 * # 动作只有四件（外加一颗标星开关）
 *
 *   刷新   重读一遍磁盘（钩子随时可能又跑了一次）—— **后处理一跑完会自己重读一次**
 *          （订阅 `postprocess-finished`，见下面那条 effect），这颗按钮是手动补一刀；
 *          **右栏详情一起重读**（列表重读了、详情还停在旧值，是最容易看出来的不一致）
 *   导出   把选中的那一条的三件套复制到用户点名的目录（`ExportModal.tsx`）
 *   选一条 看这一条的详情（结论 / 打印 / 管线 / 文件）—— 左栏点一下就是选中
 *   星标   给一条记录做个记号，方便回头找（纯前端偏好，落 `STORAGE.clientReportStarred`）。
 *          左栏行首那颗（文件图标 ↔ 星）与页头那颗开关改的是同一份表；筛选里多一档
 *          「星标」。**它不是业务动作**，所以只有它带图形。
 *
 * # 打印时间是**延后**算的（2026-10-20）
 *
 * 钩子不等估算：先落 `printTimeStatus = computing` 就退（切片器在等退出码），常驻
 * 进程算完再回填 `detail.printTime` 并补成 `ready`。于是「选中不变」的时候右栏也
 * 必须能再读一遍（`detailNonce`）：补算完成的事件一到就拨、按「刷新」也拨，
 * `computing` 期间再兜底轮询几秒。**只按 `selId` 读一次的老写法**会让那一格
 * 永远停在「—」，非得换一条记录再切回来才亮（作者点的那一版）。
 *
 * 「清理缓存」那些**没有真实实现的动作不摆**（纪律：没有实现不给入口）。
 *
 * # 字段面（2026-10-11 补齐）
 *
 * 涂胶（总长 / 换笔 / 速度 / 笔偏移）、擦料塔（层数 / 挤出比 / 安全 Z）、切片工艺
 * （切片器版本 / 预设名 / 支撑面熨烫）读 `detail.glue / tower / slicer` 三个分包，
 * 键名与旧版 `_meta.json` 一致（写侧在 `src-tauri/src/archive.rs`）；
 * 管线每步的多行事实铺在步骤名下面（`pipeline[].detail`）。**没给就不摆**：
 * 旧记录 / 失败记录没有这些键，对应整组消失，不编占位数字。
 *
 * # 视觉对齐（2026-10-11 作者口径）
 *
 *   一列字段、一列参数：`.kv` 是一张**两列表**（行盒 `display: contents` 下场，
 *   见 `PageReport.module.css`），同组里的值从同一条竖线起排。
 *   单位**跟着值走**（`6.46 mm` / `124 次`），不挂在字段名上（早先的「塔高 mm」）。
 *   笔偏移拆成 X / Y / Z 三行 —— 逗号串在一格里，三个数谁是谁看不出来。
 *
 * # 这一屏的字都能拖选（2026-10-11 作者口径）
 *
 *   报告是给人抄的：详情正文（`.main`）整块 `user-select: text` —— 文件名 / 分组摘要 /
 *   每个字段的值 / 管线每一步 / 错误原文都能拖选，且**各格分开**（从哪个值上按下就选哪个）。
 *   全局那层 `user-select: none`（去除"网页感"）在 `PageReport.module.css` 里按块打开：
 *   页签不收（控件），左边的执行记录列表也不收 —— 那是点击 / 滑盖的落点。
 */

import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react'

import { api, errorText, listen } from '../../api'
import { STORAGE } from '../../api/storageKeys'
import { STEP_NAME_KEYS } from '../postprocess/steps'
import { msg, useLocale, useT, type StringKey, type Tr } from '../../i18n'
import type {
  PostProcessFacts,
  ReportFilePathRole,
  PostProcessPrintTime,
  ReportDetail,
  PostProcessRun,
  ReportPipelineStep,
  ReportExportPlan,
  ReportGlueFacts,
  ReportFilamentFacts,
  ReportDiagnosticsFacts,
  ReportIroningFacts,
  ReportCalibrationFacts,
  ReportDebugFacts,
  ReportOffsets,
  ReportZClampFacts,
  ReportSlicerFacts,
  ReportTowerFacts,
  ReportSlicerTowerFacts,
  ReportModelMap,
  ReportCollision,
  ReportBox4,
  ReportSnapshot,
  ReportSummary,
} from '../../api'
import { POSTPROCESS_FINISHED, POSTPROCESS_PRINT_TIME } from '../postprocess/events'
import { REPORT_HISTORY_CLEARED } from './historyEvents'
import { useCatalogRevision } from '../state/deliveryState'
import NoteBar from '../shared/NoteBar'
import type { Note } from '../shared/note'
import { Btn } from '../ui/Controls'
import WriteBackPresetModal from './WriteBackPresetModal'
import SnapshotParamsModal from './SnapshotParamsModal'
import Icon from '../shell/icons'
/* ↗（动作发生在系统窗口里）—— 「文件与校验」三行那颗「打开位置」用 */
import UiIcon from '../../components/Icon'
import { REVEAL_LABEL_KEY } from '../../hooks/usePlatform'
import ExportModal from './ExportModal'
import DetailFilesSection from './DetailFilesSection'
import PostProcessModal from '../postprocess/PostProcessModal'
import CollisionMap from './CollisionMap'
import { offsetChanged } from './offsetCompare'
import BoundaryPlate from './BoundaryPlate'
import CalibrationPlate from './CalibrationPlate'
import { boundaryNumbering, moveDistanceMm } from './boundaryNumbering'
import { showsTowerGroup } from './towerVisibility'
import RelocationBoards from './RelocationBoards'
import { adaptReportDetail } from './towerTxn'
import CompactTowerBoards from './CompactTowerBoards'
import { SETTINGS_TARGET_TOWER } from '../settings/targets'
import type { SettingsTargetId } from '../settings/targets'
import { useDevPreview } from '../dev/useDevPreview'
import s from './PageReport.module.css'

/**
 * 统计里挑给用户看的几格（键与 `_meta.json` 的 `detail.stats` 同名）。
 * 第三格是**值的单位** —— 单位跟着值印（`0 mm`），不挂在字段名上。
 * 塔高不摆在这：擦料塔那一组的「层数 / 高度」就是同一件事，两处摆容易对不上。
 */
const STAT_CELLS: [string, StringKey, string][] = [
  ['glueLayerCount', 'report.stat.glueLayers', ''],
  ['totalLayerNumber', 'report.stat.totalLayers', ''],
  ['maxZHeight', 'report.stat.maxZ', 'mm'],
  ['originalPrintTime', 'report.stat.slicerEstimate', ''],
]

/** 列表滑盖的临界宽度：与 CSS 里 `@container (width < 880px)` 同一个数 */
const NARROW_W = 880
/**
 * 打印时间还在补算（`printTimeStatus === 'computing'`）时再看一眼的间隔 / 上限。
 *
 * 补算完成的那个事件（`postprocess-print-time`）是主路；轮询只是兜底 ——
 * 事件正好落在"页面还没订阅上"或"这一屏刚被打开"的那一瞬，就不该永远横着。
 * 上限之后就停手：真算不出来由后端标 `failed`，页面不替它转圈。
 */
const PRINT_TIME_POLL_MS = 800
const PRINT_TIME_POLL_MAX_MS = 30_000

/*
 * 换一条记录时内容怎么走（2026-12-06 第二版，作者：「要淡淡的消失、淡淡的出现」）。
 *
 * 旧内容先淡出，**落到底之后**新的才挂上来再淡入 —— 两段都播，不在中间硬换。
 * `DETAIL_OUT_MS` 与 CSS `.detailBody[data-stale]` 那条动画的时长是同一个数；
 * 改一处必须同时改另一处（那边有注释指回来）。
 */
const DETAIL_OUT_MS = 120

/**
 * 刷新的过场：整块内容先淡出 `DETAIL_OUT_MS`，再淡入 `REFRESH_IN_MS`。
 * 与 CSS `.content[data-refresh]` 那两条动画的时长一一对应。
 */
const REFRESH_IN_MS = 220

const TAB_ALL = 'all'

/**
 * 左栏筛选的几档（`all` 是「全部」，与详情页签那个 TAB_ALL 无关）。
 *
 * `star` 是**自己标的那几条**（见 `STORAGE.clientReportStarred`），与成败两档并列：
 * 作者要的是"标了星的方便找"，入口就该与"成功 / 失败"同一排，而不是另开一颗开关。
 */
type StatusFilter = 'all' | 'ok' | 'bad' | 'star'

/** 筛选胶囊（顺序就是摆放顺序）；计数按 id 从 `counts` 取 */
const FILTERS: [StatusFilter, StringKey][] = [
  ['all', 'report.filter.all'],
  ['ok', 'report.filter.ok'],
  ['bad', 'report.filter.bad'],
  ['star', 'report.filter.star'],
]

/**
 * 星标表（记录 id 的集合）读一遍。
 *
 * 坏值当作空的：它是**偏好**，读不出来最多这一栏没有星，不该让整页跟着报错。
 * 记录被删之后这里会留着没人认领的 id —— 渲染时按现有列表现取，不会多出一行。
 */
function readStarred(): ReadonlySet<string> {
  try {
    const raw = window.localStorage.getItem(STORAGE.clientReportStarred)
    if (raw === null) return new Set()
    const parsed: unknown = JSON.parse(raw)
    if (!Array.isArray(parsed)) return new Set()
    return new Set(parsed.filter((x): x is string => typeof x === 'string'))
  } catch {
    return new Set()
  }
}

function writeStarred(ids: ReadonlySet<string>): void {
  try {
    window.localStorage.setItem(STORAGE.clientReportStarred, JSON.stringify([...ids]))
  } catch {
    /* 存储不可用（隐私模式 / 配额满）：这一次会话里仍然能标，只是关掉页面就没了 */
  }
}

/** 文件名短于这个长度就整条铺开，不拆头尾 */
const FILE_SHORT_MAX = 22
/** 拆的时候尾段留几个字（`.gcode` 与它前面的几个字）—— 名字再长这两样也得看得见 */
const FILE_TAIL_LEN = 12

/**
 * 把一份归档记录摊成「当时那一趟」（2026-10-27 作者：报告页要一颗回放按钮）。
 *
 * **不真跑**：作者裁定只回放当时那份 `_meta.json` 里的进度 / 耗时 / 明细 / 收尾，
 * 一个文件都不碰、也不产生新记录。所以这里造出来的是 `replay: true` 的一份
 * `PostProcessRun` —— 模态框见到它就把真业务按钮全禁掉，文案也说「回放」。
 *
 * 只摊记录里**真有**的那几格：没有的给 `null`，模态框本来就有「没给就不摆」的口径。
 */
function replayRunOf(d: ReportDetail): PostProcessRun {
  const g = d.glue
  return {
    presetName: d.summary.presetName ?? '',
    gcodeName: d.summary.gcodeName ?? d.summary.modelName ?? '',
    /*
     * **两栏事实从记录里还原**（2026-11-04 作者：「这些内容要显示得跟当时一模一样呀，
     * 我都说了回放它就是真的回放，但是他不处理他的信息要是真的呀」）。
     *
     * 上一版这里是 `null` ⇒ 回放时四格全是 `—`，看着像"这一趟什么都没读到"。
     * 其实归档里那几格都在，只是散在三个地方：
     *   · `header`（切片器头部）→ 机型 / 工艺预设名
     *   · `snapshot.ir`（IR 终态，PascalCase）→ 耗材 / 喷嘴 / 层高 / 涂胶速度
     *   · `inputFile.size` → 文件大小
     * 组装口径与钩子开场报的那一份**同一个形状**（`PostProcessFacts`），
     * 所以回放屏与当时那一屏摆的是同一套字段、同一个格式化函数。
     */
    facts: replayFactsOf(d),
    question: null,
    progress: null,
    finished: {
      ok: d.summary.ok,
      cancelled: false,
      message: d.summary.error ?? '',
      /*
       * **码从结论那句里取回来**（2026-11-04）：`_meta` 顶层没有单独的码字段，
       * 但钩子写结论时一定把码写在方括号/圆括号里（`… [E_GCODE_COLLISION_001]`）。
       * 没有它，回放屏认不出"这是不是撞塔那一趟" ⇒ 既不摆那两幅图、也不给「说明」页
       * （作者：「这个回放的话也要可以切换呀」）。
       */
      code: /\b([ENWQ]_[A-Z0-9_]+_\d{3})\b/.exec(d.summary.error ?? '')?.[1] ?? null,
      stage: null,
      exitCode: d.summary.ok ? 0 : 1,
      elapsedMs: d.summary.elapsedMs ?? 0,
      output: d.outputFile?.path ?? null,
      warnings: d.warnings ?? [],
      /*
       * 右栏那几格：**有一格给一格**（2026-11-04）。
       *
       * 上一版是 `g == null ? undefined : {...}` —— 失败那趟没有涂胶组 ⇒ 整包 `undefined`
       * ⇒ 回放屏「预估打印时间 / 涂胶总长 / 处理耗时·大小 / 切片软件」四格全 `—`，
       * 可那四格里有三格记录里明明有（打印时长、文件大小、切片软件版本）。
       * 现在按格取：涂胶组缺就缺那一格，别的照给。
       */
      result: {
        penX: g?.penOffsetX ?? 0,
        penY: g?.penOffsetY ?? 0,
        penZ: g?.penOffsetZ ?? 0,
        glueSpeed: g?.glueSpeed ?? 0,
        glueLengthMm: g?.glueTotalLength,
        printTimeSeconds: d.printTime?.totalSeconds,
        slicer: d.slicer?.slicerVersion,
      },
      /*
       * **挪塔那一笔照记录给**（2026-11-04）—— 回放也要能摆"现在 / 挪后"两幅图、
       * 也能在「说明」页翻页。没有这一格（没挪过塔 / 旧记录）⇒ 缺省，那一块不摆。
       */
      relocation: d.relocation ?? null,
      /*
       * **越界几何照记录给**（2026-11-19）：回放也要能摆那张"超出范围标红 + 箭头"的
       * 俯视图、也要有「说明」页那颗切换钮 —— 作者：「回放的时候那个切换按钮没有了」。
       * 旧记录没有这一格 ⇒ `null` ⇒ 回放退回只有信息那一页（与从前一致）。
       */
      boundary: d.boundary ?? null,
      /* **碰撞几何照记录给**：失败那趟的「说明」页要拿它画两幅俯视图 */
      geo:
        d.collision == null
          ? null
          : {
            collision: d.collision,
            candidate: d.relocation?.to ?? null,
            current: [
              d.relocation?.from?.[0] ?? d.collision.towerBbox?.xMin ?? 0,
              d.relocation?.from?.[1] ?? d.collision.towerBbox?.yMin ?? 0,
            ],
          },
    },
    preview: false,
    replay: true,
    questionEmitted: true,
  }
}

/**
 * 从归档记录还原**开场那两栏事实**（`PostProcessFacts` 同一形状）。
 *
 * 一格都读不到就返回 `null` ⇒ 卡片退回"没给就不摆"的老口径（不编数）。
 *
 * ★ 为什么读 `snapshot.ir`（PascalCase 的 IR 终态）而不是 `snapshot.params`：
 *   那才是"程序实际认成了什么"。参数表是"用户给的"，IR 是"读出来的" ——
 *   回放要的是**当时那一屏真显示过的数**，也就是 IR 这一份。
 */
function replayFactsOf(d: ReportDetail): PostProcessFacts | null {
  const sl = d.slicer
  const num = (v: unknown): number =>
    typeof v === 'number' && Number.isFinite(v) ? v : 0

  /*
   * ★ 全部取自**归档里已经摊好的那几组**（`detail.slicer` / `detail.stats` /
   *   `detail.header` / `inputFile`），不去解 `snapshot.ir` 的 PascalCase 原样 ——
   *   那两份说的是同一件事，但这一份已经是"读出来的结论"，与报告页显示的数**同源**。
   *   （`snapshot.ir` 只在缺上面那几组时兜底。）
   */
  /* IR 终态是内核原样序列化的 JSON（PascalCase 键）—— 只读其中两格，按 unknown 收窄 */
  const ir = (d.snapshot?.ir ?? {}) as Record<string, unknown>
  const irFilament = (ir.Filament ?? {}) as Record<string, unknown>
  const machinePreset = sl?.machinePresetName ?? ''
  const facts: PostProcessFacts = {
    /*
     * ★ **`presetMachine` 是机型 id，不是预设名**（2026-11-04）：回放那两幅俯视图
     *   要靠它去机型表里找板子轮廓（`CollisionMap` 的 `machineType`）。
     *   上一版填的是 `machinePresetName`（`Bambu Lab A1 0.4 nozzle`）—— 表里按 `id`
     *   找，找不到就退回一张通用网格，作者看到的就是"怎么不是具体某个板子的样子"。
     *   归档顶层 `machineType` 才是 id（钩子写的是 `ir.machine.machine_type`）。
     */
    gcodeMachine: d.summary.machineType ?? machinePreset,
    presetMachine: d.summary.machineType ?? machinePreset,
    filamentType: sl?.filamentType ?? String(irFilament.filamentType ?? ''),
    /* 耗材事实直接消费归档里的那一份，回放屏不重新解析 G-code */
    materialFacts: sl?.materialFacts,
    fileSizeBytes: d.inputFile?.sizeBytes ?? 0,
    /*
     * 喷嘴（2026-11-04）：`0` 是"没有值"的哨兵，不是 0.00 mm。
     *
     * 老记录（11-04 之前写的失败那条）里这一格没写 / 是 0，直接 `??` 是退不回
     * 快照 IR 的 —— 回放屏就停在 `PETG · —`。现在把 0 当缺值，再退到 IR 终态；
     * 新记录由钩子从输入头自报的那一行写进来（见 `archive::ReportFacts`）。
     */
    nozzleDiameter: (sl?.nozzleDiameter ?? 0) > 0
      ? (sl?.nozzleDiameter ?? 0)
      : num(irFilament.nozzleDiameter),
    /*
     * 层高：先看切片组那一格（2026-11-04 起有 —— **失败那趟也写**），
     * 老记录没有这一格才退到 IR 终态的 PascalCase 那一份。
     */
    layerHeight: sl?.layerHeight ?? num(irFilament.layerHeight),
    glueSpeed: d.glue?.glueSpeed,
    slicer: sl?.slicerVersion,
    slicerPrintTimeSeconds: undefined,
  }
  /* 一格真值都没有 ⇒ 当作"没给"（别摆一排空串当数据） */
  const hasAny =
    facts.gcodeMachine !== '' ||
    facts.presetMachine !== '' ||
    facts.filamentType !== '' ||
    facts.layerHeight > 0 ||
    facts.fileSizeBytes > 0
  return hasAny ? facts : null
}

/**
 * 明细里那些**原始事实**（`disk` / `true` / `inPlace`）翻成人话。
 *
 * 记录里刻意不存"是/否"这种词（那是某一刻的语言），所以这一步在界面上做。
 * 认不出的值原样返回 —— 不猜、不吞。
 */
function argText(name: string, value: string, tr: Tr): string {
  if (value === 'true') return tr('report.value.yes')
  if (value === 'false') return tr('report.value.no')
  if (name === 'type' && (value === 'disk' || value === 'tower')) {
    return tr(value === 'disk' ? 'report.value.disk' : 'report.value.tower')
  }
  if (name === 'how' && (value === 'inPlace' || value === 'newFile')) {
    return tr(value === 'inPlace' ? 'report.value.inPlace' : 'report.value.newFile')
  }
  return value
}

/** 步内子阶段的稳定 id → 字典键（认不出的 id 原样显示）。 */
const PHASE_NAME_KEYS: Record<string, StringKey> = {
  'contact-index': 'report.phase.contactIndex',
  'main-scan': 'report.phase.mainScan',
  'glue-prepare': 'report.phase.gluePrepare',
  'glue-emit': 'report.phase.glueEmit',
}

function phaseNameText(tr: Tr, id: string): string {
  const key = PHASE_NAME_KEYS[id]
  return key === undefined ? id : tr(key)
}

/** 一步的小字：新记录按字典渲染，老记录原样摆当年那句话 */
function stepDetailText(step: ReportPipelineStep, tr: Tr): string | null {
  if (step.detailLines !== undefined && step.detailLines.length > 0) {
    return step.detailLines
      .map((l) => {
        const args: Record<string, string> = {}
        for (const [k, v] of Object.entries(l.args ?? {})) args[k] = argText(k, v, tr)
        return tr(l.key as StringKey, args)
      })
      .join('\n')
  }
  return step.detail === undefined || step.detail === '' ? null : step.detail
}

/**
 * 组小图标（跟组名一排，扫一眼找得到组）—— 只留形状，壳由 `GrpIcon` 给。
 * 24×24 网格、`currentColor` 描边，尺寸由调用方定。
 */
const GROUP_SHAPES: Record<string, ReactNode> = {
  result: (
    <>
      <circle cx="12" cy="12" r="8.5" />
      <path d="M8.5 12.5l2.5 2.5 4.5-5" />
    </>
  ),
  /* 本次后处理＝一张做完的清单：几道短横 + 右下角一个勾 */
  actions: (
    <>
      <path d="M4 6.5h9M4 12h9M4 17.5h5.5" />
      <path d="M14 17.5l2 2 4-4.5" />
    </>
  ),
  print: (
    <>
      <path d="M7 8.5V3.5h10v5" />
      <rect x="3.5" y="8.5" width="17" height="8" rx="2" />
      <path d="M7 13.5h10v7H7z" />
    </>
  ),
  glue: <path d="M12 3.5c3.5 4 6 7.2 6 10a6 6 0 0 1-12 0c0-2.8 2.5-6 6-10z" />,
  /* 熨烫＝熨斗侧影：底板一条线、机身从左往右抬、上面一道把手 */
  ironing: (
    <>
      <path d="M3.5 17.5h17" />
      <path d="M5.5 17.5v-3.2c0-3.1 2.2-5.3 5.5-5.8l6.3-.8c2.1-.3 3.7 1.2 3.7 3.3v6.5" />
      <path d="M9.5 8.4V6.9c0-.9.7-1.6 1.6-1.6h3.2" />
    </>
  ),
  /* 调试＝准星：对的是「工具头有没有走到那个位置」，不是印出来的东西 */
  debug: (
    <>
      <circle cx="12" cy="12" r="6" />
      <path d="M12 2.5v4M12 17.5v4M2.5 12h4M17.5 12h4" />
    </>
  ),
  tower: (
    <>
      <rect x="6.5" y="4" width="11" height="16" rx="1.5" />
      <path d="M6.5 9.5h11M6.5 14.5h11" />
    </>
  ),
  slicer: (
    <>
      <path d="M4 7.5h4M13 7.5h7M4 16.5h7M16 16.5h4" />
      <circle cx="10.5" cy="7.5" r="2.2" />
      <circle cx="13.5" cy="16.5" r="2.2" />
    </>
  ),
  warnings: (
    <>
      <path d="M12 4l9 15.5H3z" />
      <path d="M12 10v4.5M12 17v.5" />
    </>
  ),
  /*
   * 「挪塔」（2026-10-18 作者：「可以加上图标」）：一把擦料塔 + 一支指向右边的箭头
   * ——"这座塔被挪到别处去了"，与下面「塔位变化」那两幅板子同一个语汇。
   */
  relocation: (
    <>
      <rect x="3.5" y="6.5" width="6.5" height="11" rx="1.2" />
      <path d="M13.5 12h5.8M17 9.7l2.4 2.3-2.4 2.3" />
    </>
  ),
  /* 「塔位变化」：两幅板子 + 中间那一小段箭头（就是这一组自己画的东西） */
  'relocation-map': (
    <>
      <rect x="2.5" y="7" width="7" height="10" rx="1.4" />
      <rect x="14.5" y="7" width="7" height="10" rx="1.4" />
      <path d="M10.3 12h3.2M11.9 10.6l1.5 1.4-1.5 1.4" />
    </>
  ),
  /* 「无稀疏层」：一座压缩塔 + 上下两道高度线 */
  'no-sparse': (
    <>
      <rect x="5" y="10.5" width="6" height="9" rx="1.2" />
      <path d="M4 7.5h18M4 17.5h18" />
      <path d="M15 6l3 3-3 3" />
    </>
  ),
  pipeline: (
    <>
      <circle cx="12" cy="12" r="8.5" />
      <path d="M12 7.5V12l3 2" />
    </>
  ),
  files: (
    <>
      <path d="M7 3h7l4.5 4.5V20a1.5 1.5 0 0 1-1.5 1.5H7A1.5 1.5 0 0 1 5.5 20V4.5A1.5 1.5 0 0 1 7 3z" />
      <path d="M13.5 3v5h5" />
    </>
  ),
  /* 建议（2026-10-18）：一个箭头 —— "往这边挪" */
  advice: (
    <>
      <path d="M4 12h11" />
      <path d="M11.5 8.5l4 3.5-4 3.5" />
    </>
  ),
  /* 切片文件（底部那份可拖进 BBS 的清单）：两张叠起来的文件纸 */
  deliverables: (
    <>
      <path d="M7 3h7l4.5 4.5V20a1.5 1.5 0 0 1-1.5 1.5H7A1.5 1.5 0 0 1 5.5 20V4.5A1.5 1.5 0 0 1 7 3z" />
      <path d="M13.5 3v5h5" />
      <path d="M17.5 9.5h2.5v10.5a1.5 1.5 0 0 1-1.5 1.5H10" />
    </>
  ),
  /* 碰撞位置：热床俯视 —— 外框 + 里面两块相撞 */
  collision: (
    <>
      <rect x="3.5" y="4.5" width="17" height="15" rx="1.5" />
      <rect x="6.5" y="7.5" width="7" height="6" rx="1" />
      <rect x="11.5" y="11.5" width="6" height="5" rx="1" />
    </>
  ),
  /* 涂胶 Z 下限保护：一条下限横线 + 笔尖在上，低于线就被钳住 */
  zClamp: (
    <>
      <path d="M4 17h16" />
      <path d="M12 4v9M9.5 10.5L12 13l2.5-2.5" />
    </>
  ),
}

/**
 * 日期分组的标题词：今天 / 昨天 / N 天前（`day` 就是 `<日期>` 目录名）。
 *
 * 目录名不一定是日期（有人手动往 `gcode_history/` 里丢过一个文件夹就会这样），
 * 那时 `diff` 是 `NaN` / 负数 —— 与其摆一句「NaN 天前」，不如原样把那串名字印出来。
 */
function dayLabel(tr: Tr, day: string): string {
  const d = new Date(`${day}T00:00:00`)
  const now = new Date()
  const today = new Date(now.getFullYear(), now.getMonth(), now.getDate())
  const diff = Math.round((today.getTime() - d.getTime()) / 86400000)
  if (!Number.isFinite(diff) || diff < 0) return day
  return diff === 0
    ? tr('report.day.today')
    : diff === 1
      ? tr('report.day.yesterday')
      : tr('report.day.daysAgo', { n: diff })
}

/**
 * 列表行第二层的灰字：时间 · 预设 · 机型。
 * 拿不到的那几段**不占位**（不摆空分隔符，也不会剩一串 ` · `）。
 */
function rowMeta(row: ReportSummary): string {
  return [
    (row.startedAt ?? '').slice(11, 16),
    (row.presetName ?? '').replace(/\.toml$/i, ''),
    row.machineType ?? '',
  ]
    .filter((x) => x !== '')
    .join(' · ')
}

/** 管线一步的名字：认得出来的换中文，认不出来原样摆（没有 id 就按序号） */
function stepName(tr: Tr, id: string | undefined, i: number): string {
  if (id === undefined || id === '') return tr('report.step.nth', { n: i + 1 })
  const key = STEP_NAME_KEYS[id]
  return key === undefined ? id : tr(key)
}

/**
 * 格子值：普通字符串，或“相较上一次变了”里带括号旧值的那一档（2026-12-24）。
 * 例如笔偏移 Z 4.5 mm（上一次 4.1 mm）：前段绿色、括号白色。
 */
type CellValue = string | { text: string; previous: string }

/** 详情里的一组（页签的一项） */
interface Group {
  id: string
  title: string
  /** 组名后面那句摘要（横线上跟在标题后） */
  sum: string
  cells: [string, CellValue][]
  /** 组标题行右端那颗动作（目前只有「调试」用它带「写回预设」） */
  action?: ReactNode
  /**
   * **组内小节**（2026-11-04）。
   *
   * 只给「擦料塔」用：作者要的是同一组里分成两框 ——「MKP 擦料塔」与
   * 「切片软件擦料塔」，标题仍然只有一个。给了这一格就按小节渲染，
   * `cells` 留作兜底（旧渲染路径 / 摘要仍读它）。
   */
  sections?: { title: string; cells: [string, CellValue][] }[]
  /**
   * **一段一段的正文**（2026-11-09）。只给「警告」用。
   *
   * 警告不是"字段 → 值"的对子：左边那列（`cells` 那条路的字段列）对它没有意义，
   * 反倒白吃掉八个多字的宽度 —— 而警告恰恰是整页最长的一类句子（作者：「他这样子
   * 左右放好，还是说他撑满整个这个宽度」）。给了这一格就按段落渲染：单条不编号，
   * 多条把序号做成行首徽标（组头已经写了「警告 N 条」，单条再编一次是第三遍）。
   */
  lines?: string[]
  /**
   * 组**末尾**那一句提示 + 可选的去处（2026-11-04）。
   *
   * 目前只有「碰撞位置」用：撞了之后告诉用户"设置里能打开智能塔位置，下次就不用手动挪"。
   * ★ 之所以挂在组上而不是散在渲染分支里：组是数据（`buildGroups` 算出来的），
   *   渲染那一层只负责摆 —— 文案与"有没有这一句"的判据都留在同一个函数里。
   */
  hint?: { text: string; action?: { label: string; run: () => void } }
  /**
   * **某一行右端那颗「打开位置」**（2026-12-06）。
   *
   * 现在只有「文件与校验」那三行挂（输入 / 输出 / 预设）；下标是 `cells` 的顺序
   * （那一组没有 `sections`）。返回 `undefined` 的行不画按钮。
   */
  rowAction?: (index: number) => { tip: string; run: () => void } | undefined
  /**
   * **默认折叠**（2026-12-23 作者：「像这种后处理失败的，它默认可以折叠起来吧」）。
   * 失败趟里没跑出实质动作的组（如全 `—` 的「本次后处理」、诊断正常且切片器关闭的
   * 「涂胶与熨烫」）默认收起，点组头展开；换记录时自动恢复默认。
   */
  defaultCollapsed?: boolean
  /**
   * 组正文末尾补的一行（2026-12-27）：并入现有组的次级入口（如「查看这次的参数」）
   * 挂在这里，不另起一整个组 / 页签。
   */
  tail?: ReactNode
}

/**
 * **处理这一盘的内核**那一行（2026-12-06）：版本 + 编译时刻，写记录那一刻定格。
 *
 * 三格都可能缺：新记录有版本；11 月以来的旧记录只有 `build` 拆出来的提交与时刻
 * （`version` 缺）；再早的两样都没有 ⇒ `null`，那一行整块不摆。
 * `builtAt` 尾部的 `+08:00` 在这里去掉（这一行只是给人看"哪次编译"）。
 */
function kernelTextOf(tr: Tr, kernel: ReportDetail['kernel']): string | null {
  if (kernel == null) return null
  const version = kernel.version?.trim() ?? ''
  const raw = kernel.builtAt?.trim() ?? ''
  const time = raw === '' || raw === 'unknown' ? '' : raw.replace(/\s*\+\d{2}:\d{2}$/, '')
  if (version !== '' && time !== '') return tr('report.detail.kernel', { version, time })
  if (version !== '') return tr('report.detail.kernelVersion', { version })
  if (time !== '') return tr('report.detail.kernelTime', { time })
  return null
}

function elapsedText(tr: Tr, ms: number | null): string {
  if (ms === null) return '—'
  if (ms < 1000) return tr('report.dur.ms', { n: ms })
  const sec = ms / 1000
  if (sec < 60) return tr('report.dur.s', { n: sec.toFixed(1) })
  const m = Math.floor(sec / 60)
  return tr('report.dur.mSec', { m, s: Math.round(sec - m * 60) })
}

/** 结论里那一串内部模式名翻成人话：`ZOffset+Precise` → `Z 校准 + XY 校准`。 */
function calibrationModeText(tr: Tr, mode: string | null | undefined): string {
  if (mode == null || mode === '') return '—'
  return mode
    .split('+')
    .map((token): string => {
      const t = token.trim()
      if (/^ZOffset$/i.test(t)) return tr('report.calib.modeZ')
      if (/^(Precise|Rough)$/i.test(t)) return tr('report.calib.modeXy')
      if (/^Repetition$/i.test(t)) return tr('report.calib.modeRepetition')
      return t
    })
    .join(' + ')
}

/** 取路径最后那一段：`…/Calibration_Combined.3mf` → `Calibration_Combined.3mf`。 */
function baseName(path: string | null | undefined): string | null {
  if (path == null || path === '') return null
  return path.split(/[\\/]/).pop() ?? path
}

function printTimeText(tr: Tr, sec: number | undefined): string {
  if (sec === undefined || !Number.isFinite(sec)) return '—'
  const h = Math.floor(sec / 3600)
  const m = Math.round((sec % 3600) / 60)
  return h > 0 ? tr('report.dur.hMin', { h, m }) : tr('report.dur.m', { n: m })
}

/** 打印时间还没补上时的说法 —— 不许拿 0 凑数（延后估算的那几百毫秒里它是 null） */
function printTimeStatusText(tr: Tr, status: string | null | undefined): string {
  if (status === 'computing') return tr('report.pt.computing')
  if (status === 'failed') return tr('report.pt.failed')
  return '—'
}

/**
 * 打印时间行下那一小段：估算口径说明 + 可展开的三项分项耗时。
 *
 * 三项（切换笔 / 涂胶 / 等待）只有新内核归档才有，旧记录整段缺 ⇒ 只留说明、
 * 不给展开入口（不给空壳按钮）。三项与 `total_seconds` 同口径、彼此不重叠。
 */
function PrintTimeDetail({ pt, tr }: { pt: ReportDetail['printTime']; tr: Tr }) {
  const [open, setOpen] = useState(false)
  if (pt?.totalSeconds === undefined) return null
  const defined = (sec: number | undefined): sec is number =>
    sec !== undefined && Number.isFinite(sec)
  const rows: { key: StringKey; sec: number | undefined; sub?: boolean }[] = [
    { key: 'report.pt.model', sec: pt.modelSeconds },
    { key: 'report.pt.support', sec: pt.supportSeconds },
    { key: 'report.pt.towerMkp', sec: pt.towerMkpSeconds },
    { key: 'report.pt.towerSlicer', sec: pt.towerSlicerSeconds },
    { key: 'report.pt.glue', sec: pt.glueSeconds },
    { key: 'report.pt.penSwitch', sec: pt.penSwitchSeconds },
    { key: 'report.pt.wait', sec: pt.waitSeconds },
    /* 等待的下一级细分（缩进显示）——旧记录没有这三项就不出 */
    { key: 'report.pt.waitGlue', sec: pt.waitGlueSeconds, sub: true },
    { key: 'report.pt.waitFilament', sec: pt.waitFilamentSeconds, sub: true },
    { key: 'report.pt.waitOther', sec: pt.waitOtherSeconds, sub: true },
    { key: 'report.pt.prep', sec: pt.prepOverheadSeconds },
    { key: 'report.pt.startup', sec: pt.startupOverheadSeconds },
  ].filter((r) => defined(r.sec))
  return (
    <div className={s.ptDetail}>
      <p className={s.ptNote}>{tr('report.pt.note')}</p>
      {rows.length > 0 && (
        <>
          <button
            type="button"
            className={s.ptToggle}
            aria-expanded={open}
            onClick={() => setOpen((v) => !v)}
          >
            {tr('report.pt.breakdown')}
            <Icon name="chevronDown" size={12} />
          </button>
          {open && (
            <dl className={s.ptList}>
              {rows.map((r) => (
                <div
                  className={r.sub === true ? `${s.ptRow} ${s.ptRowSub}` : s.ptRow}
                  key={r.key}
                >
                  <dt>{tr(r.key)}</dt>
                  <dd>{elapsedText(tr, defined(r.sec) ? r.sec * 1000 : null)}</dd>
                </div>
              ))}
            </dl>
          )}
        </>
      )}
    </div>
  )
}

/**
 * 警告正文（2026-11-09）：**整段满宽**，不是"序号 | 正文"两列。
 *
 * 序号只在多条时出现，做在行首 —— 单条时它零信息（组头已经写了「警告 N 条」），
 * 而那个字段列却要白吃掉八个多字的宽度。换行回到卡片左内边：长句要的就是那一列
 * 宽度，缩进反而把续行挤窄。
 */
function WarnLines({ lines }: { lines: string[] }) {
  const many = lines.length > 1
  return (
    /* `data-many` 才切到"序号 | 正文"两栏（挂起缩进）：单条时正文要占满整行 */
    <ol className={s.warnList} data-many={many}>
      {lines.map((w, i) => (
        <li key={i} className={s.warnItem}>
          {many && <span className={s.warnNo}>{i + 1}</span>}
          {w}
        </li>
      ))}
    </ol>
  )
}

function shaShort(sha: string | undefined): string {
  return sha === undefined ? '—' : sha.slice(0, 12)
}

function mb(bytes: number | undefined): string | null {
  return bytes === undefined ? null : `${(bytes / 1024 / 1024).toFixed(2)} MB`
}

/** 数字尽量不留尾零：整数原样，小数最多两位（`-0.05` / `1.4` / `23`）。 */
function fmtNum(v: number): string {
  return Number.isInteger(v) ? String(v) : String(Number(v.toFixed(2)))
}

/** 毫米：绝对值过 1000 换米（两位小数），例：`9.35 m` / `0.6 mm` / `5 mm`。 */
function mmText(v: number | undefined): string | null {
  if (v === undefined || !Number.isFinite(v)) return null
  return Math.abs(v) >= 1000 ? `${(v / 1000).toFixed(2)} m` : `${fmtNum(v)} mm`
}

/** 格子值：数字按 `fmtNum` 加后缀，缺了给「—」。 */
function numCell(v: number | undefined, suffix = ''): string {
  return v === undefined ? '—' : `${fmtNum(v)}${suffix}`
}

/**
 * 统计格的值：数字**带着单位**印 —— `mm` 那一档交给 `mmText`（越 1000 换 m），
 * 其余单位补一个空格（`124 次`）。`originalPrintTime` 是切片器原话（字符串），原样铺；
 * 键没有 / 不是数字就给「—」（不拿 0 凑数）。
 */
function statCell(v: unknown, unit: string): string {
  if (typeof v === 'number' && Number.isFinite(v)) {
    if (unit === '') return fmtNum(v)
    if (unit === 'mm') return mmText(v) ?? fmtNum(v)
    return `${fmtNum(v)} ${unit}`
  }
  return typeof v === 'string' && v !== '' ? v : '—'
}

/**
 * 从切片器的原话里抠「total estimated time」的秒数
 * （`"3h 16m 52s; total estimated time: 3h 22m 55s"` → 12175）—— 对不上就是 `null`。
 */
function slicerEstimateSeconds(original: string | undefined): number | null {
  if (original === undefined) return null
  const m = /total estimated time:\s*(?:(\d+)\s*h\s*)?(?:(\d+)\s*m\s*)?(?:(\d+)\s*s)?/.exec(
    original,
  )
  if (m === null || (m[1] === undefined && m[2] === undefined && m[3] === undefined)) return null
  return Number(m[1] ?? 0) * 3600 + Number(m[2] ?? 0) * 60 + Number(m[3] ?? 0)
}

/**
 * 笔偏移对比格（2026-12-24）：相较紧邻的上一次后处理（同预设）变了 ⇒ 绿色新值
 * + 白色括号旧值；没变 / 没有上一条（换过预设）⇒ 就现在这样纯文本。
 */
function offsetCell(
  tr: Tr,
  current: number | undefined,
  previous: number | undefined,
): CellValue {
  const curText = mmText(current) ?? '—'
  if (!offsetChanged(current, previous)) {
    return curText
  }
  return {
    text: curText,
    previous: tr('report.glue.prevValue', { value: mmText(previous) ?? '—' }),
  }
}

/** 涂胶组（键与 `detail.glue` 同名；全格都空就整组不摆） */
function glueGroup(
  tr: Tr,
  glue: ReportGlueFacts,
  previousOffsets?: ReportOffsets | null,
): Group | null {
  const primeModeText =
    glue.primeMode === undefined
      ? null
      : glue.primeMode === 'off' || glue.primeMode === 'repeat' || glue.primeMode === 'tower'
        ? tr(`report.glue.primeMode.${glue.primeMode}`)
        : glue.primeMode
  const primeBits: string[] = []
  if (primeModeText !== null) primeBits.push(primeModeText)
  if (glue.primeTriggerHeight !== undefined) {
    primeBits.push(tr('report.glue.primeInterval', { n: fmtNum(glue.primeTriggerHeight) }))
  }
  if (glue.primeTotalLength !== undefined) {
    primeBits.push(`${glue.primeTotalLength.toFixed(1)} mm`)
  }
  const cells: [string, CellValue][] = [
    [tr('report.glue.total'), mmText(glue.glueTotalLength) ?? '—'],
    [
      tr('report.glue.switches'),
      glue.gluePenSwitches === undefined
        ? '—'
        : tr('report.glue.unit.times', { n: fmtNum(glue.gluePenSwitches) }),
    ],
    [
      tr('report.glue.passes'),
      glue.gluePassCount === undefined
        ? '—'
        : tr('report.glue.unit.passes', { n: fmtNum(glue.gluePassCount) }),
    ],
    [tr('report.glue.speed'), numCell(glue.glueSpeed, ' mm/s')],
    /* 笔偏移拆 X / Y / Z 三行：逗号串在一格里，三个数谁是谁看不出来。
       2026-12-24：与上一次同预设后处理比较，变了绿字 +（上一次 x mm） */
    [tr('report.glue.offsetX'), offsetCell(tr, glue.penOffsetX, previousOffsets?.x)],
    [tr('report.glue.offsetY'), offsetCell(tr, glue.penOffsetY, previousOffsets?.y)],
    [tr('report.glue.offsetZ'), offsetCell(tr, glue.penOffsetZ, previousOffsets?.z)],
    [
      tr('report.glue.liftHeight'),
      glue.glueZLiftHeight === undefined
        ? '—'
        : `${fmtNum(glue.glueZLiftHeight)} mm${
            glue.glueZLiftHeightFirstLayers === undefined
              ? ''
              : tr('report.glue.firstLayer', { n: fmtNum(glue.glueZLiftHeightFirstLayers) })
          }`,
    ],
    [tr('report.glue.interLift'), mmText(glue.glueInterModelLiftHeight) ?? '—'],
    [tr('report.glue.zOffset'), glue.glueZOffset === undefined ? '—' : `${fmtNum(glue.glueZOffset)} mm`],
    [tr('report.glue.prime'), primeBits.length === 0 ? '—' : primeBits.join(' · ')],
  ]
  if (glue.contactRegionOnly !== undefined) {
    cells.push([
      tr('report.glue.contactOnly'),
      tr(glue.contactRegionOnly ? 'report.actions.yes' : 'report.actions.no'),
    ])
  }
  if (glue.useIroningPath !== undefined) {
    cells.push([
      tr('report.glue.ironingPath'),
      tr(glue.useIroningPath ? 'report.actions.yes' : 'report.actions.no'),
    ])
  }
  if (!hasAnyValue(cells)) return null
  const sum = [
    primeModeText === null ? null : tr('report.glue.primeSum', { mode: primeModeText }),
    mmText(glue.glueTotalLength),
    glue.gluePenSwitches === undefined
      ? null
      : tr('report.glue.swSum', { n: fmtNum(glue.gluePenSwitches) }),
  ]
    .filter((x): x is string => x !== null)
    .join(' · ')
  return { id: 'glue', title: tr('report.glue.title'), sum, cells }
}

/**
 * 涂胶诊断与支撑面熨烫组（`detail.diagnostics` + `detail.ironing`）—— 判据的**事后事实**。
 *
 * 这一组回答的是「这一盘支撑面熨烫到底判了什么」：按切片器打的小块（`M1031 S1 …`）各判各的，
 * 一张大面会被切成几十块 —— 所以「面数」与「最大一块」必须并排看，只看其中之一会误判。
 *
 * ★ 上限不另存一份：借切片工艺组已经摊开的 `ironingThreshold`（同一件事只说一处）。
 * ★ 切片器没开支撑面熨烫（`slicerIroningEnabled=false` 或 `ironingMode='off'`）时
 *   只写明「切片器关闭」，不摆一排 0；开了（或旧记录没留开关但事实存在）才摊统计。
 * ★ 涂胶诊断摘要（`_meta.json` diagnostics）也并在这组里，只摆状态与总数。
 */
function ironingGroup(
  tr: Tr,
  f: ReportIroningFacts,
  threshold: number | undefined,
  diag: ReportDiagnosticsFacts | null | undefined,
  slicer: ReportSlicerFacts | null | undefined,
  glue?: ReportGlueFacts | null,
): Group | null {
  const hasIroningData =
    f.blocks !== undefined ||
    f.removed !== undefined ||
    f.maxESum !== undefined ||
    f.layersIroning !== undefined ||
    f.layersMoisture !== undefined ||
    f.layersFallback !== undefined ||
    f.minCoverage !== undefined
  const hasDiag = diag !== undefined && diag !== null
  const slicerKnown =
    slicer !== null &&
    slicer !== undefined &&
    (slicer.slicerIroningEnabled !== undefined || slicer.ironingMode !== undefined)
  const slicerOff =
    slicer?.slicerIroningEnabled === false || slicer?.ironingMode === 'off'
  const hasGlueToggles =
    glue?.contactRegionOnly !== undefined || glue?.useIroningPath !== undefined
  if (!hasDiag && !slicerKnown && !hasIroningData && !hasGlueToggles) return null
  const cells: [string, string][] = []
  const sumParts: string[] = []
  if (glue?.contactRegionOnly !== undefined) {
    cells.push([
      tr('report.ironing.contactOnly'),
      tr(glue.contactRegionOnly ? 'report.actions.yes' : 'report.actions.no'),
    ])
  }
  if (glue?.useIroningPath !== undefined) {
    cells.push([
      tr('report.ironing.useIroningPath'),
      tr(glue.useIroningPath ? 'report.actions.yes' : 'report.actions.no'),
    ])
  }
  /* 涂胶高度判定诊断摘要（`_meta.json` diagnostics）：只摆状态与总数，完整过程在 `_diag.json` */
  if (hasDiag) {
    const statusText =
      diag.status === undefined
        ? '—'
        : diag.status === 'ok'
          ? tr('report.diag.statusOk')
          : diag.status === 'failed'
            ? tr('report.diag.statusFailed')
            : diag.status === 'unavailable'
              ? tr('report.diag.statusUnavailable')
              : diag.status
    cells.push([tr('report.diag.status'), statusText])
    cells.push([
      tr('report.diag.blocks'),
      diag.blocks === undefined ? '—' : tr('report.diag.unit.blocks', { n: fmtNum(diag.blocks) }),
    ])
    cells.push([
      tr('report.diag.moves'),
      diag.moves === undefined ? '—' : tr('report.diag.unit.moves', { n: fmtNum(diag.moves) }),
    ])
    if (diag.detail !== undefined && diag.detail !== '') {
      cells.push([tr('report.diag.detail'), diag.detail])
    }
    if (diag.blocks !== undefined) {
      sumParts.push(tr('report.diag.sumBlocks', { n: fmtNum(diag.blocks) }))
    }
  }
  if (slicerKnown) {
    cells.push([
      tr('report.ironing.slicer'),
      slicerOff ? tr('report.ironing.slicerOff') : tr('report.ironing.slicerOn'),
    ])
  }
  if (slicerOff) {
    sumParts.push(tr('report.ironing.slicerOff'))
  } else if (hasIroningData) {
    const blocks = (v: number | undefined): string =>
      v === undefined ? '—' : tr('report.ironing.unit.blocks', { n: fmtNum(v) })
    const layers = (v: number | undefined): string =>
      v === undefined ? '—' : tr('report.ironing.unit.layers', { n: fmtNum(v) })
    const maxE =
      f.maxESum === undefined || f.maxESum === null
        ? '—'
        : threshold === undefined
          ? `${fmtNum(f.maxESum)} mm`
          : `${fmtNum(f.maxESum)} mm · ${tr('report.slicer.threshold', { v: fmtNum(threshold) })}`
    cells.push(
      [tr('report.ironing.blocks'), blocks(f.blocks)],
      [tr('report.ironing.removed'), blocks(f.removed)],
      [tr('report.ironing.maxE'), maxE],
      [tr('report.ironing.layersIroning'), layers(f.layersIroning)],
      [tr('report.ironing.layersMoisture'), layers(f.layersMoisture)],
      [tr('report.ironing.layersFallback'), layers(f.layersFallback)],
      [
        tr('report.ironing.minCoverage'),
        f.minCoverage === undefined || f.minCoverage === null
          ? '—'
          : `${fmtNum(f.minCoverage)} %`,
      ],
    )
    if (f.blocks !== undefined) {
      sumParts.push(tr('report.ironing.unit.blocks', { n: fmtNum(f.blocks) }))
    }
    if (f.removed !== undefined) {
      sumParts.push(tr('report.ironing.sumRemoved', { n: fmtNum(f.removed) }))
    }
  }
  /* 没跑出任何实质动作（诊断正常 0 块 0 条、切片器熨烫关闭）⇒ 默认折叠 */
  const noRealWork =
    !hasIroningData &&
    (!hasDiag ||
      (diag?.status === 'ok' && (diag.blocks ?? 0) === 0 && (diag.moves ?? 0) === 0)) &&
    slicerOff
  return {
    id: 'ironing',
    title: tr('report.ironing.title'),
    sum: sumParts.join(' · '),
    cells,
    defaultCollapsed: noRealWork,
  }
}

/**
 * 擦料塔组（键与 `detail.tower` 同名）。
 *
 * 两节：MKP 自己的擦料塔（层数/高度、挤出比、抬笔/安全 Z、移动速度/模式）与切片软件
 * 自己的 prime tower（开关、层数/高度、耗材、位置）。两节说的不是一件事，所以分开摆。
 *
 * 四格全是 `—` 且没有 `slicerTower` ⇒ 整组不摆（旧记录 / 没跑出塔的那一趟）。
 * ★ 校准件那一趟不摆这一组 —— 判据在 `showsTowerGroup`，那一趟的板子图让给结论里的
 *   校准件位置图。
 */
function towerGroup(
  tr: Tr,
  tower: ReportTowerFacts,
  filament?: ReportFilamentFacts | null,
): Group | null {
  const cells: [string, string][] = [
    [
      tr('report.tower.layersHeight'),
      tower.towerLayers === undefined && tower.towerHeight === undefined
        ? '—'
        : `${
            tower.towerLayers === undefined
              ? '—'
              : tr('report.glue.unit.layers', { n: fmtNum(tower.towerLayers) })
          } · ${tower.towerHeight === undefined ? '—' : `${fmtNum(tower.towerHeight)} mm`}`,
    ],
    [
      tr('report.tower.ratio'),
      tower.towerExtrudeRatio === undefined ? '—' : fmtNum(tower.towerExtrudeRatio),
    ],
    [
      tr('report.tower.liftSafe'),
      tower.towerZLift === undefined && tower.towerSafeZOffset === undefined
        ? '—'
        : `${tower.towerZLift === undefined ? '—' : fmtNum(tower.towerZLift)} / ${
            tower.towerSafeZOffset === undefined ? '—' : fmtNum(tower.towerSafeZOffset)
          } mm`,
    ],
    [
      tr('report.tower.travel'),
      tower.towerTravelSpeed === undefined && tower.fastTowerMode === undefined
        ? '—'
        : `${numCell(tower.towerTravelSpeed, ' mm/s')} · ${tower.fastTowerMode ?? '—'}`,
    ],
    [
      tr('report.tower.mkpFilament'),
      filament?.towerGrams === undefined || !Number.isFinite(filament.towerGrams)
        ? '—'
        : `${fmtNum(filament.towerGrams)} g`,
    ],
  ]
  if (tower.towerStyle !== undefined) {
    cells.push([
      tr('report.tower.style'),
      tower.towerStyle === 'slicer'
        ? tr('postproc.tower.styleSlicer')
        : tr('postproc.tower.styleCross'),
    ])
  }
  if (tower.towerCrossRandomStart !== undefined) {
    cells.push([
      tr('report.tower.crossRandomStart'),
      tr(tower.towerCrossRandomStart ? 'report.actions.yes' : 'report.actions.no'),
    ])
  }
  if (tower.towerWipeEnabled !== undefined) {
    cells.push([
      tr('report.tower.wipeEnabled'),
      tr(tower.towerWipeEnabled ? 'report.actions.yes' : 'report.actions.no'),
    ])
  }
  if (tower.towerSpeedRamp !== undefined) {
    cells.push([
      tr('report.tower.speedRamp'),
      tr(tower.towerSpeedRamp ? 'report.actions.yes' : 'report.actions.no'),
    ])
  }
  /*
   * 切片软件自己的擦料塔：开关 / 层数 / 高度 / 耗材 / 位置。
   * `slicerTower` 缺（老记录）⇒ 只留 MKP 那一节；`enabled=false` 时也只显示「关」，
   * 不摆一排空数字。
   */
  const slicer = tower.slicerTower
  const onOff = (v: boolean | undefined): string =>
    v === undefined ? '—' : tr(v ? 'report.slicer.on' : 'report.slicer.off')
  const sbox = slicer?.bbox ?? null
  const slicerCells: [string, string][] = [
    [tr('report.tower.slicerOnOff'), onOff(slicer?.enabled)],
    [
      tr('report.tower.layersHeight'),
      slicer?.layers === undefined && slicer?.height === undefined
        ? '—'
        : `${
            slicer?.layers === undefined
              ? '—'
              : tr('report.glue.unit.layers', { n: fmtNum(slicer.layers) })
          } · ${slicer?.height === undefined ? '—' : `${fmtNum(slicer.height)} mm`}`,
    ],
    [
      tr('report.tower.slicerFilament'),
      slicer?.filamentGrams === undefined ? '—' : `${fmtNum(slicer.filamentGrams)} g`,
    ],
    [
      tr('report.tower.slicerPosition'),
      sbox === null ||
      sbox.minX === undefined ||
      sbox.maxX === undefined ||
      sbox.minY === undefined ||
      sbox.maxY === undefined
        ? '—'
        : `X ${fmtNum(sbox.minX)}–${fmtNum(sbox.maxX)} · Y ${fmtNum(sbox.minY)}–${fmtNum(sbox.maxY)}`,
    ],
  ]
  if (!hasAnyValue(cells) && slicer === undefined) return null
  const sum = [
    tower.towerLayers === undefined
      ? null
      : tr('report.glue.unit.layers', { n: fmtNum(tower.towerLayers) }),
    tower.towerHeight === undefined ? null : `${fmtNum(tower.towerHeight)} mm`,
  ]
    .filter((x): x is string => x !== null)
    .join(' · ')
  return {
    id: 'tower',
    title: tr('report.tower.title'),
    sum,
    cells,
    sections: [
      { title: tr('report.tower.mkpSection'), cells },
      { title: tr('report.tower.slicerSection'), cells: slicerCells },
    ],
  }
}

/** 切片工艺组（键与 `detail.slicer` 同名） */
function slicerGroup(tr: Tr, slicer: ReportSlicerFacts): Group | null {
  const onOff = (v: boolean | undefined): string =>
    v === undefined ? '—' : tr(v ? 'report.slicer.on' : 'report.slicer.off')
  /* 0 是"没有值"的哨兵（内核缺值一律 0）—— 别把它印成 `0 mm`，与回放屏同一口径 */
  const nozzle: number | undefined =
    slicer.nozzleDiameter !== undefined && slicer.nozzleDiameter > 0
      ? slicer.nozzleDiameter
      : undefined
  const cells: [string, string][] = [
    [tr('report.slicer.software'), slicer.slicerVersion ?? '—'],
    [tr('report.slicer.machinePreset'), slicer.machinePresetName ?? '—'],
    [tr('report.slicer.processPreset'), slicer.processPresetName ?? '—'],
    [
      tr('report.slicer.filament'),
      slicer.filamentType === undefined && nozzle === undefined
        ? '—'
        : `${slicer.filamentType ?? '—'} · ${nozzle === undefined ? '—' : `${fmtNum(nozzle)} mm`}`,
    ],
    [
      tr('report.slicer.ironing'),
      slicer.slicerIroningEnabled === undefined &&
      slicer.ironingMode === undefined &&
      slicer.ironingThreshold === undefined
        ? '—'
        : `${onOff(slicer.slicerIroningEnabled)} · ${slicer.ironingMode ?? '—'} · ${tr(
            'report.slicer.threshold',
            {
              v: slicer.ironingThreshold === undefined ? '—' : fmtNum(slicer.ironingThreshold),
            },
          )}`,
    ],
    [
      tr('report.slicer.support'),
      slicer.treeSupport === undefined
        ? '—'
        : tr(slicer.treeSupport ? 'report.slicer.tree' : 'report.slicer.normal'),
    ],
  ]
  if (!hasAnyValue(cells)) return null
  return { id: 'slicer', title: tr('report.slicer.title'), sum: slicer.slicerVersion ?? '', cells }
}

/**
 * 校准件身份证据链（键与 `detail.calibration` 同名）。
 *
 * 这一组回答的是**当时怎么判的**，不是结论好不好：
 * 原始模型是哪个、两边各写了什么、实测多大、最终用了哪一档。排查"识别错了 /
 * 档位选错了"全看这几行。
 *
 * 值一律**照实说话**：读不到就摆 `—`，判定结果翻成人话，不把 `only_3mf` 这种机器串
 * 直接甩给用户。
 */
function calibrationGroup(tr: Tr, c: ReportCalibrationFacts): Group | null {
  const verdictText: Record<string, StringKey> = {
    from_3mf: 'report.calib.verdict3mf',
    absent: 'report.calib.verdictAbsent',
  }
  const verdict = verdictText[c.verdict] !== undefined ? tr(verdictText[c.verdict]) : c.verdict
  const modelFile =
    c.model3mf != null
      ? `${c.model3mf}${c.exists ? '' : tr('report.calib.gone')}`
      : c.originPath != null
        ? `${c.originPath}${tr('report.calib.not3mf')}`
        : '—'

  const cells: [string, string][] = [
    [tr('report.calib.model'), modelFile],
    [tr('report.calib.mark'), c.identity3mf ?? '—'],
    [tr('report.calib.verdict'), verdict],
  ]
  if (c.note != null && c.note !== '') cells.push([tr('report.calib.note'), c.note])

  if (c.measured != null) {
    const [x0, x1, y0, y1] = c.measured
    cells.push([tr('report.calib.measured'), `${fmtNum(x1 - x0)} × ${fmtNum(y1 - y0)} mm`])
  }
  if (c.profileId != null) {
    const nominal =
      c.footprint != null
        ? tr('report.calib.nominal', { w: fmtNum(c.footprint[0]), h: fmtNum(c.footprint[1]) })
        : null
    const tol = c.tolerance != null ? tr('report.calib.tolerance', { n: fmtNum(c.tolerance) }) : null
    const extra = [nominal, tol].filter((x): x is string => x !== null).join('，')
    cells.push([tr('report.calib.profile'), extra === '' ? c.profileId : `${c.profileId}（${extra}）`])
  }
  /*
   * 模式只在「结论」那一行说。这一组回答的是**证据链**（哪个模型、标记写了什么、
   * 判读结果、实测多大、命中哪一档），不再重复结论里已经写着的那句。
   */

  /* 只有"没有标记 + 也没认到档"才是真的一无所有（普通模型本不该进这里） */
  if (!hasAnyValue(cells)) return null
  return {
    id: 'calibration',
    title: tr('report.calib.title'),
    sum: c.profileId ?? verdict,
    cells,
  }
}

/**
 * 调试那一趟（`detail.debug`，2026-11-11）。
 *
 * 与「涂胶 / 擦料塔 / 校准」同构：四格指标 + 一句「本次为调试模式」。
 * 普通那一趟后端不写这一格 ⇒ 旧记录读到 `null` ⇒ 整组不摆。
 */
function debugGroup(tr: Tr, d: ReportDebugFacts, onWrite: () => void): Group | null {
  const waitY = d.waitY !== 0 ? ` / ${fmtNum(d.waitY)}` : ''
  const actions = [
    d.testMount ? tr('report.debug.actMount') : null,
    d.testUnmount ? tr('report.debug.actUnmount') : null,
  ]
    .filter((x): x is string => x !== null)
    .join(' → ')

  /*
   * 「等待位 → 目标位」：调试时等待位可以跟随驻点位（`null`），
   * 也可能这份记录早于那个功能（缺键）。三种情况各说各的，不拿驻点位回填。
   */
  const withWait = (wait: number | null | undefined, target: number): string => {
    if (typeof wait === 'number') return `${fmtNum(wait)} → ${fmtNum(target)} mm`
    if (wait === null) return `${tr('report.debug.follow')} → ${fmtNum(target)} mm`
    return `${fmtNum(target)} mm`
  }

  const cells: [string, string][] = [
    [tr('report.debug.wait'), `${fmtNum(d.waitX)}${waitY} mm`],
    [tr('report.debug.mount'), withWait(d.mountWaitX, d.mountX)],
    [tr('report.debug.unmount'), withWait(d.unmountWaitX, d.unmountX)],
    [tr('report.debug.speed'), `${fmtNum(d.speed)} mm/min`],
    [tr('report.debug.actions'), actions === '' ? '—' : actions],
  ]
  return {
    id: 'debug',
    title: tr('report.debug.title'),
    sum: tr('report.debug.summary'),
    cells,
    action: (
      <Btn size="sm" onClick={onWrite}>
        {tr('report.debug.writeOpen')}
      </Btn>
    ),
  }
}

/**
 * 涂胶 Z 下限保护组（2026-12-24）：只统计涂胶/校准块里被钳到 0.1mm 的行，
 * 模型正常打印不受影响。旧记录没有 `zClamp` ⇒ 整组不摆。
 */
function zClampGroup(tr: Tr, z: ReportZClampFacts): Group | null {
  const floor = `${fmtNum(z.floorMm)} mm`
  const clamped = z.clampedLines ?? 0
  const cells: [string, CellValue][] = [
    [tr('report.zClamp.floor'), floor],
    [
      tr('report.zClamp.count'),
      clamped > 0
        ? tr('report.zClamp.lines', { n: fmtNum(clamped) })
        : tr('report.zClamp.none'),
    ],
  ]
  if (clamped > 0) {
    const before = z.lowestBeforeMm
    const after = z.lowestAfterMm ?? z.floorMm
    if (typeof before === 'number' && Number.isFinite(before)) {
      cells.push([
        tr('report.zClamp.lowest'),
        `${fmtNum(before)} mm → ${fmtNum(after)} mm`,
      ])
    }
    const vals = (z.valuesBeforeMm ?? []).filter((v) => Number.isFinite(v))
    if (vals.length > 0) {
      cells.push([
        tr('report.zClamp.values'),
        tr('report.zClamp.valuesText', {
          list: vals.map((v) => `${fmtNum(v)} mm`).join(' / '),
        }),
      ])
    }
  }
  return {
    id: 'zClamp',
    title: tr('report.zClamp.title'),
    sum:
      clamped > 0
        ? tr('report.zClamp.sumHit', { n: fmtNum(clamped) })
        : tr('report.zClamp.sumNone'),
    cells,
    /* 没触发钳制 ⇒ 默认收起，点组头展开 */
    defaultCollapsed: clamped === 0,
  }
}

/** 一组里所有格子的值都是「—」就别摆这一组（成功/失败两种情况字段不一样多） */
function hasAnyValue(cells: [string, CellValue][]): boolean {
  return cells.some(([, v]) => (typeof v === 'string' ? v !== '—' : true))
}

/**
 * 把详情摊成几组（键与 `_meta.json` 同名，值一律按"有没有"说话）。
 *
 * `onOpenSettings`：碰撞那一组的"去设置里打开智能塔位置"要有去处；外壳没给
 * 就只留句子、不留按钮（与预设页那条横幅同一条规矩：出口由外壳给）。
 */
function buildGroups(
  tr: Tr,
  detail: ReportDetail,
  onOpenSettings?: (target: SettingsTargetId) => void,
  onWriteDebug?: (d: ReportDebugFacts) => void,
  onRevealPath?: (role: ReportFilePathRole) => void,
  filesPlan?: ReportExportPlan | null,
  onOpenSnapshot?: () => void,
): Group[] {
  detail = adaptReportDetail(detail)
  const st = detail.summary
  const stats = detail.stats ?? {}
  const groups: Group[] = []
  const okText = () => tr(st.ok ? 'report.row.ok' : 'report.row.bad')
  /* 旧记录没有新加的事实字段，但参数快照已经存了当时预设值：结论/擦料塔就用它兜底 */
  const snapshotParams = detail.snapshot?.params ?? {}
  const snapshotBool = (key: string): boolean | undefined => {
    const v = (snapshotParams[key] ?? '').trim().toLowerCase()
    if (v === 'true' || v === 'on') return true
    if (v === 'false' || v === 'off') return false
    return undefined
  }
  const snapshotStyle = (): string | undefined => {
    const v = (snapshotParams['wiping.tower_style'] ?? '').trim().toLowerCase()
    if (v === 'slicer') return 'slicer'
    if (v === 'cross') return 'cross'
    return undefined
  }
  const glueDerived: ReportGlueFacts | null | undefined =
    detail.glue != null
      ? {
          ...detail.glue,
          contactRegionOnly:
            detail.glue.contactRegionOnly ??
            snapshotBool('wiping.glue_contact_region_only'),
          useIroningPath:
            detail.glue.useIroningPath ?? snapshotBool('wiping.use_ironing_path'),
        }
      : detail.glue

  /* 结论：一眼的答案 */
  const resultCells: [string, string][] = [
    [tr('report.cell.result'), okText()],
    [tr('report.cell.elapsed'), elapsedText(tr, st.elapsedMs)],
    [tr('report.cell.printTime'), printTimeText(tr, detail.printTime?.totalSeconds)],
    [
      tr('report.cell.presetMachine'),
      [st.presetName, st.machineType].filter((x): x is string => x !== null).join(' · ') || '—',
    ],
    /*
     * 文件行：3MF 模型名在前（拿得到的话），G-code 名跟在括号里 ——
     * 模型名是钩子在切片器临时目录里取的，老记录 / 搬走的 G-code 都没有它，
     * 那时退回只显示 G-code 名（`?? null` 是给"后端没这一格"兜底，不编名字）。
     */
    [
      tr('report.cell.file'),
      st.modelName != null && st.gcodeName != null
        ? tr('report.cell.filePair', { model: st.modelName, gcode: st.gcodeName })
        : (st.gcodeName ?? '—'),
    ],
  ]
  /*
   * 校准那一趟：结论里直接写"识别到的是什么" —— 用户要在一眼看得见的地方看到它，
   * 不靠翻「校准身份」组的证据链。模式缺（没认到档那段）时退回身份结论。
   * 普通模型没有 `calibration` 这一格 ⇒ 结论不多这一行。
   */
  if (detail.calibration != null) {
    const c = detail.calibration
    const what =
      c.mode != null && c.mode !== ''
        ? calibrationModeText(tr, c.mode)
        : c.verdict === 'from_3mf'
          ? tr('report.calib.verdict3mf')
          : tr('report.calib.verdictAbsent')
    resultCells.push([tr('report.calib.modeLabel'), what])
  }
  /* 校准档表来源（2026-12-24）：只在校准模式里摆 —— 普通打印用不到校准参数文件，
     摆出来只会让人疑惑；旧记录没有这一格 ⇒ 同样不多这一行。 */
  if (detail.calibrationTable != null && detail.actions?.isCalibrationMode === true) {
    const t = detail.calibrationTable
    const m = t.matched
    const sourceText =
      m != null
        ? m.source === 'ota-latest'
          ? tr('report.calibTable.ota')
          : m.source === 'ota-history'
            ? tr('report.calibTable.history')
            : tr('report.calibTable.bundled')
        : t.source === 'ota'
          ? tr('report.calibTable.ota')
          : tr('report.calibTable.bundled')
    const sha = (m?.sha256 ?? t.sha256) ? (m?.sha256 ?? t.sha256).slice(0, 8) : '—'
    const date = m?.dateLabel ?? null
    const parts = [sourceText]
    /* 最新 / 旧件占同一格：后端读取时已按当前生效的最新档表重判 isLatest
       （下载了云端新档表后，旧报告命中的那份就写「旧件」而不是「最新」）。 */
    if (m != null) parts.push(tr(m.isLatest ? 'report.calibTable.latest' : 'report.calibTable.oldMatched'))
    if (date != null) parts.push(date)
    parts.push(sha)
    let line = parts.join(' · ')
    if (t.fallbackReason) {
      line += `（${tr('report.calibTable.fallback', { reason: t.fallbackReason })}）`
    }
    resultCells.push([tr('report.calibTable.label'), line])
  }
  /* 耗材：报告里也列出这一盘用到的槽，接口槽单独标注，避免只看一个材料名猜错 */
  const materialSlots = detail.slicer?.materialFacts?.slots ?? []
  if (materialSlots.length > 0) {
    const facts = detail.slicer?.materialFacts
    const interfaceOff = facts?.interfaceSlot == null || facts.interfaceSlot === 0
    const iface = facts?.slots.find((slot) => slot.slot === facts.interfaceSlot)
    const interfaceLine = interfaceOff
      ? tr('postproc.material.interfaceOff')
      : `${tr('postproc.material.interfaceSlot')} ${tr('postproc.material.filament')} ${facts?.interfaceSlot} ${
          iface?.profileName || iface?.materialType || tr('postproc.material.unknown')
        }`
    const text = [interfaceLine, ...materialSlots.map((slot) =>
      `${tr('postproc.material.filament')} ${slot.slot} ${slot.profileName || slot.materialType}`,
    )].join('\n')
    resultCells.push([tr('report.cell.material'), text])
  }
  /* 总耗材：切片器头部总耗材 + 本次 MKP 擦料塔挤出。旧记录 / 头部没有耗材行 ⇒ 不摆 */
  const filamentTotal = detail.filament?.totalGrams
  if (filamentTotal !== undefined && Number.isFinite(filamentTotal)) {
    const mkpTowerGrams = detail.filament?.towerGrams
    const slicerTower = detail.tower?.slicerTower
    const slicerTowerGrams = slicerTower?.filamentGrams
    const lines = [`${fmtNum(filamentTotal)} g`]
    if (mkpTowerGrams !== undefined && Number.isFinite(mkpTowerGrams)) {
      lines.push(tr('report.cell.filamentTower', { g: fmtNum(mkpTowerGrams) }))
    }
    if (
      slicerTowerGrams !== undefined &&
      Number.isFinite(slicerTowerGrams) &&
      (slicerTower?.enabled === true || slicerTowerGrams > 0)
    ) {
      lines.push(tr('report.cell.filamentSlicerTower', { g: fmtNum(slicerTowerGrams) }))
    }
    resultCells.push([tr('report.cell.filamentTotal'), lines.join('\n')])
  }
  /* 最近新增的关键工艺开关，在结论里一眼看到（旧记录缺字段用参数快照兜底，都没有就不多摆） */
  const towerStyle = detail.tower?.towerStyle ?? snapshotStyle()
  if (towerStyle !== undefined && towerStyle !== '') {
    resultCells.push([
      tr('report.cell.towerStyle'),
      towerStyle === 'slicer'
        ? tr('postproc.tower.styleSlicer')
        : tr('postproc.tower.styleCross'),
    ])
  }
  const contactRegionOnly = glueDerived?.contactRegionOnly
  if (contactRegionOnly !== undefined) {
    resultCells.push([
      tr('report.cell.glueContactOnly'),
      tr(contactRegionOnly ? 'report.actions.yes' : 'report.actions.no'),
    ])
  }
  const useIroningPath = glueDerived?.useIroningPath
  if (useIroningPath !== undefined) {
    resultCells.push([
      tr('report.cell.glueIroningPath'),
      tr(useIroningPath ? 'report.actions.yes' : 'report.actions.no'),
    ])
  }
  const ironingMode =
    detail.slicer?.ironingMode ?? (snapshotParams['wiping.ironing_mode'] ?? '')
  if (ironingMode !== undefined && ironingMode !== '') {
    const modeText =
      ironingMode === 'off'
        ? tr('field.switch.off')
        : ironingMode === 'on'
          ? tr('field.switch.on')
          : ironingMode === 'auto'
            ? tr('report.value.auto')
            : ironingMode
    const threshold = detail.slicer?.ironingThreshold
    const withThreshold =
      threshold !== undefined && Number.isFinite(threshold)
        ? `${modeText} · ${tr('report.slicer.threshold', { v: fmtNum(threshold) })}`
        : modeText
    resultCells.push([tr('report.cell.ironingMode'), withThreshold])
  }
  if (st.error !== null) resultCells.push([tr('report.cell.reason'), st.error])
  groups.push({
    id: 'result',
    title: tr('report.g.result'),
    sum: `${okText()} · ${elapsedText(tr, st.elapsedMs)}`,
    cells: resultCells,
  })

  /* 本次后处理：固定 10 行、顺序固定。没有的事实写 `—` 占位 —— 字段本身不许消失
     （2026-11-28 作者：「一条横线反正要占位，不要说没有，就它这个字段都不出现」）。 */
  const actions = detail.actions
  const actionYesNo = (v: boolean | null | undefined): string =>
    v == null ? '—' : v ? tr('report.actions.yes') : tr('report.actions.no')
  const actionNumber = (v: number | null | undefined, unit = ''): string =>
    v == null ? '—' : `${v}${unit}`
  const actionText = (v: string | null | undefined): string =>
    v == null || v === '' ? '—' : v
  const actionCells: [string, string][] = [
      [tr('report.actions.isCalibrationMode'), actionYesNo(actions?.isCalibrationMode)],
      [tr('report.actions.forceCalibrationMode'), actionYesNo(actions?.forceCalibrationMode)],
      [tr('report.actions.suppressAmsUnload'), actionYesNo(actions?.suppressAmsUnload)],
      /* 按执行顺序：开头收笔在打印前，收尾收笔在打印后 */
      [tr('report.actions.beginStageRetract'), actionYesNo(actions?.beginStageRetract)],
      [tr('report.actions.endStageRetract'), actionYesNo(actions?.endStageRetract)],
      [tr('report.actions.endStageLiftMm'), actionNumber(actions?.endStageLiftMm, ' mm')],
      [tr('report.actions.skipVibration'), actionYesNo(actions?.skipVibration)],
      /* 只有真的撞了塔、用户做过选择才有值；没碰撞就 `—` 占位 */
      [
        tr('report.actions.towerAvoid'),
        (() => {
          const choice = detail.relocation?.choice
          if (choice === 'relocate') return tr('report.actions.towerAuto')
          if (choice === 'model') return tr('report.actions.towerManual')
          return '—'
        })(),
      ],
      /* 校准专属那几行：**不是校准模式就连行都不摆** —— 空在那里占位置没意义。
         旧记录没有 `isCalibrationMode` 这一格 ⇒ 同样不摆。 */
      ...(actions?.isCalibrationMode === true
        ? ([
            [tr('report.actions.directSkipLoad'), actionYesNo(actions.directSkipLoad)],
            [tr('report.actions.directSkipBedLeveling'), actionYesNo(actions.directSkipBedLeveling)],
            [tr('report.actions.directSkipUnload'), actionYesNo(actions.directSkipUnload)],
            [tr('report.actions.directDropModel'), actionYesNo(actions.directDropModel)],
            /* 结论那行已经写了是哪两种校准，这里给模型名 */
            [
              tr('report.actions.calibrationBlocks'),
              actionText(
                baseName(detail.calibration?.model3mf) ??
                  baseName(detail.calibration?.originPath) ??
                  actions.calibrationBlocks,
              ),
            ],
            [tr('report.actions.zDwell'), actionNumber(actions.zCalibrationDwellSec, tr('report.actions.unitSeconds'))],
            [tr('report.actions.xyDwell'), actionNumber(actions.xyCalibrationDwellSec, tr('report.actions.unitSeconds'))],
          ] as [string, string][])
        : []),
  ]
  groups.push({
    id: 'actions',
    title: tr('report.g.actions'),
    sum: actions == null ? '—' : tr('report.actions.sum'),
    cells: actionCells,
    /* 全 `—`（没跑出任何后处理动作）⇒ 默认折叠，点组头展开 */
    defaultCollapsed: !hasAnyValue(actionCells),
  })

  /* 警告紧跟结论：出了事要一眼看见；没有就不摆（空组还要占一条横线，等于喊狼来了） */
  if (detail.warnings.length > 0) {
    groups.push({
      id: 'warnings',
      title: tr('report.g.warnings'),
      sum: tr('report.warnings.count', { n: detail.warnings.length }),
      /* 正文走 `lines`，不走"字段 → 值"那张两列网格（见 Group.lines 的说明） */
      cells: [],
      lines: detail.warnings,
    })
  }

  /* 打印：切片器给的事实 + 本程序算出来的打印时间 */
  const printCells: [string, string][] = [
    [
      tr('report.cell.printTime'),
      detail.printTime?.totalSeconds === undefined
        ? printTimeStatusText(tr, detail.printTimeStatus)
        : printTimeText(tr, detail.printTime.totalSeconds),
    ],
    ...STAT_CELLS.map(([key, label, unit]): [string, string] => [
      tr(label),
      statCell(stats[key], unit),
    ]),
  ]
  if (detail.printTime?.segments !== undefined) {
    printCells.push([tr('report.cell.segments'), String(detail.printTime.segments)])
  }
  /* 本程序估算 vs 切片器原话：两个数都真有才摆（这一段最值钱的信息） */
  const slicerSec = slicerEstimateSeconds(
    typeof stats.originalPrintTime === 'string' ? stats.originalPrintTime : undefined,
  )
  const ours = detail.estimatedPrintSeconds ?? detail.printTime?.totalSeconds
  if (slicerSec !== null && slicerSec > 0 && ours !== undefined) {
    const pct = Math.round(((ours - slicerSec) / slicerSec) * 100)
    printCells.push([tr('report.cell.vsSlicer'), `${pct >= 0 ? '+' : ''}${pct}%`])
  }
  if (hasAnyValue(printCells)) {
    groups.push({
      id: 'print',
      title: tr('report.g.print'),
      sum: printTimeText(tr, detail.printTime?.totalSeconds),
      cells: printCells,
    })
  }

  /* 涂胶 / 擦料塔 / 切片工艺：旧记录没有这些分包 ⇒ 整组不摆（不编占位值） */
  if (glueDerived !== undefined && glueDerived !== null) {
    const g = glueGroup(tr, glueDerived, detail.previousOffsets ?? null)
    if (g !== null) groups.push(g)
  }
  /* 支撑面熨烫：判据的事后事实（块 / 剔除 / 最大一块 / 路径层数）；涂胶诊断摘要也并在这组里。
     切片器熨烫开关也在这一组里说清（没开就写「切片器关闭」），所以 slicer 存在时也交给它判。 */
  if (
    (detail.ironing !== undefined && detail.ironing !== null) ||
    (detail.diagnostics !== undefined && detail.diagnostics !== null) ||
    (detail.slicer !== undefined && detail.slicer !== null)
  ) {
    const g = ironingGroup(
      tr,
      detail.ironing ?? {},
      detail.slicer?.ironingThreshold,
      detail.diagnostics,
      detail.slicer,
      glueDerived ?? null,
    )
    if (g !== null) groups.push(g)
  }
  /*
   * 擦料塔：普通记录照摆（字段 + 下方画布）；校准件那一趟不摆 ——
   * 那一趟没有塔，板子图让给「结论」里的校准件位置图。
   */
  if (showsTowerGroup(detail) && detail.tower != null) {
    const towerForGroup: ReportTowerFacts = {
      ...detail.tower,
      towerStyle: detail.tower.towerStyle ?? snapshotStyle(),
      towerCrossRandomStart:
        detail.tower.towerCrossRandomStart ??
        snapshotBool('wiping.tower_cross_random_start'),
      towerWipeEnabled:
        detail.tower.towerWipeEnabled ?? snapshotBool('wiping.tower_wipe_enabled'),
      towerSpeedRamp:
        detail.tower.towerSpeedRamp ?? snapshotBool('wiping.tower_speed_ramp'),
    }
    const g = towerGroup(tr, towerForGroup, detail.filament ?? null)
    if (g !== null) groups.push(g)
  }
  if (detail.slicer !== undefined && detail.slicer !== null) {
    const g = slicerGroup(tr, detail.slicer)
    if (g !== null) groups.push(g)
  }

  /* 校准件身份证据链：普通模型那一趟后端不写这一格 ⇒ 整组不摆（旧记录同理） */
  if (detail.calibration != null) {
    const g = calibrationGroup(tr, detail.calibration)
    if (g !== null) groups.push(g)
  }

  /* 涂胶 Z 下限保护：新记录才有 `zClamp`，旧记录缺键 ⇒ 整组不摆 */
  if (detail.zClamp != null) {
    const g = zClampGroup(tr, detail.zClamp)
    if (g !== null) groups.push(g)
  }

  /* 调试那一趟：普通记录没有这一格 ⇒ 整组不摆 */
  if (detail.debug != null) {
    const g = debugGroup(tr, detail.debug, () => onWriteDebug?.(detail.debug!))
    if (g !== null) groups.push(g)
  }

  /*
   * **碰撞那两块**（2026-10-18）：只有碰撞失败的那一趟有 `collision` ⇒ 别的记录
   * 一组都不多（旧记录读到 `null`，整组不摆）。
   *
   * ① 建议：内核已经把方向 / 至少挪多少算好了，连那句话（含码）都渲染好了 ——
   *   这里只管摆，不自己拼（拼了就等于句子有两处真值）。
   * ② 碰撞位置：一张俯视图，撞在哪一眼看见（组件自己画）。
   */
  if (detail.collision != null) {
    const c = detail.collision
    const adviceCells: [string, string][] = []
    if (c.adviceText !== undefined && c.adviceText !== '') {
      adviceCells.push([tr('report.cell.advice'), c.adviceText])
    }
    /* 方向 / 至少挪多少：**只有"挪模型"那档才有数**（挪塔那档是 0，摆出来是噪音） */
    if (c.target === 'model') {
      if (c.direction !== undefined && c.direction !== '') {
        adviceCells.push([tr('report.cell.direction'), tr('report.cell.moveDir', { dir: c.direction })])
      }
      const mm = (v: number | undefined): string | null =>
        v === undefined || v <= 0 ? null : `${v.toFixed(1)} mm`
      const noMove = tr('report.cell.noMove')
      const xs = [mm(c.requiredMoveX), mm(c.requiredMoveY)]
      if (xs[0] !== null || xs[1] !== null) {
        adviceCells.push([
          tr('report.cell.minMove'),
          [
            tr('report.cell.axisX', { v: xs[0] ?? noMove }),
            tr('report.cell.axisY', { v: xs[1] ?? noMove }),
          ].join(' · '),
        ])
      }
    }
    if (c.conflictCount !== undefined && c.conflictCount > 0) {
      adviceCells.push([tr('report.cell.conflicts'), tr('report.cell.conflictCount', { n: c.conflictCount })])
    }
    if (c.adviceCode !== undefined && c.adviceCode !== '') {
      adviceCells.push([tr('report.cell.code'), c.adviceCode])
    }
    if (adviceCells.length > 0) {
      groups.push({
        id: 'advice',
        title: tr('report.g.advice'),
        sum: tr(c.target === 'wipe-tower' ? 'report.advice.tower' : 'report.advice.model'),
        cells: adviceCells,
      })
    }
    /*
     * **撞了之后去哪儿**（2026-11-04 作者：关掉智能塔位置之后，碰撞失败页要提示可以去
     * 设置里打开）。判据是「这一趟真的撞停了」—— 也就是有这个 `collision` 事实。
     *
     * ★ 只在那两档"没帮上忙"的情形才提示：`off`（关着 ⇒ 压根不问）与没人答/答了不挪。
     *   已经挪过塔的记录走的是 `relocation` 那条路，`verified` / `to` 说得很清楚，
     *   这里再劝一句"去把它打开"就是噪音。
     * ★ 不去读用户当前的设置来判"关没关"（报告页没有那份状态，也不该为了这一句多拉一次
     *   IPC）；措辞写成"可以"而不是"你现在是关着的"，两种情况都不说谎。
     */
    const relocatedAlready =
      detail.relocation != null && detail.relocation.to != null
    groups.push({
      id: 'collision',
      title: tr('report.g.collision'),
      sum: tr('report.collision.sum'),
      cells: [],
      ...(relocatedAlready
        ? {}
        : {
            hint: {
              text: tr('report.collision.hintTower'),
              ...(onOpenSettings !== undefined
                ? {
                    action: {
                      label: tr('report.collision.hintGo'),
                      /* 带上目标：设置页要滚到「智能塔位置」那一行（不再只是把页签切过去，
                         2026-11-04 作者：「点了之后是跳过去，然后滚动定位到那个开关位置」） */
                      run: () => onOpenSettings(SETTINGS_TARGET_TOWER),
                    },
                  }
                : {}),
            },
          }),
    })
  }

  /*
   * **挪塔那一块**（2026-10-18）：作者要「怎么移动，多少距离，用户选择自动移动吗？
   * 还是选了自己去移动模型停止了」。数据说了算 —— `relocation` 是 `null` 就整块不摆。
   *
   * 四行：你的选择 / 塔位置（从 → 到）/ 复检 / 塔高。数字**不取整**（与挪塔那一屏同一口径）。
   */
  if (detail.relocation != null) {
    const r = detail.relocation
    const choiceText =
      r.choice === 'relocate'
        ? tr('report.reloc.choiceAuto')
        : r.choice === 'model'
          ? tr('report.reloc.choiceModel')
          : r.choice === 'timeout'
            ? tr('report.reloc.choiceTimeout')
            : tr('report.reloc.choiceNoRoom')
    const cells: [string, string][] = [[tr('report.cell.yourChoice'), choiceText]]
    const mm = (v: number | null | undefined): string =>
      v === null || v === undefined ? '—' : v.toFixed(1)
    if (r.to != null) {
      cells.push([
        tr('report.cell.towerPos'),
        tr('report.reloc.posFromTo', {
          fx: mm(r.from[0]),
          fy: mm(r.from[1]),
          tx: mm(r.to[0]),
          ty: mm(r.to[1]),
        }),
      ])
      cells.push([tr('report.cell.moved'), `${mm(r.movedMm)} mm`])
    } else {
      cells.push([
        tr('report.cell.towerPos'),
        tr('report.reloc.posNoMove', { fx: mm(r.from[0]), fy: mm(r.from[1]) }),
      ])
    }
    if (r.verified === true) {
      cells.push([
        tr('report.cell.recheck'),
        tr('report.reloc.recheckOk', { n: r.beforeConflictCount }),
      ])
    } else if (r.verified === false) {
      cells.push([
        tr('report.cell.recheck'),
        tr('report.reloc.recheckBad', { n: r.afterConflictCount ?? 0, m: r.beforeConflictCount }),
      ])
    }
    cells.push([tr('report.cell.towerHeight'), `${mm(r.towerHeightMm)} mm`])
    groups.push({
      id: 'relocation',
      title: tr('report.g.reloc'),
      sum: tr(r.to != null ? 'report.reloc.sumAuto' : 'report.reloc.sumNone'),
      cells,
    })
    /*
     * 两幅板子（2026-10-18 作者：「成功挪塔的也可以显示，画出来碰撞位置，就是把后处理的
     * 那两个板子也做进报告页面」）—— 事实跟着 `relocation.before` 走，所以成功那趟也画得出。
     *
     * ★ 只在**真的挪过**时才摆（作者 2026-10-18：「这个失败的，就是没有移动的，就不要
     *   显示塔位变化了」）：答「自己挪模型」/ 超时 / 板上没有空位时 `to` 是 `null`，
     *   图里只剩一幅「现在」加一支没有终点的箭头 —— 等于凭空说"塔要过去"。
     *   那种记录看上面「挪塔」那一组（你的选择 / 塔位置（没有挪）/ 塔高）就够了。
     */
    const moved = r.to != null && (r.to[0] !== r.from[0] || r.to[1] !== r.from[1])
    if (r.before != null && moved) {
      groups.push({
        id: 'relocation-map',
        title: tr('report.g.relocMap'),
        sum: tr('report.reloc.mapSum'),
        cells: [],
      })
    }
  }

  /* 无稀疏层（2026-12-21）：独立分组，不与旧「碰撞位置」「塔位变化」混在一起 */
  if (detail.noSparseTower != null) {
    const rec = detail.noSparseTower
    const txn = detail.towerTxn
    /* 新统一记录的 `rec.collision` 是最终落位图示事实（成功趟为干净图）；
     * 这里的“碰撞”行必须说挪前触发事实，故优先取 `towerTxn.collision.compact`
     * 与挪塔前事实；确实没有触发碰撞时整行不显示。 */
    const triggerCollision =
      txn?.collision?.compact ??
      txn?.relocation?.before?.compact ??
      rec.relocation?.before ??
      rec.collision ??
      null
    const hasTriggerCollision =
      triggerCollision != null &&
      (triggerCollision.worst.cellCount > 0 ||
        triggerCollision.offenders.length > 0 ||
        (triggerCollision.worst.maxRise ?? 0) > triggerCollision.worst.allowedRise)
    const noSparseCells: [string, string][] = []
    const partKey = (part: string | undefined | null): StringKey | null => {
      switch (part) {
        case 'nozzle':
          return 'compact.part.nozzle'
        case 'toolhead':
          return 'compact.part.toolhead'
        case 'rod':
          return 'compact.part.rod'
        case 'lid':
          return 'compact.part.lid'
        default:
          return null
      }
    }
    const partText = (part: string | undefined | null): string => {
      const k = partKey(part)
      return k === null ? (part ?? '—') : tr(k)
    }
    if (!rec.applied) {
      const reasonKey = (() => {
        switch (rec.skipReason) {
          case 'no-tower':
            return 'report.noSparse.skip.no-tower' as StringKey
          case 'no-glue':
            return 'report.noSparse.skip.no-glue' as StringKey
          case 'calibration':
            return 'report.noSparse.skip.calibration' as StringKey
          case 'timelapse-smooth':
            return 'report.noSparse.skip.timelapse-smooth' as StringKey
          case 'wrapping-detection':
            return 'report.noSparse.skip.wrapping-detection' as StringKey
          case 'print-sequence':
            return 'report.noSparse.skip.print-sequence' as StringKey
          case 'no-layers':
            return 'report.noSparse.skip.no-layers' as StringKey
          default:
            return 'report.noSparse.skip.other' as StringKey
        }
      })()
      noSparseCells.push([
        tr('report.noSparse.summary'),
        tr('report.noSparse.skipped', { reason: tr(reasonKey) }),
      ])
    } else {
      noSparseCells.push([
        tr('report.noSparse.summary'),
        tr('report.noSparse.applied', {
          retained: String(rec.layersRetained),
          skipped: String(rec.layersSkipped),
          top: rec.compactedTopZ.toFixed(2),
        }),
      ])
      noSparseCells.push([tr('report.noSparse.retained'), String(rec.layersRetained)])
      noSparseCells.push([tr('report.noSparse.skippedLayers'), String(rec.layersSkipped)])
      noSparseCells.push([
        tr('report.noSparse.topZ'),
        `${rec.compactedTopZ.toFixed(2)} mm`,
      ])
      if (hasTriggerCollision && triggerCollision != null) {
        const worst = triggerCollision.worst
        noSparseCells.push([
          tr('report.noSparse.collision'),
          tr('report.noSparse.worst', {
            part: partText(worst.part),
            layer: String(worst.layerIndex),
            allowed: worst.allowedRise.toFixed(2),
            rise: worst.maxRise.toFixed(2),
          }),
        ])
        const rel = rec.relocation ?? txn?.relocation ?? null
        if (rel != null) {
          const r = rel
          const to = r.to ?? r.from
          const choiceKey = `compact.choice.${r.choice}` as StringKey
          noSparseCells.push([
            tr('report.noSparse.relocationLabel'),
            tr('report.noSparse.relocation', {
              choice: tr(choiceKey),
              fromX: r.from[0].toFixed(1),
              fromY: r.from[1].toFixed(1),
              toX: to[0].toFixed(1),
              toY: to[1].toFixed(1),
              moved: r.movedMm.toFixed(1),
            }),
          ])
          if (r.verified === false) {
            noSparseCells.push([
              tr('report.cell.recheck'),
              tr('report.noSparse.verifiedFail'),
            ])
          }
        } else {
          noSparseCells.push([
            tr('report.noSparse.relocationLabel'),
            tr('report.noSparse.relocationNone'),
          ])
        }
      }
    }
    groups.push({
      id: 'no-sparse',
      title: tr('report.g.noSparse'),
      sum: rec.applied
        ? tr('report.noSparse.applied', {
            retained: String(rec.layersRetained),
            skipped: String(rec.layersSkipped),
            top: rec.compactedTopZ.toFixed(2),
          })
        : tr('report.noSparse.summary'),
      cells: noSparseCells,
    })
  }

  /* 管线计时：一步一行，步里的多行细节跟着 */
  const pipeMs = detail.pipeline.reduce((a, p) => a + (p.elapsedMs ?? 0), 0)
  groups.push({
    id: 'pipeline',
    title: tr('report.g.pipeline'),
    sum: tr('report.pipeline.sum', {
      n: detail.pipeline.length,
      ms: pipeMs.toFixed(0),
    }),
    cells: [],
  })

  /* 文件与校验：输入/输出两边的事实摆在一起，才看得出"改了多少" */
  const inMb = mb(detail.inputFile?.sizeBytes)
  const outMb = mb(detail.outputFile?.sizeBytes)
  const diff =
    detail.inputFile?.sizeBytes !== undefined && detail.outputFile?.sizeBytes !== undefined
      ? `${((detail.outputFile.sizeBytes - detail.inputFile.sizeBytes) / 1024 / 1024).toFixed(2)} MB`
      : null
  const fileCells: [string, string][] = [
    [
      tr('report.cell.input'),
      [
        detail.inputFile?.path ?? detail.gcodePath ?? '—',
        inMb,
        detail.inputFile?.lines === undefined
          ? null
          : tr('report.files.lines', { n: detail.inputFile.lines }),
        `sha ${shaShort(detail.inputFile?.sha256)}`,
      ]
        .filter((x): x is string => x !== null)
        .join(' · '),
    ],
    [
      tr('report.cell.output'),
      [detail.outputFile?.path ?? '—', outMb, `sha ${shaShort(detail.outputFile?.sha256)}`]
        .filter((x): x is string => x !== null)
        .join(' · '),
    ],
    [tr('report.cell.preset'), detail.presetPath ?? st.presetName ?? '—'],
  ]
  if (detail.invocation?.exe !== undefined) {
    fileCells.push([
      tr('report.cell.invoke'),
      `${detail.invocation.exe}${
        detail.invocation.args !== undefined ? ` ${detail.invocation.args.join(' ')}` : ''
      }`,
    ])
  }
  const filesGroup: Group = {
    id: 'files',
    title: tr('report.g.files'),
    sum: diff === null ? '' : tr('report.files.sumChanged', { diff }),
    cells: fileCells,
  }
  /*
   * 三行各挂一颗「打开位置」：路径由后端从这条记录里读（前端只给 id + role）。
   * 那一格**根本没有路径**（旧记录 / 失败那趟没有输出）就不挂 —— 点开一个猜出来的
   * 地方比没有按钮更糟。
   */
  if (onRevealPath !== undefined) {
    const roles: (ReportFilePathRole | null)[] = ['input', 'output', 'preset']
    const hasPath = [
      /* 与那一格显示的口径同一条：输入可以是 `inputFile.path`，也可以是 `gcodePath` */
      (detail.inputFile?.path ?? detail.gcodePath) != null &&
        (detail.inputFile?.path ?? detail.gcodePath) !== '',
      detail.outputFile?.path != null && detail.outputFile.path !== '',
      detail.presetPath != null && detail.presetPath !== '',
    ]
    filesGroup.rowAction = (i) => {
      const role = roles[i] ?? null
      if (role === null || hasPath[i] !== true) return undefined
      return { tip: tr(REVEAL_LABEL_KEY), run: () => onRevealPath(role) }
    }
  }
  groups.push(filesGroup)

  /*
   * **切片文件**（报告详情最后一个分组）：原始与处理后两份 gcode，按住能拖进 BBS，
   * 也带复制路径 / 定位 —— 不用再点开导出框。
   * 摘要数的是这两份里**真在盘上**的份数；计划还没读到就空着（不编数字）。
   */
  const deliverableCount =
    filesPlan == null
      ? null
      : filesPlan.files.filter(
          (f) => (f.kind === 'original' || f.kind === 'processed') && f.exists,
        ).length
  groups.push({
    id: 'deliverables',
    title: tr('report.g.deliverables'),
    sum: deliverableCount === null ? '' : tr('report.files.sum', { n: deliverableCount }),
    cells: [],
  })

  /*
   * 当时用的参数不再单列一组 / 一个页签，并进本来就摆预设参数的那一组末尾，
   * 只留一行点开只读参数页的文字（作者 2026-12-27：不要按钮、不要原始 JSON）。
   * 优先挂「切片工艺」（机器预设 / 工艺预设那一组），没有就退回「本次后处理」。
   */
  if (detail.snapshot != null && onOpenSnapshot !== undefined) {
    const host = groups.find((g) => g.id === 'slicer') ?? groups.find((g) => g.id === 'actions')
    if (host !== undefined) {
      host.tail = <SnapshotTail snap={detail.snapshot} onOpen={onOpenSnapshot} />
    }
  }

  return groups
}

/* ---------- 参数快照（并入「切片工艺」组末尾的一行） ---------- */

/** IR 的 JSON 里取一个对象（不是对象就给空表，绝不抛） */
function objOf(v: unknown): Record<string, unknown> {
  return typeof v === 'object' && v !== null ? (v as Record<string, unknown>) : {}
}

/** IR 的 JSON 里取一个数（不是有限数就是 `null`） */
function numOf(v: unknown): number | null {
  return typeof v === 'number' && Number.isFinite(v) ? v : null
}

/**
 * 当时用的参数：并进「切片工艺」组末尾的一行文字，点开 `SnapshotParamsModal`
 * 看那一盘预设 TOML 的全量参数（只读）。缺项红字照旧摆在外面：它是"这一盘有几项
 * 退回了默认值"的警告，一眼就要看到，不能藏进框里。
 */
function SnapshotTail({ snap, onOpen }: { snap: ReportSnapshot; onOpen: () => void }) {
  const tr = useT()
  const hasParams = Object.keys(snap.params).length > 0
  return (
    <div className={s.snapTail}>
      {snap.missing !== undefined && snap.missing.length > 0 && (
        <p className={s.snapBad} role="alert">
          {tr('report.snapshot.missing', { n: snap.missing.length })}
          {snap.missing.join('、')}
        </p>
      )}
      {hasParams && (
        <button type="button" className={s.snapLine} onClick={onOpen}>
          {tr('report.snapshot.open')}
          <Icon name="chevronDown" size={12} />
        </button>
      )}
    </div>
  )
}

/**
 * **擦料塔俯视图**：同一块 `CollisionMap`，与「塔位变化」那两幅同一块板
 * （真板轮廓 + 网格）、同一个塔长相、同一个放大层（点图看大、Esc 收起）。
 *
 * 三种标记：
 *   · **判据框**（红虚线；塔框）= 这一盘**实际跑的**那个位置 —— IR 的
 *     `Wiping.WiperX/WiperY` 优先，只有预设坐标时退回预设；
 *   · **目标虚框**（灰虚线）= 预设 TOML 里写的那个位置（`params` 的
 *     `wiping.wiper_x/wiper_y`）—— 两处一致时只有一个；
 *   · 不一致时补一支箭头（预设 → 实际）；位移小到看不见就不画（`CollisionMap` 自己判）。
 *
 * 塔身 19.58mm 与内核 `TOWER_OUTER_BOUND - TOWER_INNER_BOUND`（29.79 - 10.21）同一个数；
 * 判据框每边再让一圈给外围结构（brim 那几圈 / 斜肋伸出去的那截）—— 快照里没有内核算的
 * 那份框（成功那趟不产 `collision`），这里按同一套常量估。外围结构种类 / 参数照 IR 的
 * `Wiping` / `Rib` / `Sheath` 原值给，形状与参数页是同一套算法。
 *
 * ★ **可打印区不在这里给**：`CollisionMap` 拿不到事实里的 `printable` 时会用板规格的
 *   可打印区（原点 = 机器坐标原点）。机型的 `Machine.MinX..MaxX` 是**运动范围**
 *   （A1 mini 的 -10..180），比板宽一圈，拿来映射会把塔推出板外。
 */
function TowerPlate({
  snap,
  machineType,
  modelMap,
  slicerTower,
}: {
  snap: ReportSnapshot
  /** 报告行的机型 —— `CollisionMap` 按它查板规格（`A1_MINI` 这种） */
  machineType: string | null
  /**
   * **模型俯视几何**：给了就画上（同一块板、同一套几何 —— 内核一个出口算出来）；
   * `null` / 旧记录 ⇒ 只画塔。
   */
  modelMap: ReportModelMap | null | undefined
  /**
   * **切片软件自己的擦料塔**：给了包围盒就在同一张俯视图上多画一个绿框 ——
   * 形状按实测走线并集来，不是 MKP 塔那个固定长相。
   */
  slicerTower: ReportSlicerTowerFacts | null | undefined
}) {
  const tr = useT()
  const ir = snap.ir
  const wiping = objOf(ir.Wiping)
  const rib = objOf(ir.Rib)
  const sheath = objOf(ir.Sheath)
  const presetX = Number(snap.params['wiping.wiper_x'])
  const presetY = Number(snap.params['wiping.wiper_y'])
  const irX = numOf(wiping.WiperX)
  const irY = numOf(wiping.WiperY)

  const hasPreset = Number.isFinite(presetX) && Number.isFinite(presetY)
  const hasIr = irX !== null && irY !== null
  if (!hasPreset && !hasIr) return null

  /* 塔身 19.58mm（内核的 TOWER_OUTER_BOUND - TOWER_INNER_BOUND）。
     判据框 = 塔身 + **外围结构那一圈**：brim 是 5 圈 × 0.8mm，斜肋按伸出的那截，
     护套按 IR 的 `Sheath.BaseExpand`。★ 框给足（塔位变化那张就是这么个大框）——
     给少了，`TowerCoreSvg` 画在框沿上的外围结构会被 viewBox 裁掉。 */
  const BODY_MM = 19.58
  const outer =
    typeof wiping.OuterStructure === 'string' && wiping.OuterStructure !== ''
      ? wiping.OuterStructure
      : 'brim'
  const padMm =
    outer === 'sheath'
      ? Math.max(4, numOf(sheath.BaseExpand) ?? 0)
      : outer === 'rib'
        ? 6
        : 4
  const BOX_MM = BODY_MM + padMm * 2

  /** 以塔左下角为角的判据框（机器坐标；内核同一个约定） */
  const boxAt = (x: number, y: number): ReportBox4 => ({
    xMin: x,
    xMax: x + BOX_MM,
    yMin: y,
    yMax: y + BOX_MM,
  })

  const same =
    hasPreset && hasIr && Math.abs(presetX - irX) < 0.01 && Math.abs(presetY - irY) < 0.01
  /* 实际用的那个位置：程序认到的优先 */
  const at = hasIr
    ? { x: irX as number, y: irY as number }
    : { x: presetX, y: presetY }

  /* 一份"只有塔、没有碰撞"的事实：`CollisionMap` 拿到它就照常画板轮廓 / 网格 /
     塔形状 / 判据框 / 放大层 —— 擦料塔这一栏不另写一套画法。
     `printable` 故意不给：让画布按板规格的可打印区定（理由见上面那条）。 */
  /* 切片器擦料塔的矩形（实测包围盒直接换算，不做任何"补一圈"） */
  const stb = slicerTower?.bbox ?? null
  const slicerBox: ReportBox4 | null =
    stb !== null &&
    stb.minX !== undefined &&
    stb.maxX !== undefined &&
    stb.minY !== undefined &&
    stb.maxY !== undefined
      ? { xMin: stb.minX, xMax: stb.maxX, yMin: stb.minY, yMax: stb.maxY }
      : null

  const collision: ReportCollision = {
    towerBbox: boxAt(at.x, at.y),
    ...(slicerBox !== null ? { slicerTowerBbox: slicerBox } : null),
    /* 模型几何照抄后端那一格（同一个内核出口算的，不在这里推算）—— `null` 就什么都不加。
       真实外形优先；旧记录没有这一格 ⇒ 退回凸包 */
    ...(modelMap != null
      ? {
          printable: modelMap.printable,
          modelBoxes: modelMap.modelBoxes,
          modelPolygons: modelMap.modelOutlines?.length
            ? modelMap.modelOutlines
            : modelMap.modelPolygons,
          /* 走线投影（内核预先渲染好的第一层；旧记录没有这一格） */
          modelRaster: modelMap.modelRaster,
          forbiddenZones: modelMap.forbiddenZones,
        }
      : null),
    tower: {
      outerStructure: outer,
      bodyMm: BODY_MM,
      ribWidth: numOf(rib.Width) ?? 0,
      ribExtraLength: numOf(rib.ExtraLength) ?? 0,
      ribFilletWall: rib.FilletWall === true,
      sheathBaseExpand: numOf(sheath.BaseExpand) ?? 0,
    },
  }
  /* 预设写的位置单独画一个虚框（两处一致时只有一个） */
  const ghost = hasPreset && !same ? boxAt(presetX, presetY) : null
  /* 不一致时：从预设那个位置指到实际这个位置（塔框中心之间，与「塔位变化」同一支箭头） */
  const arrow =
    ghost !== null
      ? {
          from: [presetX + BOX_MM / 2, presetY + BOX_MM / 2] as [number, number],
          vec: [at.x - presetX, at.y - presetY] as [number, number],
        }
      : null

  /*
   * 塔画哪一版：`true` = G-code 里的**真实走线**（位图自带黄色，跟着模型一起缩放），
   * `false` = 参数化 SVG 塔（红虚线判据框 + 塔身/斜肋/护套）。
   * 旧的那版留着 —— 真实那版不好看时切回 `false` 即可。
   */
  const REAL_TOWER = false

  return (
    <div className={s.plate}>
      <CollisionMap
        collision={collision}
        machineType={machineType}
        arrow={arrow}
        ghost={ghost}
        hideLegend
        noTower={REAL_TOWER}
        hideTowerBox
        height={132}
        label={tr('report.towerPlate.label')}
      />
      {/*
        ── 这一行只有一句话的分量：`预设 (20, 20) ≠ 实际 (18.19, 67.3)，按实际的跑`。
        **关系用 `=` / `≠` 说**（符号一眼就懂）；坐标本身也各自短一格
        （「预设写」→「预设」、「程序认到」→「实际」），只剩"按哪个跑"这一句尾音。
        一致时只留 `预设 (20, 20) = 实际 (20, 20)`，不再缀「—— 一致」（等于号就是）。
      */}
      <p className={same || !hasIr ? s.plateNote : `${s.plateNote} ${s.plateBad}`}>
        {hasPreset && tr('report.towerPlate.preset', { x: fmtNum(presetX), y: fmtNum(presetY) })}
        {hasPreset && hasIr && (same ? ' = ' : ' ≠ ')}
        {hasIr && tr('report.towerPlate.ir', { x: fmtNum(irX as number), y: fmtNum(irY as number) })}
        {hasPreset && hasIr && !same && tr('report.towerPlate.diff')}
      </p>
    </div>
  )
}

/**
 * 文件名：长名「尾段保真」—— 超过 22 字就拆两段，尾段（`.gcode` 与它前面那 11 个字）
 * 钉住不缩，前段自己收省略号；短名整条原样。
 *
 * 为什么不直接一句 `text-overflow: ellipsis`：那样截出来的是"前 22 个字 + …"，
 * 而用户认这份文件靠的恰恰是**尾巴**（`.gcode` 前面那截，`帕姆` / `deepfish` 那种），
 * 全被省略号吃掉了。全名挂在调用方的 `title` 上。
 */
function FileName({ name }: { name: string | null }) {
  const tr = useT()
  const n = name ?? tr('report.row.noName')
  if (n.length <= FILE_SHORT_MAX) return <>{n}</>
  return (
    <>
      <span className={s.fHead}>{n.slice(0, n.length - FILE_TAIL_LEN)}</span>
      <span className={s.fTail}>{n.slice(-FILE_TAIL_LEN)}</span>
    </>
  )
}

export default function PageReport({
  onOpenSettings,
  dismissExportNonce,
}: {
  /**
   * 「去设置里打开智能塔位置」的出口（2026-11-04）。
   * 由外壳给（`App.tsx` 的 `openSettings`），与预设页那条"去更新"横幅同一条规矩。
   * 不给 ⇒ 只留句子、不留按钮。
   *
   * 参数是**设置页里的落点 id**（唯一出处 `settings/targets.ts`）：点下去不只切页签，
   * 还要滚到那一行（2026-11-04 作者：「点了之后是跳过去，然后滚动定位到那个开关位置」）。
   * ★ 必填、且只认合法落点：以前弹窗那颗「去设置」漏带参数，只切了页签。
   */
  onOpenSettings?: (target: SettingsTargetId) => void
  /**
   * 从后处理结果的「查看详情」跳进来时，外壳递增这个 nonce，收起还开着的导出框。
   * 页面常驻挂载，框不会随切页自动关；nonce 让连点两下也能再收一次。
   */
  dismissExportNonce?: number | null
} = {}) {
  const tr = useT()
  /* null = 还在读；读失败是另一格（err），不与空列表混 */
  const [rows, setRows] = useState<ReportSummary[] | null>(null)
  const [err, setErr] = useState<string | null>(null)
  const [note, setNote] = useState<Note | null>(null)
  /* 开发台：点「浮出的条」时摆一条提示条（in-flow、要手动关，不自己消失） */
  const devNote = useDevPreview('float-toast')
  useEffect(() => {
    if (devNote.on) {
      setNote({
        text: msg('report.note.devExport', {
          path: '/Users/wzy/Library/Application Support/SupportEase/exports/',
        }),
        bad: false,
      })
    }
  }, [devNote.on, tr])
  /*
   * 刷新的过场（2026-12-06 第三版）：让**整块内容自己淡出、淡入一遍**，
   * 看起来像真的重读过一遍（作者：「做一个虚假的动画，让这个页面真的看起来是刷新过一遍」）。
   *
   * 数据在同一时刻真重读（列表 + 右栏详情）；`data-refresh` 只负责把"换过一遍"演出来。
   * `'in'` 之后不回 `'idle'` —— 动画停在最后一帧（opacity 1），下一次从 `'out'` 重新开始。
   * 过场进行中再点刷新直接忽略：从头再来会把已经淡到一半的内容**弹回全亮**，反而闪。
   */
  const [refreshFx, setRefreshFx] = useState<'idle' | 'out' | 'in'>('idle')
  const refreshFxTimer = useRef<number | null>(null)
  const refreshFxBusyUntil = useRef(0)
  useEffect(
    () => () => {
      if (refreshFxTimer.current !== null) window.clearTimeout(refreshFxTimer.current)
    },
    [],
  )
  const [selId, setSelId] = useState<string | null>(null)
  const [detail, setDetail] = useState<ReportDetail | null>(null)
  const [detailErr, setDetailErr] = useState<string | null>(null)
  /**
   * 详情**再读一遍**的触发计数（`selId` 没变时也要读）。
   *
   * 打印时间是**延后**算的：钩子先落 `printTimeStatus = computing` 就退，常驻进程
   * 算完才回填 `detail.printTime`。若只看 `selId`，这次回填永远进不了这一屏 ——
   * 表现就是「打印时间」一格一直是「—」，非得换一条记录再切回来才亮（作者 2026-10-20 点的）。
   * 所以补算完成的事件一到、按了「刷新」，都拨一下这个数。
   */
  const [detailNonce, setDetailNonce] = useState(0)
  const reloadDetail = useCallback(() => setDetailNonce((n) => n + 1), [])
  /** 右栏现在这份 `detail` 是给哪一条读的（换记录才清空，同一条补读不闪） */
  const detailFor = useRef<string | null>(null)
  /* 语言一换就重读记录：那句「为什么没成」是后端按当前语言给的（见 `localized_error`） */
  const locale = useLocale()
  /*
   * 目录换代（预设页刷新 / 自动巡检 / 换源换分支）后，当前生效的最新 OTA 校准档表可能变了。
   * 详情里的「最新 / 旧件」是后端读详情时按当前生效档表重判的，所以目录一换代就重读当前
   * 选中的那条：selId 没变 ⇒ 静默换值，不闪，也不用等用户再点一次刷新或切记录。
   */
  const catalogRevision = useCatalogRevision()
  const [tab, setTab] = useState<string>(TAB_ALL)
  /*
   * 分组折叠（2026-12-23）：失败趟里没实质内容的组默认收起，点组头展开/收起。
   * 只记用户的手动覆盖（`group id -> 是否展开`），换记录时清空 ⇒ 回到各组默认态。
   */
  const [groupOpen, setGroupOpen] = useState<ReadonlyMap<string, boolean>>(new Map())
  const [sideOpen, setSideOpen] = useState(false)
  /*
   * 左栏**手动折叠**（2026-10-27 作者：「左侧这一个可以自己折叠成小窗那种」）：
   * `true` = 折成一条 44px 的窄轨、详情自己占满；点那条轨就放回来。
   *
   * ★ 与 `sideOpen` **不是一回事**：那个是窄档滑盖的开合（窗口挤窄了才有），
   *   这个是用户在宽档里自己收的一栏。两格都留着，窄档下互不干扰（CSS 里各管各的）。
   * 不落盘：与上面那三格筛选态同一条口径，切走再回来回到展开。
   */
  const [sidePeek, setSidePeek] = useState(false)
  /*
   * 左栏工具区（V13）：搜索词 / 状态筛选 / 折叠了的日期组。
   * 三样都是**本页自己的**筛选态，不问后端、不落盘 —— 切走再回来就回到全展开。
   */
  const [query, setQuery] = useState('')
  const [filter, setFilter] = useState<StatusFilter>('all')
  /** 标了星的记录 id（落 localStorage，见 `readStarred`） */
  const [starred, setStarred] = useState<ReadonlySet<string>>(readStarred)
  const [collapsedDays, setCollapsedDays] = useState<ReadonlySet<string>>(new Set())
  /** 导出框开着没有（它的内务全在 `ExportModal` 里，页面只管这一格开关） */
  const [exportOpen, setExportOpen] = useState(false)
  /* 回放：拿当前这条记录摊成「当时那一趟」，塞进原本那扇后处理模态框 */
  const [replay, setReplay] = useState<PostProcessRun | null>(null)
  /* 开发台：（只在开发构建里收得到事件）—— 有选中记录才开那一框（没记录时那框本来是灰的） */
  const devExport = useDevPreview('export')
  useEffect(() => {
    if (devExport.on && selId !== null) setExportOpen(true)
  }, [devExport.on, selId])
  /*
   * 从后处理结果跳进来：收起留在这页的导出框，并把选中切到刚跑完的那条。
   * 与 `POSTPROCESS_FINISHED` 那条 effect 同一条路径 —— 那一趟不带记录 id，
   * 列表第一条就是它（失败也落账），详情跟着一起换。选中行自带高亮，不再闪一下。
   */
  useEffect(() => {
    if (dismissExportNonce == null) return
    if (devExport.on) devExport.close()
    setExportOpen(false)
    read(true)
    reloadDetail()
  }, [dismissExportNonce])
  /** 选中那条的导出计划（**预取**：开框就是终态高度，见 `ExportModal` 的 `preload`） */
  const [exportPlan, setExportPlan] = useState<{ id: string; plan: ReportExportPlan } | null>(null)
  /*
   * 只用来告诉 CSS「走浮层档」；交互一律看 `isFloating()` 的实际几何，不认这个布尔值。
   *
   * ★ 活口（2026-10-14 标记）：**这个 state 的值没人读**（解构里就空着一位），
   * 它只借 `setNarrow` 触发一次重渲染 —— 下面那两处 `setNarrow(...)` 是真在用的调用。
   * 别当"死 state"删了：删掉之后窄档切换时页面不重渲，浮层判据会晚一帧。
   */
  const [, setNarrow] = useState(false)

  const pageRef = useRef<HTMLDivElement>(null)
  /* 写回窗的遮罩宿主 = 报告页本体（`.page` 是 relative）。
     挂 document.body 的话，切到「设置」页它还浮在别的页面上 —— 作者截图里就是这样。 */
  const [pageEl, setPageEl] = useState<HTMLElement | null>(null)
  useEffect(() => {
    setPageEl(pageRef.current)
  }, [])
  const sideRef = useRef<HTMLElement>(null)
  /*
   * 浮层判据 = **真的浮着**（`position:absolute`），不是窄档这个布尔值。
   *
   * ★ 二者必须分开判：窄档下 DOM 里是同一份 `.side`，但 CSS 的档位是**容器查询**算的，
   *   与 JS 的窄档判断可能差一帧，也可能因为"页面被挤窄"这类布局反噬而不同步。
   *   若只认 `narrow`，一个布尔值的误判就会把整份列表变成"怎么点都不响应"
   *   （拖拽被当成滑盖、那次 click 又被压掉）。以实际生效的几何为准，才不会整页死。
   */
  const isFloating = useCallback(() => {
    const el = sideRef.current
    return el !== null && getComputedStyle(el).position === 'absolute'
  }, [])


  /**
   * `pickNewest` = 读完把选中切到最新那条。手动刷新不传（别抢用户正看着的那条）；
   * **后处理跑完那一趟才传**（作者 2026-10-17）—— 新记录就该是主角，右栏跟着换详情。
   */
  const read = useCallback((pickNewest = false) => {
    setErr(null)
    /*
     * ★ 这里**不许**再把 `rows` 打回 `null`（2026-10-31）。
     *
     * 原来第一句是 `setRows(null)`：刷新 / 换语言 / 后处理跑完每一趟，整块双栏都会
     * 先塌成一句「正在读取…」，数据回来再重新铺一遍 —— 列表、选中的行、滚动位置
     * 全跟着闪一下（作者 2026-10-31：「打开的时候左侧的抽屉列表是空白的，像闪烁」）。
     * 旧数据比一句 loading 有用，读到再原地换。
     *
     * ★ 刷新也**不再挂提示条**（2026-12-06）：读的是本机盘，一两帧就回来；多出一条
     *   横幅会把下面整块内容顶下去（作者：「这会改变我内容的高度的像素」）。
     *   刷新有没有发生，由 `.content` 那次淡出淡入（`refreshFx`）回答。
     *   首次进来 `rows` 本来就是 `null`，所以这一句删掉不影响 loading 态。
     */
    api.getReportList().then(
      (list) => {
        setRows(list)
        if (pickNewest) {
          /* 后处理刚跑完：选最新那条（失败记录也选 —— 失败更该立刻看见） */
          setSelId(list[0]?.id ?? null)
        } else {
          /* 默认选中最新那条：进页面就有内容看，不用先点一下 */
          setSelId((cur) => cur ?? list[0]?.id ?? null)
        }
      },
      (e: unknown) => {
        setRows([])
        setErr(errorText(e))
      },
    )
  }, [])

  useEffect(() => {
    read()
  }, [read])

  /**
   * 刷新：**真重读 + 演一遍淡出淡入**（2026-12-06 第三版）。
   *
   * 数据重读与过场同时开始；列表 / 详情的值在一两帧内就换好，过场只负责让人看见
   * "刷过一遍"。过场进行中再点直接忽略 —— 从头再演会把淡到一半的内容弹回全亮。
   */
  const runRefresh = useCallback(() => {
    if (Date.now() < refreshFxBusyUntil.current) return
    refreshFxBusyUntil.current = Date.now() + DETAIL_OUT_MS + REFRESH_IN_MS
    setRefreshFx('out')
    if (refreshFxTimer.current !== null) window.clearTimeout(refreshFxTimer.current)
    refreshFxTimer.current = window.setTimeout(() => setRefreshFx('in'), DETAIL_OUT_MS)
    read()
    reloadDetail()
  }, [read, reloadDetail])

  /*
   * 后处理一跑完就**自己重读一遍**（作者 2026-10-11：「这个报告需要自己更新一下」）。
   *
   * 报告页读的就是那一趟落下的账（`gcode_history/…/_meta.json`），而钩子跑完时用户
   * 多半还站在切片器那边 —— 等他切回来，这一条应当已经在列表里了，不用先按刷新。
   * **成功与失败都重读**：失败也落一条记录，那一条更该立刻看得见。
   *
   * 事件名与那一屏模态框共用一处（`postprocess/events.ts`）—— 字面量只许有那一处。
   */
  useEffect(() => {
    let alive = true
    const offs: (() => void)[] = []
    void listen(POSTPROCESS_FINISHED, () => {
      if (!alive) return
      read(true)
      /*
       * 列表挑到最新那条之后详情也得跟着换。`read(true)` 里那句 `setSelId` 在
       * 「最新那条本来就是选中的」时是同值赋值 ⇒ 详情 effect 不会重跑，所以这里
       * 显式再拨一次（那一趟刚落下时打印时间多半还是 `computing`）。
       */
      reloadDetail()
    }).then((off) => {
      /* 订阅回执比卸载晚到时就地退订（否则监听器留在后端没人收） */
      if (alive) offs.push(off)
      else off()
    })
    /*
     * 延后的打印时间**补算完了** —— 右栏正看着的那条把它补上。
     *
     * 这一条事件只带秒数、不带记录 id（`hook_ui::PrintTimeDto`），所以只是**再读一次
     * 当前选中的那条**：读错了也只多一次读盘，读对了那一格就从「—」跳到真实时间。
     */
    void listen<PostProcessPrintTime>(POSTPROCESS_PRINT_TIME, () => {
      if (alive) reloadDetail()
    }).then((off) => {
      if (alive) offs.push(off)
      else off()
    })
    return () => {
      alive = false
      for (const off of offs) off()
    }
  }, [read, reloadDetail, locale])

  /*
   * 设置页「清理数据」清过执行记录之后会发一声（`REPORT_HISTORY_CLEARED`）：
   * 这一页是常驻挂载的，不重读的话切回来还摆着已经删掉的记录。
   */
  useEffect(() => {
    const onCleared = () => read(true)
    window.addEventListener(REPORT_HISTORY_CLEARED, onCleared)
    return () => window.removeEventListener(REPORT_HISTORY_CLEARED, onCleared)
  }, [read])

  /*
   * 导出计划**在选中那一条时就读**（不是等按了「导出」才读）。
   *
   * 那一条命令只是"读一份 meta + 看看三个文件在不在"，比列表本身还轻；换来的是点
   * 「导出」时框**打开就是终态高度** —— 现场读的话会先摆一行"正在读…"、再长高跳一下，
   * 看着就像整页闪了一下（作者 2026-10-11 点的）。
   * 预取失败**不在这儿报**：真按了「导出」时框会自己再读一次，并把后端那句话摆出来。
   */
  useEffect(() => {
    if (selId === null) {
      setExportPlan(null)
      return
    }
    let alive = true
    api.getReportExportPlan(selId).then(
      (plan) => {
        if (alive) setExportPlan({ id: selId, plan })
      },
      () => {
        /* 预取失败 = 什么都不留（框那边自己去读、自己报错） */
      },
    )
    return () => {
      alive = false
    }
  }, [selId])

  /* 展开一条：详情按需读（列表只带摘要，选中才读整份 meta） */
  useEffect(() => {
    if (selId === null) {
      detailFor.current = null
      setDetail(null)
      setDetailErr(null)
      return
    }
    /*
     * 换一条 = **旧内容先淡出，新的才挂上来淡入**（2026-12-06 第二版）。
     *
     * 第一版只做了"新的淡入"：旧的在同一帧被摘掉、新层从 0 开始，作者看到的仍是
     * 「闪一下」—— 他说「不是那种非常淡淡的消失、淡淡的出现」。所以现在分两拍：
     *
     *   ① 点下去的那一帧，旧内容（此刻 `detail` 还是上一条）带 `data-stale`
     *      开始淡出（`DETAIL_OUT_MS`，CSS 里那条）；
     *   ② 新的等它走完再 `setDetail`，挂上来时播淡入。
     *
     * 只有**读失败**才即时清空（旧内容已经不是"这一条"的了，没什么可淡的）。
     * 同一条的补读（打印时间刚补上 / 按了刷新）不换键、也不等 —— 静默换值。
     */
    const prevId = detailFor.current
    const first = prevId !== selId
    if (first) {
      detailFor.current = selId
      setDetailErr(null)
      /* 换记录 ⇒ 分组折叠回到新记录各组的默认态 */
      setGroupOpen(new Map())
    }
    /* 首读没有旧内容，不用等；`outStart` 是旧内容开始淡出的时刻（本 effect 紧随那次渲染） */
    const outStart = Date.now()
    const holdMs = first && prevId !== null ? DETAIL_OUT_MS : 0
    let alive = true
    let timer: number | null = null
    /** 到点再落地：早换、晚换都不行，必须等旧的走完 */
    const settle = (apply: () => void) => {
      const left = outStart + holdMs - Date.now()
      if (left <= 0) {
        apply()
        return
      }
      timer = window.setTimeout(() => {
        if (alive) apply()
      }, left)
    }
    api.getReportDetail(selId).then(
      (got) => {
        if (!alive) return
        settle(() => setDetail(got))
      },
      (e: unknown) => {
        if (!alive) return
        /* 补读失败时已经摆着的那份不动（旧值比一句红字有用）；换记录后读不到才报 */
        if (first) {
          detailFor.current = null
          settle(() => {
            setDetail(null)
            setDetailErr(errorText(e))
          })
        }
      },
    )
    return () => {
      alive = false
      if (timer !== null) window.clearTimeout(timer)
    }
  }, [selId, detailNonce, locale, catalogRevision])

  /*
   * 打印时间还在补算（`printTimeStatus === 'computing'`）时的兜底：隔一会儿再看一眼。
   *
   * 主路是 `postprocess-print-time` 那条事件；这一条只补"事件落在缝里"的那种情形
   * （订阅刚挂上 / 这一屏刚被打开那一刻正好算完）。状态一变 `ready` / `failed`
   * 这里自然停下；上限到了也停 —— 真算不出来后端会自己标 `failed`，页面不替它转圈。
   */
  const printTimePollFrom = useRef<number | null>(null)
  useEffect(() => {
    if (detail === null || detail.printTimeStatus !== 'computing') {
      printTimePollFrom.current = null
      return
    }
    const now = Date.now()
    if (printTimePollFrom.current === null) printTimePollFrom.current = now
    const left = PRINT_TIME_POLL_MAX_MS - (now - printTimePollFrom.current)
    if (left <= 0) return
    const id = setTimeout(reloadDetail, Math.min(PRINT_TIME_POLL_MS, left))
    return () => clearTimeout(id)
  }, [detail, reloadDetail])

  /*
   * 窄档判断：CSS 里的容器查询管布局，JS 只要一个布尔值来决定"点了是滑开还是选中"。
   *
   * ★ 量的是**窗口**内宽，不是页面自己的 `clientWidth`：库里这条左栏是 `position:absolute`
   *   浮层（窄档档位），页面一旦被挤到比窗口窄（Tauri 的窗口控制浮层展开时就会挤），
   *   `page.clientWidth` 仍然报"宽"，于是 CSS 已经切成浮层盖住了列表、JS 这边却以为还是
   *   常驻双栏 ⇒ 点列表只当"选行"，永远滑不开 —— 表现就是**列表点不动**。
   *   窗口内宽是这条判据里唯一不会被自己布局反噬的量。
   */
  useEffect(() => {
    const measure = () => {
      const el = pageRef.current
      if (el === null) {
        setNarrow(window.innerWidth < NARROW_W)
        return
      }
      const box = el.getBoundingClientRect()
      /*
       * 贴着窗口右缘（差值 ≤ 2px）时以页面宽为准（对得上 CSS 的容器查询）；
       * 否则说明页面被挤窄了 —— 取两者小的那个，宁可早一点当窄档。
       */
      const flush = Math.abs(box.right - window.innerWidth) <= 2
      setNarrow((flush ? Math.min(box.width, window.innerWidth) : box.width) < NARROW_W)
    }
    measure()
    const ro = new ResizeObserver(measure)
    const el = pageRef.current
    if (el !== null) ro.observe(el)
    window.addEventListener('resize', measure)
    return () => {
      ro.disconnect()
      window.removeEventListener('resize', measure)
    }
  }, [])

  /*
   * 选一条记录。
   *
   * ★ 常驻双栏档下**只有一条路**：选中它 —— 早先这里用 JS 的 `narrow` 当闸，
   *   一旦这个布尔值与 CSS 的档位不同步（页面被挤窄 / 收窄到刚好过界），
   *   点一下会被当成"该滑开"而吞掉 ⇒ **整份列表怎么点都不响应**。
   *   现在收起/展开只认**真的是浮层**时的状态，常驻档永远落到"选中"。
   */
  const pick = (row: ReportSummary) => {
    setSelId(row.id)
    /* 浮层档（窄窗）里选完一条就收回去；宽档两栏常驻，不必收 */
    if (isFloating()) setSideOpen(false)
  }

  /*
   * 折起来的那一栏被点了一下 ⇒ 放回去。
   *
   * 两档各走各的出口，但都只动**同一个面板**（不再有第二条"窄轨"在旁边等着）：
   *   · 宽档：退出折叠，面板宽度 44 → 340（首列 auto 跟着连续让位）；
   *   · 窄档：面板本来就是这条窄条，把它撑开到 `min(340px, 82%)` 盖住详情。
   * 两种收/展都是**有过程的**（260ms，见 CSS 折叠段）。
   */
  const unfoldSide = () => {
    setSidePeek(false)
    if (isFloating()) setSideOpen(true)
  }

  /* ---------- 列表：搜索 + 筛选 + 按日分组 ---------- */

  /**
   * 当前搜索 + 筛选下看得见的记录（顺序照后端给的：最新在前）。
   *
   * 搜索只认**行上看得见的那两个字**（G-code 文件名）—— 拿 3MF 模型名去匹配
   * 就会出现"打「帕姆」跳出一行 `.63288.1.gcode`"这种对不上的事。
   * 大小写不敏感；筛选按成败两档 + 星标一档。两样都空就是原样一张表。
   */
  const q = query.trim().toLowerCase()
  const visible = (rows ?? []).filter((r) => {
    if (filter === 'ok' && !r.ok) return false
    if (filter === 'bad' && r.ok) return false
    if (filter === 'star' && !starred.has(r.id)) return false
    if (q === '') return true
    return (r.gcodeName ?? '').toLowerCase().includes(q)
  })

  /*
   * 胶囊计数看**全量**，不随搜索变：它回答的是"这批记录里有多少条失败"，
   * 不是"我现在看得见几条"（后者会让"失败 3"在打字时一路缩，读起来像在丢记录）。
   * 星标那一格同理，数的是"这批记录里有几条标了星"，不是筛出来的。
   */
  const counts = {
    all: (rows ?? []).length,
    ok: (rows ?? []).filter((r) => r.ok).length,
    bad: (rows ?? []).filter((r) => !r.ok).length,
    star: (rows ?? []).filter((r) => starred.has(r.id)).length,
  }

  /** 标 / 取消星标一颗。只改这一格偏好，**不动选中**（标星不是"打开这条"） */
  const toggleStar = (id: string) => {
    const next = new Set(starred)
    if (next.has(id)) next.delete(id)
    else next.add(id)
    writeStarred(next)
    setStarred(next)
  }

  const days: string[] = []
  const byDay = new Map<string, ReportSummary[]>()
  visible.forEach((r) => {
    if (!days.includes(r.day)) days.push(r.day)
    const list = byDay.get(r.day)
    if (list === undefined) byDay.set(r.day, [r])
    else list.push(r)
  })

  /** 日期组：点一下收起来 / 再点展开 */
  const toggleDay = (day: string) => {
    setCollapsedDays((cur) => {
      const next = new Set(cur)
      if (next.has(day)) next.delete(day)
      else next.add(day)
      return next
    })
  }

  /* 「写回预设」那一扇：只有调试组的按钮能开，带上这条记录的机型 */
  const [writeBack, setWriteBack] = useState<{
    machine: string | null
    facts: ReportDebugFacts
  } | null>(null)

  /* 「当时的参数」那一扇（2026-12-06）：参数快照那一段的「查看参数」能开 */
  const [snapshotOpen, setSnapshotOpen] = useState(false)
  /* 换一条记录 / 数据重读 ⇒ 那扇窗跟着关（框里摆的是上一条的参数，留着就是错的） */
  useEffect(() => {
    setSnapshotOpen(false)
  }, [selId])

  /*
   * 「文件与校验」三行那颗「打开位置」（2026-12-06）：只给 `id + role`，路径由后端
   * 从这条记录里读。失败走页面那条提示条（与刷新 / 导出同一处），不弹窗 ——
   * 这只是"去看看文件"，不是一次会产生现场的业务动作。
   */
  const onRevealPath = useCallback(
    (role: ReportFilePathRole) => {
      if (selId === null) return
      void api.revealReportPath(selId, role).catch((e: unknown) => {
        setNote({ text: msg('report.reveal.failed', { detail: errorText(e) }), bad: true })
      })
    },
    [selId],
  )

  const reportDetail = detail === null ? null : adaptReportDetail(detail)
  /* 切片文件那一组吃页面为这条记录预取的导出计划；对不上 id 就不用（那是上一条的） */
  const deliverablesPlan =
    detail !== null && exportPlan !== null && exportPlan.id === detail.summary.id
      ? exportPlan.plan
      : null
  const groups = detail === null
    ? []
    : buildGroups(
        tr,
        detail,
        onOpenSettings,
        (d) => setWriteBack({ machine: detail.summary.machineType, facts: d }),
        onRevealPath,
        deliverablesPlan,
        () => setSnapshotOpen(true),
      )
  /* 内核那一行（标题下）：写记录那一刻定格，缺格就少说一格，全缺不摆 */
  const kernelText = detail === null ? null : kernelTextOf(tr, detail.kernel)
  const activeTab = groups.some((g) => g.id === tab) ? tab : TAB_ALL
  /** 组是否展开：用户点过就用覆盖值，否则用 `buildGroups` 给的默认态 */
  const isGroupOpen = (g: Group): boolean => groupOpen.get(g.id) ?? !g.defaultCollapsed
  const toggleGroup = (g: Group): void =>
    setGroupOpen((prev) => new Map(prev).set(g.id, !isGroupOpen(g)))
  const sel = (rows ?? []).find((r) => r.id === selId) ?? null
  /** 右栏这一条标了星没有 —— 页头那颗开关与左栏行首那颗读同一份表 */
  const selStarred = selId !== null && starred.has(selId)
  /*
   * 右栏摆着的还是上一条（新的在路上）—— 这一帧起它按"旧内容"淡出
   * （CSS `.detailBody[data-stale]`）。新的到了会换键重挂、播淡入。
   */
  const bodyStale = detail !== null && detail.summary.id !== selId

  /*
   * 左栏 = **一个面板**（2026-10-27 作者第三次改口径：「不要有两个的感觉，就感觉是
   * 一个整体，只是被折到里面了和伸出来这种感觉」）。
   *
   * 所以这里不再有"列表 + 旁边一条窄轨"两个东西，而是一个 `<nav>`：
   *   · `.sideBody` 是面板本身，宽度**不塌**（min-width 兜着），外壳收窄时它不重排、
   *     只被裁 —— 看起来就是把抽屉推进去；
   *   · `.sideFace` 是折起来之后露出的那张脸（竖排「执行记录」+ 条数），
   *     绝对定位钉在左缘，常驻但平时透明。
   *
   * ★ 2026-10-29：收/展回了**有过程**（作者：「不够灵动…喜欢首页那种展开折叠」）——
   *   宽度连续变，内容跟着交叉（列表先淡出、脊后浮现；展开时反过来），
   *   任何一帧里只有一件东西是实的。进度表见 `PageReport.module.css` 的折叠段。
   */
  const listHtml = (
    <nav className={s.side} ref={sideRef} data-open={sideOpen}>
      <div className={s.sideBody}>
        <div className={s.sideHead}>
          {/*
            收起这一栏（两档同一个动作：盒子变窄，露出那张竖排的脸）。
            ★ 2026-10-30 作者：「展开折叠的按钮都放在左边吧，这样我的鼠标不用来回」
            —— 它原来挂在栏头**最右**（离左缘 320px），折起来后那只 44px 的脊在左缘，
            鼠标要横跨整栏才能再展开。现在它是栏头第一颗，中心与脊上的箭头同一条竖线，
            收起 / 展开都在同一个位置点。
          */}
          <button
            type="button"
            className={s.sideFold}
            onClick={() => {
              /* 折起来 = 这一栏收场：窄档里若还挂着「展开」，遮罩会留在屏上把整页压暗
                 （2026-10-27 作者截图：折起来后内容整片发灰）。两个状态一起翻 */
              setSidePeek(true)
              setSideOpen(false)
            }}
            data-tip={tr('report.side.fold')}
            aria-label={tr('report.side.fold')}
          >
            <Icon name="chevronDown" size={12} className={s.sideFoldIcon} />
          </button>
          <span className={s.sideLb}>{tr('report.side.title')}</span>
          <span className={s.sideCnt}>{tr('report.side.count', { n: (rows ?? []).length })}</span>
        </div>

        <div className={s.sideTools}>
          <div className={s.searchBox}>
            <svg
              className={s.searchIcon}
              width={14}
              height={14}
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth={2}
              aria-hidden="true"
            >
              <circle cx="11" cy="11" r="6.5" />
              <path d="M16 16l4.5 4.5" />
            </svg>
            <input
              className={s.searchInput}
              type="text"
              placeholder={tr('report.side.searchPh')}
              aria-label={tr('report.side.searchAria')}
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
          </div>
          <div className={s.filterBar}>
            {FILTERS.map(([id, label]) => (
              <button
                key={id}
                type="button"
                className={s.filterPill}
                data-on={filter === id}
                aria-pressed={filter === id}
                onClick={() => setFilter(id)}
              >
                {tr(label)} <b>{counts[id]}</b>
              </button>
            ))}
          </div>
        </div>

        <ul className={s.sideList}>
          {days.length === 0 && (
            <li>
              <p className={s.listEmpty}>{tr('report.side.noMatch')}</p>
            </li>
          )}
          {days.map((day) => {
            const collapsed = collapsedDays.has(day)
            const count = byDay.get(day)?.length ?? 0
            return (
              <li key={day}>
                <button
                  type="button"
                  className={s.dayRow}
                  data-collapsed={collapsed}
                  aria-expanded={!collapsed}
                  onClick={() => toggleDay(day)}
                >
                  <svg
                    className={s.dayIcon}
                    width={13}
                    height={13}
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    strokeWidth={1.8}
                    aria-hidden="true"
                  >
                    <rect x="3.5" y="5" width="17" height="15.5" rx="2.5" />
                    <path d="M8 3v4M16 3v4M3.5 10h17" />
                  </svg>
                  <span className={s.dayName}>
                    {dayLabel(tr, day)} · {day}
                  </span>
                  <svg
                    className={s.dayChev}
                    width={12}
                    height={12}
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    strokeWidth={2}
                    aria-hidden="true"
                  >
                    <path d="M6 15l6-6 6 6" />
                  </svg>
                  <span className={s.dayLine} aria-hidden="true" />
                  <span className={s.dayCount} title={tr('report.side.count', { n: count })}>
                    {count}
                  </span>
                </button>
                {!collapsed && (
                  <ul className={s.dayList}>
                    {(byDay.get(day) ?? []).map((row) => {
                      const on = starred.has(row.id)
                      return (
                        <li
                          key={row.id}
                          className={s.sideItem}
                          data-on={row.id === selId}
                          /*
                           * 整行都能点（2026-12-06）：行高由内衬撑出来，两颗按钮只占
                           * 里面一块，上下 / 右侧那圈空白原来点了没反应（作者：
                           * 「整一个列表那一行都能点到」）。落在这圈空白上算选中；
                           * 落在按钮上的一律交给按钮自己（星标 / 选行各走各的）。
                           */
                          onClick={(e) => {
                            const el = e.target as HTMLElement
                            if (el.closest('button') !== null) return
                            pick(row)
                          }}
                        >
                          {/*
                            左边那枚 = **标星**（作者 2026-11-18）：平时是文件图标，
                            鼠标落到这一行 / 键盘停上来时换成空心星，点一下标上；
                            标过的那条常驻一颗橙黄实心星。
                            它与整行是**两颗按钮**（按钮不能套按钮），所以选中底与悬停底
                            都挂在 `.sideItem` 那条通长色带上，两半各自透明。
                          */}
                          <button
                            type="button"
                            className={s.starBtn}
                            data-starred={on}
                            aria-pressed={on}
                            aria-label={tr(on ? 'report.row.unstar' : 'report.row.star')}
                            data-tip={tr(on ? 'report.row.unstar' : 'report.row.star')}
                            onClick={() => toggleStar(row.id)}
                          >
                            <span className={s.starFile} aria-hidden="true">
                              <svg
                                width={15}
                                height={15}
                                viewBox="0 0 24 24"
                                fill="none"
                                stroke="currentColor"
                                strokeWidth={1.7}
                              >
                                <path d="M7 3h7l4.5 4.5V20a1.5 1.5 0 0 1-1.5 1.5H7A1.5 1.5 0 0 1 5.5 20V4.5A1.5 1.5 0 0 1 7 3z" />
                                <path d="M13.5 3v5h5" />
                              </svg>
                            </span>
                            <span className={s.starGlyph} aria-hidden="true">
                              <svg width={16} height={16} viewBox="0 0 24 24">
                                <path
                                  d="M12 3.4l2.65 5.37 5.93.86-4.29 4.18 1.01 5.9L12 16.92l-5.3 2.79 1.01-5.9-4.29-4.18 5.93-.86z"
                                  fill="currentColor"
                                  stroke="currentColor"
                                  strokeWidth={1.4}
                                  strokeLinejoin="round"
                                />
                              </svg>
                            </span>
                          </button>
                          <button
                            type="button"
                            className={s.sideRow}
                            data-ok={row.ok}
                            data-tip={`${row.gcodeName ?? tr('report.row.noName')} · ${row.startedAt ?? row.day} · ${elapsedText(tr, row.elapsedMs)}`}
                            onClick={() => pick(row)}
                          >
                            <span className={s.rowMain}>
                              <span className={s.rowTop}>
                                <span className={s.sideFile}>
                                  <FileName name={row.gcodeName} />
                                </span>
                                <span className={s.rowStatus} data-ok={row.ok}>
                                  <span className={s.stDot} aria-hidden="true" />
                                  {row.ok ? tr('report.row.ok') : tr('report.row.bad')}
                                </span>
                              </span>
                              <span className={s.rowSub}>
                                <span className={s.rowMeta}>{rowMeta(row)}</span>
                                <span className={s.sideDur}>{elapsedText(tr, row.elapsedMs)}</span>
                              </span>
                            </span>
                          </button>
                        </li>
                      )
                    })}
                  </ul>
                )}
              </li>
            )
          })}
        </ul>
      </div>

      {/*
        折起来之后露出的那张脸（成熟做法：VS Code / Finder 侧边栏那种 rail ——
        竖排标签**静止不动**，只是慢慢露出来 / 慢慢没入，字从不旋转、从不淡）。

        ★ 2026-10-30 撤掉那一版"标题整体旋转 90° 落到脊上"：作者看到的是
          「转的时候把后面那些挡住了，后面又突然消失」—— 旋转的字必然扫过一大片区域。
        ★ 这里的字是**固定的竖排**（`writing-mode: vertical-rl`），位置全程不变：
          折叠时列表那条边往左走、把它一点一点让出来（被列表实底盖住 → 逐渐露出）；
          展开时被列表反过来一点一点盖回去。字本身既不动也不淡。
        ★ z 0：列表（z 1）盖着它。`pointer-events` 只在收起态开，展开态 `visibility:
          hidden` 保证 Tab 停不到它。
      */}
      <button
        type="button"
        className={s.sideFace}
        onClick={unfoldSide}
        data-tip={tr('report.side.unfold', { n: (rows ?? []).length })}
        aria-label={tr('report.side.unfold', { n: (rows ?? []).length })}
      >
        <Icon name="chevronDown" size={12} className={s.sideFaceIcon} />
        <span className={s.sideFaceLb}>{tr('report.side.title')}</span>
        <span className={s.sideFaceCnt}>{(rows ?? []).length}</span>
      </button>
    </nav>
  )

  return (
    <section className={s.page} ref={pageRef} aria-label={tr('report.aria.page')}>
      <header className={s.head}>
        <p className={s.sub}>{tr('report.head.sub')}</p>
        <div className={s.headActions}>
          {/*
            两颗都是产品那套 `.btn`（`ui/Controls`）—— 槽上的 `[data-page] .btn`
            已经给了胶囊圆角。**不另开一套按钮皮**：全站按钮只许一套（同"模态框只许
            一套"那条），而且动作按钮一律文字、不带图标（见 `shell/icons.tsx` 那条）。

            ★ 2026-10-26 起用 `size="sm"`：这一行要与工艺页工具条同高（41px，见
              `--head-h`），而那两枚胶囊是 24px 高 —— 它们一大一小的话，两页顶条
              怎么调都对不齐（作者：「改小报告的胶囊按钮和工艺的一样」）。

            ★ 星标那颗是**唯一带图形的**（作者 2026-11-18：「右上角也需要星标按钮」）：
              它是一颗状态开关，不是业务动作 —— 图形就是它的名字，文字留在气泡里。
              不标星时是灰的空心星，标了是橙黄实心星（与左栏行首那颗同一个长相）。
          */}
          <Btn
            size="sm"
            disabled={selId === null}
            aria-pressed={selStarred}
            aria-label={tr(selStarred ? 'report.row.unstar' : 'report.row.star')}
            title={tr(selStarred ? 'report.row.unstar' : 'report.row.star')}
            onClick={() => {
              if (selId !== null) toggleStar(selId)
            }}
          >
            <span className={s.headStar} data-on={selStarred}>
              <svg
                width={14}
                height={14}
                viewBox="0 0 24 24"
                fill={selStarred ? 'currentColor' : 'none'}
                stroke="currentColor"
                strokeWidth={1.6}
                strokeLinejoin="round"
                aria-hidden="true"
              >
                <path d="M12 3.4l2.65 5.37 5.93.86-4.29 4.18 1.01 5.9L12 16.92l-5.3 2.79 1.01-5.9-4.29-4.18 5.93-.86z" />
              </svg>
            </span>
          </Btn>
          <Btn size="sm" disabled={selId === null} onClick={() => setExportOpen(true)}>
            {tr('report.action.export')}
          </Btn>
          <Btn
            size="sm"
            disabled={detail === null}
            title={detail === null ? tr('report.replay.needDetail') : undefined}
            onClick={() => {
              if (detail !== null) setReplay(replayRunOf(detail))
            }}
          >
            {tr('report.action.replay')}
          </Btn>
          <Btn size="sm" onClick={runRefresh}>
            {tr('report.action.refresh')}
          </Btn>
        </div>
      </header>

      <div className={s.noteSlot}>
        <NoteBar note={note} onClose={() => setNote(null)} />
      </div>

      <div className={s.content} data-refresh={refreshFx === 'idle' ? undefined : refreshFx}>
        {err !== null ? (
          <p className={s.err} role="alert">
            {tr('report.err.list', { err })}
          </p>
        ) : rows === null ? (
          <p className={s.empty}>{tr('report.empty.loading')}</p>
        ) : rows.length === 0 ? (
          /*
           * 空状态（2026-10-28 作者：「报告页面空着的时候不好看」）：
           * 原来是一条虚线框 + 一句长句，下面整片空 —— 改成**居中**的图形 + 标题 + 说明，
           * 视线落在页面中间，而不是贴着顶栏往下读一句就没了。
           */
          <div className={s.emptyState}>
            <svg
              className={s.emptyArt}
              viewBox="0 0 48 48"
              fill="none"
              stroke="currentColor"
              strokeWidth="1.6"
              strokeLinecap="round"
              strokeLinejoin="round"
              aria-hidden="true"
            >
              <rect x="9" y="6.5" width="30" height="35" rx="4.5" />
              <path d="M16.5 16.5h15M16.5 23.5h15M16.5 30.5h9" />
              <circle cx="35" cy="35" r="6.5" />
              <path d="M35 31.8V35l2.2 1.6" />
            </svg>
            <p className={s.emptyTitle}>{tr('report.empty.title')}</p>
            <p className={s.emptyHint}>{tr('report.empty.none')}</p>
          </div>
        ) : (
          <div className={s.pane} data-peek={sidePeek} data-open={sideOpen}>
            {listHtml}
            <div className={s.scrim} onClick={() => setSideOpen(false)} role="presentation" />

            <section className={s.main}>
              {sel === null ? (
                <p className={s.empty}>{tr('report.detail.pick')}</p>
              ) : (
                <>
                  <div className={s.mainHead}>
                    <h3 className={s.mainFile} data-tip={sel.gcodeName ?? tr('report.row.noName')}>
                      <FileName name={sel.gcodeName} />
                    </h3>
                    <span className={sel.ok ? s.chip : `${s.chip} ${s.chipBad}`}>
                      {sel.ok ? tr('report.row.ok') : tr('report.row.bad')}
                    </span>
                    <span className={s.mainWhen}>
                      {sel.startedAt ?? sel.day} · {elapsedText(tr, sel.elapsedMs)}
                    </span>
                    {kernelText !== null && (
                      <span className={s.mainKernel}>{kernelText}</span>
                    )}
                  </div>

                  {detail !== null && (
                    /*
                     * 正文（页签 + 面板）按记录 id 换键。换一条的完整过程：
                     * 旧层先带 `data-stale` 淡出（这一帧就是），新的等它走完才挂上来
                     * 淡入 —— 两段都在 `.detailBody` 那两条动画里，不摆骨架、不摆空态。
                     */
                    <div
                      className={s.detailBody}
                      key={detail.summary.id}
                      data-stale={bodyStale || undefined}
                    >
                      <div className={s.tabs} role="tablist">
                        <button
                          type="button"
                          role="tab"
                          className={s.tab}
                          data-on={activeTab === TAB_ALL}
                          aria-selected={activeTab === TAB_ALL}
                          onClick={() => setTab(TAB_ALL)}
                        >
                          {tr('report.tab.all')}
                        </button>
                        {groups.map((g) => (
                          <button
                            key={g.id}
                            type="button"
                            role="tab"
                            className={s.tab}
                            data-on={activeTab === g.id}
                            data-tone={g.id === 'warnings' ? 'warn' : undefined}
                            aria-selected={activeTab === g.id}
                            onClick={() => setTab(g.id)}
                          >
                            {g.title}
                          </button>
                        ))}
                      </div>

                      <div className={s.panels}>
                        {groups.map((g) => (
                          <div
                            key={g.id}
                            className={s.panel}
                            data-on={activeTab === TAB_ALL || activeTab === g.id}
                            data-tone={g.id === 'warnings' ? 'warn' : undefined}
                            data-collapsed={!isGroupOpen(g) ? 'true' : undefined}
                          >
                            <p className={s.grpBar}>
                              <button
                                type="button"
                                className={s.grpToggle}
                                aria-expanded={isGroupOpen(g)}
                                onClick={() => toggleGroup(g)}
                              >
                                <span className={s.grpIcon} aria-hidden="true">
                                  <svg
                                    width={15}
                                    height={15}
                                    viewBox="0 0 24 24"
                                    fill="none"
                                    stroke="currentColor"
                                    strokeWidth={1.8}
                                    strokeLinecap="round"
                                    strokeLinejoin="round"
                                  >
                                    {GROUP_SHAPES[g.id]}
                                  </svg>
                                </span>
                                <b>{g.title}</b>
                                {g.sum !== '' && <span className={s.grpSum}>{g.sum}</span>}
                                <span className={s.grpChev} aria-hidden="true">
                                  <Icon name="chevronDown" size={12} />
                                </span>
                              </button>
                              {g.action !== undefined && (
                                <span className={s.grpAction}>{g.action}</span>
                              )}
                            </p>
                            {g.lines !== undefined ? (
                              <WarnLines lines={g.lines} />
                            ) : g.id === 'pipeline' ? (
                              <>
                              <ol className={s.steps}>
                                {detail.pipeline.map((step, i) => (
                                  <li key={i} className={s.step}>
                                    <span className={s.stepHead}>
                                      <b>{stepName(tr, step.id, i)}</b>
                                      <span className={s.stepMs}>
                                        {step.waitMs !== undefined
                                          ? tr('report.step.processWait', {
                                              process: elapsedText(
                                                tr,
                                                Math.max(
                                                  0,
                                                  (step.elapsedMs ?? 0) - step.waitMs,
                                                ),
                                              ),
                                              wait: elapsedText(tr, step.waitMs),
                                            })
                                          : elapsedText(tr, step.elapsedMs ?? null)}
                                      </span>
                                      {/* 失败 / 取消的记录：最后停在的那一步给个记号
                                          （status 由钩子写侧给；旧记录没有就不摆） */}
                                      {step.status === 'error' && (
                                        <span className={s.stepBad}>{tr('report.step.stopped')}</span>
                                      )}
                                      {step.status === 'cancelled' && (
                                        <span className={s.stepStopped}>
                                          {tr('report.step.cancelled')}
                                        </span>
                                      )}
                                    </span>
                                    {stepDetailText(step, tr) !== null && (
                                      <span className={s.stepDetail}>
                                        {stepDetailText(step, tr)}
                                      </span>
                                    )}
                                    {step.phases !== undefined && step.phases.length > 0 && (
                                      <span className={s.stepDetail}>
                                        {step.phases
                                          .map(
                                            (phase) =>
                                              `${phaseNameText(tr, phase.id)} ${elapsedText(tr, phase.elapsedMs ?? null)}`,
                                          )
                                          .join(' · ')}
                                      </span>
                                    )}
                                  </li>
                                ))}
                              </ol>
                              {detail.progressTiming?.longestGapMs !== undefined && (
                                <span className={s.stepDetail}>
                                  {tr('report.pipeline.longestGap', {
                                    dur: elapsedText(tr, detail.progressTiming.longestGapMs),
                                    step:
                                      detail.progressTiming.longestGapStep !== undefined
                                        ? stepName(tr, detail.progressTiming.longestGapStep, 0)
                                        : '—',
                                  })}
                                  {detail.progressTiming.stalls !== undefined &&
                                  detail.progressTiming.stalls.length > 0
                                    ? ` · ${tr('report.pipeline.stalls', { n: detail.progressTiming.stalls.length })}`
                                    : ''}
                                </span>
                              )}
                              </>
                            ) : g.id === 'relocation-map' ? (
                              reportDetail?.relocation?.before != null ? (
                                <RelocationBoards
                                  before={reportDetail!.relocation!.before}
                                  from={reportDetail!.relocation!.from}
                                  to={reportDetail!.relocation!.to ?? null}
                                  machineType={detail.summary.machineType}
                                />
                              ) : null
                            ) : g.id === 'deliverables' ? (
                              /* 切片文件：原始 / 处理后两份，可拖进 BBS、可复制路径 / 定位 */
                              <DetailFilesSection
                                reportId={detail.summary.id}
                                plan={deliverablesPlan}
                                onError={(text) => setNote({ text, bad: true })}
                              />
                            ) : g.id === 'collision' ? (
                              /*
                               * 碰撞位置：左边一张俯视图，右边（那半屏原本空着）摆
                               * 「撞停之后去哪儿」—— 一句话 + 一个去处（2026-11-04 作者：
                               * 「右侧有空位，你可以把这些文案呀，那个设置按钮啊，也放到右侧了」）。
                               * 图缺了就只摆右半边（组件自己判有没有几何）。
                               */
                              <div className={s.collisionRow}>
                                {reportDetail?.collision != null && (
                                  <div className={s.collisionMapCell}>
                                    <CollisionMap
                                      collision={reportDetail!.collision}
                                      machineType={detail.summary.machineType}
                                    />
                                  </div>
                                )}
                                {g.hint !== undefined && (
                                  <div className={s.collisionHint}>
                                    <p className={s.collisionHintText}>{g.hint.text}</p>
                                    {g.hint.action !== undefined && (
                                      <button
                                        type="button"
                                        className={s.collisionHintGo}
                                        onClick={g.hint.action.run}
                                      >
                                        {g.hint.action.label}
                                      </button>
                                    )}
                                  </div>
                                )}
                              </div>
                            ) : (
                              <>
                                <dl className={s.kv}>
                                  {(g.sections ?? [{ title: '', cells: g.cells }]).flatMap(
                                    (sec, si) => [
                                      ...(sec.title === ''
                                        ? []
                                        : [
                                            <div className={s.subTitle} key={`sec-${si}`}>
                                              {sec.title}
                                            </div>,
                                          ]),
                                      ...sec.cells.flatMap(([k, v], i) => {
                                        /* 行内动作只挂在"这一组自己的行"上（小节里没有） */
                                        const act =
                                          sec.title === '' ? g.rowAction?.(i) : undefined
                                        const row = (
                                          <div className={s.kvRow} key={`${si}-${k}-${i}`}>
                                            <dt>{k}</dt>
                                            <dd
                                              className={
                                                k === tr('report.cell.material') ||
                                                k === tr('report.cell.filamentTotal')
                                                  ? s.prelineCell
                                                  : k === tr('report.cell.invoke') ||
                                                      k === tr('report.cell.code')
                                                    ? s.mono
                                                    : undefined
                                              }
                                            >
                                              {typeof v === 'string' ? (
                                                v
                                              ) : (
                                                <>
                                                  <span className={s.offsetChanged}>{v.text}</span>
                                                  <span className={s.offsetPrev}>{v.previous}</span>
                                                </>
                                              )}
                                              {act !== undefined && (
                                                <button
                                                  type="button"
                                                  className={s.rowReveal}
                                                  /* `data-tip-always`：图标名不在屏幕上，气泡就是它的字
                                                     （TipLayer 默认只给"被截断的值 / 禁用原因"弹） */
                                                  data-tip={act.tip}
                                                  data-tip-always=""
                                                  aria-label={act.tip}
                                                  onClick={act.run}
                                                >
                                                  <UiIcon name="external" size={12} />
                                                </button>
                                              )}
                                            </dd>
                                          </div>
                                        )
                                        /* 口径说明 + 三项展开挂在第一格「预估打印时间」行下，
                                           跨满两列，不挤进右列读数里 */
                                        return g.id === 'print' && si === 0 && i === 0
                                          ? [
                                              row,
                                              <div
                                                className={s.ptCell}
                                                key={`${si}-pt-detail`}
                                              >
                                                <PrintTimeDetail
                                                  pt={detail.printTime}
                                                  tr={tr}
                                                />
                                              </div>,
                                            ]
                                          : [row]
                                      }),
                                    ],
                                  )}
                                </dl>
                                {/* 擦料塔：同一块板，画塔位与模型在板上占哪一块
                                    （校准件那一趟没有这一组，判据在 showsTowerGroup） */}
                                {g.id === 'tower' && detail.snapshot != null && (
                                  <TowerPlate
                                    snap={detail.snapshot}
                                    machineType={detail.summary.machineType}
                                    modelMap={detail.modelMap}
                                    slicerTower={detail.tower?.slicerTower}
                                  />
                                )}
                                {/* 无稀疏层碰撞：三视角图示（俯视 / 侧面高度 / 高度对比），与旧碰撞分开 */}
                                {g.id === 'no-sparse' && reportDetail?.noSparseTower?.collision != null && (
                                  <div className={s.noSparseBoards}>
                                    <CompactTowerBoards
                                      facts={reportDetail!.noSparseTower!.collision}
                                      machineType={detail.summary.machineType}
                                      record={reportDetail!.noSparseTower}
                                      snapshot={detail.snapshot}
                                      collisionFree={reportDetail?.towerTxn?.verified === true &&
                                        reportDetail.towerTxn.finalFacts != null &&
                                        reportDetail.towerTxn.finalCollision == null}
                                    />
                                  </div>
                                )}
                                {/* 校准件：同一块画布，画真实外形与实测包围盒。
                                    多块盘（Z + XY 同盘）把各块的实测框画在**同一张**上 ——
                                    轮廓本来就只有一份，画两张只会看到两个一样的板子。 */}
                                {g.id === 'result' &&
                                  (() => {
                                    const boxes = (detail.calibration?.plates ?? [])
                                      .map((p) => p.measured)
                                      .filter(
                                        (
                                          m,
                                        ): m is [number, number, number, number] =>
                                          m != null,
                                      )
                                    const fallback = detail.calibration?.measured
                                    const all =
                                      boxes.length > 0
                                        ? boxes
                                        : fallback != null
                                          ? [fallback]
                                          : []
                                    /* 强制普通打印的校准件（2026-12-24）：没有 measured 但
                                       modelMap 有模型几何 ⇒ 仍画热床与轮廓兜底 */
                                    const mm = detail.modelMap
                                    const hasGeometry =
                                      mm != null &&
                                      ((mm.modelOutlines?.length ?? 0) > 0 ||
                                        (mm.modelPolygons?.length ?? 0) > 0 ||
                                        (mm.modelBoxes?.length ?? 0) > 0)
                                    const showPlate =
                                      all.length > 0 ||
                                      (detail.calibration != null && hasGeometry) ||
                                      (detail.calibrationStrokes?.length ?? 0) > 0
                                    if (!showPlate) return null
                                    return (
                                      <div className={s.plate}>
                                        <CalibrationPlate
                                          measured={all}
                                          modelMap={mm ?? null}
                                          strokes={detail.calibrationStrokes ?? null}
                                          machineType={detail.summary.machineType}
                                        />
                                      </div>
                                    )
                                  })()}
                                {/* 越界那一趟：同一块画布，凸出允许范围的那一块标红
                                    （旧记录没有 `boundary` ⇒ 不摆） */}
                                {g.id === 'result' &&
                                  detail.boundary != null &&
                                  (detail.boundary.pieces ?? []).length > 0 && (
                                    <div className={s.plate}>
                                      <BoundaryPlate
                                        boundary={detail.boundary}
                                        modelMap={detail.modelMap ?? null}
                                        machineType={detail.summary.machineType}
                                        /* 与弹窗说明页同一份编号 / 同一句位移 —— 孤零零的
                                           「1」没有意义，旁边必须写着"1 号模型挪多少" */
                                        numbered
                                        caption={
                                          <ul className={s.boundaryList}>
                                            {boundaryNumbering(detail.boundary.pieces ?? []).map(
                                              ({ n, piece }) => (
                                                <li key={n}>
                                                  {tr('postproc.boundary.item', {
                                                    n: String(n),
                                                    mm: moveDistanceMm(piece).toFixed(1),
                                                  })}
                                                </li>
                                              ),
                                            )}
                                          </ul>
                                        }
                                      />
                                    </div>
                                  )}
                                {g.tail}
                              </>
                            )}
                          </div>
                        ))}
                      </div>
                    </div>
                  )}

                  {detailErr !== null && (
                    <p className={s.err} role="alert">
                      {tr('report.detail.err', { err: detailErr })}
                    </p>
                  )}
                </>
              )}
            </section>
          </div>
        )}
      </div>

      {/*
        导出框挂在 `.page` 上（不是整页）：遮罩盖住这一页的内容区，
        窗口标题栏那几颗窗口键照样点得着 —— 全站模态框的约定（见 `components/modal`）。
      */}
      {/*
        ★ 导出成功**不在这一页顶上报一句**了（作者 2026-10-11）：那一句与框里说的是同一件事，
        两条并排只是吵；框现在留着把"落在哪 + 打开位置"一起给完，这一页不必再通知一次。
      */}
      <ExportModal
        open={exportOpen}
        id={selId}
        preload={exportPlan}
        onClose={() => {
          if (devExport.on) devExport.close()
          setExportOpen(false)
        }}
      />

      {/* 回放：还是那扇后处理模态框，只是数据来自这一条记录（不真跑、不落新账） */}
      {replay !== null && (
        <PostProcessModal
          view={{
            run: replay,
            dismissed: false,
            sinceMs: null,
            dismiss: () => setReplay(null),
            reopen: () => {},
            park: () => setReplay(null),
            close: () => setReplay(null),
            silent: false,
            quietUntil: null,
          }}
          onOpenReport={() => setReplay(null)}
        />
      )}
      {/* 写回预设那扇窗：只有「调试」组那颗按钮能开它 */}
      {writeBack !== null && pageEl !== null && (
        <WriteBackPresetModal
          host={pageEl}
          open
          onClose={() => setWriteBack(null)}
          machine={writeBack.machine}
          facts={writeBack.facts}
          onDone={() => {}}
        />
      )}
      {/* 「当时的参数」那扇窗：参数快照那一段的「查看参数」能开它（只读，没有编辑模式） */}
      {snapshotOpen && detail?.snapshot != null && pageEl !== null && (
        <SnapshotParamsModal
          host={pageEl}
          open
          snap={detail.snapshot}
          presetName={baseName(detail.presetPath) ?? detail.summary.presetName ?? null}
          onClose={() => setSnapshotOpen(false)}
        />
      )}
    </section>
  )
}
