/**
 * 前端与后端之间唯一的约定。
 *
 * 这个文件里只有类型，没有实现 —— 于是「接口长什么样」与「这一轮由谁来答」被彻底分开：
 * 现在答的是 mock（src/api/mock.ts），将来答的是桌面壳注入的那份（src/api/bridge.ts）。
 * 页面只认这里的签名，换实现不动页面。
 *
 * 命名规则：读用 get*，写用 save*，让壳去做的动作用动词（openModel）。
 */

/** 三轴偏移，单位 mm。x / y 是平面内的笔尖偏移，z 是笔尖高度 */
export interface Axes {
  x: number
  y: number
  z: number
}

/**
 * 一根轴的取值范围 —— **注册表口径**（`RecipeParam.min/max` 原样透传）。
 *
 * 校准页（读数输入框 / Z 板与 XY 板的点选增量）与参数页吃同一套限制：
 * `toolhead.offset.z` 注册表写的是 `[0, 20]`，所以校准里 z 也不许为负 ——
 * 点了负刻度 / 手输负数都夹回边界（`undefined` = 该方向不限）。
 */
export interface AxisLimit {
  min?: number
  max?: number
}

/** 三轴各自的取值范围（哪一轴没在注册表里登记就整项不设限） */
export interface AxisLimits {
  x: AxisLimit
  y: AxisLimit
  z: AxisLimit
}

/** 一份预设 = 某机型某打印件版本对应的那个 toml，外加它带来的偏移基准 */
/**
 * 一份预设的用量（`getPresetUsage` 的一行）。
 *
 * `count` = 被"应用"过几次；`lastUnix` 是最近一次（UTC epoch 秒），现在只留作以后
 * "最近用过"的排序尺，界面暂时不用。
 */
export interface PresetUsageEntry {
  /** `local:<用户根相对路径>` / `cloud:<内部根相对路径>` */
  key: string
  count: number
  lastUnix: number
}

export interface Preset {
  /**
   * **实际会用的那一份**的文件名（有「我的一份」时就是它）。
   *
   * 用它回答"我现在改/校准的是哪份文件"（校准页 pill、首页卡片的「正在使用」）。
   * 但**它不该回答"这个套餐配的是哪份预设"** —— 那件事看 `bundleName`。
   */
  name: string
  /**
   * **套餐（云端交付）里那份 MKP 预设**的文件名（2026-10-17 加）。
   *
   * 选机型页那一块「预设文件」显示的是它：第三级选的就是套餐，用户要看的就是
   * "这个套餐配的预设叫什么"，而不是他自己复制出来的那一份
   * （作者：「他为什么显示复制出来的，而不是显示云端下载的、套餐里面的」）。
   * 与 `name` 分开存，是为了让两句话各说各的 —— `name` 说"在用哪份"，它说"套餐是哪份"。
   */
  bundleName: string
  /** 套餐里那份的落点（与 `bundleName` 成对）—— 只当悬停提示用 */
  bundlePath: string
  /**
   * **落点**（用户线是相对用户根的 `presets-local/…`，云端线是相对内部根的
   * `delivery/mkp/presets/…`）—— 读正文、保存校准都把它交回后端，所以它**不是**
   * 本机绝对路径：后端只收相对落点（绝对路径一律被那道防穿越的闸拒掉）。
   * 界面上只当悬停提示与去重键用。
   */
  path: string
  axes: Axes
  /** 三轴的注册表范围（校准页消费；与参数页同一套 min/max，见 `AxisLimits`） */
  axisLimits: AxisLimits
  speed: number
  /**
   * **「我那一份」的落点** —— 校准保存写它（2026-10-08 资源库改判：偏移随「我的预设」走）。
   * `null` = 这个机型 / 版本还没有你的一份：校准页照旧显示云端默认值，**保存被拦**
   * （先另存一份自己的才有得存 —— 云端那一份是模板，永远不可变）。
   */
  local: { path: string; fileName: string } | null
}

/** 校准板模型（Z 板 / XY 板 / 支撑测试件） */
export interface CalibModel {
  id: string
  name: string
  desc: string
  /** 交付文件名（catalog 登记的那个）—— 「取回」走下载管道、「打开」找盘上那份，都认它 */
  fileName: string
  /** 本机那份的真实大小（'3.1 MB'）。`null` = 本机还没有这份文件 —— 不编假大小 */
  size: string | null
  /** 本机有没有这份文件（下载区或旧缓存里找得到），以磁盘为唯一权威 */
  ready: boolean
  /** 本机缓存的字节数（没有缓存 = null） */
  cachedSize: number | null
  /** 本机缓存的 sha256（没有缓存 / 读不到 = null） */
  cachedSha256: string | null
  /** 云端目录登记的字节数（目录没登记 = null） */
  cloudSize: number | null
  /** 云端目录登记的 sha256（目录没登记 = null） */
  cloudSha256: string | null
  /**
   * 缓存 ↔ 云端对比结论：`missing` 无缓存 / `same` 一致 / `stale` 云端有新的 / `unknown` 无法比较。
   * 主判据是 **sha256**（逐字节一致才算同一版）；目录没登记 sha 时退回按大小比，都拿不到就是 `unknown`。
   */
  cacheState: 'missing' | 'same' | 'stale' | 'unknown'
}

/* ---------- 后处理执行报告（报告页） ---------- */

/** 输入 / 输出文件的事实（大小、行数、SHA） */
export interface ReportFileFact {
  path?: string
  sizeBytes?: number
  sha256?: string
  lines?: number
}

/** 打印时间估算（`detail.printTime`） */
export interface ReportPrintTime {
  totalSeconds?: number
  toolMovementSeconds?: number
  prepOverheadSeconds?: number
  startupOverheadSeconds?: number
  segments?: number
  byType?: Record<string, { seconds?: number; count?: number; percent?: number }>
  /** 切换笔运动耗时（s）—— 内核按 `;MKP_BEGIN/END swap` 标记统计；旧记录缺键 */
  penSwitchSeconds?: number
  /** 涂胶运动耗时（s）—— 内核按 `;MKP_BEGIN/END paint` 标记统计；旧记录缺键 */
  glueSeconds?: number
  /** 等待总耗时（s）—— 全部 G4/M400 停留，与 byType.non-motion-wait 同源 */
  waitSeconds?: number
  /** 模型运动耗时（s）—— 不在塔/支撑/切笔/涂胶区间里的运动段，含空驶与回抽 */
  modelSeconds?: number
  /** 支撑运动耗时（s）—— `; FEATURE: Support*` 区间 */
  supportSeconds?: number
  /** MKP 擦料塔运动耗时（s）—— 塔层/塔底/护套/斜肋标记区间 */
  towerMkpSeconds?: number
  /** 切片软件擦料塔运动耗时（s）—— `; FEATURE: Prime tower` 区间 */
  towerSlicerSeconds?: number
  /** 等待细分：涂胶组静置（涂胶区间内的 G4） */
  waitGlueSeconds?: number
  /** 等待细分：换料擦嘴（M400 等待，切片器换料/校准流程） */
  waitFilamentSeconds?: number
  /** 等待细分：其它等待（waitSeconds 减去上面两项） */
  waitOtherSeconds?: number
}

/** 管线一步的计时（`pipeline[]`） */
export interface ReportPipelineStep {
  id?: string
  elapsedMs?: number
  message?: string
  status?: string
  /**
   * 这一步自报的多行事实，`\n` 分行 —— 步骤名下面铺小字，排查时最值钱的一段。
   *
   * **只有老记录才有**（那时记录里存的就是句子）。新记录用 `detailLines`。
   */
  detail?: string
  /**
   * 同样的几行事实，按**字典键 + 原始参数**存（2026-10-26）。
   *
   * 记录里存事实不存句子：同一份 `_meta.json` 中英两界面各读各的。缺 = 老记录，
   * 回落 `detail`（当年那句中文，**不会复译**）。
   */
  detailLines?: { key: string; args?: Record<string, string> }[]
  /** 步内子阶段耗时（2026-12-20 可选新增；当前 pass1 提供） */
  phases?: ReportPipelinePhase[]
  /** 步内等待用户作答的时长（ms，如避让检查的挪塔提问）；旧记录缺键 */
  waitMs?: number
}

/** 管线某一步内部的子阶段耗时（如 pass1 的 contact-index / main-scan / glue-emit） */
export interface ReportPipelinePhase {
  id: string
  elapsedMs?: number
}

/** 进度事件间隔 / 长等待摘要（`_meta.json` 顶层 `progressTiming`，旧记录没有） */
export interface ReportProgressTiming {
  events?: number
  longestGapMs?: number
  longestGapStep?: string
  longestGapFraction?: number
  stalls?: { step: string; waitedMs: number; fraction?: number }[]
}

/** 一个轴对齐框（mm，机器坐标） */
export interface ReportBox4 {
  xMin?: number
  xMax?: number
  yMin?: number
  yMax?: number
}

/**
 * **走线投影**（报告页贴的那张静态图）。
 *
 * 内核在算模型几何那一遍扫描里，把**第一层**的挤出线按 `cellMm` 栅格化、裁到有内容的
 * 范围，编成一张透明底的走线 PNG（模型灰 / 支撑绿）。画布只负责按下面五个数把它摆进
 * 板坐标 —— 打开记录不读 G-code、不重新算。
 */
export interface ReportRaster {
  /** 图片左下角在机器坐标里的位置（mm） */
  xMin: number
  yMin: number
  /** 一格多少毫米 */
  cellMm: number
  width: number
  height: number
  /** PNG 的 base64（`data:image/png;base64,` 后面那一段） */
  pngBase64: string
}

/**
 * **模型俯视几何**（2026-10-27，`_meta.json` 顶层 `modelMap`）。
 *
 * 作者：「我希望把它模型的包围盒也显示出来，就是后处理的时候碰撞检测的那个显示的一样的，
 * 复用的」。所以这里**只有几何、没有塔、没有冲突** —— 塔由报告页按 IR 补，冲突是另一格。
 * 三档字段与 `ReportCollision` 里那三个同名键逐字同义（同一个内核出口算出来）：
 * 报告页擦料塔那一栏的俯视图拿它画"模型在板上占哪一块"。
 *
 * `modelBbox` 不在这里：画图只用 `modelBoxes` / `modelPolygons`（一个模型一块），
 * 整体框是给"挪模型"那条建议算方向的。
 */
export interface ReportModelMap {
  /** 可打印区（映射基准；与碰撞那一趟同一口径：gcode 的 `; printable_area` 优先） */
  printable?: ReportBox4
  /** 一个模型一个框（内核按 2mm 占用格连通块切） */
  modelBoxes?: ReportBox4[]
  /** 一个模型一块轮廓（凸包，≤24 边，机器坐标）—— 碰撞示意图与旧记录的兜底 */
  modelPolygons?: [number, number][][]
  /**
   * **一个模型一块真实外形**（内凹保留，≤24 点，机器坐标；2026-11-23）。
   *
   * 与 `modelPolygons` 的分工：那个是凸包（L 形会被填平成梯形），这个是沿占用格
   * 走出来的一圈。报告页的校准件画布画它；空 / 缺这一格（旧记录）⇒ 退回凸包。
   */
  modelOutlines?: [number, number][][]
  /** **走线投影**（预先渲染好的 PNG）；旧记录没有 ⇒ 不画这一层 */
  modelRaster?: ReportRaster | null
  /** 机型禁区（通常没有） */
  forbiddenZones?: [number, number][][]
}

/**
 * **越界那一趟的一块模型**（2026-11-19，`_meta.json` 顶层 `boundary.pieces[]`）。
 *
 * 一块模型一条：轮廓是凸包（≤24 边），框是它的外接框，两个都**已加笔偏移** ——
 * 与判据同一坐标系，所以图上凸出去的那块与消息里那个数是同一件事。
 */
export interface ReportBoundaryPiece {
  /** 轮廓（凸包，**喷嘴坐标**，与切片器所见同一个位置）—— 图上画的就是它 */
  polygon?: [number, number][]
  /** 这一块的框（mm，**喷嘴坐标**） */
  bbox?: ReportBox4
  /** 建议位移（mm，含符号）：把这块挪进允许范围的最小平移；`[0, 0]` = 没越界 */
  shift?: [number, number]
  /** 内核判定这一块真的有涂胶笔画；没涂的块不画笔尖轮廓与红色越界区 */
  hasGlue?: boolean
}

/**
 * **越界那一趟的几何**（2026-11-19，`_meta.json` 顶层 `boundary`）。
 *
 * `limit` 是内核 `BoundaryLimit` 事实给出的允许范围（机型打印范围 / 涂胶范围），
 * `pieces` 是一块模型一条（轮廓 + 建议位移）。图上凸出 `limit` 的那部分标红，
 * 越界的块各一支箭头 —— 用户要的就是"超出范围的地方在哪儿、往哪挪"。
 */
export interface ReportBoundary {
  /** 判据用的允许范围（mm，**笔尖坐标**；涂胶那一档是涂胶范围） */
  limit?: ReportBox4
  /**
   * 笔尖相对喷嘴的偏移（mm）：`[x_offset, y_offset]`；没有涂胶路径时是 `null`。
   *
   * 有值才画笔尖轮廓（模型 `+ pen`）并按 `limit − pen` 裁红区；`null` 时两样都不画。
   */
  pen?: [number, number] | null
  /** 内核真正判超界的那一点（判据坐标）；界面只标它所在的那一块 */
  offender?: [number, number] | null
  /** 擦料塔的判据框（机器坐标）；给了就在越界图里画塔的位置 */
  towerBbox?: ReportBox4 | null
  /** 塔的真实形状；前端直接拿它画 `TowerCoreSvg`，不另画红矩形 */
  towerShape?: {
    outerStructure?: string
    bodyMm?: number
    ribWidth?: number
    ribExtraLength?: number
    ribFilletWall?: boolean
    sheathBaseExpand?: number
  } | null
  /** 每块模型一条（**喷嘴坐标**）；空 / 旧记录 ⇒ 不摆图 */
  pieces?: ReportBoundaryPiece[]
}

/**
 * **碰撞那一趟的事实**（2026-10-18）。
 *
 * 内核算完检测就把这些一起带出来（旧版有"移动建议"，这一稿把它落进执行记录）：
 * 撞的是谁、建议挪谁、往哪挪多少、冲突点在哪、画俯视图要的几何。
 *
 * 建议那句（`adviceText`）是**内核按 `messages.toml` 渲染好的**，码在 `adviceCode` ——
 * 界面只管摆，不自己拼句子。
 */
export interface ReportCollision {
  /** `model` / `prime-tower` / `both` / `forbidden` / `wipe-tower-needed` */
  kind?: string
  /** 建议挪谁：`model` / `wipe-tower` */
  target?: string
  /** 方向（中文；算不出方向是空串 —— 那时看 `target` 走"挪塔"那句） */
  direction?: string
  requiredMoveX?: number
  requiredMoveY?: number
  conflictCount?: number
  /** 冲突点采样（mm，机器坐标；内核封顶 200 个，够画出分布） */
  conflictPoints?: [number, number][]
  /** **判据用的塔包围盒**（含外围结构扩展；左下角 = wiper_x / wiper_y）。
   *  ★ 键名是 `Bbox` 不是 `BBox`：Rust 侧 `tower_bbox` 走 camelCase 就长这样 ——
   *  第一稿写成 `towerBBox`，大小写对不上 ⇒ 俯视图整块退掉（2026-10-18 真机踩的）。 */
  towerBbox?: ReportBox4
  /**
   * **切片器自己的擦料塔**的俯视包围盒（2026-11-04）。
   *
   * 与 `towerBbox`（MKP 塔的判据框）是两件事：这一格来自 G-code 里
   * `; FEATURE: Prime tower` 段的真实走线并集，形状随盘变（有时又长又宽、有时很小），
   * 所以只画矩形，不套 `TowerCoreSvg`。
   * 老记录 / 没开官方塔 ⇒ `undefined`，那一层不画。
   */
  slicerTowerBbox?: ReportBox4
  /** 模型挤出点的整体包围盒（禁区那一档没有 ⇒ 全 0）。**只给"挪模型"建议方向用**——
   *  画图请用下面的 `modelBoxes`（每个模型各一个框）。 */
  modelBbox?: ReportBox4
  /**
   * **每个模型各自的包围盒**（2026-10-18 作者：「做出来，分开的独立的包围盒」）。
   *
   * 内核按占用格的连通块切（`Occupancy::boxes`），两个模型中间隔着空 ⇒ 两个框。
   * 旧记录 / 没算这一档 ⇒ `undefined` 或空数组，界面退回 `modelBbox` 那一个框。
   */
  modelBoxes?: ReportBox4[]
  /**
   * **每个模型各自的轮廓**（凸包，≤24 边，机器坐标）—— 旧记录的兜底。
   * 矩形四个角会把模型旁边的空算进去，看着像早就撞上了。
   * 空 / 缺这一格（旧记录、稀疏块）⇒ 界面退回 `modelBoxes` 的矩形。
   */
  modelPolygons?: [number, number][][]
  /**
   * **每个模型的真实外形**（内凹保留，机器坐标）：与 `modelMap.modelOutlines` 同一套算法。
   * 画图优先用它；缺这一格（旧记录）⇒ 退回 `modelPolygons` 的凸包。
   */
  modelOutlines?: [number, number][][]
  /** **走线投影**（预先渲染好的 PNG）；旧记录没有 ⇒ 不画这一层 */
  modelRaster?: ReportRaster | null
  /** 可打印区 */
  printable?: ReportBox4
  /** 画塔真实形状要的参数（与参数页同一套算法） */
  tower?: {
    outerStructure?: string
    bodyMm?: number
    ribWidth?: number
    ribExtraLength?: number
    ribFilletWall?: boolean
    sheathBaseExpand?: number
  } | null
  forbiddenZones?: [number, number][][]
  adviceCode?: string
  adviceText?: string
  /** **建议挪动的箭头**（俯视图画"往哪边、挪多少"）：起点 = 挪谁的中心（机器坐标）、
   *  位移 = **带符号** mm；位移为零 = 没有方向可画（挪不开那一档）。
   *  旧记录没有这两格 ⇒ 可缺（缺就不画箭头）。 */
  arrowFrom?: [number, number]
  arrowVec?: [number, number]
}

/* ---------- 无稀疏层擦料塔（2026-12-21，独立于原版碰撞） ---------- */

export interface CompactClearanceParams {
  nozzleConeRadius: number
  bodyRadius: number
  rodHeight: number
  rodDistance: number
  lidHeight: number
  nozzleHeight: number
  spiralReach: number
  zHop: number
  /** 改装工具头在 −Y 前侧额外伸出的净空（= toolhead.offset_y + 占位余量）；旧归档缺省按 0 */
  frontExtra?: number
  /** 模型四周统一安全余量（mm）；旧归档缺省按 0（无余量视图） */
  collisionMargin?: number
  /** 笔尖 X / Y / Z 偏移（mm，`toolhead.offset_*`）；只供图示绘制，旧归档缺省按 0 */
  penOffsetX?: number
  penOffsetY?: number
  penOffsetZ?: number
}

/** 塔的真实外形参数（与旧碰撞事实 `collision.tower` 同形） */
export interface CompactTowerShape {
  outerStructure: string
  bodyMm?: number
  ribWidth?: number
  ribExtraLength?: number
  ribFilletWall?: boolean
  sheathBaseExpand?: number
}

export interface CompactLayerSample {
  layerIndex: number
  layerZ: number
  towerZ: number
  towerTopZ: number
  modelTopZ: number
  collided: boolean
  part?: 'nozzle' | 'toolhead' | 'rod' | 'lid' | string | null
  allowedRise?: number | null
  maxRise?: number | null
}

export interface CompactOffender {
  part: 'nozzle' | 'toolhead' | 'rod' | 'lid' | string
  layerIndex: number
  layerZ: number
  towerZ: number
  allowedRise: number
  maxRise: number
  excess: number
  cellCount: number
  outline: [number, number][]
}

export interface CompactCollisionDetail {
  part: 'nozzle' | 'toolhead' | 'rod' | 'lid' | string
  layerIndex: number
  layerZ: number
  towerZ: number
  allowedRise: number
  maxRise: number
  excess: number
  cellCount: number
}

/**
 * 分层工具头的一档长方形扫掠范围（A1 mini / A1 模型轮廓）。
 * `fromZ` = 该档最低处离喷嘴针尖的高度（mm），即落在 `sweep` 内时的允许上升高度。
 */
export interface CompactHeadLayer {
  /** `hotend` / `shroud` / `body` / `beam` */
  id: string
  /** `nozzle` / `toolhead` / `rod` */
  part: string
  fromZ: number
  sweep: ReportBox4
}

export interface CompactTowerCollisionFacts {
  towerBbox: ReportBox4
  towerHull: [number, number][]
  nozzleRing: [number, number][]
  bodyRing: [number, number][]
  rodBand: ReportBox4
  /** 分层工具头扫掠范围（A1 mini / A1 走模型轮廓；P 系列为整块 XY 范围；旧归档缺省为空 ⇒ 退回旧圆环与杆带） */
  headLayers?: CompactHeadLayer[]
  /** 净空档位族：`a`（A 系列分层）/ `p`（P 系列整块 XY 范围）/ 空（旧单档） */
  profileFamily?: string | null
  /** 正视图模型高度剪影：`[x, 该 X 列模型最高 Z]`（≤128 点；旧归档缺省 ⇒ 正视图退回等高块） */
  frontProfile?: [number, number][]
  /** 左侧视图模型高度剪影：`[y, 该 Y 行模型最高 Z]`（≤128 点；旧归档缺省 ⇒ 左视图退回等高块） */
  sideProfile?: [number, number][]
  /** 擦料塔外形（旧归档缺省 ⇒ 图示退回快照解析/矩形兜底） */
  towerShape?: CompactTowerShape | null
  printable: ReportBox4
  clearance: CompactClearanceParams
  /** 本次判定实际使用的模型四周安全余量（mm）；旧归档缺省按 0 */
  collisionMargin?: number
  /** 真实模型外形（与报告 `modelMap.modelOutlines` 同源；旧归档缺省 ⇒ 退回 `modelPolygons`） */
  modelOutlines?: [number, number][][]
  /** 真实模型框（与报告 `modelMap.modelBoxes` 同源；旧归档缺省） */
  modelBoxes?: ReportBox4[]
  /** 模型走线投影（与报告 `modelMap.modelRaster` 同源；旧归档缺省 ⇒ 不画走线） */
  modelRaster?: ReportRaster | null
  /** 正视模型走线投影（X-Z；旧归档缺省 ⇒ 只画剪影） */
  frontRaster?: ReportRaster | null
  /** 左侧模型走线投影（Y-Z；旧归档缺省 ⇒ 只画剪影） */
  sideRaster?: ReportRaster | null
  worst: CompactCollisionDetail
  offenders: CompactOffender[]
  modelPolygons: [number, number][][]
  conflictPoints: [number, number][]
  totalLayers: number
  modelMaxZ: number
  compactedTopZ: number
  layers: CompactLayerSample[]
}

export interface CompactTowerRelocation {
  choice: 'auto' | 'relocate' | 'model' | 'timeout' | 'unavailable' | 'off' | string
  from: [number, number]
  to?: [number, number] | null
  movedMm: number
  verified?: boolean | null
  before?: CompactTowerCollisionFacts | null
  /** 当时搜到的安全候选（即使没挪，如超时/选自己挪，说明页也要显示"建议塔位"） */
  candidate?: [number, number] | null
}

export interface CompactTowerRecord {
  enabled: boolean
  applied: boolean
  compression?: boolean
  skipReason?: string | null
  layersTotal: number
  layersRetained: number
  layersSkipped: number
  /** 因短涂胶跳过塔片的层数（不参与碰撞判定） */
  skippedTowerLayers?: number
  firstLayerZ: number
  compactedTopZ: number
  layers: CompactLayerSample[]
  collision?: CompactTowerCollisionFacts | null
  relocation?: CompactTowerRelocation | null
  /** 最终落位（挪后/原地）的完整图示事实 */
  finalFacts?: CompactTowerCollisionFacts | null
  /** 最终落位复检仍撞的事实（候选均被拒绝时） */
  finalCollision?: CompactTowerCollisionFacts | null
  /** 最终复检结论：null 未复检、true 干净、false 仍撞 */
  verified?: boolean | null
}

export interface TowerTxnCollision {
  mode: 'compact' | 'legacy' | string
  compact?: CompactTowerCollisionFacts | null
  legacy?: ReportCollision | null
  candidate?: [number, number] | null
  current: [number, number]
  towerHeight: number
  conflictCount: number
}

export interface TowerTxnRelocation {
  choice: string
  from: [number, number]
  to?: [number, number] | null
  movedMm: number
  verified?: boolean | null
  before?: TowerTxnCollision | null
}

export interface TowerTxnRecord {
  enabled: boolean
  applied: boolean
  compression: boolean
  skipReason?: string | null
  layersTotal: number
  layersRetained: number
  layersSkipped: number
  skippedTowerLayers?: number
  firstLayerZ: number
  compactedTopZ: number
  layers: CompactLayerSample[]
  collision?: TowerTxnCollision | null
  relocation?: TowerTxnRelocation | null
  /** 最终落位（挪后/原地）的完整图示事实 */
  finalFacts?: CompactTowerCollisionFacts | null
  /** 最终落位复检仍撞的事实 */
  finalCollision?: TowerTxnCollision | null
  /** 最终复检结论：null 未复检、true 干净、false 仍撞 */
  verified?: boolean | null
}

export interface CompactTowerQuestionPayload {
  collision: CompactTowerCollisionFacts
  candidate?: [number, number] | null
  current: [number, number]
}

/** 涂胶组（`detail.glue`）—— 键名与旧版 `_meta.json` 的 `detail` 同名 */
export interface ReportGlueFacts {
  glueTotalLength?: number
  /** 换笔次数（旧版的叫法；内核里是 GlueCutterChanges） */
  gluePenSwitches?: number
  gluePassCount?: number
  /** mm/s */
  glueSpeed?: number
  penOffsetX?: number
  penOffsetY?: number
  penOffsetZ?: number
  glueZLiftHeight?: number
  glueZLiftHeightFirstLayers?: number
  glueInterModelLiftHeight?: number
  glueZOffset?: number
  /** 润笔方式：`off` / `repeat` / `tower`（旧记录没有此键 ⇒ 不编） */
  primeMode?: string
  /** 润笔触发间隔高度（mm） */
  primeTriggerHeight?: number
  primeTotalLength?: number
  /** 仅涂模型接触区域（`wiping.glue_contact_region_only`） */
  contactRegionOnly?: boolean
  /** 涂胶面优先走熨烫路径（`wiping.use_ironing_path`） */
  useIroningPath?: boolean
}

/**
 * 熨烫组（`detail.ironing`，2026-11-15）—— **判据的事后事实**，不是参数。
 *
 * 为什么要有：一张看着远超「熨烫挤出上限」的熨烫面没被删掉，把上限改成 0.10 才消失。
 * 切片器把同一张面拆成几十个 `M1031` 块，判据现在把它们**连成一整段（一张面）**再合计
 * —— 这一组把那场判断如实摊出来（几张面 / 删了几张 / 最大一张多大 / 各路径的层数 /
 * 最小覆盖率）。
 *
 * ★ 与判据同一份真值：前端**不重算**、也不拿这里的数与阈值比出结论（比法在内核）。
 */
export interface ReportIroningFacts {
  /** 见到几段连续熨烫（= 几张面） */
  blocks?: number
  /** 被判掉、没进产物的段数 */
  removed?: number
  /** 所有段里最大的挤出合计（mm，耗材长度）；`null` = 一段都没有 */
  maxESum?: number | null
  /** 这一层最终用熨烫路径的层数（含与支撑面按区域混合） */
  layersIroning?: number
  /** 这一层整层用支撑面路径的层数 */
  layersMoisture?: number
  /** 这一层回退到支撑体（`iface_fallback`）的层数 */
  layersFallback?: number
  /** 参与过配对的覆盖率里最小的那个（%）；`null` = 一次都没配对 */
  minCoverage?: number | null
}

/**
 * 涂胶高度判定诊断摘要（`_meta.json` 顶层 `diagnostics`，2026-12-20）。
 *
 * 完整判定过程在同目录 `<id>_diag.json`；报告页只摆这一份摘要（状态 / 块数 / 移动数）。
 */
export interface ReportDiagnosticsFacts {
  schemaVersion?: number
  /** `ok` / `failed` / `unavailable` */
  status?: string
  file?: string
  sha256?: string
  blocks?: number
  moves?: number
  /** 写诊断失败时的原因 */
  detail?: string
}

/** 擦料塔组（`detail.tower`） */
export interface ReportTowerFacts {
  towerLayers?: number
  towerHeight?: number
  towerExtrudeRatio?: number
  towerZLift?: number
  towerSafeZOffset?: number
  towerTravelSpeed?: number
  fastTowerMode?: string
  /** 塔片样式：`cross` = 十字，`slicer` = 切片器式（旧记录缺键） */
  towerStyle?: string
  /** 十字塔每层随机起点 */
  towerCrossRandomStart?: boolean
  /** 回塔后塔上擦嘴（已把 `tower_wipe_disabled` 翻成可读开关） */
  towerWipeEnabled?: boolean
  /** 切片器式塔换笔密打块提速 */
  towerSpeedRamp?: boolean
  /**
   * **切片器自己的擦料塔**（2026-11-04）。
   *
   * 与上面那几格（MKP 擦料塔）是两件事：这里讲的是 Bambu 的 prime tower。
   * 老记录没有这一格 ⇒ `undefined`，界面按「未知」降级（不假装它是「关」）。
   */
  slicerTower?: ReportSlicerTowerFacts | null
}

/**
 * 耗材用量（`detail.filament`）—— 结论里「总耗材」那一行。
 *
 * 只加不改：旧记录 / 失败记录 / 头部没有耗材行 ⇒ `null`，整行不摆。
 */
export interface ReportFilamentFacts {
  /** 输入 G-code 头部切片器给出的总耗材（多槽求和），单位 g */
  slicerGrams?: number
  /** 本次 MKP 擦料塔挤出耗材，单位 g */
  towerGrams?: number
  /** slicerGrams + towerGrams，单位 g */
  totalGrams?: number
}

/** 切片器擦料塔（`detail.tower.slicerTower`） */
export interface ReportSlicerTowerFacts {
  /** G-code 头部 `; enable_prime_tower` */
  enabled?: boolean
  /** 有塔块的层数 */
  layers?: number
  /** 塔块首末 Z 之差（mm） */
  height?: number
  /** 耗材克数（E 总量 × 截面积 × 密度，与切片器面板同口径） */
  filamentGrams?: number
  /** 俯视包围盒（mm，机器坐标）；没塔块走线时是 `null` */
  bbox?: ReportSlicerTowerBBox | null
}

/** 切片器擦料塔的俯视矩形（mm）。前端按它实时画框，**不套** MKP 塔的固定形状。 */
export interface ReportSlicerTowerBBox {
  minX?: number
  maxX?: number
  minY?: number
  maxY?: number
}

/** 一个实际用到的耗材槽（与内核 `MaterialSlotFact` 对齐） */
export interface MaterialSlotFact {
  /** 1 起槽号 */
  slot: number
  materialType: string
  profileName: string
}

/** 耗材提醒档位：多槽琥珀，筏层界面与主体不同升红 */
export type MaterialNotice = 'None' | 'Mixed' | 'RaftMismatch'

/** 耗材事实（内核单一真源，开场表 / 报告回放 / 提醒都消费它） */
export interface MaterialFacts {
  slots: MaterialSlotFact[]
  bodySlot: number | null
  interfaceSlot: number | null
  effectiveMaterial: string
  notice: MaterialNotice
}

/** 支撑设置提醒档位：开启仅涂模型接触区域且顶部接触面层数为 1 升红，其余命中琥珀 */
export type SupportSettingsNotice = 'None' | 'Warn' | 'Danger'

/** 支撑设置事实（G-code 头里的顶部接触面层数 / 顶部 Z 距离 / 顶部接触面线距，内核单一真源） */
export interface SupportSettingsFacts {
  supportsEnabled: boolean | null
  interfaceTopLayers: number | null
  topZDistance: number | null
  interfaceSpacing: number | null
  contactRegionOnly?: boolean
  notice: SupportSettingsNotice
}

/** 切片工艺组（`detail.slicer`） */
export interface ReportSlicerFacts {
  slicerVersion?: string
  machinePresetName?: string
  processPresetName?: string
  filamentType?: string
  materialFacts?: MaterialFacts
  nozzleDiameter?: number
  /**
   * 层高（2026-11-04）：原来只在 `snapshot.ir` 里（PascalCase），失败那趟没有快照 ⇒
   * 回放屏永远是「—」。现在随这一组一起写，成功 / 失败都读得到。
   */
  layerHeight?: number
  slicerIroningEnabled?: boolean
  ironingMode?: string
  ironingThreshold?: number
  treeSupport?: boolean
  useDiskWipe?: boolean
}

/**
 * 校准件身份证据链（`_meta.json` 的 `detail.calibration`）。
 *
 * 一份记录能独立回答「当时看的是哪个模型、两边各写了什么、怎么判的、最终用了哪一档」——
 * 用户把原始 3MF 删了也解释得清。
 */
/** 调试那一趟的参数（`detail.debug`）：报告页据此显示「本次是调试模式」 */
export interface ReportDebugFacts {
  waitX: number
  waitY: number
  /**
   * 落笔等待位 X。`null` = 跟随驻点位；**缺键 = 旧记录没记这一项**。
   *
   * 两者不能混：跟随是该位置没定过，没记是当时还没有这个概念 ——
   * 写回时都不写，但界面上要分得开。
   */
  mountWaitX?: number | null
  /** 收笔等待位 X。`null` = 跟随驻点位（同上） */
  unmountWaitX?: number | null
  mountX: number
  unmountX: number
  speed: number
  testMount: boolean
  testUnmount: boolean
}

/** 一组笔偏移 X/Y/Z（mm）：报告页“涂胶”组与上一次同预设记录对比用 */
export interface ReportOffsets {
  x: number
  y: number
  z: number
}

/**
 * 涂胶 Z 下限保护事实（`_meta.json` 的 `detail.zClamp`，2026-12-24）。
 * 只统计涂胶/校准块里目标 Z < 0.1mm 被钳制到 0.1mm 的行；正常模型打印行不受影响。
 */
export interface ReportZClampFacts {
  floorMm: number
  clampedLines: number
  lowestBeforeMm?: number | null
  lowestAfterMm?: number | null
  valuesBeforeMm?: number[] | null
}

/** 校准档表来源事实（`_meta.json` 的 `detail.calibrationTable`，2026-12-24） */
export interface ReportCalibrationTableFacts {
  /** `bundled` = 出厂份，`ota` = OTA 份 */
  source: 'bundled' | 'ota' | string
  /** 最新那份档表的 sha256 */
  sha256: string
  /** 回落出厂份的原因；OTA 生效为 null */
  fallbackReason?: string | null
  /** 候选池份数（含出厂份） */
  poolCount?: number
  /** 本次真正命中的那份档表（旧记录缺键 ⇒ 不摆） */
  matched?: {
    source: string
    sha256: string
    dateLabel?: string | null
    isLatest: boolean
  } | null
}

export interface ReportCalibrationFacts {
  /** `origin.txt` 的原值（可能是 `.stl`，也可能为空） */
  originPath: string | null
  /** 仅当扩展名是 `.3mf` 时给出 —— 只有它才可能是身份来源 */
  model3mf: string | null
  /** 该路径**当时**是否真实存在（现在可能已被移走） */
  exists: boolean
  /** 3MF `MKPSE:Calibration` 的**原值**（未归一，可能是旧写法） */
  identity3mf: string | null
  /**
   * `from_3mf`（3MF 里有身份）/ `absent`（没有或读不到，原因见 `note`）。
   *
   * 只有这两种 —— 身份的唯一来源是 3MF 里那条 `MKPSE:Calibration`，
   * G-code 那一路载体已整条删除。
   */
  verdict: string
  /** 读不到的原因（人可读一条）；不是错误，只是解释 */
  note: string | null
  /** 实测挤出包围盒 `[xMin, xMax, yMin, yMax]`（mm）；经典分支拿不到 */
  measured: [number, number, number, number] | null
  /** 命中的档 id（`calibration_models.toml` 的 `[[models]] id`） */
  profileId: string | null
  /** 该档的尺寸容差（mm） */
  tolerance: number | null
  /** 该档声明的标称外形 `[宽, 高]` */
  footprint: [number, number] | null
  /** 最终采用的校准身份（`ZOffset` / `Precise` / `Rough` / `Repetition`） */
  mode: string | null
  /**
   * 多块盘时逐块的认档结果（顺序即执行顺序，Z 在前）。
   *
   * 单块盘只有一项；旧记录没有这一格 ⇒ 退回上面那组单值字段。
   */
  plates?: ReportCalibrationPlate[] | null
}

/** 一块校准板的认档结果（`ReportCalibrationFacts.plates` 的一项） */
export interface ReportCalibrationPlate {
  /** 这一块用的身份（`ZOffset` / `Precise` / `Rough` / `Repetition`） */
  mode: string
  /** 这一块自己的实测挤出包围盒 `[xMin, xMax, yMin, yMax]`（mm） */
  measured: [number, number, number, number] | null
  profileId: string | null
  tolerance: number | null
  footprint: [number, number] | null
}

/** 一次执行的摘要（报告页列表行）。字段与 `_meta.json`（schema v2）一一对应 */
export interface ReportSummary {
  /** 记录 id = `_meta.json` 文件名去掉后缀，全树唯一 */
  id: string
  /** 哪一天的账（日期目录名） */
  day: string
  startedAt: string | null
  finishedAt: string | null
  elapsedMs: number | null
  presetName: string | null
  machineType: string | null
  /** 输入 G-code 的文件名 */
  gcodeName: string | null
  /**
   * **3MF 模型名**（`帕姆.3mf` → `帕姆`）—— 钩子在 G-code 还在切片器临时目录里时，
   * 从旁边的 `origin.txt` / 同名 zip / `_temp_1.config` 三级兜底取的（`_meta.json`
   * 顶层 `modelName`）。三级都没拿到、或老记录没有这一格 ⇒ `null`。
   *
   * 页面拿它拼「结论 → 文件」那一行：`帕姆（.63288.2.gcode）`；
   * `null` 时就只显示 G-code 名 —— **不编名字**。
   */
  modelName: string | null
  /** `false` 有两种：跑失败（有 error）与记录本身坏了 —— 都进列表，不许藏 */
  ok: boolean
  error: string | null
  warningCount: number
}

/** 一个日期目录的执行记录占用（设置页「清理数据」框里的清单行） */
export interface ReportHistoryDay {
  /** 日期目录名（`YYYY-MM-DD`） */
  day: string
  records: number
  bytes: number
  /** 按「保留最近 3 天」这一档，这一天是否保留（后端算好，界面不另算） */
  keep: boolean
}

/** 执行记录占用总览：总量 + 按日期从新到旧的清单 */
export interface ReportHistoryUsage {
  records: number
  bytes: number
  /** 「保留最近 N 天」的 N（界面开关开启时原样传回后端） */
  keepDays: number
  days: ReportHistoryDay[]
}

/** 清理执行记录那一下的回执 */
export interface ReportClearResult {
  keptRecords: number
  removedRecords: number
  removedBytes: number
}

/** 数据根的只读占用统计（清理整个软件的数据那一页用） */
export interface DataUsage {
  root: string
  bytes: number
}

/**
 * **这一趟的参数快照**（2026-10-21，作者：「我当时切片的时候的 TOML 和 IR 识别到的
 * 对照一下看有没有错误的」）。
 *
 * 为什么必须落在记录里：用户切完往往接着改预设（真机就是这样把擦料塔从 20 改到 101 的），
 * 回头再读那份 TOML 已经读不到"当时那一盘用的是哪个值"了。
 */
export interface ReportSnapshot {
  /** 预设 TOML 里读到的全量参数（注册表 key → 控件看得懂的字符串），顺序稳定 */
  params: Record<string, string>
  /** **IR 终态原样**（内核 `Ir` 的 JSON，PascalCase 键）—— "程序实际认成了什么" */
  ir: Record<string, unknown>
  /**
   * **这一份预设里读不出来的参数**（中文名，相对它最初的原文镜像比）。
   *
   * 空 = 一项不缺。非空时报告页要说清"这一盘有 N 项用了默认值"—— 缺项不报错，
   * 但结果一定不是用户想的那样（2026-10-21 作者：「报告页面能看到这些对应的错误」）。
   * 旧记录没有这个键 ⇒ `undefined` ⇒ 那一行不摆。
   */
  missing?: string[]
}

/** 一条执行记录的详情（展开那一屏） */
/**
 * 本次后处理的 10 条动作事实（报告「本次后处理」分组，顺序固定）。
 *
 * 每一项都可能是 `null`：表示这一趟没有这件事，页面写 `—` 占位，
 * **字段本身不消失**。
 */
export interface ReportPostprocActions {
  /** 本次是不是校准模式（报告第一行，决定下面校准那些行有没有意义） */
  isCalibrationMode: boolean | null
  /** 强制校准模式（宿主偏好，归档那一层补进来） */
  forceCalibrationMode: boolean | null
  /** 屏蔽 AMS 退料（本次是否真的屏蔽了） */
  suppressAmsUnload: boolean | null
  /** 2 收尾横移前抬到的高度（mm） */
  endStageLiftMm: number | null
  /** 3 末尾收笔（`M18` 之前） */
  endStageRetract: boolean | null
  /** 4 开头收笔 */
  beginStageRetract: boolean | null
  /** 5 跳过震动检测 */
  skipVibration: boolean | null
  /** 6 直接校准不装料（仅 direct） */
  directSkipLoad: boolean | null
  /** 7 直接校准跳过调平（仅 direct） */
  directSkipBedLeveling: boolean | null
  /** 8 直接校准跳过退料（仅 direct） */
  directSkipUnload: boolean | null
  /** 9 直接校准移除模型（仅 direct） */
  directDropModel: boolean | null
  /** 10 校准块（`ZOffset+Precise`；无校准 = `null`） */
  calibrationBlocks: string | null
  /** Z 轴校准停留时间（秒；非校准 = `null`） */
  zCalibrationDwellSec: number | null
  /** XY 轴校准停留时间（秒；非校准 = `null`） */
  xyCalibrationDwellSec: number | null
}

/**
 * **处理这一盘的内核**（`_meta.json` 顶层 `kernel`，2026-12-06）。
 *
 * 写记录那一刻定格 —— 用户装了新版之后，当前 exe 的 mtime 会变，但这条记录
 * 说的仍是"当时那个内核"。三格可缺：旧记录没有这一格时后端从 `build` 指纹
 * 拆出 `commit` / `builtAt`（`version` 缺），再早的两样都没有 ⇒ 不摆那一行。
 */
export interface ReportKernelFact {
  /** `Cargo.toml` 的版本号（`0.0.19-preview.2`）—— 旧记录缺 */
  version?: string | null
  /** 构建时那个提交（带 `-dirty` = 编的时候工作区有未提交改动） */
  commit?: string | null
  /** 主程序 exe 的 mtime（`YYYY-MM-DD HH:MM:SS +08:00`；读不到是 `unknown`） */
  builtAt?: string | null
}

export interface ReportDetail {
  summary: ReportSummary
  /**
   * **处理这一盘的内核**（版本 / 提交 / 编译时刻）。没有这一格（更早的记录）⇒ 不摆。
   */
  kernel?: ReportKernelFact | null
  inputFile: ReportFileFact | null
  outputFile: ReportFileFact | null
  /** 刮出来的切片器头部事实（机型 / 工艺预设名、支撑面熨烫开关、3mf 名） */
  header: Record<string, unknown> | null
  /** 16 项统计（塔高 / 涂胶层 / 层数……）—— 键与 `_meta.json` 的 `detail.stats` 同名 */
  stats: Record<string, unknown> | null
  printTime: ReportPrintTime | null
  /**
   * 打印时间估算的状态：`computing` / `ready` / `failed`。
   *
   * 打印时间是**延后**算的（钩子写完盘就退，交给常驻进程），所以刚生成的记录
   * 可能还没有 `printTime` —— 这时看这个状态显示"正在估算…"，**不许拿 0 凑数**。
   */
  printTimeStatus: string | null
  /**
   * 估算出的打印秒数（`detail.estimatedPrintSeconds`）—— 「比切片器预估多多久」
   * 拿它与 `stats.originalPrintTime` 里解析出的秒数比。旧记录没有这一格。
   */
  estimatedPrintSeconds?: number | null
  /** 涂胶组（旧记录 / 失败记录没有 ⇒ `null`，整组不摆） */
  glue?: ReportGlueFacts | null
  /** 熨烫组（判据的事后事实；旧记录 / 失败记录没有 ⇒ `null`，整组不摆） */
  ironing?: ReportIroningFacts | null
  /** 涂胶诊断摘要（旧记录没有 ⇒ `null`，不摆诊断行） */
  diagnostics?: ReportDiagnosticsFacts | null
  /** 擦料塔组 */
  tower?: ReportTowerFacts | null
  /** 切片工艺组 */
  slicer?: ReportSlicerFacts | null
  /** 耗材用量（切片器头部总耗材 + 本次 MKP 擦料塔挤出）；旧记录 / 失败记录缺键 */
  filament?: ReportFilamentFacts | null
  /**
   * **校准件身份证据链**（2026-10-18，`_meta.json` 的 `detail.calibration`）。
   *
   * 作者原话：「每次处理拿到了什么、从哪里拿到、怎么判断、最终用了什么，都留下记录。」
   * 普通模型那一趟后端**不写这一格**；旧记录也没有 ⇒ `null` ⇒ 整块不摆。
   * 判空一律 `!= null`（Rust 的 `Option` 线上是显式 `null`）。
   */
  calibration?: ReportCalibrationFacts | null
  /**
   * 本次后处理的 10 条动作事实（`detail.actions`）。
   *
   * 旧记录 / 失败记录没有这一格 ⇒ 报告页 10 行仍固定出现，值用 `—` 占位。
   */
  actions?: ReportPostprocActions | null
  /**
   * **调试模式那一趟**（2026-11-11，`_meta.json` 的 `detail.debug`）。
   *
   * 普通那一趟不写这一格、旧记录也没有 ⇒ `null` ⇒ 整组不摆。
   */
  debug?: ReportDebugFacts | null
  /** 涂胶 Z 下限钳制事实（`detail.zClamp`，2026-12-24）；旧记录缺键 ⇒ `null` 不摆 */
  zClamp?: ReportZClampFacts | null
  /** 校准档表来源事实（`detail.calibrationTable`，2026-12-24）；旧记录缺键 ⇒ `null` 不摆 */
  calibrationTable?: ReportCalibrationTableFacts | null
  /**
   * **当时真实跑过的校准空驶描线**（2026-12-25）：每条 `[x1, y1, x2, y2]`（机器坐标 mm），
   * 后端从归档的处理后 `<基名>.gcode` 现提（校准块是无 E 的 G1 空驶，不进 `modelMap`）。
   * 只有校准件那一趟有 ⇒ 别的记录 `null`，图上不摆这一层。
   */
  calibrationStrokes?: [number, number, number, number][] | null
  /**
   * 上一次后处理（同一份预设）的笔偏移 X/Y/Z（2026-12-24）。
   * 仅当紧邻的上一次记录用同一预设时后端才给；换了预设或没有上一条 ⇒ `null`。
   */
  previousOffsets?: ReportOffsets | null
  /**
   * **参数快照**（2026-10-21，`_meta.json` 的 `detail.snapshot`）。
   *
   * 切片那一刻的两份原文：预设 TOML 里读到的全量参数 + IR 终态。
   * 旧记录、失败 / 取消记录都没有这一格 ⇒ `null` ⇒ 整组不摆（不编）。
   */
  snapshot?: ReportSnapshot | null
  pipeline: ReportPipelineStep[]
  /** 进度事件间隔 / 长等待摘要（旧记录没有 ⇒ null） */
  progressTiming?: ReportProgressTiming | null
  /**
   * **碰撞那一趟的事实**（2026-10-18，`_meta.json` 顶层 `collision`）。
   *
   * 只有 `E_GCODE_COLLISION_001` 那一趟会写：撞在哪、建议往哪挪多少、画俯视图的几何。
   * 别的记录（含成功记录与旧记录）一律 `null` ⇒ 报告页那两块整组不摆。
   */
  collision: ReportCollision | null
  /**
   * **模型俯视几何**（2026-10-27，`_meta.json` 顶层 `modelMap`）。
   *
   * 报告页擦料塔那一栏的俯视图拿它画"模型在板上占哪一块" —— 与碰撞那一屏同一份
   * `CollisionMap`、同一套几何（内核 `model_map_facts` 一个出口算出来）。
   *
   * 为什么单独一格：成功那趟 `collision` 恒为 `null`（撞了走不到成功出口），而要看
   * 的恰恰是成功那趟。旧记录 / 那趟扫不出模型点 ⇒ `null` ⇒ 图只画塔。
   */
  modelMap?: ReportModelMap | null
  /**
   * **越界那一趟的俯视几何**（2026-11-19，`_meta.json` 顶层 `boundary`）。
   * 每块模型一条轮廓 + 建议位移，报告页据此把越界那块标红并画箭头。
   *
   * 只有 `E_GCODE_BOUNDARY_00x` 会写：`limit` 是判据用的允许范围（与消息里那句
   * 「允许范围」同一份），`model` 是模型（**含笔偏移**）的包围盒。报告页据此把
   * 凸出 `limit` 的那一块标红 —— 与 `modelMap` 的区别是它**不裁掉**越界点。
   * 旧记录 / 别的失败一律 `null` ⇒ 不摆那张图。
   */
  boundary?: ReportBoundary | null
  /**
   * **挪塔记录**（2026-10-18，`_meta.json` 顶层 `relocation`）。
   *
   * 走到了"自动挪塔 / 自己挪模型"那一问才有；别的记录与旧记录一律 `null` ⇒ 整块不摆。
   * 与 `collision` 同一套判空口径（`!= null`）。
   */
  relocation?: RelocationRecord | null
  /** **无稀疏层擦料塔记录**（`_meta.json` 顶层 `noSparseTower`）；关着 / 旧记录 = `null` */
  noSparseTower?: CompactTowerRecord | null
  /** **统一擦料塔事务记录**（`_meta.json` 顶层 `towerTxn`） */
  towerTxn?: TowerTxnRecord | null
  /**
   * 这一趟的警告，**已经按现在这套语言说好**（2026-11-09）。
   *
   * 记录里存的是键 + 参数（`warningRefs`），读口按打开时的语言重说 —— 切了语言
   * 再翻旧记录，这里跟着换；老记录只有当年那句，认得出表里哪一条就重说，
   * 认不出就原样摆。界面直接摆，不要再自己拼。
   */
  warnings: string[]
  /** 调用现场（exe + argv）—— 排查「用的哪份预设跑的」看它 */
  invocation: { exe?: string; args?: string[] } | null
  presetPath: string | null
  gcodePath: string | null
}

/**
 * 导出三件套里一份的**机器名**。
 *
 * 中文说明（「原始文件（改动前的备份）」那三句）住界面这一侧 —— 后端不写界面的话，
 * 与 `ErrorCode` 那条纪律同一条。
 */
export type ReportExportKind = 'original' | 'processed' | 'meta' | 'kernelSrc' | 'diag'

/**
 * 「文件与校验」三行里**哪一行**（[`MkpApi.revealReportPath`] 的 `role`）。
 *
 * 与导出三件套是两套说法：这里说的是记录里那三格路径（输入 / 输出 / 预设）。
 */
export type ReportFilePathRole = 'input' | 'output' | 'preset'

/** 导出计划里的一份文件（要落到用户目录里的那一份） */
export interface ReportExportFile {
  kind: ReportExportKind
  /** 落地时的文件名（`<基名>_original.gcode` 这种，**完整不省略** —— 框里要照实显示） */
  name: string
  /**
   * **归档里那一份的绝对路径**（`<数据根>/gcode_history/<日>/<id>_original.gcode`）。
   *
   * 信息页拿它显示 / 复制 / 交给「在访达中显示」；**只读** —— 定位那条命令收的是
   * `id + kind`，路径永远由后端自己算（同「打开位置」那条纪律）。
   *
   * 这一份**不在盘上**时也照给（那正是它本该在的位置）—— 那一行虽然灰着，
   * 路径仍然可以复制、可以定位到"它本该在这儿"。
   */
  path: string
  /**
   * 这一份**真在盘上**吗。
   *
   * 2026-11-04 起计划**恒报三份**：处理失败的那一次没有「处理后的文件」，
   * 那一行照样出现、`exists=false` —— 界面把它灰掉划线（作者：「第三个也显示出来
   * 然后灰色划线意思没有这个文件」），底下那句"归档里没有…"因此可以省掉。
   */
  exists: boolean
}

/**
 * 「导出执行报告」的计划：三件套叫什么、默认落到哪、哪几份真在盘上。
 *
 * 界面拿它画那个导出框（逐行文件名 + 路径胶囊），确认时才真写盘
 * （[`MkpApi.exportReportArchive`]）—— 两侧的基名由 Rust 侧同一个纯函数算，不会漂。
 */
export interface ReportExportPlan {
  /** 基名：`<模型名 或 归档自己的名字>_<切片时刻>`（`帕姆_20261011142431`） */
  base: string
  /**
   * 默认落点的**父目录**（`<桌面>/MKP-导出报告`；2026-11-04 由 `<用户根>/exports` 改判，
   * 桌面问不到时才退回老地方）。界面显示时自己拼上 `<基名>/`，
   * 导出时交回去的也是这个父目录 —— 两处口径一致。
   */
  defaultDir: string
  /**
   * **恒为三份**（顺序固定：原始 / 处理后 / 元数据）。
   *
   * 缺的那一份也在里面（`exists=false`）：界面把那行灰掉划线，
   * 而不是整行消失、再在底下补一句话解释少了什么。
   */
  files: ReportExportFile[]
}


/**
 * 一个参数的值从哪来。
 *
 * `base` = 机型的基础配方（改它，这台机型的全部版本都会变）
 * `variant` = 这个版本自己盖过的值（只影响这一个版本）
 */
export type ParamOrigin = 'base' | 'variant'

/** 参数怎么显示、怎么改，全部由后端下发 —— 界面不写死任何键名与分组 */
export interface RecipeParam {
  /** 参数注册表里的稳定标识。TOML 路径会随分段调整而变，这个不会 */
  key: string
  /**
   * 这个参数在 MKP 预设 TOML 里对应的**字段名**（`offset_x` / `speed_limit`…）。
   *
   * 与 `ParamMeta.tomlKey` 同值同源（`ParamDef.toml_key`）—— 两条通道都带着它，是因为
   * 用的地方不同：参数页拿这一份改值（字段级 patch 要它）。**一一对应**一个 TOML 字段
   * （2026-10-02 起 `offset = { x, y, z }` 已拆成 `offset_x/y/z`，不再有共享 tomlKey 的形状）。
   */
  tomlKey: string
  label: string
  /** 英文显示名（2026-10-26 双语注册表）。缺省 = 回落 `label` */
  labelEn?: string
  /** 日 / 繁中显示名（2026-10-31 四册）。缺省 = 回落中文 */
  labelJa?: string
  labelTw?: string
  /** 一句话说明，鼠标悬停时显示。注册表本来就有这份数据 */
  desc: string
  /** 英文说明。缺省 = 回落 `desc` */
  descEn?: string
  /** 日 / 繁中说明。缺省 = 回落中文 */
  descJa?: string
  descTw?: string
  /** 分组名，来自注册表的 section —— 界面不自己造分类 */
  group: string
  /** 英文分组名。缺省 = 回落 `group` */
  groupEn?: string
  unit?: string
  control: 'number' | 'switch' | 'choice' | 'text'
  /**
   * control === 'choice' 时的可选项。
   *
   * `deprecated`（选项级弃用，2026-10-02）：上游把某一档标成「正在退场」。**不是**字段级弃用
   * —— 参数本身还是活的，只是这一个取值不许再被写成新值（老文件里存着的照旧读得到、能还原）。
   * 客户端把它映射到共用的 `FieldOption.deprecated`（划线），不自己造第二个弃用信号。
   */
  choices?: {
    value: string
    label: string
    /** 英文显示名。缺省 = 回落 `label` */
    labelEn?: string
    /** 日 / 繁中显示名（缺省 = 回落中文） */
    labelJa?: string
    labelTw?: string
    deprecated?: boolean
    /** 只在这些机型上弃用（与 `deprecated` 叠加） */
    deprecatedMachines?: string[]
  }[]
  min?: number
  max?: number
  step?: number
  /** 当前值。**一律字符串** —— 单位换算与小数位数不该由界面再做一遍 */
  value: string
  origin: ParamOrigin
  /**
   * 字段级弃用（2026-10-02）：该字段已退出正常编辑 / 产物生成，但**仍属于已知参数**，
   * 所以参数页继续展示它的历史状态。
   *
   * 显示 ≠ 可编辑 ≠ 会进入新产物 —— 参数定义存在 / 参数页显示 / 用户编辑禁止 /
   * 新 TOML 不生成。客户端靠 `ParamMeta.deprecated` 判（定义通道那边带），这一栏是
   * 配方通道的镜像：`getMachineParams` 照旧**排除**弃用字段，所以这里正常恒为 undefined。
   */
  deprecated?: boolean
}

/** 一台机型的一个版本（标准版 / 快拆版 / lite 版…） */
export interface MachineVersion {
  /** 'STANDARD' | 'FAST' | 'FASTV3.3' | 'LITE'，不是每台机型都有三档 */
  id: string
  /** 给人看的名字，'标准版' / '快拆版260628' */
  name: string
  /** 英文显示名（2026-10-27 双语数据）。空 = 回落 `name` */
  nameEn?: string | null
  /** 繁體显示名。空 = 回落 `name` */
  nameTw?: string | null
  /** 日文显示名。空 = 回落 `name` */
  nameJa?: string | null
  /** 角标，'推荐' / '热门' / '最新'；没有就不显示 */
  tag?: string
  /** 英文角标。空 = 回落 `tag` */
  tagEn?: string | null
  /** 繁體角标。空 = 回落 `tag` */
  tagTw?: string | null
  /** 日文角标。空 = 回落 `tag` */
  tagJa?: string | null
  description?: string
  /** 英文说明。空 = 回落 `description` */
  descriptionEn?: string | null
  /** 繁體说明。空 = 回落 `description` */
  descriptionTw?: string | null
  /** 日文说明。空 = 回落 `description` */
  descriptionJa?: string | null
  /** **模型地址**（http(s) URL）。客户端详情卡描述区显示为蓝色可点链接 */
  descriptionUrl?: string | null
  /** **描述图片**（资产库 assetId 列表）。空 = 没配图 */
  descriptionImages?: string[]
  /**
   * **备注**（2026-10-07）：客户端预设列表的**副标题**用它 —— 不再显示
   * 「下载区 mkp · 路径」那种位置文案。可空（工作台可以不写；没写副标题就空着）。
   *
   * 两条消费链**互不干扰**（2026-10-07 三轮定案）：
   *   云端表  直接显示这一句（客户端只读，不叠加任何本地改动）；
   *   本地表  用户在**备注覆盖账**（`MkpApi.getPresetRemarks`）里改过的优先
   *           （「更新不覆盖，除非他删了重新下载」），没有覆盖才用它。
   */
  remark?: string | null
  /**
   * 这个版本用哪一套 bundle。**空字符串 = 这个版本还没配**（上游的 A2L 就是这样），
   * 不是出错 —— 界面该显示「未配置」。非空时保证 bundle 一定存在（后端启动时校验过）。
   */
  bundle: string
  /**
   * **这一版专属的外观图**（**资产 id**，不是文件名）：去 `RuntimeCatalog.assets` 里按 id 查
   * `path`。**空字符串 = 回落机型图**（`Machine.image`）—— 不是"这一版没图"。
   *
   * 图位分层（作者 2026-10-03）：品牌图 → 机型图 → 版本图，版本缺则回落机型。
   * 「标准版」与「快拆版」是同一台机器下两个独立的版本实体，各自有各自的图。
   */
  image: string
}

export interface BedSize {
  width: number
  depth: number
}

export interface MovementRange {
  minX: number
  maxX: number
  minY: number
  maxY: number
  maxZ: number
}

/** 可涂胶范围 + 擦料点的 X 坐标 */
export interface GlueArea {
  glueMinX: number
  glueMaxX: number
  glueMinY: number
  glueMaxY: number
  wipeX: number
}

/** 校准时笔尖要走的那几个点 */
export interface CalibrationPoints {
  lShapeBaseX: number
  lShapeBaseY: number
  xLineX: number
  xLineY: number
  xLineYEnd: number
  yLineX: number
  yLineXEnd: number
  yLineY: number
  zStartX: number
  zStartY: number
}

export interface MachineFlags {
  /** G-code 里用来认机型的那行注释 */
  gcodeMarker: string
  hasSecondFan: boolean
}

/**
 * 机型尺寸。挂在机型上而不是版本上 —— 换快拆件不会改床身尺寸。
 *
 * 上游这里是 `map[string]any`，叶子字段连名字都不保证；这边逐个定死，
 * 少一个字段就编译不过，省得界面上出现 `undefined mm`。
 */
export interface MachineDimensions {
  bedSize: BedSize
  movementRange: MovementRange
  glueArea: GlueArea
  calibration: CalibrationPoints
  /** 边缘留白，mm */
  edgeZone: number
  flags: MachineFlags
}

export interface ZonePoint {
  x: number
  y: number
}

/** 禁区多边形。按需配置，不是每台机型都有 */
export interface ForbiddenZone {
  points: ZonePoint[]
}

/**
 * 可打印区在板轮廓坐标里的位置（mm）。**归 `Plate` 所有**。
 *
 * 机型 `MachineDimensions.bedSize` 是涂胶 / 运动口径（A1 记的是 260×255），
 * 真可打印区是这里（256×256）。塔地图必须活在可打印区里。
 */
export interface PlateFrame {
  x: number
  y: number
  w: number
  h: number
}

/**
 * 一块打印板（2026-10-02）。**独立于机型的实体**：机型只引用 id（`plateIds`），
 * 几何住在这里，随 catalog 的 `plates` 域下发（`RuntimeCatalog.plates`）。
 *
 * 坐标是板件自身的毫米：原点在板的**后缘左角**（y 向下指前缘）。`path` 含卡舌与把手，
 * 孔洞子路径靠 evenodd 镂空；`bodyPath` 是不含卡舌 / 把手的板身。
 */
export interface Plate {
  /** 稳定主键（`single-latch-256` / `dual-latch-180`）。机型的 `plateIds` 指向它 */
  id: string
  /** 给人看的名字（`单卡舌 256`） */
  name: string
  /** 板件外轮廓宽（viewBox 宽） */
  w: number
  /** 板件外轮廓深（viewBox 高） */
  d: number
  frame: PlateFrame
  /** 板身路径（不含卡舌 / 把手） */
  bodyPath: string
  /** 完整外轮廓（含卡舌 / 把手） */
  path: string
}

export interface Machine {
  /** 'A1' / 'A1_MINI' / 'P1S'…，规范形 `^[A-Z][A-Z0-9_]*$` */
  id: string
  /** 给人看的名字，'A1 mini' */
  display: string
  /** 品牌显示名，'拓竹 (Bambu Lab)' */
  brand: string
  /**
   * **资产 id**（不是文件名，也不是路径）：整机图。去 `RuntimeCatalog.assets` 里按 id 查
   * `path`，拼 `/assets/<path>` —— 客户端不再认识 `a1.webp` 这种具体文件（2026-10-03 第二刀）。
   * 空串 = 这台机型没有图（界面回落品牌 logo）
   */
  image: string
  /**
   * **第二个图位**：装了快拆件那张外观图（今天只有 A1 mini 有）。
   * 客户端在**选到版本这一级**显示它；空串/查不到则回落 `image`。
   * 这条关系 2026-10-03 之前只活在 `heroArt.ts` 的硬编码表里 —— 现在住机型文件
   */
  imageVariant: string
  icon: string
  /** 别名，用来认 G-code 里写的机型名（'A1MINI' / 'A1MC'…） */
  aliases: string[]
  /**
   * 这台机型能用的打印板 id（去 `RuntimeCatalog.plates` 里按 id 查板）。
   * 空数组 = 没有板规格（塔地图那一层不出）。**机型只持引用，不持几何**
   */
  plateIds: string[]
  /** 默认用哪一块板（塔地图按它选）；`null` = 没指定 */
  defaultPlateId: string | null
  versions: MachineVersion[]
  /**
   * `null` = **这台机型还没配尺寸**（上游的 A2L）。
   * 不给空对象也不给 0 —— 那会让「没配」和「配成 0」长得一样。
   */
  dimensions: MachineDimensions | null
  /** 没有禁区就是空数组。目前只有 P1S / P2S / X1C 有 */
  forbiddenZones: ForbiddenZone[]
}

export type FileKind = 'mkp_preset' | 'bbs_profile' | 'orca_profile'

/** 一个要下载/应用的具体文件 */
export interface FileRef {
  kind: FileKind
  /** 界面上显示的文件名 */
  fileName: string
  /**
   * 文件落点 = **`catalog.path`**（唯一路径语义，2026-10-04）：
   * MKP 预设是 `dist/mkp/presets/A1-fastv3.3.toml`、切片器配置是 `assets/bbs/…`，
   * **同一串既是云端取哪、也是客户端放哪**。前端只把它当标识 / 去重键用，
   * 不拿它拼本机路径、也不拿它拼 URL。
   */
  path: string
  /**
   * `mkp_preset` 那一支带**真值**（运行时 catalog 的文件条目对交付产物真字节算的，
   * 下载校验拿它当期望值）；切片器那两支仍是 undefined —— 资产本体的登记与
   * 下载要等交付管道接管（总纲欠账 #3），没有就显示「未知」。
   */
  size?: number
  sha256?: string
}

/** 「这个版本要哪些文件」的答案 */
export interface VersionFiles {
  files: FileRef[]
  /** true = 该有的文件没配齐。界面要说「未配置」，不是「0 个文件」 */
  incomplete: boolean
  /** 没配齐的具体原因，一条一句，可直接显示 */
  missing: string[]
}

/**
 * 本机文件的现状。**和机型清单分开给** ——
 * 清单是静态的，状态会随下载变；混成一个字段会逼着每次下载完都重拉整张表。
 *
 * 四档的区别（B03 起改了字面量，见下）：
 *
 *   `unavailable`  后端就没配这个版本的文件（A2L）。**不是本机的问题**
 *   `missing`      配了，本地还没有
 *   `ready`        本地文件齐了，还没应用到切片器/配置
 *   `applied`      已经应用生效
 *
 * B03 的改动只有两处：`unconfigured` 改名成 `unavailable`（「没配」是后端侧的事实，
 * 用 un-configured 容易被读成「用户没配置」），`partial` 换成 `applied`。
 * `partial`（本地有一半文件）这一档在假后端里从来没被返回过，也没有任何页面判过它 ——
 * 留着只是给人一个可以编假进度的口子。反过来「下好了」与「应用了」是真的两件事，
 * 那一档缺了才会逼界面自己猜。
 */
export type FilesState = 'unavailable' | 'missing' | 'ready' | 'applied'

export interface ParamSection {
  /** `space_offset` / `disk_action` …，与 param 的 layout.sectionId 对应 */
  id: string
  /** 中文名，'空间偏移' / '圆盘动作控制'。这个名字只在注册表里有，布局表那边没有 */
  label: string
  /** 英文名（空 = 回落 `label`） */
  labelEn?: string
  /** 日 / 繁中名（空 = 回落中文） */
  labelJa?: string
  labelTw?: string
  desc?: string
  /** 英文说明（空 = 回落 `desc`） */
  descEn?: string
  /** 日 / 繁中说明（空 = 回落中文） */
  descJa?: string
  descTw?: string
  /** 这一组里有几条。**已按 machineFilter 与废弃过滤**，所以是这台机型真实看得到的条数 */
  count: number
}

export interface ParamTab {
  /** 'offset' | 'wiping' | 'fan' | 'glue' | 'gcode' | 'advanced' */
  id: string
  /** '偏移' | '擦料' | '风扇' | '涂胶' | '切换' | '更多' */
  label: string
  /** 英文名（空 = 回落 `label`） */
  labelEn?: string
  /** 日 / 繁中名（空 = 回落中文） */
  labelJa?: string
  labelTw?: string
  /** 这个分类下有几条（= 各 section 的 count 之和） */
  count: number
  sections: ParamSection[]
}

/** 数值零的含义。只用于显示与登记，不改处理逻辑；未登记为 `Unknown`。 */
export type ZeroSemantics =
  | 'Disabled'
  | 'LiteralZero'
  | 'NoEffect'
  | 'Invalid'
  | 'Auto'
  | 'Unset'
  | 'NotApplicable'
  | 'Unknown'

/**
 * 一个参数的全部元信息 —— 键名、作用域、约束、布局、可见性条件。
 *
 * `RecipeParam` 给的是「怎么显示、值是多少」，这里给的是「它到底是什么」。
 * 工作台的编辑抽屉和矩阵列头要这些，普通参数页不需要，所以分开拉。
 */
export interface ParamMeta {
  key: string
  /** TOML 里的键名 */
  tomlKey: string
  jsonKey: string
  /** 后端配置结构里的字段名 */
  configKey: string
  /** TOML 节名（`toolhead` / `wiping`），与 sectionId 不是一回事 */
  section: string
  /** 布局分组 id */
  sectionId: string
  /** 组内顺序。可以是小数 */
  order: number
  scope: 'universal' | 'machine_specific'
  variantMode?: 'shared' | 'per_variant'
  valueType: 'float' | 'int' | 'bool' | 'string'
  /** 'number' | 'switch' | 'segmented' | 'select' | 'gcode' —— 一共只有这五种 */
  uiComponent: string
  unit?: string
  /** 写进 TOML 的行尾注释 */
  tomlComment?: string
  /**
   * 值为 0 时读作「自动」（2026-11-13）。只对「0 有专门含义」的字段出现，
   * 没标的字段不给这一格（不是 false，是 undefined）。
   */
  zeroMeansAuto?: boolean
  /**
   * 那个「自动」到底是多少（2026-11-13）：跟着 `from` 这条参数的当前值算。
   * 缺这一格 = 只说得清"是自动"，说不清数（界面就只写「自动」）。
   */
  autoValue?: { from: string; abs?: boolean; offset?: number }
  /** 零值语义：登记现状，界面照它显示，不据此改处理逻辑 */
  zeroSemantics?: ZeroSemantics
  mergeGroup?: string
  pinned?: boolean
  deprecated?: boolean
  /** 只在这些机型上弃用（与 `deprecated` 叠加）；不限机型时不给这个字段 */
  deprecatedMachines?: string[]
  /** 只对这些机型生效。上游是逗号字符串，这里已拆成数组；不限机型时不给这个字段 */
  machineFilter?: string[]
  /**
   * 可见性条件。**判断放前端** —— 它依赖当前草稿值，是交互态不是数据。
   * 只有一层，但被指向的字段自己也可能有条件，所以要顺着 key 往上递归。
   */
  showWhen?: { key: string; op: 'eq' | 'neq' | 'gt'; value: string }
}

/** 一处「机型:版本」。倒查结果里到处要用它，所以单独一个名字 */
export interface VersionRef {
  machine: string
  version: string
}

/** 预设仓库里的一个文件 */
export interface PresetFileInfo {
  /** asset id，等宽显示 */
  id: string
  fileName: string
  /** 相对预设仓库根 */
  path: string
  kind: FileKind
  /** 'process' 之类；mkp_preset 为空 */
  category: string
  machineIds: string[]
  /** 只有 bbs_profile 有 —— MKP 的 .toml 是涂胶预设，本来就没有喷嘴层高这回事 */
  nozzle?: string
  layerHeight?: string
  /** 被哪些 bundle 装着 */
  inBundles: string[]
  /** 被哪些「机型:版本」当作 MKP 预设 */
  usedByVersions: VersionRef[]
  /**
   * 这个文件的**交付身份**。只有两种，没有第三种：
   *
   *   `default`   默认交付 —— 你为某个版本钦定的**最终资源**。用户点下载，后台自动下好。
   *   `optional`  可选 —— 仓库里有、你没放进默认集。**在用户端的预设列表里看得到，用户自己手动下。**
   *
   * 判据不变（有没有被任何 bundle 装着、有没有被任何版本当 MKP 预设），换的是说法：
   * 「没进默认集」是一个正常状态，不是「孤儿」也不是错误 —— 实测 4 个（全是 0.2mm 的
   * 工艺 profile）。所以它不带警示色、不进 `checkResources()` 的问题清单，
   * 但要在界面上显式可见（能筛、能看见数量），否则可选与默认就分不出来了。
   */
  delivery: 'default' | 'optional'
  /**
   * 文件大小，**已经格式化好的字符串**（`4.2 KB`）。
   *
   * 为什么叫 `sizeText` 而不是 `size`：`FileRef.size` 是 `number`（字节），而这一层给的是
   * 一个可直接显示的串。同名不同类型会让 `PresetFileInfo` 不再结构兼容 `Pick<FileRef, 'size'>`，
   * 实测直接把 A32 与 A34 两稿编译弄坏了 —— 冻结的稿不能因为新字段报错。
   *
   * **两种来源，用 `statFrom` 分开**（T16）：
   *
   *   `'file'`  bbs 这一档：真仓里那份文件的**真值**（`data/bbs_files.json` 的字节数与
   *            上游 manifest 记的更新时间，由 `scripts/sync-bbs-presets.mjs` 核对过 sha256）
   *   `'demo'`  其余：假后端按 `path` 稳定推出来的**演示值** —— 但同一个文件每次刷新都一样，
   *            不是随机数。真后端要 `stat`（上游 `assets_index.json` 里 `size` 全是 0）
   *
   * 为什么不干脆不给演示值：整个界面还有一半是演示数据，列表上少了「大小」会让版面看起来没做完。
   * 但**前端一行都不许自己编** —— 编在假后端，真后端接上时换掉的是一个函数，不是一堆界面代码。
   */
  sizeText?: string
  /** 修改时间（`09-14` / ISO）。同上，两种来源见 `statFrom` */
  modifiedText?: string
  /**
   * 上面那两格是哪来的。**缺省 = 不在这一档里**（自己的文件本来就没有这两个字段）。
   *
   * 这个记号的存在理由是「界面上不许说错话」：真值那两格的 tooltip 要说「来自仓库里那个
   * 真文件」，演示值那两格照旧说「演示数据」。混在一列里靠猜是不行的。
   */
  statFrom?: 'file' | 'demo'
}

/**
 * **用户自己的一份文件**（用户线）。
 *
 * 与 `PresetFileInfo`（云端文件）是两种东西，不要混 —— 这是总纲 §1③「预设 TOML 的一生」
 * 在类型上的体现：
 *
 * ```text
 * 云端线                               用户线
 *   云端 → mkp/ → archive/              presets-local/（另存出来的那一份）
 *   有 SHA、属于版本、不可变            云端没有它：没有 SHA、不属于任何版本、不参与套餐
 * ```
 *
 * 用户那份**从云端另存出来之后与云端脱钩**，可以自由改，**永远不回写云端原件**；
 * 反过来云端换版本也不会动它。
 *
 * **形状就是盘上的事实**：路径 / 文件名 / 大小 / 改动时刻 / 认得出的类别。
 * 没有「用户自己标的适用机型」这种字段 —— 今天没有任何地方能让用户去标它，
 * 留一个永远空的字段就是在编形状（需要它的那一步再加）。
 */
/**
 * 用户自己那份**来源版本**与云端当前版的关系（第七层）。
 *
 * # 三个问题，各答各的（2026-10-28 重写）
 *
 * 旧版把三件事揉在一个判定里，最后只能靠「`# release_time`（配方写作日期）」比
 * 「`publishedAt`（发布时刻）」定方向 —— 两个不同性质的数一比，云端永远"更新"，
 * 于是**每份文件都挂「有新版」**。现在拆开：
 *
 * | 问题 | 谁来答 |
 * |---|---|
 * | 是不是同一条发布线 | `catalogId`（`sourceCatalog` vs `cloudCatalog`） |
 * | 发布有没有往前走 | `publishTag`（`sourceTag` vs `cloudTag`） |
 * | 这一份内容一不一样 | 文件 SHA-256 |
 *
 * 判定唯一出口是 Rust 侧 `runtime::local::based_on`，前端不重算。
 *
 * - `current`：同一条线、同一号、字节也一样
 * - `outdated`：同一条线、云端序号更大、**这一份字节变了** ⇒ 唯一给「更新」的一档
 * - `unchanged`：同一条线、云端序号更大，但**这一份字节没变** ⇒ 不给按钮
 * - `newer`：同一条线，但**云端序号更小**（镜像落后）⇒ 只显示「云端较旧」
 * - `elsewhere`：**不是同一条发布线**（另一条线 / 另一个目录）
 * - `unverified`：**说不清版本关系**（老副本缺发布线 / 老目录没身份 / 来源不在目录里）
 * - `inconsistent`：**目录自相矛盾**（同一条线同一个号，字节却变了）⇒ 报异常，不更新
 */
export type BasedOn =
  /** 用户改过机型 / 版本：**永久脱离云端**，改回原值也不恢复比较 */
  | 'own_attribution'
  | 'current'
  | 'outdated'
  | 'newer'
  | 'elsewhere'
  | 'unchanged'
  | 'unverified'
  | 'inconsistent'

/**
 * 「来源版本」这个结论**摆事实**用的那几格（全可空）。
 *
 * 每一格都只有一个数据来源（2026-11-04 定的维护规则：**界面上的时间 / 来源 / 版本
 * 身份，都必须能指出唯一来源，并有测试证明它不会被相邻概念替代**）。
 *
 * 界面只负责把这几行原样摆出来 —— 判定全在 Rust 侧（`runtime::local::based_on`），
 * 前端不再自己拼第二套判据。
 */
export interface BasedOnFacts {
  /** 这份本地文件怎么来的：`download` / `copy` / `import` / `unknown`。没记录 ⇒ `null` */
  sourceKind: 'download' | 'copy' | 'import' | 'unknown' | null
  /**
   * 来源是哪个源（`github#owner/repo@ref`）。
   * 唯一来源：文件尾部 `[mkp_source]` 记录里的 `platform` / `repo` / `branch`。
   * 没记录 ⇒ `null`（界面主信息显示「未知」，不编）。
   */
  sourceRef: string | null
  /**
   * 来源的配方版本标记（`# release_time` 那一行的原样值）。
   * **只做展示**：那是配方自己写下的时间，不是发布顺序，**更不是「云端发布时刻」**。
   */
  sourceRelease: string | null
  /**
   * ★ **来源版本时间**：这份对应的那个云端版本**实际发布**的时刻。
   *
   * 唯一来源 = 文件尾部来源记录里履历最后一条的 `at`（接受 / 下载那一刻写入）。
   * 没有记录 ⇒ `null` → 界面写「未知」，**绝不拿写盘记录 `generated_at` 或 mtime 顶**。
   */
  sourceVersionAt: string | null
  /** 来源那一版云端原文 SHA-256（不是本地文件此刻的字节） */
  sourceSha256: string | null
  /** **下载那一刻**云端原文的摘要（记录里的 `origin.sha256`）；没更新过时与 `sourceSha256` 相同 */
  downloadSha256: string | null
  /** 当前生效的源身份 */
  cloudSource: string | null
  /**
   * 当前云端有效资产 Tag 的发布时刻；没有 Tag 记录就是 `null`。
   * **只在判定为「有新版本」时**才显示 —— 它不属于"你手上这份"。
   */
  cloudPublishedAt: string | null
  /** 当前云端这一份的原文摘要（目录登记值）—— 「更多」里与本地对照 */
  cloudSha256: string | null
  /**
   * 来源记录里那条发布线（`catalogId`）。
   * **只在技术详情的「溯源记录」里出现** —— 它不是用户要看的主信息。没记录 ⇒ `null`
   */
  sourceCatalog: string | null
  /** 来源记录里那条线的第几号（内部账本，不显示）。没记录 ⇒ `null` */
  sourceTag: number | null
  /** 来源记录的资产版本（如 `0.19.1.8`）—— 界面显示用它 */
  sourceReleaseVersion: string | null
  /** 发布身份类型：mkp-formal / mkp-dev / mkp-test / slicer-formal / slicer-test */
  identityKind: string | null
  /** 开发快照身份 `dev-rev-<SHA>`；短 SHA 只用于展示 */
  devRev: string | null
  /** 资产 Tag 发布时间；开发快照没有发布时间 ⇒ null */
  publishedAt: string | null
  /** 旧摘要身份可重绑到当前完整 SHA ⇒ true */
  needsDevIdentityRebind: boolean
  /** 当前目录的发布线（`catalogId`）。老目录 / 随包旧版 ⇒ `null` */
  cloudCatalog: string | null
  /** 当前目录是那条线的第几号（`publishTag`） */
  cloudTag: number | null
  /**
   * `unverified` 时为什么说不清：`no_source_record` / `no_dev_identity` /
   * `no_catalog_in_record` / `no_release_tag` / `catalog_without_identity` /
   * `not_in_catalog` / `no_sha` / `no_source_identity`。
   * 其余档位是 `null`。
   */
  unverifiedReason: UnverifiedReason | null
}

/** 说不清的原因（跨 IPC 的稳定词；界面翻成人话，不自己判） */
export type UnverifiedReason =
  | 'no_source_record'
  | 'no_dev_identity'
  | 'no_catalog_in_record'
  | 'no_release_tag'
  | 'catalog_without_identity'
  | 'not_in_catalog'
  | 'no_sha'
  | 'no_source_identity'

/**
 * 用户文件的**文件级**状态（第九层）：`ok` = 能读 + 是 UTF-8 + TOML 语法能解析；
 * `unreadable` = 读不出来（编码 / TOML 语法 / 指向用户根之外）。
 *
 * **它不回答"是不是一份合法 MKP Preset"**（有哪些字段、参数类型对不对 —— 那是 Preset 语义，
 * 客户端不复制那份 schema）；外部修改过但仍是能读的 TOML ⇒ 照常 `ok`，**不因 SHA 报警**。
 */
export type LocalState = 'ok' | 'unreadable'

/** 下载那一刻该预设版本的兼容约束快照（判兼容只认它，不拿当前规则替代）。 */
export interface PresetCompatSnapshot {
  /** 范围与签名从哪来：发布自带（release）还是退回目录规则（catalogRule） */
  declaredFrom: 'catalogRule' | 'release'
  /** 整块声明的规范化摘要；判断两份声明是不是同一份 */
  contractHash: string
  schemaVersion: number | null
  requiredCapabilities: string[]
  /** 闭区间下界 */
  minClient: string | null
  /** 开区间上界 */
  maxClientExclusive: string | null
  targetClientVersions: string[]
  requiredFields: string[]
  signature: string | null
}

/** 兼容判定的一段结论（后端 `compat::judge` 产出）。 */
export interface CompatSegmentVerdict {
  /** `null` = 声明缺这一格，判不了 */
  pass: boolean | null
  reason: 'outOfRange' | 'unsupportedSchema' | 'missingCapability' | 'missingField' | string | null
  missing: string[]
}

/** 用当前客户端能力对冻结快照重判的四段结论 + 合成。 */
export interface CompatVerdict {
  version: CompatSegmentVerdict
  schema: CompatSegmentVerdict
  capability: CompatSegmentVerdict
  field: CompatSegmentVerdict
  /** `true` 兼容 / `false` 不兼容 / `null` 判不了 */
  compatible: boolean | null
}

/** 一份本地预设的溯源视图：版本、下载客户端、下载时间、正文改过没。 */
export interface LocalSituation {
  /** 这份预设是哪一版（`0.0.20.8`） */
  presetVersion: string | null
  /** **下载那一刻**的客户端版本，不是当前版本 */
  clientVersion: string | null
  /** 下载那一刻的构建类型 */
  clientBuildKind: ClientBuildKind | null
  downloadedUnix: number | null
  /** 最近一次下载或更新事务（与最初下载时间分开） */
  lastTransactionKind?: string | null
  lastTransactionAt?: number | null
  lastClientVersion?: string | null
  lastClientBuildKind?: ClientBuildKind | null
  lastTransactionId?: string | null
  firstDownloadedUnix: number | null
  /** 正文与下载时不同 ⇒ true；没有对照摘要 ⇒ null */
  contentModified: boolean | null
  recordId: string | null
  compatibility: PresetCompatSnapshot | null
  /** 用**当前客户端**能力重判的四段结论；旧后端不返回 ⇒ 视为未知 */
  compat?: CompatVerdict | null
  /** 缺哪几格（`clientVersion` / `clientBuildKind` / `downloadTime` /
   *  `downloadRecord` / `presetVersion` / `compatibilitySnapshot`） */
  missing: string[]
}

/** 一次成功的下载或更新事务（`PresetIdentity.transactions`）。 */
export interface PresetTransaction {
  id: string
  /** `download` / `update`（旧账可能含 `switch_source`，历史列表会过滤） */
  kind: string
  at: number
  clientVersion?: string | null
  clientBuildKind?: string | null
  buildFingerprint?: string | null
  path?: string | null
  cloudFile?: string | null
  sourceRef?: string | null
  catalogId?: string | null
  revision?: string | null
  publishedAt?: string | null
  beforeSha256?: string | null
  afterSha256?: string | null
  /** 操作后本地文件字节数（旧事务缺失） */
  afterSize?: number | null
  sourceSha256?: string | null
  beforeReleaseVersion?: string | null
  afterReleaseVersion?: string | null
  beforeReleaseTag?: string | null
  afterReleaseTag?: string | null
  compatibilitySource?: string | null
  compatibilityContractHash?: string | null
  legacyRecordId?: string | null
  legacyKind?: string | null
  partial?: boolean
  /** 逻辑预设键 */
  logicalKey?: string | null
  /** 所属更新线（忽略镜像） */
  track?: PresetTrackKey | null
  /** 原始来源（旧平台记录） */
  originSource?: string | null
  /** 本次实际取字节的数据源 */
  fetchSource?: string | null
  /** 更新时这一版「选择要更新的参数」的持久化快照 */
  updateDetail?: PresetUpdateDetail | null
}

export interface PresetUpdateChoice {
  value: string
  label: string
  labelEn: string
  labelJa: string
  labelTw: string
}

export interface PresetUpdateItem {
  key: string
  label: string
  labelEn: string
  labelJa: string
  labelTw: string
  unit: string | null
  control: string | null
  step: number | null
  choices: PresetUpdateChoice[]
  local: string | null
  cloudOld: string | null
  cloudNew: string | null
  conflict: boolean
  decision: 'adopt' | 'hold' | 'unsettled' | string
  finalValue: string | null
}

export interface PresetUpdateNoteComment {
  key: string
  label: string
  labelEn: string
  labelJa: string
  labelTw: string
  before: string
  after: string
}

export interface PresetUpdateAddedField {
  key: string
  label: string
  labelEn: string
  labelJa: string
  labelTw: string
  value: string | null
}

export interface PresetUpdateNotes {
  comments: PresetUpdateNoteComment[]
  addedFields: PresetUpdateAddedField[]
}

export interface PresetUpdateDetail {
  items: PresetUpdateItem[]
  notes?: PresetUpdateNotes | null
  selectedCount: number
  heldCount: number
  unsettledCount: number
  totalPending: number
  remaining: number
}

export interface PresetCopySnapshot {
  sourceIdentityId?: string | null
  sourceFileName?: string | null
  sourcePath?: string | null
  sourceLogicalKey?: string | null
  sourceBasedOn?: PresetBasedOnRef | null
  sourceUpstream?: PresetUpstreamRef | null
  sourceTrack?: PresetTrackKey | null
  sourceRef?: string | null
  platform?: string | null
  repo?: string | null
  gitRef?: string | null
}

export interface PresetBindingChange {
  from: PresetUpdateBinding
  to: PresetUpdateBinding
  reason?: string | null
  upstream?: PresetUpstreamRef | null
  track?: PresetTrackKey | null
  sourceRef?: string | null
  platform?: string | null
  repo?: string | null
  gitRef?: string | null
}

export interface PresetRebindChange {
  fromBinding: PresetUpdateBinding
  toBinding: PresetUpdateBinding
  fromUpstream?: PresetUpstreamRef | null
  toUpstream?: PresetUpstreamRef | null
  fromTrack?: PresetTrackKey | null
  toTrack?: PresetTrackKey | null
  sourceRef?: string | null
  platform?: string | null
  repo?: string | null
  gitRef?: string | null
}

export interface PresetFileEvent {
  id: string
  /** `copy` / `binding` / `rebind` */
  kind: string
  at: number
  clientVersion?: string | null
  clientBuildKind?: string | null
  buildFingerprint?: string | null
  path?: string | null
  /** 事件发生时本地文件字节数（拿不到为 null） */
  fileSize?: number | null
  copy?: PresetCopySnapshot | null
  binding?: PresetBindingChange | null
  rebind?: PresetRebindChange | null
}

export interface PresetFileHistoryPresetRef {
  identityId?: string | null
  fileName?: string | null
  path?: string | null
  locatable: boolean
}

export interface PresetFileHistorySummary {
  identityId?: string | null
  path?: string | null
  fileName?: string | null
  updateBinding?: PresetUpdateBinding | null
  logicalKey?: string | null
  basedOn?: PresetBasedOnRef | null
  cloneSource?: PresetFileHistoryPresetRef | null
  upstream?: PresetUpstreamRef | null
  track?: PresetTrackKey | null
  sourceRef?: string | null
  platform?: string | null
  repo?: string | null
  gitRef?: string | null
  provenanceKind?: string | null
  /** 身份固定属性记录的来源方式：download / copy / import 等 */
  originKind?: string | null
  /** 当前本地文件字节数 */
  fileSize?: number | null
  obtainedUnix?: number | null
}

export interface PresetFileHistoryEntry {
  entryType: 'transaction' | 'event' | string
  id: string
  kind: string
  at: number
  transaction?: PresetTransaction | null
  event?: PresetFileEvent | null
  copySource?: PresetFileHistoryPresetRef | null
}

export interface PresetFileHistory {
  summary: PresetFileHistorySummary
  entries: PresetFileHistoryEntry[]
}

/** 更新线键：`catalogId + repo + ref`（不含镜像 platform） */
export interface PresetTrackKey {
  catalogId?: string | null
  repo?: string | null
  gitRef?: string | null
}

/** 复制 / 导入的来源谱系 */
export interface PresetBasedOnRef {
  logicalKey?: string | null
  motherIdentityId?: string | null
  motherPath?: string | null
  upstreamAssetKey?: string | null
  upstreamTrack?: string | null
}

/** 上游引用（用于恢复绑定与上游改名重新定位） */
export interface PresetUpstreamRef {
  assetKey?: string | null
  track?: string | null
  platform?: string | null
  repo?: string | null
  gitRef?: string | null
  remotePath?: string | null
  versionKey?: string | null
}

export type PresetUpdateBinding = 'following' | 'paused' | 'detached'

/** 机械更新决策（后端 `runtime::preset_update_policy` 唯一出口） */
export type UpdateDecision = 'normalUpdate' | 'replaceLegacy' | 'cannotLocate'

/** 触发替换处理的原因，按重要程度排序 */
export type UpdateReason =
  | { kind: 'contentIncompatible'; compat: string; detail?: string | null }
  | { kind: 'oldLayout' }
  | { kind: 'incompleteSource' }

/** 普通更新时可安全补齐的管理元数据 */
export type MetadataRepair =
  | 'downloadRecord'
  | 'downloadTime'
  | 'clientVersion'
  | 'clientBuildKind'
  | 'presetVersion'
  | 'compatibilitySnapshot'
  | 'sourceLedgerNote'
  | 'baselineMirror'
  | 'identityAlias'
  | 'logicalKey'
  | 'upstream'
  | 'sourceRecord'

/** 后端统一状态机（`runtime::preset_state`）的状态枚举 */
export type PresetStateStatus =
  | 'notDownloaded'
  | 'current'
  | 'outdated'
  | 'unchanged'
  | 'cloudOlder'
  | 'elsewhere'
  | 'unverified'
  | 'ownAttribution'
  | 'paused'
  | 'detached'
  | 'replaceLegacy'
  | 'cannotLocate'
  | 'inconsistent'

/** 唯一主操作：下载 / 更新 / 重建来源 / 无 */
export type PresetPrimaryAction = 'none' | 'download' | 'update' | 'rebuild'

/**
 * 后端统一派生的预设状态视图。
 * 前端只按它做文案与按钮映射，不再自行拼 basedOn / updateDecision / legacy。
 */
export interface PresetStateView {
  status: PresetStateStatus
  primaryAction: PresetPrimaryAction
  /** 稳定原因码（contentIncompatible / oldLayout / incompleteSource/未确认原因等） */
  reasons: string[]
  versionRelation: BasedOn | null
  localVersion: string | null
  sourceVersion: string | null
  sourceIdentity: string | null
  cloudSource: string | null
  catalogRevision: string | null
  releaseTag: string | null
  releaseVersion: string | null
  unverifiedReason: string | null
  compatibility: string | null
  metadataRepairs: MetadataRepair[]
  legacy: boolean
  cloudFile: string | null
}

export interface LocalPresetFile {
  /** 相对**用户根**的路径（`presets-local/A1-fast.toml`）—— 读正文 / 应用时把它交回来 */
  path: string
  fileName: string
  size: number
  /** 最后改动时刻（UTF **epoch 秒**）。界面自己转人话：默认构建不引时间库 */
  modifiedUnix: number | null
  /**
   * **盘上这份自己的指纹**（整份字节的 SHA-256）—— 详情「本机指纹」读它。
   *
   * 与 `basedOnFacts.sourceSha256`（来源那一版）/ `downloadSha256`（下载那一刻）
   * 不是一回事：下载后改过、另存过，本机这份就与云端那个不同。读不出来 ⇒ `null`。
   */
  sha256: string | null
  /**
   * 文件头 `# generated_at:`：**这份字节什么时候写出来**。
   * 不是发布时间、不是 mtime；缺行 ⇒ `null` → 界面写「未知」，不拿别的时刻顶。
   */
  generatedAt: string | null
  /**
   * 认得出是哪一类就给；**认不出是 `null`**。
   *
   * 后端只认 `.toml`（MKP 预设）—— 切片器那两类都是 `.json`，光看扩展名分不出
   * 是 bbs 还是 orca，所以照实认不出。界面上认不出的那一档**在任何类型档下都列**。
   */
  kind: FileKind | null
  /**
   * 第九层的**文件级**状态（见 [`LocalState`]）。`unreadable` 的界面上说"文件无法读取"，
   * **不许应用 / 编辑**；不是预设候选（认不出是哪一类）时是 `null`
   */
  state: LocalState | null
  /**
   * 用不了时后端给的一句人话原因（可直接显示，比如"TOML 语法不对（第 3 行第 1 列）"）；
   * 能用 / 不适用是 `null`
   */
  stateDetail: string | null
  /** 它基于的云端那一版在不在（见 [`BasedOn`]）。`outdated` 就是"云端换版了，你这份基于旧版" */
  basedOn: BasedOn
  /**
   * 用户改过机型 / 版本 ⇒ **永久脱离云端**：不再比较、改回原值也不复位。
   * 与「复制出来的也跟着云端更新」开关无关。
   */
  ownAttribution: boolean
  /** 原始云端归属（首次认领时定格）；当前归属读 `machineId` / `versionId` */
  sourceMachineId: string | null
  sourceVersionId: string | null
  /**
   * 上面那个结论**摆事实**的那几格（详情面板直接显示，前端不重算）。
   *
   * 全部可空：`null` = 不知道（来源记录源没记账 / 目录没发布时刻），**不编**。
   * 源身份是规范化过的 `平台#仓库@ref`（`github#owner/repo@main`、`custom#host@-`）。
   */
  basedOnFacts: BasedOnFacts
  /** 来源记录里记的来源（`dist/mkp/presets/A1-standard.toml`）。**没有来源记录是 `null`** */
  basedOnLabel: string | null
  /** 建副本那一刻来源文件头的版本号（给人看的）。不知道就是 `null` */
  basedOnRelease: string | null
  /** 来源那份**现在**对应哪台机型 / 哪个版本（认不出留 `null`，界面不猜） */
  basedOnMachineId: string | null
  basedOnVersionId: string | null
  /**
   * **这一份自己的归属**：文件头 `# machine:` / `# variant:` 两行（对着目录
   * 大小写无关归一化到版本 id）。头里没有 / 认不出 ⇒ 回落到来源那份
   * （`basedOnMachineId` / `basedOnVersionId`）。列表的机型 / 版本两列读它。
   *
   * 「改归属」（`setLocalPresetMachineVersion`）改的就是文件头那两行 ——
   * 归属是**文件自己的属性**，随文件走。
   */
  machineId: string | null
  versionId: string | null
  /**
   * 来路：`download`（云端下载）/ `copy`（用户自己另存，母本在 `originPath`）/
   * `import`（外部导入）/ `unknown`（旧账，来路说不清）。
   * 账上没记 ⇒ `null` —— 界面照实说「未知（当时没有记录来源）」，不编。
   */
  provenanceKind: 'download' | 'copy' | 'import' | 'unknown' | null
  /** 拷贝的母本（相对用户根路径）。下载 / 导入 / 没记 ⇒ `null` */
  originPath: string | null
  /**
   * 母本已删除：副本永久独立。`originPath` / `originName` 只留作只读历史，
   * 不再参与挂树、认亲、状态派生与更新跟随。
   */
  originDetached?: boolean
  /** 上面那条路径里的**文件名**（界面直接显示用） */
  originName: string | null
  /** 这份对应的云端目录文件名（认亲用；目录换路径也还认得出） */
  cloudFile: string | null
  /**
   * ★ 「云端发布时刻」：这份对应的资产 Tag **实际发布**的时刻（只说明 Tag 发布，
   * 不代表内容变过）。没有 Tag 记录 ⇒ `null` → 界面写「未知」，
   * **不回落目录 publishedAt / 文件修改时间 / `# release_time`**。
   */
  versionPublishedAt: string | null
  /** 这份文件落进 `presets-local/` 的时刻（epoch 秒）：下载 / 拷贝 / 导入各按各的 */
  obtainedUnix: number | null
  /** 内容身份：发布 + 来源字节；保留过渡显示 / 历史兼容，不再作为稳定身份键 */
  contentId?: string | null
  /** 稳定身份 ID（不随内容哈希变化）；旧文件对账后也会有 */
  identityId?: string | null
  /** 旧键别名（旧 contentId / 旧路径）：读旧置顶 / 备注 / 用量时回退 */
  legacyKeys?: string[]
  /** 自己的逻辑预设键（下载原件 = asset_key；复制 / 导入 = local:<pid>） */
  logicalKey?: string | null
  /** 复制 / 导入的来源谱系 */
  basedOnRef?: PresetBasedOnRef | null
  /** 上游引用（用于恢复绑定与上游改名重新定位） */
  upstream?: PresetUpstreamRef | null
  /** 每实例后端更新绑定：`following` 跟随；`paused` 暂停；`detached` 完全分离 */
  updateBinding?: PresetUpdateBinding
  /** 所属更新线（忽略镜像） */
  track?: PresetTrackKey | null
  /** 后端统一状态机派生的唯一状态视图 */
  presetState?: PresetStateView
  /** 旧布局 / 不完整来源的云端下载原件（不自动迁移；更新走替换流程） */
  legacy?: boolean
  /** `oldLayout` / `incompleteSource` */
  legacyReason?: string | null
  /** 旧版文件相对 baseline 是否有本地修改 */
  legacyModified?: boolean
  /** 机械更新决策：只有 replaceLegacy 才弹「移入回收站并更新」 */
  updateDecision?: UpdateDecision
  /** 触发替换处理的原因（按重要程度排序） */
  updateReasons?: UpdateReason[]
  /** 内容结构探针分类：compatible / unknownKey / missingRequired / typeMismatch /
   *  missingMachine / syntax / unsupportedSchema */
  contentCompat?: string
  /** 可在普通更新时补齐的管理元数据（不触发替换） */
  metadataRepairs?: MetadataRepair[]
  /**
   * 「这份是哪一版、谁下的、改过没」—— 只聚合事实。
   * 旧后端不返回这一格 ⇒ `undefined`，界面按「记录缺失」渲染，不编。
   */
  situation?: LocalSituation
}

/**
 * **编辑中的那一份**（临时文件）。全局唯一 —— 同一时刻只改一份。
 *
 * 它是"临时编辑"这条链的第一步（总纲 §1③）。**两条线**的第一步：
 *
 * ```text
 * 云端线   dist/mkp/presets/A1-fast.toml ──改这份──▶ 临时文件 ──保存──▶ presets-local/A1-fast（已修改）.toml
 * 用户线   presets-local/A1-fast（已修改）.toml ──改这份──▶ 临时文件 ──保存──▶ 写回它自己（第八层）
 * ```
 *
 * 改的永远是**临时文件**（`run/draft-preset.json`，改到一半关掉也还在）；
 * 原件全程一动不动，云端那份只有"云端换版本"能替换它。
 */
export interface PresetDraft {
  /** 改的是哪一条线（交付预设文件 / 我自己那份）—— 保存按钮说什么由它决定 */
  origin: ActiveOrigin
  /** 从哪一份改出来的。云端线是 `mkp/` 里的文件名；用户线是给人看的文件名（落点看 `path`） */
  sourceFileName: string
  /** **用户线**的落点（相对用户根）：保存时写回这里。云端线是 `null`（落点由目录给） */
  path: string | null
  /** 内容身份；老草稿没有 ⇒ 按旧 path 语义 */
  contentId?: string | null
  /** 正文：用户改到哪算哪 */
  text: string
  /** 最后改动时刻（UTC epoch 秒） */
  updatedUnix: number
  /** 这次打开是**接着上次改**（草稿本来就是这一份的），不是新建的 */
  reused: boolean
}

/** 另存完成的结果：用户文件落在哪、多大、是不是盖掉了上一次那份 */
export interface CommittedDraft {
  /** 相对**用户根**的路径（`presets-local/A1-fast（已修改）.toml`） */
  path: string
  fileName: string
  size: number
  /** 盖掉了一份同名的用户文件（第二次保存就是这种） */
  replaced: boolean
}

/*
 * **修改历史账本**（2026-10-17）—— 参数弹窗「修改历史」抽屉的**持久化形态**。
 *
 * 作者口径：「修改历史是类似 git 的保存的那种形式吧，**不要清空，每次重新打开软件
 * 都存在**；所有的 toml 文件都需要存历史修改的，不管是导入的还是什么的」。
 *
 * 于是它不再是一份内存日志：一份文件一本账，落在内部根 `run/preset-history/<指纹>.json`
 * （后端 `runtime::history`），钥匙 = 哪条线 + 身份（用户线按相对路径 / 云端线按文件名）——
 * **导入的 toml 进来之后就是用户线的一份文件**，所以也天然有自己的一本。
 *
 * 前端仍然拿整本（读一次、整本写回）：一本账通常几十条、几 KB，
 * 而"撤销把上一条标成 undone"这类动作改的是**已有条目**，追加模型反而要多造一层协议。
 */
export interface PresetHistory {
  /** 这一份保存过几次（批号的水位，与条目的 `batch` 同一套数） */
  batches: number
  /**
   * 每个参数**「上一次保存之前的值」**（2026-10-21，作者：「保存之后还是那样显示，
   * 还需要一个我的旧值；不只是更新才有，所有的都能记录下来」）。
   * 跟账本走（一份文件一本、清空历史一并清）；旧账本没有这一格 ⇒ 按空读。
   */
  prevSaved: Record<string, string>
  entries: HistoryRecord[]
}

/** 一条本机参数使用统计（从 `run/preset-history` 只读汇总，不上传）。 */
export interface ParamUsageEntry {
  key: string
  label: string
  tab: string
  tabId: string
  section: string
  sectionId: string
  known: boolean
  batches: number
  rawChanges: number
  firstTs: number
  lastTs: number
  lastFrom: string
  lastTo: string
  unit?: string | null
}

export interface ParamUsageStats {
  windowDays: number
  generatedAt: number
  files: number
  ignoredFiles: number
  totalEntries: number
  params: ParamUsageEntry[]
}

/**
 * 个人参数排序（稀疏覆盖，只保存主动调整过的顺序）：
 * 未列出的页签 / 分组 / 参数永远跟随当前版本默认顺序；新增字段自动出现。
 */
export interface PersonalParamLayout {
  schema: number
  tabOrder: string[]
  sectionOrder: Record<string, string[]>
  itemOrder: Record<string, string[]>
  movedItems: Record<string, string>
}

/**
 * 备份 / 恢复的一跳进度（一次调用一路 Channel，不是全局广播）。
 *
 * `done` / `total` 的单位**按动作定**：备份是**字节**（打包时边写边报），恢复是**文件条数**
 * （zip 里多少条要放回去）。界面只认 `total > 0` 才画百分比 —— 清点阶段 `total = 0`
 * 是"还不知道"，不是"零"。
 */
export interface BackupTick {
  /** `scan` = 清点文件 / 认说明书 / 删旧树；`pack` = 真在搬（写 zip / 解条目） */
  stage: 'scan' | 'pack'
  /** 正在处理的那一份（相对内部根；清点阶段是空串） */
  file: string
  /** 当前这一份的大小（字节；备份 = 压缩前源文件大小，恢复 = zip 条目解压后大小） */
  fileBytes: number
  /** 已完成（备份 = 字节；恢复 = 文件条数） */
  done: number
  /** 总量（同 `done` 的单位） */
  total: number
}

/**
 * **恢复范围**（2026-11-09）：恢复页那一行下拉。
 *
 *   `all`      设置 + 预设 + 执行记录，全都放回（原来的"全量覆盖"）
 *   `presets`  只动预设那几棵：用户 toml / 修改历史 / 云端原文镜像 / 原文备份 / 回收站
 *   `settings` 只动设置与执行记录：catalog / app-state / delivery-index / 执行归档
 *
 * 选中范围内仍是**整棵换掉**（回到那一刻）；范围外一个都不碰。
 * 选 `presets` 而这份备份当初没带预设 ⇒ 后端**报错**（不静默什么都不做）。
 */
export type RestoreScope = 'all' | 'presets' | 'settings'

/** 备份说明书：选了 zip 就只读解析、界面照它显示"这份里有什么"（后端 backup-info.json） */
export interface BackupInfo {
  schema: number
  appVersion: string
  createdUnix: number
  files: number
  /** 这份里带了设置（catalog / app-state / 来源账等） */
  settings: boolean
  /** 这份里带了预设（toml / 修改历史 / 原文镜像 / 回收站） */
  presets: boolean
  /** 这份里带了执行记录（gcode_history） */
  history: boolean
}

/** 打完 / 恢复完一份备份的回执 */
export interface BackupSummary {
  /** 备份文件自己的绝对路径（界面照原样显示：用户要知道东西落在哪了） */
  path: string
  /** 里面几个文件 */
  files: number
  /** **打包前**那些文件的字节和（界面拿它说"原始多大 → 压缩后多大"；恢复时 = 解出来的字节和） */
  sourceBytes: number
  /** zip 本身的字节数（恢复时 = 那份包多大） */
  bytes: number
  /** 什么时候打的这份备份（UTC epoch 秒） */
  createdUnix: number
}

/** 账本里的一条改动（一次动作）。`state` 与 `HistoryEntry` 同一个枚举 */
export interface HistoryRecord {
  id: number
  no: number
  /** 人话的事件名（「改 Y 轴偏移」/「回退 第 1 次保存」） */
  action: string
  /** 发生那一刻（UTC epoch 秒）—— 持久化之后才有它 */
  tsUnix: number
  /** `draft` = 还没保存过；`saved` = 落在某次保存里；`undone` = 被撤销掉了 */
  state: 'draft' | 'saved' | 'undone'
  /** 第几次保存把它落地的；`null` = 还没保存过 */
  batch: number | null
  /**
   * 这一条是**「云端更新」落下来的**（2026-10-20）—— 修改历史里挂一枚「更新」徽章。
   * 旧账本里没有这一格 ⇒ 按 `false` 读（Rust 侧 `#[serde(default)]`）。
   */
  fromSync?: boolean
  items: HistoryRecordItem[]
}

/** 一条改动里的**一项**（一个参数） */
export interface HistoryRecordItem {
  key: string
  from: string
  to: string
  label: string
  tab: string
  section: string
  unit: string | null
}

/**
 * 「恢复默认值」要回到的那一版里的一格参数。
 *
 * 只含那一版真的写着的键：新增参数在老版里没有，恢复时保持现值不动。
 */
export interface BaselineValue {
  key: string
  value: string
}

/**
 * 「恢复默认值」要回到的那一版：**最近一次与云端某一版逐字节一致落盘的原样**。
 *
 * 参数页底栏与「编辑文件」那颗读同一份字节 —— 不是两套。
 * `origin` 只说这一版怎么来的：
 * - `cloudSync` 最近一次云端落盘（下载 / 全采用更新 / 导入 / 另存）；
 * - `migrated`  升级前的老档，按文件尾部末条 sha 从云端原文里取回；
 * - `initial`   只有最初那份，没有可迁移的云端原文。
 *
 * 缺镜像且没有可迁移的云端原文 ⇒ `null`，界面把按钮禁用，
 * **绝不回落到注册表的出厂值**（那是工作台内部口径）。
 */
export interface BaselineSnapshot {
  values: BaselineValue[]
  /** 这一版的发布时刻（目录 `publishedAt`） */
  at: string | null
  catalogId: string | null
  serial: string | null
  origin: 'cloudSync' | 'migrated' | 'initial'
}

/*
 * **正文编辑器**（「编辑文件」）那条链的草稿 —— 与上面 `PresetDraft`（参数页那条链）
 * **分开存**（2026-10-10 作者裁决）：两处同时改一份文件时互不干扰，也不互相作废。
 *
 * 唯一的例外：**参数页保存**（`commitPresetDraft`）会把**正文草稿作废**
 * （盘上字节换了，那份草稿就成了孤儿）—— 契约里写死，且只有这一个方向。
 */
export interface PresetTextDraft {
  /** 「改的是哪一份」的人话名（`A1-fast（已修改）.toml`） */
  fileName: string
  /**
   * 相对**用户根**的路径（`presets-local/A1-fast（已修改）.toml`）——
   * 编辑器只服务「本地预设」，所以这里恒有值
   */
  path: string
  /** 正文：用户改到哪算哪（**沿用所选用户线的路径**，与参数草稿共享同一个临时文件） */
  text: string
  /** 最后改动时刻（UTC epoch 秒） */
  updatedUnix: number
  /** 这次打开是**接着上次改**（草稿本来就是这一份的），不是新建的 */
  reused: boolean
  /**
   * 草稿与**盘上当前字节**比过：真有未保存的改动才算脏（2026-10-16 加）。
   *
   * 与 `reused` 是两个维度：`reused && !dirty` = "接着上次打开、但一字没改"
   * （打开过又关掉，草稿还在但内容没变）。界面拿它决定"重开时要不要直接进编辑模式
   * 并提醒还没保存"（作者 2026-10-16：「下次打开这个模态框……说刚才那些修改还没保存」）。
   *
   * ★ 比不了（那一份读不出来 / 被移走了）时**保守算脏** —— 宁可多提醒一句，不要漏报。
   */
  dirty: boolean
  /**
   * **这份正文现在的 TOML 语法错**（`null` = 能解析，2026-10-21）。
   *
   * 打开编辑器那一刻后端就校一遍：手滑敲坏一个键名 / 引号时，用户在这里**当场**看见
   * "第几行错了"，而不是等切片器拉起钩子才收到一句"预设解析失败"。
   * 文案指路：底栏「恢复默认值」退回最初那份（`baseline-local` 的原文镜像）。
   */
  problem: string | null
  /**
   * **相对最初那份少了哪些参数**（2026-10-21）：`key（中文名）`，按参数页顺序。
   *
   * 与 `problem` 是两件事：那个说"TOML 读不动"，这个说"读得动、但某一项不见了" ——
   * 粘行最典型的样子（`z_calibration_mode = "new"` 被粘进上一行行尾注释，
   * TOML 仍然合法，切片时那一项静默退回默认值）。空数组 = 一项都没缺；
   * 没有原文镜像时不检查（不编）。
   */
  missing: PresetTextMissing[]
  /** 与最初那份相比值变了的参数（空 = 一致；界面按"改了 N 项"说话） */
  changed: PresetTextChanged[]
}

/**
 * 少掉的一项参数（**给用户看的**）。
 *
 * `key` 只在排查 / 报告里有意义，界面上说的是 `label` 和"它现在在第几行" ——
 * 作者 2026-10-21：「用用户的那种面向用户的那种文案口吻去告诉他哪里错了，不要写得这么技术」。
 */
export interface PresetTextMissing {
  /** 参数主键（`wiping.z_calibration_mode`） */
  key: string
  /** 中文名（`Z校准模式`） */
  label: string
  /**
   * 这个键在正文里**出现在第几行**（1 起）。粘行时它就在"上一行"里，
   * 于是界面能说"第 102 行"而不是"某处不见了"。找不到就是 `null`。
   */
  line: number | null
}

/**
 * 与**最初那份**不一样的一项（2026-10-21 作者：「你可以让他和默认值对比一下，
 * 这样子用户很容易就知道改错了哪里」「没出问题的时候也可以和默认值对比」）。
 */
export interface PresetTextChanged {
  /** 参数主键（排查用；界面只说中文名） */
  key: string
  /** 中文名（`擦料塔X坐标`） */
  label: string
  /** 最初那份里写的值 */
  from: string
  /** 现在写的值 */
  to: string
}

/** 一份**还没有保存**的正文的校验结果（编辑器每停一下问一次，提示跟着字走） */
export interface PresetTextCheck {
  /** TOML 语法错（`null` = 能解析） */
  problem: string | null
  /** 相对最初那份少了哪些参数 */
  missing: PresetTextMissing[]
  /** 与最初那份相比值变了的参数（没变就是空数组，界面说"与最初一致"） */
  changed: PresetTextChanged[]
}

/**
 * 「草稿改没改」的唯一口径（后端 `runtime::state::DraftEditState` 原样出）。
 * 只认参数值：字节陈旧不算改过，更新时跟随重写。
 */
export type DraftEditState = 'absent' | 'clean' | 'changed' | 'unverifiable'

/*
 * 参数草稿的**摘要** —— 预设列表行上的「未保存」标记、浮动提示、"要不要重开"三处erground。
 * 只摘要不正文：`null` = 现在没有参数草稿（保存了 / 作废了 / 从没打开过）。
 */
export interface PresetDraftSummary {
  /** 改的是哪一条线（交付预设文件 / 我自己那份） */
  origin: ActiveOrigin
  /** 从哪一份改出来的。云端线是下载区里的文件名；用户线是给人看的文件名 */
  sourceFileName: string
  /** **用户线**的落点（相对用户根）；云端线是 `null`（落点由目录给） */
  path: string | null
  /** 「真改过才算」：与来源现在的字节比（只差来源记录处置 / 换行的差异不算改动） */
  dirty: boolean
  /**
   * **参数级改动处数**（值不同才算；注释 / 空行 / 来源记录不进账）。
   * 列表行上的「未保存」只看它 —— `dirty` 会把"文件被应用/同步改过、草稿还是旧正文"
   * 也算脏，`changed > 0` 才是"用户真的改了参数还没保存"。
   */
  changed: number
  /** **改没改的唯一口径**：界面底栏与云端更新守卫都读它 */
  state: DraftEditState
  /** 最后改动时刻（UTC epoch 秒） */
  updatedUnix: number
}

/** 身份账本的一行：「我这边这一份」↔「云端那一版」 */
export interface LocalPresetIdentity {
  /** 生成一次、永不变（界面上不显示，只用来对账） */
  id: string
  /** 稳定身份 ID（不随更新/哈希变化） */
  identityId?: string | null
  /** 现在落在哪（相对用户根，如 `presets-local/A1-fast.toml`） */
  path: string
  fileName: string
  /** 从云端哪个条目下来的（目录里的 `fileName`） */
  cloudSource: string
}

/** 一份用户文件的新落点与名字（第十层改名 / 第十一层另存为一份新的，两处共用这一个形状） */
export interface LocalFileIdentity {
  /** 落点（相对**用户根**，`presets-local/…`） */
  path: string
  /** 文件名 —— **落盘的就是这一串** */
  fileName: string
  /**
   * 这个名字被程序**修过了**（剔掉了不合规的字符 / 名字太长被截到上限）——
   * 界面据此照实说一句"名字太长，已截断为 X"。
   *
   * ★ 名字不合规**不算失败**（2026-10-20 作者：「改名有限制…… 不要失败，
   * 可以自动截断显示出来被截断了」）：只有空的、后缀变了的那两档才拒。
   */
  adjusted: boolean
}

/**
 * 一台机型 / 一个版本对应的「本地那份」+ 它带的校准值（校准页的初值与保存落点）。
 *
 * **整个对象缺席**（`null`）= 这个机型 / 版本还没有你的一份 —— 校准页照旧显示
 * 云端默认值，**保存被拦**（先另存一份自己的才有得存：校准的对象是「本地预设」，
 * 云端那一份是模板、永远不可变）。
 */
export interface LocalCopyCalibration {
  fileName: string
  /** 落点（相对**用户根**，`presets-local/…`）—— 保存校准时把它交回来 */
  path: string
  /** 三轴偏移；缺一个轴就是 `null`（不拿半个基准充数） */
  axes: Axes | null
  /** 涂胶速度限速；读不出来是 `null` */
  speed: number | null
}

/** 落点检查的一档（第十二层）：`ready` 能收 / `collision` 重名 / `rejected` 收不了（带原因） */
export type ImportStage = 'ready' | 'collision' | 'rejected'

/** 一份外部文件的落点检查结果 */
export interface StagedImport {
  /** 用户给的那个外部路径（原样带回，只为对号入座；界面不显示它） */
  source: string
  /** 源文件名（落点的默认名字） */
  fileName: string
  state: ImportStage
  /** `rejected` 的原因（可直接显示）；别的档是 null */
  reason: string | null
}

/** 提交导入的一份：`newName` 只在"重名、用户改了名"时给 */
export interface ImportItem {
  source: string
  newName?: string
}

/** 导入的逐份结局（与下载同一副规矩：一份出错不拖累别人） */
export interface ImportOutcome {
  source: string
  ok: boolean
  /** 落进用户根之后的相对路径（`presets-local/…`）；失败是空串 */
  path: string
  fileName: string
  /** 失败原因（可直接显示）；成功是空串 */
  message: string
}

/**
 * 菜单的一条：这个文件对客户端公开到什么程度。
 *
 *   `bundled`   已分配 —— 在某个套餐里，客户端自动下
 *   `optional`  可选 —— 在菜单上，客户端看得到、可手动下。**逐瓶指定**，不是「同机型的都算」
 *   `archived`  仅归档 —— 不在菜单上，**客户端完全不知道它存在**
 *
 * 仓库里有 ≠ 客户端能拿到。不上菜单就下不了，这是这张表存在的全部理由。
 */
export interface MenuEntry {
  /** asset id，与 `PresetFileInfo.id` 同一套标识 */
  fileId: string
  visibility: 'bundled' | 'optional' | 'archived'
}

/**
 * 客户端要后端干的事。**这一份是产品仓的口径，不是试验场那份的照抄**：
 * 试验场把四个轨（客户端 / 工作台 / 原型 / 测试端）的方法并在一张表里（38 个），
 * 产品仓的用户端只用得到下面这些 —— 工作台那一套走自己的 `src/workbench/api.ts`（`wb_*`）。
 *
 * 命名规则：读用 get*，写用 save*，让壳去做的动作用动词（openModel / copyToSlicer）。
 *
 * 前四个是 v023 移植时就有的；「客户端接发布包」这一轮（P1）补的是后面十二个 ——
 * 预设页 / 参数页要读的东西（「同步」页 2026-10-02 退役，它当时读的
 * `getPresetSource` / `setPresetSource` 现在归设置页）。**本轮只有 mock 答得上来**，
 * 真机上没接的那几个由 bridge 抛 NotImplementedError（`src/api/errors.ts`），
 * 界面上是一块「未接入」空态，不是白屏。
 */

/* ——— 新数据世界（第一圈）：随包 catalog —— ——— */

/**
 * 运行时目录里的**一份交付文件**。`path` 是相对内部数据根的落点（下载区 `mkp/`）——
 * 下载它就该落到那；`sha256` / `size` 是发布时对产物真字节算的，将来下载完拿它校验。
 */
export interface RuntimeCatalogFile {
  kind: string
  fileName: string
  path: string
  /** 远端取字节的相对路径；缺省用 `path`。共享唯一源用它指回仓库源树 */
  remotePath?: string | null
  /** `repo` = `remotePath` 相对仓库根；缺省相对 `filesRoot` */
  remoteRoot?: string | null
  machineId: string
  versionId: string
  sha256: string
  size: number
}

/**
 * 一张引导图此刻能显示什么。
 *
 * `dataUrl` 是当前 SHA 的本机缓存；`staleDataUrl` 是上一次成功的图（新图取不到时兜底）。
 * 两者都没有时界面只摆一枚小转圈（`lqip` 仍随状态回来，界面不拿它铺底）。
 * 前端不拼 URL —— 远端地址只在 Rust 的 resolver 里。
 */
export interface AssetState {
  assetId: string
  fileName: string
  sha256: string | null
  dataUrl: string | null
  lqip: string | null
  staleSha: string | null
  staleDataUrl: string | null
  bundledUrl: string | null
}

/** 品牌（`presets/brands.toml` 那一行）。`logo` 是**资产 id**，不是文件名 */
export interface RuntimeCatalogBrand {
  /** `'Bambu Lab'` —— 稳定 id */
  id: string
  /** `'拓竹 (Bambu Lab)'` —— 给人看的显示名（机型上的 `brand` 就是它） */
  name: string
  /** 英文显示名（2026-10-27 双语数据）。空 = 回落 `name` */
  nameEn?: string | null
  /** 品牌图的资产 id；空/查不到 = 回落内置字标 */
  logo: string | null
}

export interface RuntimeCatalogMachine {
  id: string
  display: string
  brand: string
  /**
   * 版本清单。**多语言那几册必须在这里也出现**（2026-10-31）：`getMachines`
   * 走的是另一套 DTO，而 `getRuntimeCatalog` 是同一份数据的第二条出口 ——
   * 类型写窄了，后端真带了字段前端也用不上（TS 会当成不存在）。
   */
  versions: {
    id: string
    name: string
    nameEn?: string | null
    nameTw?: string | null
    nameJa?: string | null
    tag?: string | null
    tagEn?: string | null
    tagTw?: string | null
    tagJa?: string | null
    description?: string | null
    descriptionEn?: string | null
    descriptionTw?: string | null
    descriptionJa?: string | null
  }[]
}

/**
 * 归档区里的一份**云端旧版本**（cloud 换版本时被换下来的那一份）。
 *
 * 归档是**云端版本生命周期**的一部分，**不是用户修改历史**：换版本时旧份进
 * `archive/`（保留最早一份，不覆盖、不删）；用户改出来的东西是另一条线
 * （另存成另一份文件），永远不回写云端原件。
 */
export interface ArchivedFile {
  /** 相对内部根的路径（`archive/dist/mkp/presets/A1-fast.toml`）—— 读正文时把它交回来 */
  path: string
  /** 文件名。与它对应的交付文件同名：换版本换的是字节，不是名字 */
  fileName: string
  size: number
  /** 这份旧字节的指纹 —— 替换事件与版本出身的对号键 */
  sha256: string
  /**
   * 这一版资产 Tag **在云端发布**的时刻（RFC3339）。**跟着 Tag 走，不跟着操作走**：
   * 从有效 Tag 反查得到；没有 Tag 记录 = `null`
   * —— 界面照实「未知」，**不拿目录发布时间 / "现在" / 换下时刻顶**。
   */
  publishedAt: string | null
  /**
   * 被**换下来**的时刻（UTC **epoch 秒**）= `DeliveryReplaced.at`（事件账）。
   * 与 `publishedAt` 是两个时间、两件事：一个是"这一版什么时候发的"，
   * 一个是"它是什么时候被换下来的" —— 永不互相顶替。
   */
  replacedUnix: number | null
  /** 认得出是谁的旧版本就有；**认不出是 `null`**（目录里已经没有这一份了）—— 不猜 */
  machineId: string | null
  versionId: string | null
  kind: string | null
}

/**
 * 盘上这一份**认得出是哪一版吗**（第三圈第 6 层：云端文件的 SHA 报警）。
 *
 * **只答"本机这份是不是我们认可的云端内容"**，不掺"云端有没有更新"（后者是
 * [`checkRemoteUpdate`]，比的是目录指纹，与本机这一份的字节无关）。混成一句「需更新」，
 * 用户既不知道自己的文件是不是被改过，也不知道该不该等更新 —— 所以它是单独一条读。
 *
 * **只列有事的**：还没下载、和与目录逐字节一致的两种不出现（它们没有问题，
 * 列进来只会把真正要处理的那几份淹掉）。
 */
export interface DeliveryTrust {
  fileName: string
  /**
   * `old`      认得出它是云端的某一版旧版（归档里有它字节，或被归档的旧目录登记过）
   * `tampered` 目录、归档、旧目录都对不上 —— 这台机器上查不出它属于哪一版
   */
  verdict: 'old' | 'tampered'
  /**
   * `old` 且归档区里有它字节时给（`archive/dist/mkp/presets/A1-fast.toml`）—— 界面据此
   * 把那一版旧正文读出来给人对。被旧目录登记、归档里没字节的那种是 `null`
   */
  archivedPath: string | null
}

/**
 * 盘上交付区里的一份（`getDownloadedFiles` / `getStaleFiles` 的行形状）。
 *
 * 时间**全部来自事件**（2026-10-06 预设事件时间模型），mtime 不再上界面：
 *
 * - `downloadedUnix` / `replacedUnix` —— 这份字节是「下载」进本机的还是「替换」上去的
 *   （两个事件**至多一个有值**：同一份字节只有一种来路）。标签跟着事件走：
 *   有 `downloadedUnix` 就叫「下载时间」，有 `replacedUnix` 就叫「替换时间」。
 *   都没有 = 认不出出身的字节（这种字节不记账，不猜）—— 界面照实「未知」；
 * - `publishedAt` —— 这份字节属于哪一代目录、那一代**在云端发布**的时刻
 *   （RFC3339）。它跟着**这一版字节**走，云端以后怎么换代都不变；查不到 = `null`。
 */
export interface OnDiskFile {
  fileName: string
  downloadedUnix: number | null
  replacedUnix: number | null
  publishedAt: string | null
  /**
   * **盘上这份的指纹**（预设 = 索引里那版；其余 = 现场算）。
   *
   * 与目录登记的 SHA 是两回事：它答"我手上这份是哪一版"，界面上「下载」那一格读它。
   * 认不出出身的旧字节也算得出（它就是字节本身），不是"未知"。
   */
  sha256: string
  /**
   * 盘上那份文件的 mtime（epoch 秒）。**只当「本地修改时间」** ——
   * 不许拿去顶「云端发布时刻」（AGENTS §6）；读不到是 `null`，界面照实「未知」。
   */
  localModifiedUnix: number | null
}

/**
 * catalog definition 里的**字段定义**（与 Rust `presetdata::ParamDef` 的 serde 形态对齐）。
 * 只声明消费面读的格子；JSON 里有更多字段（default_value / machine_variants …），
 * 见 `src-tauri/src/presetdata/registry.rs` —— 前端消费到哪一栏，声明就长到哪一栏。
 *
 * 2026-10-02（① deprecated 链路）：参数页的**字段清单改从 definition 取**（作者裁决：
 * 弃用字段「显示，但只读」）—— 所以这里补上渲染一行所需的显示格子（label / desc / unit /
 * uiComponent / valueType / choices / min / max / step）。这些 JSON 里本来就有，
 * 只是从前没声明。**这是 definition 通道**，与配方通道（`getMachineParams`，
 * 排除弃用字段）各司其职。
 */
export interface CatalogParamDef {
  key: string
  /**
   * 这个参数在 MKP 预设 TOML 里的**字段名**（`offset_x` / `speed_limit`…）。
   *
   * 真目录里本来就有它（`presetdata::ParamDef` 的 `toml_key`，serde 成 camelCase）——
   * 客户端的**写值**不读它（按注册表定位是 Rust 那边的事），
   * 只有**假后端的对比台**要靠它把演示正文对回参数键（真机上这一步在 Rust 里）。
   */
  tomlKey?: string
  /** 数据域分区（= key 前缀）。**不是界面分组** —— 分组看 layout.sectionId */
  section: string
  /** 参数自己声明的界面归属（组内顺序 + 属于哪个分组） */
  layout: { order: number; sectionId: string }
  label: string
  /** 英文显示名（2026-10-26 双语注册表）。缺省 = 回落 `label` */
  labelEn?: string
  /** 日 / 繁中显示名（2026-10-31 四册）。缺省 = 回落中文 */
  labelJa?: string
  labelTw?: string
  desc: string
  /** 英文说明。缺省 = 回落 `desc` */
  descEn?: string
  /** 日 / 繁中说明。缺省 = 回落中文 */
  descJa?: string
  descTw?: string
  unit?: string
  /** `number` / `switch` / `segmented` / `select` / `gcode` —— 控件形态的原词 */
  uiComponent: string
  valueType: 'float' | 'int' | 'bool' | 'string'
  /** 选项级弃用在 `Choice.deprecated`（全局）与 `Choice.deprecatedMachines`（点名机型）上 */
  choices?: {
    value: string
    label: string
    /** 英文显示名。缺省 = 回落 `label` */
    labelEn?: string
    /** 日 / 繁中显示名（缺省 = 回落中文） */
    labelJa?: string
    labelTw?: string
    deprecated?: boolean
    deprecatedMachines?: string[]
  }[]
  min?: number
  max?: number
  step?: number
  deprecated?: boolean
  /** 只在这些机型上弃用（与 `deprecated` 叠加） */
  deprecatedMachines?: string[]
  /** 客户端从哪个版本起能查看/编辑这一项；空 = 所有版本 */
  requiresClientVersion?: string
  /** 只对这些机型生效；空数组 = 不限机型 */
  machineFilter?: string[]
  showWhen?: { key: string; op: 'eq' | 'neq' | 'gt'; value: string }
}

/** 页签与分组的元数据（中文名、顺序的唯一权威；`layout_schema` 全文没有 label） */
export interface CatalogTabMeta {
  id: string
  label: string
  /** 英文显示名（缺省 = 回落 `label`） */
  labelEn?: string
  /** 日 / 繁中显示名（2026-10-31 四册）。缺省 = 回落中文 */
  labelJa?: string
  labelTw?: string
  order: number
  icon?: string
  sections: {
    id: string
    label: string
    labelEn?: string
    labelJa?: string
    labelTw?: string
    order: number
    description?: string
    descriptionEn?: string
    descriptionJa?: string
    descriptionTw?: string
  }[]
}

/** 参数摆放（`layout_schema`：哪个参数落在哪个 section） */
export interface CatalogLayoutTab {
  id: string
  sections: { id: string; items: { id: string; paramKey: string }[] }[]
}

/**
 * catalog 的 definition 注册表部分（字段定义 + 页签元数据 + 参数摆放）。
 * 参数页的页签/分组树从它摊 —— **首屏唯一数据源 = catalog**（总纲判据 4）。
 */
export interface CatalogRegistry {
  params: CatalogParamDef[]
  tabs: CatalogTabMeta[]
  layout: CatalogLayoutTab[]
}

/**
 * 新数据世界的说明书（`<appDataDir>/catalog.json`，随安装包释放）。
 * 形状与 Rust 侧 `runtime::catalog::Catalog` 一一对应，两边没有编译器，
 * 对齐靠 `docs/DATA-ARCHITECTURE.md` 与判据测试。
 *
 * 第二圈加厚后 Rust 侧还序列化 definition（brands / 机型的完整字段 / assets /
 * bundles / registry）。前端声明随消费面长出来：本轮先长 `registry`
 * （参数页的页签/分组树从它摊），其余几域消费时再声明。
 */
/**
 * 资产登记（`presets/assets.toml` 的 definition 面，随 catalog 下发）。
 *
 * **客户端只认识 id，不认识文件**：机型写 `image = 'a1-image'`，这里给
 * `path = 'printers/a1.webp'`，界面拼 `/assets/<path>` 去取 ——
 * 改图/换图都在数据侧发生，TS 一行不动（2026-10-03 第二刀）。
 */
export interface CatalogAsset {
  /** 主键，**大小写不敏感**唯一 */
  id: string
  /** `'image' | 'icon' | 'model' | 'slicerProfile' | 'mkPreset' | 'guide'` */
  type: string
  /** 归属机型；不属于任何机型时不给这个字段 */
  machineId?: string
  /** 给人看的登记名 */
  name: string
  /** 相对资产根的路径。`mkPreset` 类留空（产物路径由命名规则算） */
  path: string
  /** 归属版本（`mkPreset` 类专有） */
  versionId?: string
  slicer?: string
  profile?: string
  /** `download` = 进交付集合按需下载；`bundled` = 随包不下载（构建期进客户端资源） */
  delivery: 'download' | 'bundled'
}

/**
 * 分组里的一名成员（`presets/assets.toml` 的 `[[groups.members]]`）。
 *
 * `role` = 这张在这一组里演什么（`light` / `dark` / …，可空）。客户端按它挑图 ——
 * 「哪张是浅色那张」是**内容属性**，所以它写在登记里，不看文件名。
 */
export interface CatalogGroupMember {
  /** 指 [`CatalogAsset.id`]（**指 id，不指路径** —— 路径会改，id 不改） */
  asset: string
  role?: string
}

/**
 * **一组图**（2026-10-16）：归在一起的那几张（标注各是各的，组只决定怎么挑、怎么摆）。
 *
 * 与 `assets` 同一类东西 —— 都是台账登记、都进目录、都可云端下发 ⇒ 改组不用重编客户端。
 */
export interface CatalogGroup {
  /** 组 id（**同时就是那份标注源稿的文件名**） */
  id: string
  /** 组名（给人看的） */
  name: string
  members: CatalogGroupMember[]
}

/**
 * 图片教程的一页（`presets/tutorials.toml` 的 `[[tutorials.pages]]`）。
 *
 * 序号 = 在 `pages` 里的位置 + 1；`asset` 指台账里的引导图资产 id。
 * 文案四语言：中文打底，`captionEn` / `captionJa` / `captionTw` 留空回落中文。
 */
export interface CatalogTutorialPage {
  asset: string
  /** 对应第几步（1 起，指向 `steps`）；缺省 = 这页没有对应步骤 */
  step?: number
  /** 只在这个平台露图：`macos` / `windows`；缺省 = 跟教程级 */
  platform?: string
  /** 行内小缩略图（工艺页放在文字段落里）；不写 = 常规图 */
  inline?: boolean
  caption: string
  captionEn?: string
  captionJa?: string
  captionTw?: string
}

/** 编号步骤的一条：正文 + 可选小字（四语同上） */
export interface CatalogTutorialStep {
  text: string
  textEn?: string
  textJa?: string
  textTw?: string
  note?: string
  noteEn?: string
  noteJa?: string
  noteTw?: string
}

/** 「要改的项」一行（`presets/tutorials.toml` 的 `[[tutorials.items]]`） */
export interface CatalogTutorialItem {
  /** 字段键（沿用 BBS 工艺预设键名，如 `support_style`） */
  key: string
  /** 渲染类型：`text`（默认）/ `check`（自绘复选框，不看 value） */
  kind?: string
  /** 工作台显隐开关；缺省 = 显示 */
  visible?: boolean
  label: string
  labelEn?: string
  labelJa?: string
  labelTw?: string
  value?: string
  valueEn?: string
  valueJa?: string
  valueTw?: string
  hint?: string
  hintEn?: string
  hintJa?: string
  hintTw?: string
}

/** 一个「支撑样式」小节（混合树 / 普通支撑）：小标题 + 参数行 */
export interface CatalogTutorialSection {
  id: string
  label: string
  labelEn?: string
  labelJa?: string
  labelTw?: string
  items?: CatalogTutorialItem[]
}

/** 一个「方案」（下拉选项，如 0.2 喷嘴 / 0.4 喷嘴）：下含多套样式小节 */
export interface CatalogTutorialProfile {
  id: string
  label: string
  labelEn?: string
  labelJa?: string
  labelTw?: string
  sections?: CatalogTutorialSection[]
}

/** 一扇模态框图片教程（`presets/tutorials.toml` 的一条）；工艺页也走这条 OTA 链路 */
export interface CatalogTutorial {
  /** 客户端按 id 取（`postproc` / `material` / `support-guide`） */
  id: string
  /** 工作台里显示的名字（不进弹窗标题） */
  name: string
  /** 只在对应平台露图：`macos` / `windows`；缺省 = 所有平台 */
  platform?: string
  title: string
  titleEn?: string
  titleJa?: string
  titleTw?: string
  lead: string
  leadEn?: string
  leadJa?: string
  leadTw?: string
  note?: string
  noteEn?: string
  noteJa?: string
  noteTw?: string
  /** 多方案（工艺页下拉）与各方案的样式小节/参数行；旧目录没有就是空 */
  profiles?: CatalogTutorialProfile[]
  /** 工作台显隐开关：工艺页顶部「喷嘴方案」下拉这一行是否显示；缺省 = 显示 */
  profilesVisible?: boolean
  steps: CatalogTutorialStep[]
  pages: CatalogTutorialPage[]
}

/** 资产类型：MKP 按客户端兼容性选择，切片器直接取最新 */
export type PresetAssetKind = 'mkp' | 'slicer'
/** 发布状态：撤回版本保留历史，但不参与推荐 */
export type PresetReleaseStatus = 'active' | 'withdrawn' | 'invalid'

/** 兼容判据：结构版本 + 必需能力，客户端版本提示仅作快速筛选 */
export interface PresetCompatibility {
  schemaVersion: number
  requiredCapabilities?: string[]
  clientVersionHint?: string
}

/** 发布索引条目：Tag 是正式身份，SHA 证明字节 */
export interface PresetAssetRelease {
  assetKind: PresetAssetKind
  assetKey: string
  tag: string
  commitSha: string
  version: string
  baseClientVersion?: string
  compatibility?: PresetCompatibility
  sha256: string
  /** 历史字节路径；强制下载指定发布时用它 */
  sourcePath?: string | null
  size?: number | null
  /** 这条发布面向哪些客户端版本 */
  targetClientVersions?: string[]
  /** 内容变化类型 */
  contentKind?: string | null
  /** 这条发布必须存在的字段 */
  requiredFields?: string[]
  /** 这条发布自己的字段清单；参数页按它过滤全局 registry */
  fieldManifest?: { fields?: Array<{ path: string }> }
  status?: PresetReleaseStatus
  publishedAt: string
}

/** 兼容性规则的目录侧副本（从结构规则表派生，单一真值） */
export interface PresetCompatibilityRule {
  signature: string
  schemaVersion: number
  requiredCapabilities?: string[]
  minClient: string
  /** 适用范围上界（不含）；空/缺 = 无上限 */
  maxClientExclusive?: string | null
  /** 测试版 / dev 客户端展示用的范围下界（含）；只做展示 */
  previewMinClient?: string | null
  /** 测试版 / dev 客户端展示用的范围上界（不含）；只做展示 */
  previewMaxClientExclusive?: string | null
  note?: string
}

/** 统一资产解析结果：单独下载与套餐下载逐字段一致 */
export interface AssetResolution {
  assetKind: 'mkp' | 'slicer'
  assetKey: string
  version: string | null
  tag: string | null
  /** 内容身份：资产 + 发布 + 字节；同路径换发布后不继承旧账 */
  contentId?: string | null
  /** 五类发布身份稳定词：mkp-formal / mkp-dev / mkp-test / slicer-formal / slicer-test */
  identity: string | null
  /** 资产 Tag 的发布时间；开发快照无发布时间 ⇒ null，不拿生成时间顶替 */
  publishedAt: string | null
  sha256: string | null
  compat: string
  /** 字段级兼容：Compatible / CapabilityLimited / Incompatible / Unknown */
  fieldCompat?: string | null
  /** 字段级判定理由 */
  fieldReason?: string | null
  /** 需要更新客户端才能查看/编辑的能力字段 */
  fieldCapability?: string[]
  /** 能看到这些能力字段的建议客户端版本 */
  fieldSuggestedClient?: string | null
  /** 实际命中的预设发布版本 */
  matchedReleaseVersion?: string | null
  /** 从哪个更高版本回落 */
  fallbackFromVersion?: string | null
  /** 回落原因 */
  fallbackReason?: string | null
  /** 版本发现层：候选里最新发布版本（不管兼容与否） */
  latestVersion?: string | null
  /** 兼容性层：当前客户端最后可用的兼容版本 */
  lastCompatibleVersion?: string | null
  /** 最新版的兼容结果（Compatible / CompatibleWithMigration / OutOfClientRange / ...） */
  latestCompat?: string | null
  /** 最新版不可用的原因（后端人读句，界面按 reason 码本地化展示） */
  latestReason?: string | null
  /** 最新版声明的客户端版本范围下界 */
  latestMinClient?: string | null
  /** 最新版声明的客户端版本范围上界（不含） */
  latestMaxClientExclusive?: string | null
  /** 最新版声明的目标客户端名单 */
  latestTargets?: string[]
  /** 内容变化类型 */
  contentKind?: string | null
  /** 当前发布自己的字段清单路径 */
  fieldManifestPaths?: string[]
}

export interface RuntimeCatalog {
  catalogSchema: number
  /** 目录指纹：源或交付产物变了它就变 —— 将来「该不该同步」看它，不作完整性校验 */
  revision: string
  /**
   * **发布线身份**（`support-ease`）—— 这条目录属于哪一支产品线，
   * 与厂商官方无关（这套预设是第三方整理分发的）。
   *
   * **与 `publishTag` 同生同死**：两个都在 = 这是一次正式发布的目录；
   * 两个都不在 = 老目录 / 随包旧版（判不出"第几号"，界面照实说「未知」）。
   * 只有一个 = 目录被手工改坏了（后端 `Catalog::parse` 会直接拒收）。
   */
  catalogId?: string
  /**
   * **单调发布序号**：这条线的第几次正式发布（从 1 开始，只增不减，回滚也 +1）。
   *
   * 它答的是 `revision` 答不了的那个问题：**发布有没有往前走**
   * （`revision` 是内容指纹，比不了大小）。与 `publishedAt` 无关 ——
   * 后者只做展示。
   */
  publishTag?: string
  /**
   * **发布时刻**（RFC3339 / UTC）。发布侧落盘时写进目录（与 manifest 的 `updated`
   * 同一个戳），客户端云端表的「时间」列显示它 —— 显示时按本机时区转。
   *
   * **可选**：随包 bootstrap 目录刻意不带这一格（随包生成物的产物要逐字节可复现，
   * 而且"随包"没有发布事件）；旧版发布的目录也没有。缺了就是「没有可信的发布时刻」
   * —— 界面照实说「未知」，**不编**。
   */
  publishedAt?: string
  machines: RuntimeCatalogMachine[]
  /**
   * 品牌（含品牌图的**资产 id**）：机型与版本都没有图时回落到品牌图，再回落才是内置字标。
   * 2026-10-03 起品牌图正式进资产体系（`presets/brands.toml` 的 `logo` 引用资产 id）。
   *
   * 可选：盘上那份 catalog.json 可能还是旧版（那时 `assets` 也没有）。
   */
  brands?: RuntimeCatalogBrand[]
  files: RuntimeCatalogFile[]
  /**
   * 文件名 → 这一份产物写出来的时刻（`# generated_at`，生成时从内核产物读出来）。
   * 交付产物是确定性字节、不带那一行，所以只能在目录这一侧带上它。
   * 老目录没有这一栏 ⇒ 界面写「未知」，不拿发布时间或 mtime 顶。
   */
  generatedAtByFile?: Record<string, string>
  /** 交付快照最近一次实际数据变更的 Git 提交时间（生成阶段烘焙，不进 revision） */
  sourceUpdatedAt?: string | null
  /** 与上面对应的完整 commit SHA，供追溯 */
  sourceUpdatedCommit?: string | null
  /**
   * 资产登记：界面按 id 查 path（见 [`CatalogAsset`]）。
   *
   * **可选**：客户端读的是盘上那份 catalog.json，它可能还是旧版本释放的
   * （那一版里没有这一栏）。缺了就是「图认不出文件在哪」⇒ 回落品牌 logo，不是错误。
   */
  assets?: CatalogAsset[]
  /**
   * **分组登记**（2026-10-16）：哪几张图共用同一份标注、每张在那个组里演什么角色。
   *
   * 客户端**按它挑图**（例：引导图按主题要 `role = 'light'` / `'dark'` 那一张）——
   * 从前那种"把两个资产 id 写死在源码里"的做法，一改名或一换图就得重编客户端。
   * 现在组是台账里的一份登记 ⇒ 换图、换成员、改组名都只是发一份新目录，**不用重编**。
   *
   * **可选**：盘上那份 catalog.json 可能还是旧版释放的（那一版里没有这一栏）。
   * 缺了就是「不知道哪张是哪张」⇒ 那一处引导不出图（缺图一路往下落，不白屏）。
   */
  groups?: CatalogGroup[]
  /**
   * **图片教程**（`presets/tutorials.toml`）：标题 / 步骤 / 有序图片页，四语文案随目录下发。
   * 老目录没有这一格 ⇒ 空（教程文字回落到缺省提示，不白屏）。
   */
  tutorials?: CatalogTutorial[]
  /**
   * 引导图的极小占位图：资产 id → `data:image/webp;base64,…`。
   * 老目录没有这一格 ⇒ 空（缺图时照旧往下落，不白屏）。
   */
  assetLqip?: Record<string, string>
  registry: CatalogRegistry
  /** 打印板（2026-10-02）：机型持引用（`Machine.plateIds`），几何住这里，按 id 查 */
  plates: Plate[]
  /** 数据源通道：official / development，由数据源显式声明 */
  sourceChannel?: string
  /** 开发修订标识；正式发布目录不带 */
  developmentRevision?: string
  /** 发布索引：资产版本选择只读它，不在前端枚举 Tag */
  assetReleases?: PresetAssetRelease[]
  /** 兼容规则目录侧副本，与结构规则表同源 */
  compatibilityRules?: PresetCompatibilityRule[]
  /** 结构签名：与 compatibilityRules[].signature 配对，取当前适用范围 */
  structureSignature?: string
}

/**
 * 使用中那一份**住在哪条线上**（第七层起）。
 *
 * ```text
 * preset  云端预设线：目录（catalog）登记的 MKP 预设（`delivery/mkp/presets/…`）——
 *         只读，只有云端换版本能替换它
 * local   用户线：用户自己那份（`presets-local/…`）—— 用户可改，不属任何云端版本
 * ```
 *
 * **"只读"是文件归属的属性，不是"能不能被使用"的属性** —— 两条线都能成为使用中的那一份。
 *
 * ★ 与列表行的分类（[`PresetOrigin`]：`asset` / `preset` / `local`）**不是同一套**：
 * 能成为"使用中"的只有 `preset` 与 `local` 两类，资源（`asset`）没有"使用中"这回事。
 *
 * ★ `'cloud'` 与 `'mine'` 是**盘上老档里的旧值**（术语改造 / C 阶段定名留下的），
 * 后端按只读别名读得进来，写回一律是 `'preset'` / `'local'`。
 */
export type ActiveOrigin = 'preset' | 'local'

/**
 * 使用中指针（新数据世界的第一个用户状态，全局唯一）。
 *
 * `intact` 是"盘上那份还是应用时刻的那份"。**两条线上它的意思不一样**：
 * 云端线正常恒 true（`mkp/` 是只读区）；用户线在用户自己又改了那份时是 false ——
 * 那是正常事（那份是他的），不是"这份配置坏了"。
 */
export interface ActivePreset {
  origin: ActiveOrigin
  fileName: string
  /** 用户线的落点（相对用户根）；云端线是 `null`（落点由目录给） */
  path: string | null
  /** 内容身份；旧指针没有 ⇒ 按 path/fileName 兼容（保留过渡） */
  contentId?: string | null
  /** 稳定身份 ID（不随内容哈希变化） */
  identityId?: string | null
  sha256: string
  /** 认不出是哪台机型哪一版时是空串（用户那份没有来源记录、或目录里已经没有来源那份） */
  machineId: string
  versionId: string
  intact: boolean
}

/**
 * 「取回交付预设」的结果（[`fetchCloudPreset`]，2026-10-09 改判）。
 *
 * `fetched` 说这次**有没有真的取回来一份**云端原件（本机已经是当前版时是 `false`，
 * 一次网络都不发）；`created` 说这次**有没有新落一份我自己的工作副本**
 * （没有的话用的是已经在的那一份，那份一个字节都没动）。
 *
 * 两个都是"这次到底做了什么"的实情 —— 界面据此说清「取回来了没有」与
 * 「你之前那份还在不在」。`path` / `fileName` 是本地那份的落点：调用方要接着
 * 「使用」它（[`applyPreset`]）时就用这两个，不用自己拼路径。
 */
export interface FetchCloudResult {
  fetched: boolean
  created: boolean
  fileName: string
  /** 本地那份的落点（相对用户根：`presets-local/…`） */
  path: string
  /**
   * **同名已经有一份了**（2026-10-10）：这次**没落新的一份** —— 界面该问用户
   * "要不要导入（自动改名）"（不覆盖、也不静默丢掉）。
   *
   * 值是"占着这个名字的那一份的落点"。
   */
  takenBy?: string
  /**
   * 上面那一档里，用户同意导入之后**会自动改成什么名字**
   * （`A1-fast-2.toml` 这种）—— 弹框里直接显示给用户看，不用他自己猜。
   */
  suggestedName?: string
  /**
   * 这次下载的回执（三段身份 + 实际字节摘要 + 完整性分档）。
   * **撞名未导入**那一档也带着：取回原件这件事本身发生了。
   */
  receipt: DownloadReceipt
  /** 取回内容的内容身份；本地状态账用它隔离 */
  contentId?: string | null
}

/**
 * 远端目录检查结果（两端共用契约：比较的是 revision 指纹，不逐项 diff）。
 * 开发期远端 = 工作台发布的 dist/catalog.json；真云端来了只换来源，这个形状不动。
 */
export interface RemoteUpdateCheck {
  upToDate: boolean
  localRevision: string
  remoteRevision: string
  /**
   * 本客户端**读得懂这一代远端目录吗**（能力优先、版本兜底，见 `runtime::structure::can_read`）。
   *
   * `false` = 远端有这一代数据，但当前客户端不具备读它的能力 —— 此时**不该采用**它
   * （`applyRemoteUpdate` 会拒绝并抛 `NOT_SUPPORTED`）。用户要做的不是"再下一遍"，
   * 而是**去升级客户端**。★ 它是"能不能读"，不是"有没有新版本"（后者是 `upToDate`）。
   */
  readable: boolean
}

/**
 * **软件更新**状态（`release.json`）——与预设数据**完全两条链**。
 *
 * 它回答的是「有没有新版本的 SupportEase 这个软件」，与"预设数据能不能读"（`RemoteUpdateCheck`）
 * 是**两个不同的系统**，两个入口（设置页 / 预设页提示），**不混成一句话**。
 *
 * 信息源 = 仓库根的 `release.json`（`presets/` 外），**不属于** catalog / manifest。
 */
export interface SoftwareUpdate {
  /** 有没有比当前更新的正式版本 */
  hasUpdate: boolean
  /** 当前客户端版本（来自构建期，唯一真值） */
  currentVersion: string
  /** 最新正式版本（没有 release.json 时回落成 `currentVersion`） */
  latestVersion: string
  /** 更新说明；没有就是 `undefined` */
  notes?: string
  /** 去哪更新 / 看详情；没有就是 `undefined` */
  url?: string
  /**
   * **可下载的安装包**（`.app.zip`，2026-10-05 第五刀）。
   *
   * ★ `undefined` = 这一版**没给安装包** ⇒ 客户端退回"打开下载页"
   *   （那是 0.0.2 / 0.0.3 的行为，仍然成立）。**有它才摆"在应用内下载"按钮。**
   */
  asset?: ReleaseAsset
  /**
   * **用户主动点「重新检查」才给的并列候选**（2026-11-05 双通道）。
   *
   * 正式版排第一、预览版排第二；空数组 = 这次没查到候选（不是「没有预览版」）。
   * ★ 顶层 `hasUpdate` / `latestVersion` 仍只按**正式版**判定，
   *   预览版不参与自动通知，也不改变主状态。
   */
  candidates?: UpdateCandidate[]
}

/** 一条可主动选择的更新通道（与 Rust `release_info::UpdateCandidate` 逐字对齐） */
export interface UpdateCandidate {
  channel: 'stable' | 'preview'
  version: string
  notes?: string
  url?: string
  asset?: ReleaseAsset
}

/** 发布出去的安装包（`release.json` 的可选 `asset` 格） */
export interface ReleaseAsset {
  name: string
  url: string
  /** 字节数；给了就照它收（对不上 = 这一份坏了，不装） */
  size: number
  /** 小写十六进制；空 = 不校验 */
  sha256: string
  /** 适用平台（`macos` / `windows`）；老发布物没这格 */
  platform?: string
  /** 资产种类：`appZip`（macOS 解包替换）/ `nsis`（Windows 静默安装） */
  kind?: string
}

/**
 * 应用内更新的状态（`runtime::updater::UpdateState` 的线上形状）。
 *
 * **带 `state` 判别字段**（`tag` 序列化）—— 前端 `switch` 它，一处形状要认。
 */
export type UpdateState =
  | { state: 'idle' }
  | { state: 'downloading'; received: number; total: number }
  | { state: 'paused'; received: number; total: number }
  /* 已就绪：`version`/`channel` 是**这一份**的身份证 —— 界面要据此判"能不能点安装"
     （只看 `path` 的话，下完预览版再去点正式版那张卡，会以为同一份已经就绪） */
  | { state: 'ready'; path: string; size: number; version: string; channel: 'stable' | 'preview' }
  | { state: 'failed'; reason: string }
  | { state: 'cancelled' }

/** 上一次安装的结果（退出后那个脚本写的账，下次启动读） */
export interface UpdateResult {
  version: string
  ok: boolean
  reason: string
  at: string
}

/** 一次检查的记录。**成功与失败严格分开**（失败不要长得像"刚查过"）。 */
export interface UpdateCheckRecord {
  at?: string | null
  ok: boolean
  reason?: string | null
  trigger?: 'auto' | 'manual' | null
  channel: 'stable' | 'preview'
}

/** 安装这一档的业务阶段（下载中/暂停属于进程态，见 `state`）。 */
export type UpdateInstallPhase = { phase: 'idle' } | { phase: 'ready'; version: string }

/**
 * **整份更新快照** —— 标题栏、设置页、更新面板、通知全部读这一份。
 *
 * 业务事实（候选 / 检查记录 / 忽略 / 上次安装结果）来自 `run/update-state.json`；
 * `state` 与 `install` 是本次进程的下载态，重启即 `idle`。
 */
export interface UpdateInfo {
  state: UpdateState
  install: UpdateInstallPhase
  hasUpdate: boolean
  /**
   * 标题栏胶囊读的那一版：当前渠道上第一条候选，且**没被忽略**。
   * `null` = 没有待更新（可能是有候选但被忽略了）。
   */
  pendingVersion?: string | null
  /** 并列候选（正式版排第一）。设置页按渠道切换时读它。 */
  candidates?: UpdateCandidate[]
  currentVersion: string
  latestVersion: string
  notes?: string | null
  url?: string | null
  asset?: ReleaseAsset | null
  /**
   * 上一次安装的结果。**没有那本账时是真 `null`**（后端 `Option` 序列化成了 `null`，
   * 不是缺键）；mock 里没装过时给的是 `undefined`。两种"没有"都得认 ——
   * 判空写 `!== undefined` 会漏掉 `null`，而这一页是常驻挂载的，一抛就整窗白（见
   * `PageSettings` 那条注释）。
   */
  lastResult?: UpdateResult | null
  /** 安装日志的绝对路径（点「重启并安装」没反应时要看的就是它） */
  installLog: string
  /** 最近一次检查的记录 */
  checked: UpdateCheckRecord
  /** 用户忽略的那一版（落盘，不再只住 localStorage） */
  ignored?: string | null
  /** 快照协议代次 */
  schema: number
}

/**
 * 一次下载的阶段。**只有这四个** —— 没有"校验中 / 落盘中"：
 * 那两步发生在管道内部，命令层拿不到它们的时机，报出来就成了编出来的进度。
 */
export type DownloadStage = 'connecting' | 'transferring' | 'done' | 'failed'

/**
 * 一次下载的水位。与 Rust 侧 `ipc::catalog::DownloadTick` 逐字段对齐
 * （两侧之间隔着 IPC，没有编译器，靠这里一份形状与那边的 serde rename 对上）。
 */
export interface DownloadTick {
  stage: DownloadStage
  fileName: string
  received: number
  /** 服务端没给长度时是 `null` —— 界面那时就别说百分比，说"已收多少字节" */
  total: number | null
  /** 只在 `failed` 上有值：失败原因，来自后端，前端不造句 */
  message?: string
}

/** 下载回执里的发布身份（目录自报；随包目录没有 ⇒ `null`，不从数据源推导） */
export interface ReleaseIdentity {
  catalogId: string
  serial: string | null
  publishedAt: string | null
}

/**
 * 这一次字节有没有被校验过。
 *
 * - `verified`：目录登记了期望 SHA，落盘前比对通过（今天只有 MKP 预设）
 * - `notRecorded`：目录没登记期望值（`bbs_config` / `model` / `icon`）—— **没有校验**，
 *   界面不许说成"已校验"
 */
export type DownloadIntegrity = 'verified' | 'notRecorded'

/** 一次下载开始时固定的三段身份（数据源 / 发布 / 目录代次） */
export interface DownloadContext {
  /** `platform#repo@ref` 的原来那份；认不出 ⇒ `null` */
  source: { platform: string; repo: string; gitRef: string } | null
  release: ReleaseIdentity | null
  /** 目录内容指纹（对照用，不是身份） */
  catalogRevision: string
}

/** 某一个切片器账号目录没写进去的原因 */
export interface AccountFailure {
  account: string
  message: string
}

/**
 * 放入事务的回执：这次往哪几个账号目录写了、成了几份、哪几个没成。
 *
 * `failed` 为空 ⇒ 全部成功；有内容 ⇒ 界面必须把失败的那几个说出来，
 * 不许用一句「下载成功」盖过去。
 */
export interface InstallReceipt {
  fileName: string
  targets: number
  written: number
  replaced: boolean
  failed?: AccountFailure[]
}

/**
 * 一次下载的回执。**只在提交路径全部走完之后产生**：
 * 字节已经落到落点、来源记录已经写进文件尾、运行索引的结果如实带在这一格里。
 */
export interface DownloadReceipt {
  fileName: string
  /** 落点（相对内部根） */
  path: string
  sha256: string
  integrity: DownloadIntegrity
  context: DownloadContext
  /** 运行索引（`run/provenance.json`）写成没有；没写不等于下载失败 */
  indexed: boolean
  /** 顺带放入切片器的结果（另一件事）；没做 ⇒ 没有这一格 */
  placed?: InstallReceipt
}

/** 批量下载里每一份的结局。**一份出错不拖累别人**，所以按份返回，不是一次总的结果 */
export interface DownloadOutcome {
  fileName: string
  ok: boolean
  /** 失败原因同样来自后端 */
  message: string
  /** 成功那一份的回执；失败 ⇒ 没有 */
  receipt?: DownloadReceipt
}

/**
 * 一个**内置云端源**（作者 2026-10-05 拍"两个云端源"）。
 *
 * 界面摆两个固定单选就靠它 —— **用户没有输错地址的机会，这是防错的第一道**。
 */
export interface BuiltinPresetSource {
  /** `github` / `gitee` —— **id 是契约**（盘上存的就是它，别改） */
  id: string
  /** 给用户看的那一句（如「Gitee（国内直连）」） */
  label: string
  /** 这个源的 Bootstrap 地址（指向 `source.json`） */
  address: string
}

/**
 * 当前数据源（**用户选的是哪一个**，不是一个地址）
 *
 * - `mode`：`github` / `gitee` / `custom` —— 用户在三个里选，不手输；
 * - `address`：当前生效的入口地址（自定义时可能是"数据源根"，也可能是 `source.json`
 *   地址 —— **后端两种都认**，见 `runtime::source::CustomShape`）。
 */
export interface PresetSource {
  mode: string
  /** 模式名（给用户看的那一句） */
  label: string
  /** 当前生效的入口地址；空串 = 选了自定义但还没填 */
  address: string
  /** `true` = 用户自己填的（`custom`） */
  fromUser: boolean
  /** 两个内置源（没注入的那个不出现） */
  builtin: BuiltinPresetSource[]
  /** 出厂默认是哪一个（0.0.7 起 `gitee`）—— 「恢复默认」那一句要说清它是什么 */
  defaultMode: string
  /** 出厂默认那个源的地址 */
  builtinDefault: string | null
  /**
   * **规范化后的源身份**（`github#owner/repo@main`，2026-10-27）。
   *
   * 只用来显示（云端详情里"这个云端是哪个源"）；判据在 Rust 侧，前端不拿它算新旧。
   * 认不出就是 `null`。
   */
  identity: string | null
  /** 更新分支（与下载镜像分开）；`null` = 用镜像地址自带的分支 */
  branch?: string | null
}

/** 切换绑定 / 重新绑定后的本地实例范围信息 */
export interface PresetBindingResult {
  identityId: string
  path: string
  fileName: string
  logicalKey?: string | null
  basedOn?: PresetBasedOnRef | null
  upstream?: PresetUpstreamRef | null
  updateBinding: PresetUpdateBinding
  track?: PresetTrackKey | null
}

/* ---------- 界面偏好（2026-10-12） ---------- */

/**
 * 界面主题档位 —— **id 是契约**（与 Rust `runtime::app_state::ThemePref` 一一对应，
 * 盘上 / 界面 / 前端都认这三个字面量）。
 *
 * `system` = 跟随系统深浅：程序不猜操作系统此刻是深是浅，界面读
 * `prefers-color-scheme` 解析（webview 里那个才是真值）。
 */
export type ThemePref = 'light' | 'dark' | 'system'

/* ---------- 界面语言（2026-10-25） ---------- */

/**
 * 界面语言档 —— **id 是契约**（与 Rust `runtime::app_state::LocalePref` 一一对应）。
 *
 * - `system`：跟随系统（出厂档）；
 * - `zh-CN`：简体中文；
 * - `zh-TW`：繁體中文（台灣用字，2026-10-30 加）；
 * - `ja`：日本語（2026-10-30 加）；
 * - `en`：English。
 *
 * ★ 线上字面量带大写（`zh-CN`）—— Rust 那一侧是逐个 `serde(rename)`，
 *   不是 `rename_all`，改这里必须同时改那边。
 * ★ `null`（还没选过）与 `'system'`（明确点了跟随系统）分得开，与主题同一条口径。
 */
export type LocalePref = 'system' | 'zh-CN' | 'zh-TW' | 'ja' | 'en'

/* ---------- 前端那两格偏好的出厂档（2026-11-18） ---------- */

/**
 * [`MkpApi.getClientDefaults`] 的形状 —— 与 Rust `ipc::prefs::ClientDefaultsDto` 一一对应。
 *
 * 只有**前端自己拿着**的那几格（切片器 / 重新切片提示 / 操作引导）需要它：其余偏好的出厂档都在
 * 后端解（`None` 直接落成出厂值），界面拿到的就是最终值。
 */
export interface ClientDefaultsDto {
  /** `system` / `bambu` / `orca` —— 出厂档不会给 `custom`（那要一条本机路径） */
  slicer: SlicerId
  /** 保存参数后要不要弹「回切片器重新切片」那一屏 */
  guideShow: boolean
  /** 应用内操作引导（悬浮提示 + 左上角教程入口）要不要出现 */
  onboardShow: boolean
}

/* ---------- 主窗怎么摆（2026-10-17） ---------- */

/**
 * 置顶档位 —— **id 是契约**（与 Rust `runtime::app_state::PinPref` 一一对应）。
 *
 * - `off`：不置顶；
 * - `page`：**只有工艺页置顶**（切到别的页签自动解除，切回来又浮上去）；
 * - `always`：任何页面都置顶。
 *
 * ★ 档位是"用户选的"，**当刻真有没有置顶**是算出来的（`page` 档不在工艺页时就不置顶），
 *   两件事不要混成一个开关。
 */
export type PinPref = 'off' | 'page' | 'always'

/** 窗口这一族的两格账（与 Rust `ipc::window_layout::WindowPrefs` 同形） */
export interface WindowPrefs {
  /** 置顶档位 */
  pin: PinPref
  /** 现在是不是窄窗态（600 宽、贴屏幕右缘、高占可用高 90%） */
  compact: boolean
}

/* ---------- 后处理偏好（2026-10-17） ---------- */

/** 「跑完这一趟界面怎么摆」：`silent` = 后台静默不起窗，`gui` = 独立窗口（出厂）。 */
export type PostprocUiMode = 'silent' | 'gui'

/**
 * **智能塔位置**三档（2026-11-04 由 `boolean` 换掉）。
 *
 * | 档 | 模型与擦料塔相撞时 |
 * |---|---|
 * | `off`（出厂） | 按碰撞停下，原文件不动 |
 * | `auto` | **不问**，直接把塔挪到不撞的位置，挪完复检、跑完这一趟 |
 * | `ask` | 停下问一句（「自动挪塔 / 我自己挪模型」），用户点了才挪 |
 *
 * ★ 三档互斥，不是"开关 + 还问不问"两个布尔 —— 后者能拼出"关着又问"这种非法态。
 * ★ 线上字符串是契约（盘上 / DTO / 前端共用）：`TowerRelocateMode::wire()`。
 */
export type TowerRelocateMode = 'off' | 'auto' | 'ask'

/**
 * 设置页里那几档的**解析后**值（`null` 已解、量程已夹）。
 *
 * 管线读的就是这一份（经 `runtime::postproc_prefs::apply_to_ir` 写进 `ir.prefs`）——
 * 界面只负责把它画出来、改它。
 */
export interface ResolvedPostprocPrefs {
  notifyOnFinish: boolean
  uiMode: PostprocUiMode
  /**
   * **后处理那一屏在等回答时把主窗置顶**（出厂 = 开，2026-11-17）。
   *
   * 那一屏是切片器拉起来的：用户切回切片器看模型时它会被盖住，等到超时都没人看见。
   * 只影响窗口层级，**不进 IR、不改产物**。
   */
  autoTopOnAsk: boolean
  glueBottomEnabled: boolean
  /** **下方支撑余量（实验）**：涂胶段离笔下方支撑边界够远就不抬高 */
  underSupportEnabled: boolean
  /** 余量阈值（mm），量程见 `limits.underSupport` */
  underSupportMm: number
  skipVibrationCalibration: boolean
  /**
   * **屏蔽收尾退料**（AMS / AMS lite / BMCU）：开（出厂）时收尾的退料与切丝段整段不写，
   * 耗材留在喷头里；关掉时校准块会挪到退料之后，趁热先退料再降温做校准。
   */
  suppressAmsUnload: boolean
  /**
   * **直接校准不装料**：`direct_calibrate` 时把起始段的 AMS 装料整段去掉
   * （含耗材判断、切料换号、加热与挤料）。
   */
  directSkipLoad: boolean
  /** **直接校准跳过调平**：`direct_calibrate` 时删掉 `;===== bed leveling =====` 段 */
  directSkipBedLeveling: boolean
  /**
   * **收尾再收一次笔**：AMS 退料段之后把笔送回笔架。
   * 复用开头那张机型表，区别是不归零、不碰 Z —— 收尾开头已经抬到最高层之上。
   */
  endStageRetractEnabled: boolean
  beginStageRetractEnabled: boolean
  beginStageRetractZLiftMm: number
  /**
   * **校准「切笔」的安全抬升量**（mm，量程见 `limits.calibLift`）：
   * 校准块的挂笔前 / 收笔前 / 进块前都抬到 `首层 + 笔偏移 + 这一格`。
   */
  calibrationSafeLiftMm: number
  /** 调试模式：切片只产出「只跑落笔/收笔」的骨架 */
  debugModeEnabled: boolean
  debugWaitX: number
  /** 落笔等待位 X；`null` = 跟随驻点位 */
  debugMountWaitX: number | null
  debugMountX: number
  /** 收笔等待位 X；`null` = 跟随驻点位 */
  debugUnmountWaitX: number | null
  debugUnmountX: number
  debugSpeed: number
  /** 调试时动不动 Y 轴（A 系列只走 X；P 系列要站到 Y 才有得撞） */
  debugWaitY: number
  /** 落笔等待位 Y；`null` = 跟随驻点位 */
  debugMountWaitY: number | null
  /** 落笔位的 Y；`null` = 跟随落笔等待位 */
  debugMountY: number | null
  /** 收笔等待位 Y；`null` = 跟随驻点位 */
  debugUnmountWaitY: number | null
  /** 收笔位的 Y；`null` = 跟随收笔等待位 */
  debugUnmountY: number | null
  debugMoveY: boolean
  /** 这一趟重复几遍（1 = 一遍） */
  debugRepeat: number
  /** 动作到位后停几秒；`null` = 不停（那一格开关就是它） */
  debugDwellSec: number | null
  /** 到驻点的速度（mm/min），`debugUseTravelSpeed` 为真时才生效 */
  debugTravelSpeed: number
  debugUseTravelSpeed: boolean
  /** 高级模式：整段动作块自己写；`null` = 按字段生成 */
  debugCustomGcode: string | null
  zCalibrationDwellSec: number
  xyCalibrationDwellSec: number
  bedGlueEnabled: boolean
  bedGlueAllModels: boolean
  /** 预涂胶速度（mm/s，5–100），始终生效 */
  bedGlueSpeedMmS: number
  /** 预热温度（°C，1–70），始终生效 */
  bedGluePreheatTempC: number
  /** 预涂胶完成后等待多久再打第一层（秒）；0 = 不等待 */
  bedGlueWaitSeconds: number
  /**
   * **强制校准模式**：不看 3MF 里那条身份，只按模型实测外形认校准件。
   *
   * 给"手上只有模型文件、3MF 里没有 `MKPSE:Calibration`"那一类用。
   * 打开后外形对不上任何一块校准板 ⇒ 这一趟**停下**（原文件不动），
   * 报「不是校准件」并提示关掉这个开关。
   */
  forceCalibrationMode: boolean
  /** **智能塔位置**（2026-11-04 三档）：撞了是停下、直接挪、还是问一句 */
  autoTowerPosition: TowerRelocateMode
  /** **校准打擦料塔**：中途插入式一次性校准照普通模型从第一层起生成擦料塔（出厂开） */
  calibrationTowerWipeEnabled: boolean
}

/**
 * 盘上那一格（`run/app-state.json` 的 `postproc`）。
 *
 * 每一项 `null`/缺省 = **这一项从没动过** ⇒ 用出厂档
 * （与"明确选了出厂档"分得开，见 `runtime::app_state::PostprocPrefs` 的注释）。
 * 写的时候传这个形状：改一项传全量，某项给 `null` = 那一项回到出厂档。
 */
export interface PostprocPrefsWire {
  notifyOnFinish?: boolean | null
  uiMode?: PostprocUiMode | null
  /** 等回答时置顶窗口：`null` = 回到出厂档（开） */
  autoTopOnAsk?: boolean | null
  glueBottomEnabled?: boolean | null
  /** **下方支撑余量（实验）**：`null` = 回到出厂档（关） */
  underSupportEnabled?: boolean | null
  /** 余量阈值（mm）：`null` = 回到出厂档（0.5） */
  underSupportMm?: number | null
  skipVibrationCalibration?: boolean | null
  /** 屏蔽 AMS 退料：`null` = 回到出厂档（开） */
  suppressAmsUnload?: boolean | null
  /** 直接校准不装料：`null` = 回到出厂档（开） */
  directSkipLoad?: boolean | null
  /** 直接校准跳过调平：`null` = 回到出厂档（开） */
  directSkipBedLeveling?: boolean | null
  /** 收尾收笔：`null` = 回到出厂档（开） */
  endStageRetractEnabled?: boolean | null
  beginStageRetractEnabled?: boolean | null
  beginStageRetractZLiftMm?: number | null
  /** 校准抬升高度（mm）：`null` = 回到出厂档（10） */
  calibrationSafeLiftMm?: number | null
  debugModeEnabled?: boolean | null
  debugWaitX?: number | null
  debugMountWaitX?: number | null
  debugMountX?: number | null
  debugUnmountWaitX?: number | null
  debugUnmountX?: number | null
  debugSpeed?: number | null
  debugWaitY?: number | null
  debugMountWaitY?: number | null
  debugMountY?: number | null
  debugUnmountWaitY?: number | null
  debugUnmountY?: number | null
  debugMoveY?: boolean | null
  debugRepeat?: number | null
  /** 动作到位后停几秒：`null` = 不停 */
  debugDwellSec?: number | null
  debugTravelSpeed?: number | null
  debugUseTravelSpeed?: boolean | null
  debugCustomGcode?: string | null
  zCalibrationDwellSec?: number | null
  xyCalibrationDwellSec?: number | null
  bedGlueEnabled?: boolean | null
  bedGlueAllModels?: boolean | null
  bedGlueSpeedMmS?: number | null
  bedGluePreheatTempC?: number | null
  /** 预涂胶后等待时间（秒）；`null` = 回出厂（0） */
  bedGlueWaitSeconds?: number | null
  /** **强制校准模式**：`null` = 回到出厂档（关） */
  forceCalibrationMode?: boolean | null
  /** **智能塔位置**（2026-11-04 三档）：`null` = 回到出厂档（`off`） */
  autoTowerPosition?: TowerRelocateMode | null
  /** **校准打擦料塔**：`null` = 回到出厂档（开） */
  calibrationTowerWipeEnabled?: boolean | null
}

/**
 * 调试窗「默认点位」的一行。
 *
 * 数据来自随包预设的 `[toolhead]` 段（`preset::BUILTIN_PRESETS`），
 * 不是前端抄的一份快照 —— 版本 id、落笔位、收笔位、等待位 Y 都跟着预设走。
 */
export interface DebugAnchorRow {
  /** 版本 id（预设文件名里 `机型-` 之后那段，小写） */
  variant: string
  mountWaitX: number
  /** `null` = 预设没写这一格（跟随驻点位） */
  mountWaitY: number | null
  mountX: number
  unmountWaitX: number
  /** `null` = 预设没写这一格 */
  unmountWaitY: number | null
  unmountX: number
}

/** 一台机型的全部版本，组内顺序 = 随包预设的文件名顺序 */
export interface DebugAnchorMachine {
  machine: string
  rows: DebugAnchorRow[]
}

/**
 * 「恢复默认」对话框里客户端壳那几项的一侧（当前 / 出厂）。
 *
 * 与 `PostprocPrefsView` 分开：那 15 项走 `getPostprocPrefs`，这几项是 app-state 的
 * 其它格（主题 / 语言 / 自动清理 / 自动检查更新 / 预设页三项 / 数据源覆盖）。
 */
export interface ClientPrefsSlice {
  theme: string
  locale: string
  autoCleanHistory: boolean
  autoCheckUpdate: boolean
  copiesFollowCloud: boolean
  autoCopyScript: boolean
  autoUseAfterDownload: boolean
  /** 数据源：`gitee` / `github` / `custom:<地址>` */
  source: string
}

/** `getClientPrefsView` 的回执：两列并排（左边现在、右边出厂） */
export interface ClientPrefsView {
  current: ClientPrefsSlice
  factory: ClientPrefsSlice
}

/** `getPostprocPrefs` 的回执：盘上原样 + 解析后 + 量程。 */
export interface PostprocPrefsView {
  raw: PostprocPrefsWire
  resolved: ResolvedPostprocPrefs
  /**
   * **出厂档**（全 `null` 解析出来的那一份）：`[Prefs]` 那 12 项 + 通知 / 显示方式 /
   * 置顶 / 强制校准这 4 项（后者来自同一份文件的 `[Client]` 段）。
   *
   * 设置页「恢复默认」的对比要用它 —— 只写「出厂」两个字，用户看不出点完变成
   * 开还是关、数字多少。调试动作那组不在这里（它有自己的恢复）。
   */
  factory: {
    notifyOnFinish: boolean
    uiMode: PostprocUiMode
    autoTopOnAsk: boolean
    forceCalibrationMode: boolean
    skipVibrationCalibration: boolean
    suppressAmsUnload: boolean
    directSkipLoad: boolean
    directSkipBedLeveling: boolean
    endStageRetractEnabled: boolean
    beginStageRetractEnabled: boolean
    beginStageRetractZLiftMm: number
    calibrationSafeLiftMm: number
    zCalibrationDwellSec: number
    xyCalibrationDwellSec: number
    underSupportEnabled: boolean
    underSupportMm: number
    glueBottomEnabled: boolean
    bedGlueEnabled: boolean
    bedGlueAllModels: boolean
    bedGlueSpeedMmS: number
    bedGluePreheatTempC: number
    bedGlueWaitSeconds: number
    autoTowerPosition: string
    /** 校准打擦料塔：出厂开 */
    calibrationTowerWipeEnabled: boolean
  }
  /** 量程来自后端，界面**不另写一份** */
  limits: {
    zDwell: { min: number; max: number }
    xyDwell: { min: number; max: number }
    zLift: { min: number; max: number }
    calibLift: { min: number; max: number }
    underSupport: { min: number; max: number }
    bedGlueSpeedMmS: { min: number; max: number }
    bedGluePreheatTempC: { min: number; max: number }
    bedGlueWaitSeconds: { min: number; max: number }
  }
}

/* ---------- baseline + 对比台（2026-10-08） ---------- */

/**
 * 云端预设的一个版本（云端表按预设归组之后，组内的每一行）。
 *
 * ★ **这不是"过时判定"**：它说的是"云端登记过这一版、我这一版下过没有"，
 * 不是"你那份该更新了"。用户自己那份是完整、可继续使用的一份，系统不替他更新。
 */
export interface CloudVersion {
  /** 归属的云端预设文件名（`A1-fast.toml`）—— 界面按它归组 */
  fileName: string
  /** 内容摘要（版本的唯一身份）。**界面不显示** —— 用户没必要看见哈希 */
  sha256: string
  /** 云端**发布日期真值**（该版正文文件头的 `# release_time`）。`null` = 还没下载，拿不到 */
  releaseTime: string | null
  /** 目录代时间（`catalog.publishedAt`）—— 兜底，界面上标明是"目录发布时间" */
  publishedAt: string | null
  /** 这一版本机下过没有（= 隐藏 baseline 里有它） */
  downloaded: boolean
  /**
   * 这一版是**当前目录登记的那一版** —— 只有它的「下载」真能拿到（历史版本没法按摘要重下）。
   * 界面据此决定给不给「下载」：历史版本没下过也给不出一个真能成的动作。
   */
  current: boolean
}

/** 一次参数改动：参数 key + 目标值的字符串形式（形态由注册表决定，前端**不拼 TOML**） */
export interface ParamEdit {
  paramKey: string
  value: string
}

/** 一份用户预设的参数值（对比台里的一列） */
export interface PresetParamValues {
  /** 相对用户根的路径（`presets-local/A1-fast-2026-10-15.toml`） */
  path: string
  fileName: string
  /** 参数 key → 控件看得懂的值（`-1.5` / `true` / `standard` / 多行 G-code） */
  values: Record<string, string>
  /** 这一份读不出来时的一句人话（此时 `values` 是空表） */
  problem: string | null
}

/* ---------- 逐参数「云端更新」（2026-10-09） ---------- */

/**
 * 一个参数上"我做过的那次决定"。
 *
 * `adopt` = 采用云端新值（文件里那一项已经写成云端新值）；
 * `hold` = 明确保持本地值（文件里那一项一个字没动）。
 * 两者都把这一项的水位推到当时的云端版 —— 于是同一版不会再挂着，云端再改才会重新进待处理。
 */
export type ParamDecisionKind = 'adopt' | 'hold'

/** 一个参数上的四方账。`null` = 这一格没有值（**不是空串**：文件里没有这一项就是没有） */
export interface ParamSyncEntry {
  /** 参数 key（注册表的键，与 `RecipeParam.key` 同一套） */
  key: string
  /** 我这份文件里现在写着的值 */
  local: string | null
  /**
   * 云端**旧值**：我上次处理到的那一版云端里这一项是什么。
   *
   * ★ 它跟着"处理水位"走 —— 采用/保持之后水位推到当前版，这一格就等于 `cloudNew`。
   * 所以它**不拿来当界面上的「上次云端」**：那一格看 `origin`。
   */
  baselineOld: string | null
  /**
   * **上次云端值**（2026-10-31 的滚动记录）：我上次从云端拿到的那一版里这一项是多少。
   *
   * 只在两个时刻动：① 用户第一次把这一项改得与云端不同（记那版的值）；
   * ② 整份对齐到新云端（滚成被换下来的那版）。**不会被采用/保持推进**。
   * `null` = 还没记过（旧档 / 从没改过）⇒ 界面退回 `baselineOld`。
   */
  origin: string | null
  /** 云端**当前最新值**。云端当前版字节不在本机 ⇒ `null`（界面照实说"还没取回来"） */
  cloudNew: string | null
  /** 云端改过这一项、而我还没处理 */
  pending: boolean
  /**
   * **这一项是冲突**（2026-10-10）：云端新版改了它、**我也改过它**，
   * 两边的值还不一样。更新时这类项**必须让用户选**（使用新版值 / 保留本地值）；
   * 不是冲突的（云端改了、我没动）点「更新」就可以直接按新版采用。
   */
  conflict: boolean
  /** 我已经对**当前云端版**处理过这一项 */
  decided: ParamDecisionKind | null
}

/**
 * 「说明与字段」那一类变化（非参数值）：注释改了什么、新增了哪些字段。
 * 云端没给这一格（旧后端 / 还没算）时为 `null`，界面退回一句总说明。
 */
export interface ParamSyncNotes {
  /** 改动的注释：哪一项、改前 → 改后（空串 = 原本没有 / 现在没有） */
  comments: { key: string; before: string; after: string }[]
  /** 新增的字段（注册表键） */
  addedFields: string[]
}

/**
 * 一份用户预设的「云端更新」总账。
 *
 * 三方 = **我这份文件 / 云端旧值（我上次处理到的那一版） / 云端当前最新版**。
 * 用户看不见"旧值是哪一版"这种话 —— 界面上只说"云端旧值 → 云端新值"。
 */
export interface PresetParamSync {
  /** 相对用户根的路径（`presets-local/A1-fast.toml`） */
  path: string
  fileName: string
  /** 这份预设自己的归属（文件头两行归一化后的）。认不出是 `null` */
  machineId: string | null
  versionId: string | null
  /** 云端那一份的文件名（`A1-fast.toml`）。认不出是 `null` —— 那就比不出云端更新 */
  cloudFileName: string | null
  /** 我这份当初基于的那一版云端的发布时间（给人看的） */
  basedOnReleaseTime: string | null
  /** 我这份当初基于的那一版云端预设版本号（`0.0.20.7`）；来源记录没记 / 旧记录 ⇒ `null` */
  basedOnReleaseVersion: string | null
  /** 云端当前版的发布时间（给人看的）。拿不到是 `null` */
  currentReleaseTime: string | null
  /** 云端当前版的预设版本号（`0.0.20.8`）；认不出 / 无发布条目 ⇒ `null` */
  currentReleaseVersion: string | null
  /** 云端当前版的字节**在本机可用**（可用就能逐项比） */
  cloudReady: boolean
  /** 用户改过机型 / 版本 ⇒ 永久脱离：不比较、不给逐项采用入口 */
  ownAttribution: boolean
  /** 云端换版了：当前版与我这份当初那一版不是同一份 */
  versionAdvanced: boolean
  /** 待处理条数（= `entries` 里 `pending` 的条数） */
  pendingCount: number
  /** 逐参数的四方账，顺序与参数定义一致 */
  entries: ParamSyncEntry[]
  /** 「说明与字段」的变化明细（注释改动 / 新增字段）；缺省或 `null` 时界面退回一句总说明 */
  notes?: ParamSyncNotes | null
}

/** 一条要落下去的决定 */
export interface ParamDecision {
  paramKey: string
  kind: ParamDecisionKind
  /** 决定作出前的本地值与冲突标记（保存草稿后再应用决定时，历史快照仍能还原用户看到的这一项） */
  snapshot?: { local: string | null; conflict: boolean } | null
}

/* ——— 后处理钩子那一趟（切片器导出 G-code 时起的那个进程）———
 *
 * 几个形状与 Rust 侧 `hook_ui` 里的 `FactsPayload` / `ProgressPayload` /
 * `QuestionPayload` / `FinishedPayload` / `RunSnapshot` 一一对应
 * （两边没有编译器，靠这里的注释对齐）。
 */

/**
 * 开场那几个事实（那一屏左栏那张表）。
 *
 * **只报开跑那一刻就确定的那几格**：总层数要 pass1 刮出来、擦料塔类型要 support 步的
 * 判据定 —— 那两个不在这一条里（`Finished` 之前拿不到，编一个比空着糟）。
 */
export interface PostProcessFacts {
  /** G-code 自报的机型（`; printer_model` 那一档） */
  gcodeMachine: string
  /** 预设那份的机型（维度与打印边界按它算） */
  presetMachine: string
  /** 生效耗材类型（实际用槽的那一份） */
  filamentType: string
  /** 耗材事实；老钩子没有这一格 ⇒ 不摆多材料摘要 */
  materialFacts?: MaterialFacts
  /** 支撑设置事实；老钩子没有这一格 ⇒ 不做支撑设置提醒 */
  supportSettings?: SupportSettingsFacts
  /** 输入 G-code 的字节数 */
  fileSizeBytes: number
  /** 喷嘴直径（mm） */
  nozzleDiameter: number
  /** 层高（mm）—— 常规层高那一档 */
  layerHeight: number
  /** 涂胶速度（mm/s）——「切片与预估」那一格（跑着的时候就摆）；旧版钩子不报就不摆 */
  glueSpeed?: number
  /**
   * 切片软件 —— 跑着的时候只有预设里那个**名字**（如 `"BambuStudio"`）；
   * 带版本号的完整串要等 pass1 扫输入头行，那是跑完的 `result.slicer`。
   */
  slicer?: string
  /**
   * **切片器自报的预估总时长**（秒）—— 输入头 `; total estimated time: 3h 22m 55s` 那一行。
   *
   * 「切片与预估」栏的「预估打印时间」用它（跑着的时候就摆）；跑完之后那一格换成内核
   * 重算的（`result.printTimeSeconds`）—— 两个数不一样是正常的：**这是切片器说的、
   * 那是内核说的**（报告页也是两个都摆）。头里没有这一行就不摆。
   */
  slicerPrintTimeSeconds?: number
  /**
   * **点位测试那一趟的动作参数**（正常那一趟缺键）。
   *
   * 开跑前那一屏的「说明」页要摆的就是它（驻点 / 落笔 / 收笔 / 速度 / 测哪些）——
   * 与跑完的 `result.debug` 同一份结构，只是这一份在开场就送到了。
   */
  debug?: DebugPlan | null
  /**
   * 这一趟 `--Toml` 指的预设落点（2026-12-26）：结果屏长按四格 hero 满格后打开它的
   * 「修改参数」模态框时靠它认这一份预设。落在用户根下是相对路径（`presets-local/…`，
   * 与预设表同键），否则是绝对路径；旧钩子 / 预览没有这一格。
   */
  presetPath?: string
}

/** 一条进度。**全局百分比不在这里** —— 阶段名与权重是界面的事（见 `app/postprocess/steps.ts`） */
export interface PostProcessProgress {
  /** 阶段 id（内核的稳定标识：`input` / `pass1`…） */
  step: string
  /** 步内比例 `0..1`；`null` = 这一步此刻给不出比例 */
  fractionInStep: number | null
  message: string
}

/** 要用户回答的一个问题 */
/** 问句里的一颗按钮（与 Rust `hook_ipc::QuestionChoice` 逐字对齐） */
export interface PostProcessChoice {
  /** 回给钩子的 id：`keep` / `stop` / `print` / `direct` … */
  id: string
  label: string
  /** 一行补充说明（后果 / 何时选它） */
  hint?: string
  /** `true` = 主按钮 */
  accent: boolean
}

export interface PostProcessQuestion {
  /**
   * 问题种类：`machine-mismatch` = 机型不匹配（「继续 / 停下」）；
   * `calibration-mode` = 校准件怎么跑；`calibration-not-a-model` = 校准 3MF 里这一盘
   * 不是校准模型（答 `force-print` 按普通模型继续）；`tower-relocation` / `debug-plan` 同理；
   * `material-notice` = 耗材提醒；`support-notice` = 支撑设置提醒（两者都是停止处理 / 强制继续）。
   *
   * ★ 字段名是 `questionKind` 而不是 `kind`（2026-10-17 真机事故）：线上的枚举标签
   * 已经叫 `kind`（`{"kind":"question",…}`），payload 再来一个同名键，解析会报
   * `duplicate field 'kind'` 并把这一条**整条丢掉** —— 界面上就是"没有选择框"。
   */
  questionKind: string
  text: string
  /**
   * **可选答项**（2026-10-17 泛化）：空 / 缺省 = 用默认那两颗按钮（机型那一问）；
   * 非空 = 照这张表画按钮，点哪颗就把它的 `id` 回给钩子。
   *
   * 文案由后端给（后端才知道每个选项对管线意味着什么），界面不按 id 猜。
   */
  choices?: PostProcessChoice[]
  /**
   * 没人作答时**什么时候自动按"不跑"收场**（unix 毫秒；`0` = 这一问不会自己超时）。
   *
   * 界面据此显示倒计时（「1 分 52 秒后自动终止」）。给绝对时刻、不给"还剩几秒"：
   * 补推那一趟也照着同一条数，不会重新从头开始数。
   */
  deadlineUnixMs?: number
  /**
   * **挪塔那一问附带的画布几何**（2026-10-18）：只有 `tower-relocation` 这一问有，
   * 别的一问没有这一格 ⇒ 缺省。界面照它画俯视图与坐标。
   */
  geo?: RelocateGeo | null
  /**
   * **要现场填的一组数值**（2026-11-11，调试那一问）。
   *
   * 空 / 缺省 = 这一问只有按钮；非空 = 除了按钮还要画这些输入框，
   * 答复时把改后的值一并带回（`answerPostProcess` 的第三个参数）。
   */
  fields?: PostProcessQuestionField[]
  /** 无稀疏层碰撞那一问的图示几何（独立于旧 `geo`） */
  compact?: CompactTowerQuestionPayload | null
}

/** 问句里的一个数值输入框（与 Rust `hook_ipc::QuestionField` 逐字对齐） */
export interface PostProcessQuestionField {
  /** 钩子按它读回填好的值 */
  key: string
  label: string
  /** `mm` / `mm/min` / 空 */
  unit: string
  value: number
  min: number
  max: number
  step: number
}

/**
 * 挪塔那一问的**画布几何 + 坐标**（机器坐标 mm；**不取整** —— 作者：「可以显示坐标，
 * 不用整数也可以的」）。
 */
export interface RelocateGeo {
  /** 碰撞那一整套事实（与报告页俯视图同一份结构 ⇒ 界面复用同一个画布） */
  collision?: ReportCollision | null
  /** **挪塔记录**（2026-10-18）：走到了那一问才有；旧记录读到 `null` ⇒ 整块不摆 */
  relocation?: RelocationRecord | null
  /** 自动摆塔算出来的塔**左下角**；`null` = 板子摆不下（那就没有"自动挪塔"这颗按钮） */
  candidate?: [number, number] | null
  /** 现在塔的左下角（`wiper_x` / `wiper_y`） */
  current: [number, number]
  /** 统一擦料塔事务记录（压缩/非压缩） */
  txn?: TowerTxnRecord | null
}

/**
 * **挪塔记录**（2026-10-18）：报告页 / 执行记录照着它说"塔怎么挪的"。
 *
 * 与 `_meta.json` 的 `relocation` 逐字段对齐（Rust `#[serde(rename_all = "camelCase")]`）。
 * 只有真的走到"挪塔那一问"时才有这一格；别的记录读到 `null` ⇒ 整块不摆。
 */
export interface RelocationRecord {
  /** 用户当时选了什么：自动挪塔 / 自己挪模型 / 没答（超时）/ 板上没位 */
  choice: 'relocate' | 'model' | 'timeout' | 'unavailable'
  /** 塔左下角，挪之前（mm，**不取整**） */
  from: [number, number]
  /** 塔左下角，挪之后；没挪 = `null` */
  to?: [number, number] | null
  /** 直线位移（mm）；没挪 = `null` */
  movedMm?: number | null
  /** 挪之前的冲突点数 */
  beforeConflictCount: number
  /** 挪完复检的冲突点数（没挪 = `null`） */
  afterConflictCount?: number | null
  /** 挪完复检过没过（`null` = 没挪） */
  verified?: boolean | null
  /** 这一趟用的塔高（mm）—— 斜肋塔的底座随它变大 */
  towerHeightMm: number
  /**
   * **挪之前那一份碰撞事实**（2026-10-18）：报告页拿它画「现在 / 挪后」两幅俯视图。
   * 成功那趟 `collision` 是 `null`（撞了就走不到成功出口），所以事实跟着记录走。
   */
  before?: ReportCollision | null
}

/** 那一趟的结论 */
/** 校准排列调整说明（2026-12-27，`PostProcessResult.calibAdjust`） */
export interface CalibAdjustNotice {
  /** 目前只有 `"rectGlue"`（第 7 盘矩形涂胶） */
  kind: 'rectGlue' | string
  /** 本次所选校准精度 / 每列偏移步距（mm：0.2 / 0.5 / 1.0 / 2.0） */
  precision: number
  /** 总槽位数（含最右预留格）：2.0→7，0.5/1.0/0.2→9 */
  slots: number
  /** 实际生成涂胶路径的格数（0.2 预留最右 1 格 → 8） */
  activeCount: number
  /** 最右槽位是否预留 */
  reservedRight: boolean
  /** 相邻矩形中心距（mm）= 基准间距 + precision */
  spacing: number
  centerX: number
  centerY: number
  /** 实际涂胶最左 / 最右格相对 0 点的偏移（mm） */
  maxLeftOffset: number
  maxRightOffset: number
  /** 预留槽位相对 0 点的偏移（mm）；无预留为 null/缺省 */
  reservedOffset?: number | null
}

/** 校准档表命中提示（2026-12-24，`PostProcessFinished.calibTableNotice`） */
export interface CalibTableNotice {
  /** 命中那份档表的取回日期时间标签；出厂份为 `null` */
  matchedDateLabel: string | null
  /** 命中那份档表的 sha256 */
  matchedSha256: string
  /** 命中的是不是最新 OTA 档表（`false` ⇒ 提示校准件较旧） */
  isLatest: boolean
}

export interface PostProcessFinished {
  ok: boolean
  /** 用户按了停止（或 Ctrl-C）—— 不是"失败"，说法不一样 */
  cancelled: boolean
  /** **原因**（人话）。稳定错误码已经从这句里剥走了，单独给 `code` ——
   * 整句码塞给用户，他读不到到底哪儿不对 */
  message: string
  /** 稳定错误码（`E_*_NNN`，报问题时带上它）。取消与没有码的几句是 `null` */
  code: string | null
  /** 停在哪一阶段（内核的阶段 id，界面转中文名）；还没出过进度时是 `null` */
  stage: string | null
  /** 给切片器的退出码（0 成功 / 1 失败或取消 / 2 输入·预设错） */
  exitCode: number
  elapsedMs: number
  /** 产物落点（成功时就是输入那一份 —— 原地覆盖） */
  output: string | null
  warnings: string[]
  /**
   * 校准件那一趟选了哪种跑法：`print` = 先打印再校准（模型原样）/ `direct` = 直接校准
   * （去掉打印件）。不是校准件 = 缺省。
   *
   * 两种**都是成功**，界面同一个成功屏，只有那一句结论文案按它分开说。
   */
  calibChoice?: 'print' | 'direct'
  /**
   * **碰撞那一趟的画布几何**（2026-11-04）：失败那屏的「说明」页要把上面那张红卡
   * 换成"现在 / 挪后"两幅俯视图 —— 画它要塔框 / 模型框 / 可打印区这一整套，
   * 与「每次提问」那张卡**同一份结构**（`RelocateGeo`）。
   *
   * ★ 不是撞塔的趟 ⇒ 缺省，那一块不摆（与从前一字不差）。
   */
  geo?: RelocateGeo | null
  /**
   * **这一趟挪过塔的记录**（2026-11-04）。
   *
   * 与归档 `_meta.json` 的 `relocation` **同一份**（Rust `archive::RelocationRecord`）。
   * 有它 ⇒ 那一屏摆「现在 / 挪后」两幅俯视图 + 挪动距离；没有 ⇒ 那一块不摆（旧记录一字不差）。
   *
   * ★ 为什么要走结算消息：`auto`（开）档**不弹问句**，界面上没有 `question.geo`，
   *   于是"塔被挪到哪"只有这条消息带得来（作者：开了自动也得把塔的移动显示出来）。
   */
  relocation?: RelocationRecord | null
  /**
   * **越界那一趟的俯视几何**（2026-11-19）：与归档 `_meta.json` 的 `boundary`
   * **同一份**（Rust `archive::BoundaryRecord`）。
   *
   * 有它 ⇒ 结果屏多一页「说明」，摆"超出范围那块标红 + 每块一支箭头"那张图；
   * 别的失败 / 成功 ⇒ `null`，那一页不摆（与从前一字不差）。
   */
  boundary?: ReportBoundary | null
  /** **无稀疏层这一趟的记录**（成功 / 失败都带）；开关关着 = 缺省 */
  noSparseTower?: CompactTowerRecord | null
  /** **统一擦料塔事务记录**（成功 / 失败都带） */
  towerTxn?: TowerTxnRecord | null
  /**
   * **结果读数**（那一屏「结果」几扇要摆的读数：指标条 + 擦料与胶水消耗那几格）。
   *
   * 内核在成功那一条里报上来（Rust 侧 `hook::result_facts`，值就是归档那份事实：
   * `detail.glue` / `detail.slicer` / `printTime`）；失败 / 取消没有这一段
   * （内核还没把那几个数算出来）。界面按"有哪几格摆哪几格"渲染。
   *
   * ★★ **必须写成 `| null`**（2026-10-17 实测踩到）：Rust 侧这一格是
   *   `Option<...>`，序列化出来是**显式的 `null`**、不是省略这个键。
   *   只写 `?`（= `| undefined`）的话，判空写成 `res !== undefined` 就是一路假安全 ——
   *   线上真的会传 `null` 进来，然后在 `res.penX` 上当场抛。
   */
  result?: PostProcessResult | null
  /** 校准档表命中提示（2026-12-24）：命中历史/出厂旧件时前端提示并给跳转校准页按钮 */
  calibTableNotice?: CalibTableNotice | null
}

/**
 * 结果读数（`PostProcessFinished.result`）—— 字段全是可选的：
 * 内核报到哪几格，界面就摆哪几格（没到的不摆，不编）。
 *
 * **口径：全是原始数值**（mm / mm·s⁻¹ / 秒）—— 文案是界面的事，与报告页同一个规矩
 * （那边读归档也是拿数值自己格式化）。换算只在 Rust 侧做过一次：涂胶速度的
 * mm/min → mm/s（`archive::glue_speed_of`，全仓唯一换算点）。
 */
export interface PostProcessResult {
  /** 笔偏移 X / Y / Z（mm）—— 预设里那一组（`detail.glue.penOffsetX` …） */
  penX?: number
  penY?: number
  penZ?: number
  /** 涂胶速度（mm/s，界面按整数原样显示，如 `"70 mm/s"`） */
  glueSpeed?: number
  /**
   * 预估打印秒数。**有界面时它是后补的**：钩子必须立刻退出（切片器在等退出码），
   * 打印时间交给常驻进程算 —— 算完由 `postprocess-print-time` 那条事件补上这一格
   * （见 `usePostProcessRun`）。所以成功那一刻它常常先是 `undefined`。
   */
  printTimeSeconds?: number
  /** 总耗材（g）—— 结果屏「预估打印时间 / 耗材」斜杠后面的克数，与报告「总耗材」同一个数 */
  filamentTotalGrams?: number
  /** 涂胶总长（mm）—— 报告页「涂胶」那一组的头一格（同一口径，不换算成体积） */
  glueLengthMm?: number
  /** 切片软件（`"BambuStudio 02.08.02.60"` —— pass1 从输入头行刮到的完整串） */
  slicer?: string
  /**
   * **这一趟开着热床预涂胶**：产物里插了涂胶块，打印时那支笔会真的在板面上走一圈。
   *
   * 结果屏拿它先摆一句"盯住首层"——涂胶那一段没人看着就可能划伤打印板。
   * 缺 = 不知道（回放 / 老钩子）⇒ 不提示；`true` 才提示。
   */
  bedGlue?: boolean
  /**
   * 层厚的**最小 / 最大**（mm）—— 两个一样 = 固定层高。
   *
   * 缺 = 层数太少量不出来（或老钩子没这两格）⇒ 界面退回开场事实里那个标称
   * `facts.layerHeight`。**可变层高（自适应）只有跑到 pass1 数完 `; Z_HEIGHT:` 才知道**：
   * 输入头里那一行 `; layer_height = 0.2` 写的仍是标称值，照它显示等于没说
   * （作者 2026-11-08：「如果用户开了可变层高怎么办？……层高是多少多少到多少多少」）。
   */
  layerHeightMin?: number
  layerHeightMax?: number
  /**
   * **调试那一趟的动作参数**（正常那一趟是 `null`）。
   *
   * 结果页要摆的正是问句里那行概要（驻点 / 落笔 / 收笔 / 速度）——
   * 有它的时候「预估打印时间」「涂胶总长」**不摆**：那两个数是从原文件算的，
   * 而这份产物只跑笔的动作（作者 2026-11-12：「把那些对应的坐标也显示出来」、
   * 「预估打印时间、胶总长这些就是不要了」）。
   */
  debug?: DebugPlan | null
  /** 本次校准的排列/偏移调整说明（矩形涂胶盘显示“中间对齐、每列偏移多少”） */
  calibAdjust?: CalibAdjustNotice | null
}

/**
 * 调试动作参数（Rust `postprocess::ir::types::DebugIr` 的镜像）。
 *
 * ★ 字段名是 **snake_case**：那个结构没有 `rename_all`，序列化出来就是 Rust 的字段名
 *   （与 `_meta.json` 的 `detail.debug` 同一份形状）。
 */
export interface DebugPlan {
  /** 驻点位：调试循环从这里出发，收口也回到这里 */
  wait_x: number
  wait_y: number
  /** 落笔等待位 X。`null` = 跟随驻点位 */
  mount_wait_x?: number | null
  mount_x: number
  /** 收笔等待位 X。`null` = 跟随驻点位 */
  unmount_wait_x?: number | null
  unmount_x: number
  /** 动作行的移动速度（mm/min） */
  speed: number
  test_mount: boolean
  test_unmount: boolean
  /** 这一趟重复几遍（`0` 与 `1` 等价） */
  repeat: number
  /** 要不要动 Y 轴 */
  move_y: boolean
  /** 高级模式：整段动作块由用户写。非空时上面的坐标不作数 */
  custom_gcode?: string | null
}

/**
 * 延后的打印时间**补算完了**（事件 `postprocess-print-time`）。
 *
 * 只补那一格：值落进 `PostProcessFinished.result.printTimeSeconds`，
 * 界面上「预估打印时间」那一行由它亮起来（补算失败就不发这条 —— 那一格继续空着）。
 */
export interface PostProcessPrintTime {
  /** 预估打印秒数（与管线内同一口径：同一个 `printtime::estimate` + 同一组 Options） */
  totalSeconds: number
}

/**
 * 新一趟的开场（事件 `postprocess-started`）。
 *
 * 界面据此把上一趟的结论与"我关过了"一起清掉 —— 窗口是常驻的、结论会留到下一次顶掉它
 * （旧世代同一条），所以"新的一趟开始了"必须有个明确的开场信号。
 */
export interface PostProcessStarted {
  presetName: string
  gcodeName: string
  /** 这一趟是开发台演出来的 ⇒ 界面把真业务按钮禁掉、标「预览模式」（见 `PostProcessRun.preview`） */
  preview: boolean
}

/**
 * 钩子那一趟的**全量快照**：窗口起来时读一次，之后跟着事件走。
 *
 * 只靠事件是不够的：窗口起来时那一趟可能已经跑到一半、甚至已经跑完（早期的失败尤其快）。
 */
export interface PostProcessRun {
  presetName: string
  gcodeName: string
  /** 开场那几个事实（左栏那张表）；那一趟在报事实之前就结束了 ⇒ `null` */
  facts: PostProcessFacts | null
  question: PostProcessQuestion | null
  progress: PostProcessProgress | null
  finished: PostProcessFinished | null
  /**
   * 这一屏是**开发台演出来的**（不是真钩子跑出来的）。
   *
   * `true` 时那一屏把真业务按钮（停止 / 后台运行 / 强制继续 / 终止）**禁掉**
   * 并标上「预览模式」—— 那些按钮走的是真钩子回写线，预览里点了只会如实报
   * "现在没有在跑后处理"（作者 2026-10-14：预览就明确是预览，不许点出真业务）。
   */
  preview: boolean
  /**
   * **界面自己造出来的回放**（2026-10-27）：报告页拿一份归档记录摊成"当时那一趟"，
   * 点开看进度、耗时、明细与收尾。它同样不接真业务，但文案说「回放」不说「预览」。
   *
   * 只由前端置位，**后端永远不下发这个键**。
   */
  replay?: boolean
  /**
   * 快照里这份问句，事件**有没有送到过界面**（2026-10-17）。
   *
   * `false` = 读快照与订阅事件这两条路里，订阅慢了（钩子推问句和开始等答复之间没有
   * 间隙，先后全看运气）—— 界面得喊一声 `replayPostProcessQuestion` 补推一次，
   * 否则就是"一片空白地等"，直到钩子那侧超时按不跑处理（作者真机看到的就是这个）。
   */
  questionEmitted: boolean
}

/**
 * 首页「复制后处理脚本」那**一整条命令**的现况（`getPostProcessCommand` 的答案）。
 *
 * # 两个概念分开（2026-10-10 作者裁定）
 *
 * - **按钮常驻**：界面规则 —— 不拿 `ready` 决定摆不摆按钮，只拿它显示"现在能不能抄"；
 * - **命令能不能给**：`ready` 由两条**真实事实**决定（本程序自己 + 预设真在本机）。
 *   `ready: false` 时**没有命令、没有路径**，只有一句 `reason`（可直接显示）。
 *
 * 前端不拼任何一段路径、也不长期缓存命令：点一下向后端现要一次，状态一变再要一次
 * （下载 / 应用 / 换份都可能把指向换掉）。当前平台 / 当前实例 / 真实落点现拼 ——
 * macOS 用 macOS 的可执行物与落点，Windows 用 Windows 的，两个平台同一份代码。
 */
export interface PostProcessCommand {
  /** 两个事实都成立才有命令 */
  ready: boolean
  /** `ready` 时 = 整条命令（`"<exe>" --Toml "<toml>" --Gcode`）；否则没有 */
  command?: string
  /** `ready` 时 = `--Toml` 指的那份预设的**本机绝对路径**（给人看）；否则没有 */
  toml?: string
  /** 不能给时的一句人话（为什么 + 下一步做什么）；能给时没有 */
  reason?: string
}

/**
 * 「放进切片器」这一次干了什么（[`MkpApi.copyToSlicer`] 的返回值）。
 *
 * `replaced: true` = 有目标那儿原来已经有一份同名的，这一手把它**换成了**我们这份
 * （2026-10-13 作者改判：同名就覆盖）；`false` = 全是新建。提示条按它说话 ——
 * 「替换掉了你别的东西」与「新放了一份」是两件事，不合并成一句"已放入"。
 *
 * `targets` = 这一手**写进了几个账号目录**：切片器读的是当前登录那个账号的目录，
 * 所以一次写全所有账号目录 —— 提示条按它说清去处。
 */
export interface CopyToSlicerOutcome {
  replaced: boolean
  targets: number
}

/**
 * 能往里放的切片器 —— 就是 [`SlicerId`] 里那两个**有自己预设目录**的档。
 *
 * 写成 `Extract` 而不是另抄一遍联合类型：抄一遍就会有一天少一个档。
 * `system` / `custom` 是"用哪个程序打开模型"的档，没有自己的账号目录。
 */
export type SlicerTarget = Extract<SlicerId, 'bambu' | 'orca'>

/**
 * 一份预设落在**某个切片器的某个账号目录**里的实况
 * （[`MkpApi.getSlicerPlacements`] 一行）。
 *
 * `account` 是切片器自己分的目录名（数字 uid / `default` / `BBL` …）；`placed` =
 * 那个目录里**现在**真有这份文件 —— 在系统文件管理器里删掉之后它就会变 `false`。
 */
export interface SlicerPlacement {
  /** 哪个切片器 —— 框里按它分组 */
  slicer: SlicerTarget
  account: string
  /** 那个 `process` 目录的绝对路径（界面显示用，也是「打开文件夹」的落点） */
  path: string
  placed: boolean
}

/**
 * 「这份放进了哪些账号目录」—— 「查看放入情况」那个框的全部数据。
 *
 * 列的是**放入会写的那些目录**（含还没建出来的 `default/process`）：不存在的那一格
 * 也列出来、`placed: false` —— 用户要看到「还有这一处没放」。
 *
 * **自己那一档排在最前**，本机装了的另一个切片器（OrcaSlicer）跟在后面 —— 那一档可以
 * 手动放，但它不是"这份预设有没生效"的判据（字段表是另一套，界面会说清）。
 * `available: false` = 本机没有**自己那一档**的 `user/` 目录，`reason` 是那句人话。
 */
export interface SlicerPlacements {
  available: boolean
  reason: string | null
  dirs: SlicerPlacement[]
}

/* ---------- 切片软件（2026-10-13 第二刀：「其他应用…」从磁盘指定） ---------- */

/**
 * 打开模型用哪个切片软件（`app/shared/slicer.ts` 里那份 `SlicerId` 与它**逐字对齐**）。
 *
 * - `'system'` = 跟随系统关联（不指定应用，没选过时就是它）
 * - `'bambu'` / `'orca'` = 内置的两家
 * - `'custom'` = 用户**从磁盘指定**的那个 —— 路径随 `slicerApp` 一起给
 *   （见 [`MkpApi.openModel`]）
 */
export type SlicerId = 'system' | 'bambu' | 'orca' | 'custom'

/**
 * 一个切片软件：用户从磁盘挑的那个（[`MkpApi.pickSlicerApp`]），
 * 或系统当前关联的那个（[`MkpApi.getSystemSlicerApp`]）。
 *
 * `path` 是**可执行物**（macOS 是 `.app` 包、Windows 是 `.exe`）。`name` 在取它的
 * 那一刻就该取好（列目录时取 / 问系统时取）—— 界面直接拿来显示（下拉里那一条），
 * 不再让谁去解析路径。
 */
export interface SlicerApp {
  /** 显示名（如 `PrusaSlicer`） */
  name: string
  /** 可执行物绝对路径 */
  path: string
}

/** 回收站里的一条：删掉的用户预设 + 它的来源记录 */
export interface RecoveryEntry {
  id: string
  /** 原相对路径（`presets-local/xxx.toml`） */
  path: string
  fileName: string
  /** 删除时刻（UTC epoch 秒） */
  deletedAt: number
  hasOrigin: boolean
  cloudFile: string | null
  pid?: string | null
  logicalKey?: string | null
  platform?: string | null
  updateBinding?: PresetUpdateBinding | null
  machine?: string | null
  version?: string | null
  hasDraft?: boolean
  hasTextDraft?: boolean
  historyEntries?: number
  canCompare?: boolean
}

/** 永久删除后的墓碑记录：只有元数据，无正文/参数，不可参与对比 */
export interface DeletedPresetRecord {
  id: string
  pid?: string | null
  logicalKey?: string | null
  name: string
  machine?: string | null
  version?: string | null
  originalPath: string
  sha256?: string | null
  deletedAt: number
  reason: string
}

/** 旧版预设替换结果（移入回收站并更新） */
export interface ReplaceLegacyResult {
  oldRecoveryId: string
  oldModified: boolean
  oldWasActive: boolean
  newIdentityId: string
  newPath: string
  newFileName: string
  newLayout: boolean
}

/** Coordinates in the rectified preview, normalized to [0, 1]. */
export type VisionPoint = [number, number]
export interface VisionAxis {
  sides: [[VisionPoint, VisionPoint], [VisionPoint, VisionPoint]]
  origin: VisionPoint
}
export interface VisionFrame {
  preview: string
  marks: VisionPoint[]
  origin: VisionPoint
  radius: number
  originVerified: boolean
  axis: VisionAxis | null
  /** Deprecated. Contact height is set by the operator and is never inferred. */
  contact: VisionPoint | null
  mapNorm: number[]
  half: number
  /** Projected outer frame + locator contours in normalized photo coordinates. */
  outline: VisionPoint[][]
  /** Corroborated locator fraction in [0,1]; low values mean a weak fit. */
  confidence: number
}
export type VisionIssue = 'image' | 'size' | 'clutter' | 'board' | 'ambiguous' | 'hole'
  | 'axis' | 'views' | 'inconsistent' | 'outside' | 'desktop' | 'failed' | 'contact'
export type VisionResult<T> = { value: T } | { rejected: VisionIssue }
export type VisionObservations =
  | { kind: 'contact'; point: VisionPoint; origin: VisionPoint }
  | { kind: 'shaft'; axes: VisionAxis[] }
export interface VisionMeasurement {
  delta: VisionPoint
  compensation: VisionPoint
}

export interface MkpApi {
  analyzeXyPhoto(data: string): Promise<VisionResult<VisionFrame>>
  measureXy(observations: VisionObservations): Promise<VisionResult<VisionMeasurement>>

  /**
   * **把校准好的三轴偏移写进「我的预设」**（2026-10-08 资源库改判）。
   *
   * `path` 来自 [`getLocalCopyFor`]（或用户线列表）—— 必须是 `presets-local/…` 里
   * 真在的那一份。三个值一起写、不按页分；后端只改注册表派生的那三处值
   * （注释、键序、来源记录一个字节不动）。
   * 云端那一份是模板、永远不可变：还没有你的一份就先「另存为本地预设」。
   */
  savePresetCalibration(path: string, axes: Axes): Promise<void>

  /** 校准板清单 */
  getCalibModels(): Promise<CalibModel[]>

  /**
   * 让壳去打开一个模型文件（本地有缓存就直接开，没有就先下载）。
   * 前端不碰文件系统，也不关心它是下载还是命中缓存 —— 那是壳的事。
   *
   * `opts.slicer`（2026-10-13）：**用哪个切片软件打开**（`'system'` = 跟随系统关联，
   * 不指定应用）。不传 = 跟随系统 —— 旧调用一个都不用改；设置页「切片」那格是
   * 默认值，模态框里「仅这一次」覆盖的那一次由前端随调用带给壳。
   *
   * ★ `opts.slicerApp`（2026-10-13 第二刀）：`'custom'` 时**必须**带上 —— 那是用户
   *   从磁盘指定的那个应用的可执行物路径（`SlicerApp.path`）。壳读不到 webview 的
   *   localStorage，这个值只能由前端随调用递过去；不带就回落跟随系统。
   */
  openModel(modelId: string, opts?: { slicer?: SlicerId; slicerApp?: string }): Promise<void>

  /**
   * 打开这份模型**所在的文件夹**并在里面选中它（「在访达中显示」）。
   *
   * 与 [`openModel`] 同一个落点判据（下载区优先、退旧缓存）：界面说"已有缓存"的那个
   * 状态与这颗按钮是同一件事。本机还没有 → 照实报错，不打开一个空文件夹。
   */
  revealModelFile(modelId: string): Promise<void>

  /**
   * 清掉这份模型在本机的那一份（下载区 / 旧缓存）—— 回到「没有缓存」。
   *
   * 与 [`revealModelFile`] 同一个落点判据，所以三件事永远一致：状态说"没有缓存"、
   * 「从缓存打开」是灰的、这颗按钮不在。删了随时能从云端重新取回（字节有 SHA 锚定）。
   */
  clearModelCache(modelId: string): Promise<void>

  /**
   * **从磁盘挑一个切片软件**（设置页「切片」那格选「其他应用…」时走它，2026-10-13 第二刀）。
   *
   * 作者原话：「也可以打开软件去指定呀…就像比如说 macOS 打开那个文件管理器的时候，
   * 就在 application」。做法按平台各自成熟的那一套：macOS 停在 `/Applications`
   * （扫 `/Applications/*.app` 太脆 —— 扫出来的东西跟着系统版本漂），Windows 用标准
   * 文件对话框挑 `.exe`。**走的是前端的对话框插件**（与 `pickExportDir` 同一条），
   * 不新增 Rust 命令 —— 挑一个文件是界面上的事，产品里它不进后端账本。
   *
   * **取消给 `null`，不是错误**（与 `pickExportDir` 同一条口径）—— 什么都不写。
   */
  pickSlicerApp(): Promise<SlicerApp | null>

  /**
   * **这台机器上 `.3mf` 现在关联的程序**（2026-10-16）。
   *
   * 「切片」那格与「打开模型」框里都有「跟随系统默认」这一档 —— 它是四档里**唯一一档
   * 名字里没有应用名**的：用户看着它没法知道双击会开哪个软件（作者原话：「我不知道
   * 它默认的是哪一个」）。这一条就是去把这个名字取回来，让界面摆在该档旁边。
   *
   * 问的是**系统真值**，两边各自问各自的那一套（macOS 走 LaunchServices、
   * Windows 走注册表，见 `src-tauri/src/ipc/slicer.rs` —— 都在壳那一侧：
   * 前端不扫盘、不猜安装位置）。
   *
   * **问不出来给 `null`**（这台机器没关联任何程序 / 这一次问不成）：界面回落原来那句话
   * （「用 .3mf 关联的程序打开」），**不编一个应用名顶上** —— 那句话是给用户看的。
   */
  getSystemSlicerApp(): Promise<SlicerApp | null>

  /**
   * **把用户送到"改 `.3mf` 默认应用"的那一处**（2026-10-16）。
   *
   * 我们**不替用户改**系统默认 —— 那是他自己的账，改不改、改成什么该由他在系统那一侧按。
   * 这一条只把他送过去：
   * - macOS：**系统设置里根本没有"文件关联"这一页**（查过：那 280 个设置扩展里没有一个
   *   管默认应用），唯一能改的是访达的「显示简介 → 打开方式 → 更改全部…」⇒ 我们**打开那份
   *   示例的「显示简介」窗口**。★ 要过一次「自动化 → 控制访达」的授权（第一次弹一张系统框，
   *   点「好」之后不再弹）；拒绝了就如实报错，并把手工那三步写在那句话里。
   *   ★ 只把文件夹定位出来**不算**（作者 2026-10-16：「我不是要打开那个文件夹呀，我是要像
   *   你那个打开显示简介一样呀」）。
   * - Windows：「你要如何打开这个文件？」那个框（勾上"始终"就是改默认）。
   *
   * 拿去当把手的是壳自己放的**一份空的示例 `.3mf`**（`<内部根>/open-with/`）——
   * 两个平台的 UI 都只是"对一份文件发问"，判据是扩展名，**不依赖本机下载过什么**。
   *
   * 回来的是**下一步提示**（界面照原样弹一条）—— "到了那儿还要点哪儿"是平台知识，
   * 由壳那一侧说清（`src-tauri/src/ipc/slicer.rs`），前端不复述、不翻译。
   */
  openDefaultAppSettings(): Promise<string>

  /**
   * **「自动化」授权被拒后的反悔入口**（2026-10-17）：macOS 拒过一次就永远不会再弹
   * 授权框（TCC 没有"再问一次"的 API）—— 用户反悔的唯一正路是系统设置 →
   * 隐私与安全性 → 自动化 里把「访达」勾回来。这一条用系统给的直达 URL 把
   * **那一页**打开，省得他自己翻。依旧**不替他勾**。
   *
   * 前端**只在 `PERMISSION_DENIED` 那条错之后**摆这颗按钮 —— 授权没被拒过，
   * 那一页对他没有信息量。Windows / 其余平台没有"授权"这回事（`NOT_IMPLEMENTED`）。
   */
  openAutomationSettings(): Promise<void>

  /**
   * 首页「复制后处理脚本」要的**那一整条命令**（**当前平台、当前实例、真实落点**现拼）。
   *
   * 两段真值都从这一侧来：可执行物 = 本程序自己（`current_exe()`：开发态是
   * `target/debug/…`，装好了就是安装位置）；预设 = 那台机器上真实的绝对落点
   * （本地那份优先，其次是云端那份——**必须真在盘上**）。前端不拼任何一段路径：
   * 早先首页硬编码的是**另一个仓库**的 Windows exe，Mac 上复制出去的命令必然跑不通。
   *
   * 给不出来（还没下载 / 目录里没有这个组合 / 拿不到自己的路径）时不抛错：
   * `ready: false` + `reason` —— 界面照摆按钮、照说原因，**不抄一条假命令**
   * （贴进切片器就是 `Error code: 2`）。
   *
   * `path`（可选）= **被点名的那一份**在用户根里的相对落点（`presets-local/…`）。
   * 预设页右键某一行要抄的就是**那一行**：同一机型版本下可能有好几份副本，
   * 只按 `(machineId, versionId)` 寻址会落到「正在使用」的那份上（2026-10-19 修）。
   * 首页 / 标题栏字标不传它 —— 它们指的是"当前使用的那一套"，由后端按归属挑。
   */
  getPostProcessCommand(
    machineId: string,
    versionId: string,
    path?: string,
  ): Promise<PostProcessCommand>

  /* ——— 后处理钩子那一趟：看它 / 停它 / 答它那一问（切在 `app/postprocess/`）——— */

  /**
   * 钩子那一趟的全量快照。`null` = **现在没有在跑后处理**（普通模式，从桌面图标起来的）
   * —— 不是错误：界面据此不摆那一屏模态框。
   */
  getPostProcessRun(): Promise<PostProcessRun | null>

  /**
   * 界面那颗「停止」：请求取消。
   *
   * 取消落在内核的**步骤边界**上（写盘前还有最后一道），所以按下去之后原文件不会被写坏；
   * 顺带把"等你回答机型那一问"的等待也放开（按停止 = 不跑）。
   */
  cancelPostProcess(): Promise<void>

  /** 回答「机型不匹配还跑不跑」：`keep = true` 继续，`false` 停下 */
  /**
   * 回答屏幕上那一问（机型 / 校准方式 …）：`questionKind` 对得上那一问、`id` 是按钮 id
   * （`keep` / `stop` / `print` / `direct`）。对不上 = 那一屏已经过期，后端会拒绝。
   */
  answerPostProcess(questionKind: string, id: string): Promise<void>

  /**
   * 把快照里那份问句**再推一次事件**（只给首帧竞态收尾用）。
   *
   * 见 `PostProcessRun.questionEmitted`：界面读完快照发现"有一问、但自己从没收到过事件"
   * 时喊一次。不动任何状态 —— 问句还在后端手里，钩子那边还在等。
   */
  replayPostProcessQuestion(): Promise<void>

  /**
   * **这一趟整份重推一遍**（2026-10-18，首帧竞态的另一半）。
   *
   * 界面读完快照、订阅也挂上之后仍然什么都没看见 ⇒ `postprocess-started` 落在
   * 「读快照」与「订阅挂上」那条缝里了（抬窗在 `Hello` 里、还排在 emit 前面，
   * 所以"窗口被抬起来了"不代表事件送到了）。喊一声把开场 / 事实 / 进度 / 那一问 /
   * 结论按序重推。不动任何状态。
   */
  replayPostProcessRun(): Promise<void>

  /* ——— 机型与文件（预设页 / 参数页要读的） ——— */

  /** 机型目录：品牌 → 机型 → 版本。客户端画三级选择用 */
  getMachines(): Promise<Machine[]>

  /**
   * 某个「机型:版本」下配了哪些文件。
   * `null` = 后端没有这个组合（不是空），与 `VersionFiles.files` 空数组是两件事。
   */
  getVersionFiles(machineId: string, versionId: string): Promise<VersionFiles | null>

  /**
   * 统一资产解析（单独下载与套餐下载共用同一入口）。
   * 前端只传资产身份与自身能力，版本/Tag/兼容性由后端唯一解析器决定。
   */
  resolveAssetVersions(
    requests: Array<{ assetKind: 'mkp' | 'slicer'; assetKey: string }>,
    client: { supportedSchemaVersions: number[]; capabilities: string[] },
  ): Promise<AssetResolution[]>

  /** 被动巡检：当前在用预设能否被本客户端解析（不依赖用户点按钮） */
  checkActivePresetSupport(): Promise<boolean>

  /** 本机预设目录里**已经有的**文件名（云端那一批，固定演示集合） */
  getLocalFiles(): Promise<string[]>

  /**
   * **用户自己的预设文件**（用户线，`<appDataDir>/user/presets-local/`）。
   *
   * 盘就是底账（扫盘）：用户随时可能在 Finder 里改这个目录，所以没有账本可记。
   * 一份都没有 = 空数组，**不是错误**。
   *
   * 每一份都带上**来源记录**（如果它带着 `# mkp_source` 三行）与它对应的判定
   * （[`BasedOn`]）—— 那是"云端换版了、你这份还是基于旧版"这件事的判据。
   */
  getLocalPresetFiles(): Promise<LocalPresetFile[]>
  /**
   * 某份本地预设的完整文件记录（事务 + 文件操作事件，最新在前）与当前来源摘要；
   * 按 identityId 或 path 查询。
   */
  getPresetFileHistory(
    identityId?: string | null,
    path?: string | null,
    opId?: string,
  ): Promise<PresetFileHistory>

  /**
   * **用户改过的备注**整本（副标题覆盖账）。**只有本地表的副标题读它** ——
   * 云端表只读工作台写的那句（本地改动不许影响云端显示，2026-10-07 作者定）。
   * 键 = 文件身份（交付预设行是 `catalog.path`，用户线是相对用户根的路径）；
   * 有 ⇒ 本地副标题用它，没有 ⇒ 用那一版工作台写的 `remark`（都没写就空着）。
   * 「更新不覆盖；删了重新下载才回到工作台那句」——删除文件时后端把键一起清掉。
   */
  getPresetRemarks(): Promise<Record<string, string>>

  /**
   * **改一份预设的备注**（本地副标题覆盖账）。**用户写什么就是什么 —— 包括空串**
   * （2026-10-07 作者改口：「可以空着，不要回退」；空 = 副标题就空着）。
   * `null` = 恢复默认（删掉覆盖，退回落入「工作台写的 → 空着」）。
   * 只动这一本账 —— 文件字节与目录全程不碰。
   */
  setPresetRemark(key: string, remark: string | null): Promise<void>

  /**
   * **改一份用户预设的归属**（机型 / 版本）：把文件头的 `# machine:` / `# variant:`
   * 两行换成新值（正文一个字节不动）。**机型与版本都可自定义**：目录里对得上时
   * 用目录的规范写法，对不上就照原文显示。
   */
  setLocalPresetMachineVersion(
    path: string,
    machineId: string,
    versionId: string,
  ): Promise<void>

  /** 把旧摘要身份的 development 副本重绑到当前完整 commit SHA 快照；正文不动。 */
  rebindDevSnapshot(path: string): Promise<void>

  /**
   * 读用户自己那份的正文。**只认 `presets-local/`**（入参是 [`getLocalPresetFiles`] 给的路径），
   * 不是 UTF-8 就如实报错 —— 用户自己的文件也一样，读不出来就说读不出来。
   */
  readLocalPresetText(path: string): Promise<string>

  /**
   * **开始改一份预设**：把正文复制进临时文件，**原件一动不动**。
   *
   * 两条线走同一个入口（`origin` 缺省 `preset`，与 [`applyActivePreset`] 同一形状）：
   * 云端线认**文件名**（目录的键），用户线认**路径**（用户目录里可以自己分文件夹）。
   *
   * 前置都在后端拦：只改 MKP 预设（TOML）；云端线还要求盘上这份与目录逐字节一致
   * （第六层：旧版本 / 被改过的不许改）；用户线只要求盘上真有 —— **它不查 SHA**，
   * 用户那份本来就是允许改的。
   *
   * 已经有同一份的草稿 → **接着改**（`reused: true`），不覆盖用户的改动。
   */
  beginPresetEdit(fileName: string, origin?: ActiveOrigin, path?: string, contentId?: string | null): Promise<PresetDraft>

  /** 把改动写进临时文件（界面边改边存）。**只动正文** —— 来源与那一刻的指纹不动 */
  putPresetDraft(text: string): Promise<void>

  /**
   * **按参数 key 改草稿里的一个值**（参数页底座：字段级写回）。
   *
   * 与 [`putPresetDraft`] 的分工：那条是"把界面上那一整份正文写进去"（编辑器逐字改的场景）；
   * 这条是"我只改这一个字段"（参数页用控件改值的场景）—— 后者**不碰**注释、键序、
   * 别的行，只把那一处换掉。两条都只动草稿正文，云端原件与下载区全程不碰。
   *
   * `paramKey` 是**注册表主键**（如 `toolhead.offset.x`），不是 TOML 字段名 ——
   * 定位与取值形态（数字 / 布尔 / 字符串）归后端按字段定义决定，前端不拼 TOML 字面量。
   */
  patchPresetDraft(paramKey: string, value: string): Promise<void>

  /**
   * **一次手势里的多项改动，一次落地**（2026-10-21）。
   *
   * 拖一下擦料塔会同时改 X 与 Y。分两条 `patchPresetDraft` 发的话，后端每条都是
   * 「读草稿 → 只改自己那一项 → 写回」，两条交错时后写的那条基于旧正文，把前一条冲掉
   * —— 真机踩过：拖到 (101, 85)，保存后重进只剩 Y=85、X 还是出厂 20
   * （修改历史里两项都记着，因为内存里是对的，盘上丢了一半）。
   *
   * 所以**一次手势 = 一条命令**：读一次正文、叠完所有项、写一次。
   * 后端是"任何一项失败整批不落"，与 `apply` 一次一条撤销同一条语义。
   *
   * `allowInsertKeys` 只放行云端更新带入、当前文件还没写的新参数（默认拒绝缺键）：
   * 允许时后端在字段定义指定的已有 section 表内补写这一行，其它写入语义不变。
   * `removeKeys` 撤回刚插入草稿的新增字段（只删那一行；必须属于同一份白名单）。
   */
  patchPresetDraftBatch(
    edits: ParamEdit[],
    allowInsertKeys?: string[],
    removeKeys?: string[],
  ): Promise<void>

  /** 放弃这次编辑：丢掉临时文件（幂等；云端原件与下载区全程没被碰过，所以它天生安全） */
  discardPresetDraft(): Promise<void>

  /**
   * **草稿里改过的那几项参数**（`param_key → 草稿现在的值`，控件形态；没有草稿 = 空表）。
   *
   * 给**冷启动**接回草稿层用（2026-10-19）。后端那份草稿活在 `run/app-state.json`，
   * 而界面那一层（`useParams` 的 `draft`）是进程内存 —— 关掉软件再打开，
   * `beginPresetEdit` 虽然答 `reused`（还是这一份的草稿），但"改了哪几项"没有别的来源：
   * 不补这一条，参数弹窗就会"盘上有草稿、摘要说脏，界面一个改动都看不见"。
   *
   * 判据是**参数值**，不是字节：注释 / 空行 / 来源记录那几行不算改动。
   */
  readPresetDraftChanges(): Promise<Record<string, string>>

  /**
   * **读这一份的修改历史**（一份文件一本；没改过 = 空本，不是错误）。
   * `origin` 与 `beginPresetEdit` 同一套：用户线认 `path`、云端线认 `fileName`。
   */
  getPresetHistory(origin: ActiveOrigin, id: string, contentId?: string | null): Promise<PresetHistory>

  /**
   * **整本写回**这一份的修改历史（改一条 / 撤销一条 / 保存一次之后）。
   * 给的就是界面眼里整本账（含批号水位），后端照写 —— 空本会被删掉文件。
   */
  putPresetHistory(origin: ActiveOrigin, id: string, history: PresetHistory, contentId?: string | null): Promise<void>

  /** **清空**这一份的修改历史（抽屉右上那颗；二次确认在界面那侧做） */
  clearPresetHistory(origin: ActiveOrigin, id: string, contentId?: string | null): Promise<void>

  /** 本机参数使用统计（近 N 天，0 = 全部；只读本机历史，不上传） */
  getParamUsageStats(windowDays: number): Promise<ParamUsageStats>
  /** 读取个人参数排序覆盖（不存在/损坏 = 空覆盖） */
  getPersonalParamLayout(): Promise<PersonalParamLayout>
  /** 保存个人参数排序覆盖（只存本机） */
  savePersonalParamLayout(layout: PersonalParamLayout): Promise<PersonalParamLayout>
  /** 恢复默认参数排序（删除个人覆盖文件） */
  resetPersonalParamLayout(): Promise<void>
  /**
   * 挑一份排序 JSON（导入用）。走系统文件选择器，与 `pickExportDir` 同一条插件权限；
   * **取消给 `null`，不是错误**。
   */
  pickLayoutJson(): Promise<string | null>
  /**
   * 把当前草稿的排序 JSON 写进用户挑的目录，返回落点。
   * 文件名带时刻（不覆盖已有文件）；内容不是本程序导出的格式（schema 对不上）当场报错。
   */
  exportPersonalLayout(destDir: string, json: string): Promise<string>
  /** 读用户挑的那份排序 JSON，校验后存成本机排序，返回生效的那份 */
  importPersonalLayout(path: string): Promise<PersonalParamLayout>
  /** 在文件管理器里选中刚导出的那份排序 JSON（「打开位置」） */
  revealPersonalLayoutExport(path: string): Promise<void>

  /**
   * **「哪份预设用得最多」的本机学习账**（2026-10-17）。
   *
   * 写在"应用预设"那一步（后端 `apply_active_preset` 成功 +1），所以这里只有读。
   * 界面拿它给选择器抽屉排序：**同一版本里用得多的排前面**。
   *
   * ★ 这份数据住在 `<appDataDir>/run/usage.json`，**不进备份**（换设备就从零学）。
   * ★ 引擎：`local:<用户根相对路径>` / `cloud:<内部根相对路径>` —— 与行上的 `ref` 同口径。
   */
  getPresetUsage(): Promise<PresetUsageEntry[]>

  /**
   * **打一份备份**（设置页）：把这台机器的家当收进一个 zip，落在 `destDir` 里。
   *
   * 备份里有的：应用设置（`run/app-state.json`）、目录（`catalog.json`）、
   * **全部用户预设 toml（含导入的）**、**修改历史**、云端基准与原文镜像、执行归档。
   * 备份里没有的：云端下载区原件 / 换代归档 / 日志 / 导出产物 —— 那些都能重新拿到，
   * 备份要的是"丢了就再也回不来的东西"。
   *
   * 文件名由后端定（`SupportEase-备份-<时刻>.zip`），于是同一天打几份也不会互相盖掉。
   *
   * `includePresets = false`：跟预设有关的那几棵（用户 toml / 修改历史 / 云端原文镜像 /
   * 原文备份 / 回收站）**不进包**（界面上那颗「连同预设一起备份」）—— 包里只剩设置与执行归档。
   * 这份包恢复时也不动它们 —— 判断依据记在说明书里，不靠调用方再传一次。
   *
   * `includeHistory = false`：执行归档（`user/gcode_history`）**不进包**（界面上那颗
   * 「连同执行记录一起备份」）—— 那是包里最大的一块，不带它能快很多。恢复时同样不动
   * 现在那一棵，判据也在说明书里。
   *
   * `onTick` 可选：给了就看过程（`scan` → 一跳一跳的 `pack`），不给就是"点了等结果"。
   * 命令本身跑在线程池里（几百 MB 的归档不会把窗口冻住），**进度只有这一条路**。
   */
  createBackup(
    destDir: string,
    includeSettings: boolean,
    includePresets: boolean,
    includeHistory: boolean,
    onTick?: (tick: BackupTick) => void,
  ): Promise<BackupSummary>

  /**
   * **从一份备份恢复**（设置页）：**全量覆盖** —— 备份里有的一律覆盖，
   * 被管的那几棵树里备份没有的删掉（= 回到"打那份备份那一刻"）。
   *
   * ★ 不做选择性恢复：同名文件"选哪一份"没有天然答案，成熟方案要么整机快照
   * （靠多份备份按时间选拿细粒度），要么细粒度同步（要求每个文件有稳定 id 与合并语义）。
   * 我们走前者。
   *
   * `scope` 决定**动不动哪一块**（见 [`RestoreScope`]）：选中范围内整棵换掉，
   * 范围外一个都不碰。默认在界面那侧是 `all`。
   *
   * 恢复完界面要**整窗重载**（盘上的数据换过了，内存里的都不算数）。
   */
  /**
   * **只读解析一份备份**（选了 zip 就认，不等点恢复）：返回说明书摘要。
   * 不是我们的备份 / 代次不支持 / 比当前客户端新 ⇒ 当场报错（界面在选文件时就说）。
   */
  inspectBackup(zipPath: string): Promise<BackupInfo>

  restoreBackup(
    zipPath: string,
    scope: RestoreScope,
    onTick?: (tick: BackupTick) => void,
  ): Promise<BackupSummary>

  /** 按块恢复：设置 / 预设 / 执行记录各自独立勾选（包里没有的桶即使勾了也不动） */
  restoreBackupBlocks(
    zipPath: string,
    includeSettings: boolean,
    includePresets: boolean,
    includeHistory: boolean,
    onTick?: (tick: BackupTick) => void,
  ): Promise<BackupSummary>

  /**
   * **取消正在跑的备份 / 恢复**（协作式）。
   *
   * 只置位一个取消开关：备份在下一个块 / 文件边界收手并删掉半成品与临时文件
   * （不留半截 zip）；恢复在下一个条目边界收手并回滚到取消前的原样。
   * 正在跑的那条命令以 `CANCELLED` 错误返回 —— 界面据此显示中性的「已取消」。
   */
  cancelBackup(): Promise<void>

  /**
   * **备份的默认落点**（2026-11-09 作者：默认就放桌面）。
   *
   * 后端算（系统认得的桌面，建不出来就照实报错；没有桌面环境退回数据根下的
   * `exports/`）—— 界面**照它显示**，不自己拼 `~/Desktop`：Windows 的桌面不叫这个名，
   * 被 iCloud / OneDrive 接管的桌面又是另一个真路径。
   */
  defaultBackupDir(): Promise<string>

  /**
   * **在系统文件管理器里选中那份备份**（备份框成功之后那颗「打开位置」）。
   *
   * 只认**绝对路径 + `.zip` + 盘上真有这一份**（路径是 `createBackup` 自己给的），
   * 别的一律拒 —— 这条口子不是"打开任意路径"。
   */
  revealBackup(path: string): Promise<void>

  /**
   * **把这一份存进用户根**，然后丢掉草稿。存到哪由**这份草稿改的是哪一份**决定：
   * 云端线**另存**成 `presets-local/<原名>（已修改）<后缀>`（原件全程不动）；
   * 用户线**写回它自己** —— 同一个路径、同一份文件，不产生第二份（第八层）。
   *
   * 云端线写下去的 = 草稿正文 + **尾部 `[mkp_source]` 来源记录**（`origin` 一节；
   * 另存本身**不新增履历**）—— 于是这份文件**拷到哪台电脑上都说得清自己从哪来、基于哪一版**。
   * 那是"文件本身的信息"（随文件走），所以**不**另写进 `run/`（第七层作者定的原则）；
   * 用户线写回时那三行**照抄原来那一段**（出处没变）。
   *
   * 不碰云端原件、不碰下载区、也**不碰使用中指针**（生效走 [`applyActivePreset`]）。
   * 云端线再存一次就是覆盖它自己（`replaced` 说出来这次是不是盖掉了上一次那份）；
   * 用户线写的就是原来那一份所在的位置（`replaced` 恒为 true）。
   */
  commitPresetDraft(): Promise<CommittedDraft>

  /**
   * **参数草稿的摘要**（预设列表行上的「未保存」标记、浮动提示、"要不要重开"三处共用）。
   *
   * **只摘要不正文**、**没有 null 之外的空值**：现在没有草稿就是 `null`。
   * 改入口还是 [`putPresetDraft`] / [`patchPresetDraft`] / [`commitPresetDraft`] /
   * [`discardPresetDraft`] 四条 —— 这条只是给"列表上要不要标一下"用的。
   */
  getPresetDraftSummary(): Promise<PresetDraftSummary | null>

  /**
   * **开始改一份用户预设的正文**（预设页「编辑文件」）。与上面参数页那条链（`beginPresetEdit`）
   * 不是一回事 —— 这里返回的正文**带着这一份的来源记录**（只在这份文件上有效），
   * 且要带着 **这份文件的 sha256**（保存时比一下有没有被别人抢先改）。
   */
  beginTextEdit(fileName: string, path: string): Promise<PresetTextDraft>

  /**
   * **这份用户文件的默认原样** ——「编辑文件」模态框那颗「恢复默认值」读它。
   *
   * 来源 = `baseline-local/` 的路径镜像（与 [`readPresetBaselineValues`] 同一份字节）：
   * 下载 / 导入 / 复制 / 另存落盘时写入；更新合并只在逐字节等于云端原文时刷新。
   * 都没有 ⇒ `null` —— 界面把那颗按钮禁用（不猜、不编一个"默认"出来）。
   */
  readLocalOriginText(path: string): Promise<string | null>

  /**
   * **「恢复默认值」要回到的那一版**（参数页底栏用；与 [`readLocalOriginText`] 同一份字节）。
   *
   * 返回那一版的参数值 + 发布时刻 + 序号；老档会按尾部末条 sha 从云端原文迁移。
   * 没有可恢复的版本 ⇒ `null`，按钮禁用。**不回落到注册表的出厂值**。
   */
  readPresetBaselineValues(path: string): Promise<BaselineSnapshot | null>

  /**
   * 把改动写进临时文件（编辑框边改边存）。**只动正文**，[`beginTextEdit`] 那一刻的其它不变。
   * 调用前必须有正在改的那一份正文（页面先调 [`beginTextEdit`]）。
   */
  putTextDraft(text: string): Promise<void>

  /**
   * **保存正文**：把正文草稿**原子地**写回它自己 —— 一次替换**整份文件**
   * （先写临时文件、再换上去）。写完丢掉正文草稿，并把参数页那份草稿一并作废
   * （它基于的旧字节已经不在）。
   */
  commitTextDraft(): Promise<CommittedDraft>

  /**
   * **实时校验一份还没保存的正文**（2026-10-21，作者：「它是实时的吗？……我希望它
   * 那种是比较实时的检测」）。
   *
   * 编辑框每停一下打一次：红条跟着字走 —— 改回合法、把被粘的行拆开，红条立刻消失。
   * `path` 用来找它最初的原文镜像（缺参数是相对那份比的）。
   */
  checkPresetText(path: string, text: string): Promise<PresetTextCheck>

  /** 放弃这次编辑：丢掉临时文件。**天然幂等**（有没有草稿都不会报错） */
  discardTextDraft(): Promise<void>

  /**
   * **身份账本**：「我这边这一份」和「云端那一版」的对应关系。
   *
   * 预设页判「下载区里这一份我有没有一份」的唯一依据 —— 也是「更新」找**要更新的是哪一份**的依据。
   * **只有云端的那一版活着的时候才进**（那一版已被移出版次的、**外来 / 自己写的**一律不进）。
   */
  getLocalPresetIndex(): Promise<LocalPresetIdentity[]>

  /**
   * **重命名一份用户文件**（第十层）：只改名字，**字节一个不动** —— 内容、那三行来源记录、
   * TOML 都不重写；改完还是同一份 Preset。只换名字不换目录（`presets-local/` 那一格内）；
   * 新名字不许带路径分隔符、不许空、**后缀保持原样**（改名不改它是哪一类）；
   * 落点已经有东西就拒绝（**不覆盖**）。
   *
   * 后端还会把两本状态账跟着改：**正指着它的使用中指针**（路径与文件名换成新的，指纹原样）
   * 与**这一份的草稿**（用户线认路径，「接着上次改」不接丢）。失败原话冒上来。
   */
  renameLocalPreset(path: string, newName: string): Promise<LocalFileIdentity>

  /**
   * **另存为一份新的**（第十一层）：把我自己那一份**按字节**复制成同一格里另一份新的用户文件。
   *
   * **本地文件 → 本地文件**：原文件一个字节不动；内容与那三行 `mkp_source` 来源记录
   * **原样带过去**（来源已经是用户文件，不重算来源记录 —— 重算会把"从哪一版云端派生"说错）。
   * 新名字过同一套门槛、落点已有东西就拒绝（**不覆盖、也不自动改名** —— 名字由用户自己换）。
   *
   * **一个状态都不碰**：不改使用中指针、不迁移草稿、不建草稿、不进 archive ——
   * 新文件从诞生起就是独立的一份（之后能独立编辑 / 改名 / 删除 / 应用）。
   */
  copyLocalPreset(path: string, newName: string): Promise<LocalFileIdentity>

  /**
   * **这台机型 / 这个版本，本地那份在哪**（校准页：初值从它读、保存写它）。
   *
   * 找法（有先后）：底账正用着的那一份（origin=local 且归属匹配）> 用户目录里
   * 第一份匹配的。归属 = 文件头 `# machine:` / `# variant:` 归一化后回落来源记录
   * （与用户线列表同一套口径）。
   *
   * 一份都没有 / 都读不出来 ⇒ `null`：校准页照旧显示云端默认值，保存被拦。
   */
  getLocalCopyFor(machineId: string, versionId: string): Promise<LocalCopyCalibration | null>

  /* ---------- 第十二层：通用文件导入入口（Preset 只是第一个消费者）---------- */

  /**
   * **导入第一段：看落点**（拖拽与文件选择器都走这里）。只检查、不动盘；
   * 重名（`collision`）只如实说，**不自动改名** —— 名字由用户在界面上改。
   * `rejected` 带原因（现在只收 `.toml` 预设；ZIP / 备份包还没有认领它的导入器）。
   */
  stageImport(sources: string[]): Promise<StagedImport[]>

  /**
   * **导入第二段：真的复制进 `presets-local/`**。逐份独立（一份出错不拖累别人）：
   * 源文件只读；**不覆盖**（`newName` 走改名那套名字门槛）；**内容按字节复制、不校验 TOML**
   * （能不能当 Preset 用是后面 Preset 语义入口的事 —— 导入不是"安装 Preset"；
   * 有来源记录原样带过去，没有也不编造）；**不碰任何状态**（不改使用中指针、
   * 不迁移 / 不建草稿、不进 archive）。
   */
  commitImport(items: ImportItem[]): Promise<ImportOutcome[]>

  /**
   * 打开系统文件选择器（多选）。用户取消 = 空数组（不是错误）。
   * 这是"通用入口"的一半：拖拽那一半住在 App 层（`FileImportProvider`）。
   */
  pickImportFiles(): Promise<string[]>

  /* ---------- 第十三层：文件外部管理 ---------- */

  /**
   * **在文件管理器里显示**：打开 Finder（Windows 上是文件资源管理器）并**选中**这份
   * 用户文件 —— 之后复制 / 压缩 / 发给别人 / 备份都随用户，**不经过 SupportEase 的业务逻辑**
   * （"文件外部管理"的含义就这一句；不另造一套"分享 / 导出"）。
   *
   * 只认「本地文件」（照旧过用户根那两道闸）；**读不出来的那份也能显示**
   * （文件管理同族：它只是一份文件，打开文件夹不吃内容）；**不改任何状态**
   * （使用中指针 / 草稿 / archive 一个都不碰）。文件被外面删了会如实报找不到。
   */
  revealInFolder(path: string): Promise<void>

  /**
   * 打开**我们自己的落点**（下载区 `assets/bbs/…` 里那一份）所在的文件夹，并选中它。
   *
   * 与 [`revealInFolder`] 是**两个地方**，别混：那一条只认 `presets-local/`（你的文件），
   * 这一条认**目录登记**（交付区里我们发的那一份）。只收文件名，路径不由前端拼；
   * 盘上还没有这份 → 照实报告"先下载"（不打开空文件夹）。
   */
  revealDeliveredFile(fileName: string): Promise<void>

  /**
   * 打开**切片器目录里那份**（`user/<账号>/process/…`）所在的文件夹。
   *
   * 那是「放入」过去的落点（切片器的生效就是那一手），与我们自己的下载区**不是一处** ——
   * 用户在 BBS 里改的也是那一份，所以「去文件夹里看看」得能分别打开两处。
   *
   * `slicer` 不给 = 这份预设自己那一档（BBS 的工艺预设 → `bambu`）；`account` 给了就
   * 只看那个账号目录：文件在就选中它，**不在就打开目录本身**（框里那一行的「打开文件夹」
   * 在未放入时也点得动）；两个都不给就取第一个真有这份的目录，一份都没有 → 照实报告
   * "先放入"。
   */
  revealSlicerFile(fileName: string, slicer?: SlicerTarget, account?: string): Promise<void>

  /**
   * **删除一份用户文件**：进**回收站**，不是真删（2026-10-29 作者改判）。
   *
   * 文件 + 原文镜像 + 来源账一起收进 `recovery/<id>/`；设使用中 / 有草稿的先把状态撤掉。
   * 收不进去就不删 —— 宁可这次失败，也不做"删了找不回"。
   */
  deleteLocalPreset(path: string): Promise<void>

  /** 回收站列表（最新删除的在前） */
  listRecovery(): Promise<RecoveryEntry[]>

  /** 从回收站恢复一条，返回恢复后的相对路径；**不自动设为使用中** */
  restoreLocalPreset(id: string): Promise<string>

  /** 永久删掉一条回收记录 */
  purgeRecovery(id: string): Promise<void>

  /** 清空回收站，返回清掉的条数 */
  emptyRecovery(): Promise<number>

  /** 只读读取回收站条目的 TOML 正文（参数对比用） */
  readRecoveryText(id: string): Promise<string>

  /** 只读读取回收站条目的参数值（参数对比台回收站列） */
  readRecoveryParams(id: string): Promise<PresetParamValues>

  /** 永久删除后的删除记录（墓碑）列表：仅元数据 */
  listDeletedPresets(): Promise<DeletedPresetRecord[]>

  /** 清除全部删除记录 */
  clearDeletedPresets(): Promise<number>

  /** 清除单条删除记录 */
  removeDeletedPreset(id: string): Promise<boolean>

  /** 旧版预设替换更新：移入回收站并安装全新实例（原子） */
  replaceLegacyPreset(path: string, cloudFile?: string | null): Promise<ReplaceLegacyResult>

  /**
   * 已经放进切片器的那些（**文件名**，与下载 / 应用 / 读正文同一个取用口径）。
   *
   * 盘就是底账，而且是**每一个账号目录里都有**才算「已放入」：切片器读的是当前登录
   * 那个账号的目录，少一处用户换个账号就选不到，那不算放好。
   */
  getSlicerCopied(): Promise<string[]>

  /**
   * 这份预设在**每个账号目录**里的实况（「查看放入情况」那个框按它逐行画）。
   *
   * 列的是**放入会写的那些目录**（含还没建出来的 `default/process`）—— 不存在的那一格
   * 也列出来、`placed: false`。在系统文件管理器里删掉之后重开这个框，那一行就变回
   * 「未放入」：读的是盘，不是记忆。
   */
  getSlicerPlacements(fileName: string): Promise<SlicerPlacements>

  /**
   * 把一份切片器配置放进切片器自己的用户配置目录 —— **切片器的「生效」就是这一手**
   * （MKP 预设的生效是「启用」，两回事）。
   *
   * 写的是**那一个切片器的每一个**账号目录（登录哪个账号都能选到它）；`slicer` 不给 =
   * 这份预设自己那一档（行上那颗「放入」就是这么走的），给了就写指定的那个切片器（框里
   * 那一行点名要放 OrcaSlicer 时走这里）；`account` 再给就只写那一个账号目录。名字都是
   * 后端扫出来的，认不出来就整次拒绝。
   *
   * 真机上会落盘。真实的失败照实抛：不是切片器配置 / 本机还没有那份字节（先「下载」）/
   * 一个目录都没写成 / 只写成了一部分。
   *
   * ★ **目标已有同名就换掉它**（2026-10-13 作者改判：「有相同的就覆盖吧」）——
   *   原来是拒的，理由是"那份可能被用户在切片器里改过"。覆盖走原子替换，切片器正开着
   *   也不会读到半个；返回值说清这次是**新建**还是**替换**、写进了几个账号目录。
   */
  copyToSlicer(
    fileName: string,
    slicer?: SlicerTarget,
    account?: string,
  ): Promise<CopyToSlicerOutcome>

  /** 预设仓库的清单（含交付身份 / 大小 / 修改时间） */
  getPresetFiles(): Promise<PresetFileInfo[]>

  /** 菜单表：每个文件对客户端公开到什么程度（bundled / optional / archived） */
  getMenu(): Promise<MenuEntry[]>

  /** 参数注册表（名字 / 类型 / 控件 / 选项 / 范围 / 条件 / 单位） */
  getParamMeta(): Promise<ParamMeta[]>

  /**
   * 某一版参数的值与元数据。`versionId` 传 `null` = 只看机型基底。
   * 客户端**不做继承推导** —— 这一份是后端摊平好的结果。
   */
  getMachineParams(machineId: string, versionId: string | null): Promise<RecipeParam[]>

  /**
   * 一份目录文件的**云端下载链接**（「复制链接」复制的就是它）。
   *
   * 寻址与下载管道同一个出口算 —— 复制到的链接就是下载时取的那个地址。
   * 没配数据源时照实报错，不拼一个猜的 URL。
   */
  getFileUrl(fileName: string): Promise<string>

  /**
   * **后处理执行报告与历史**（报告页）：钩子每跑一次落一份 `_meta.json`，
   * 这里把它们读成摘要列表（新在前）。空列表 = 还没有执行记录（不是错误）；
   * 读不出来的那几条**照进列表**（`ok=false` + 原因），不许消失。
   */
  getReportList(): Promise<ReportSummary[]>

  /** 一条执行记录的详情（展开那一屏）。`id` 是 [`ReportSummary::id`] */
  getReportDetail(id: string): Promise<ReportDetail>

  /**
   * 执行记录的占用总览（设置页「清理数据」框的默认清理用）：
   * 总量 + 按日期目录从新到旧的清单，`keep` 标记由后端按「保留最近 3 天」算好。
   */
  getReportHistoryUsage(): Promise<ReportHistoryUsage>

  /**
   * 清理执行记录（设置页「清理数据」框的默认清理）。
   *
   * `keepRecentDays` 不给（`null`）= 清掉全部执行记录；给了数（3）= 保留最近 N 个
   * 日历日（含今天），只清更早的。整条记录一起删，预设与偏好不动，清完**不退出程序**。
   */
  clearReportHistory(keepRecentDays: number | null): Promise<ReportClearResult>

  /**
   * 「导出执行报告」的计划（三件套的文件名 + 默认落点 + 缺哪几份）。
   * 点开导出框时读一次；`id` 不认识 ⇒ `NOT_FOUND`。
   */
  getReportExportPlan(id: string): Promise<ReportExportPlan>

  /**
   * **把这一条的三件套导出去**（报告页唯一的写口），一字不改。
   *
   * `dir` 是**父目录**（默认值来自 [`MkpApi.getReportExportPlan`]），必须是绝对路径 ——
   * 相对路径会落到进程的当前目录，那不是用户点过的任何一个地方。
   *
   * `compress` = 导出框那颗「导出时启用压缩」（默认开、用户关过就记住）：
   * 真 ⇒ 打成一个 `<基名>.zip` 落在 `dir` 下；假 ⇒ 散着复制到 `dir/<基名>/` 里。
   *
   * `overwrite` = 用户**明确点了「重新导出」**（2026-11-04 作者问「位置已有怎么办」）：
   * 假 ⇒ 撞名整批不落，抛的那条错带 `E_REPORT_EXPORT_EXISTS_001`，界面据此把
   * 「重新导出」摆出来；真 ⇒ 盖掉位置上同名的那几份（只动那三份 / 那个 zip，
   * 目录里别的东西一概不碰）。**不许默认传真**：那份可能是用户自己改过的唯一一份。
   *
   * 返回真正落盘的路径。三种拒绝都是照实抛，不吞：
   * 目标里已经有同名的那一份（"整批不落"，见 `overwrite`）、保存位置就是归档自己的目录、
   * 这条记录一份文件都不在盘上。
   */
  exportReportArchive(
    id: string,
    dir: string,
    compress: boolean,
    overwrite: boolean,
  ): Promise<string[]>

  /**
   * **打开这次导出的那个落点**（导出框上那颗「打开位置」）。
   *
   * 导出成功之后用户要做的事只剩一件：去那个文件夹里看一眼 —— 所以那一刻
   * 「更改位置」换成它。`dir` 与 [`MkpApi.exportReportArchive`] 收到的是**同一个**
   * 父目录，基名由后端算；两种落点两种开法：散着导出的是一个目录（打开它），
   * 压成一包时是一个 zip（在父目录里选中它）。**只有那个落点真在**才开
   * （还没导出过就如实报找不到）。
   */
  revealReportExport(id: string, dir: string): Promise<void>

  /**
   * **打开保存位置本身**（导出框胶囊上那颗「打开位置」，2026-12-05）。
   *
   * 胶囊写的是**落点**（`<保存位置>/<基名>/` 或 `…/<基名>.zip`），而落点那一层目录
   * 要等「确认导出」才建出来 —— 在那之前点「打开位置」打开的是**上一级**，
   * 也就是用户自己选的那个保存目录。作者的原话：
   *
   * > 他打开的不是这一个，因为这个我们还没创建，所以它打开的是上一级，
   * > 所以说它其实就是查看父位置的感觉
   *
   * `dir` 与 [`MkpApi.exportReportArchive`] 收到的是**同一个**保存目录。它必须是
   * 绝对路径、而且**真是一个目录**；不在就照实报找不到（附期望路径），不往上兜。
   */
  revealReportExportDir(dir: string): Promise<void>

  /**
   * **在系统文件管理器里定位归档里的那一份**（导出框信息页那颗「定位」）。
   *
   * 作者要的是"不导出直接定位这个文件"：不写盘、不复制，打开文件管理器并**选中**
   * `gcode_history/<日>/` 下的那一份。前端只给 `id + kind`，路径由后端自己算；
   * 那一份不在（失败那一次没有「处理后的文件」）就照实拒绝并附期望路径。
   */
  revealReportSource(id: string, kind: ReportExportKind): Promise<void>

  /**
   * **把归档里的一份 gcode 交给系统发起文件拖拽**（报告页底部切片文件清单）。
   *
   * 只认 `original` / `processed` 两份（能拖进 BBS 的 gcode）；前端只给 `id + kind`，
   * 路径由后端从归档树里算并核对在盘，不接受任意路径。拖拽被用户取消不算失败；
   * 拖拽进行中的 Promise 在系统拖拽结束后才落定。`dark` 只决定系统拖拽预览卡片的
   * 配色（浅色 / 深色模式各一套），不影响路径与落点。
   */
  startReportFileDrag(id: string, kind: ReportExportKind, dark: boolean): Promise<void>

  /**
   * **「文件与校验」三行那颗「打开位置」**（2026-12-06）。
   *
   * 前端只给 `id + role`，路径由后端从这条记录的 `_meta.json` 里读：
   *
   * - `input`：先定位记录里那个切片器临时文件，**缺了退归档里的原件副本**
   *   （`<日>/<id>_original.gcode`）；
   * - `output`：记录里的输出，缺了退归档 `<id>.gcode`；
   * - `preset`：记录里那份预设（它不在归档里）—— 不在了照实报找不到。
   *
   * 一个都不在 ⇒ `NOT_FOUND` + 期望路径；只开系统文件管理器，不改任何状态。
   */
  revealReportPath(id: string, role: ReportFilePathRole): Promise<void>

  /**
   * 选一个目录（导出框那颗「更改位置」）。走系统目录选择器，`current` 是打开时停在的
   * 那个目录。**取消给 `null`，不是错误**。
   */
  pickExportDir(current: string): Promise<string | null>

  /**
   * 新数据世界的目录（第一圈骨架）。读运行时释放进数据根的那份 catalog.json，
   * 零网络 —— 与 getMachines（旧世界解析 TOML 树）并存，收口后由它接班。
   */
  getRuntimeCatalog(): Promise<RuntimeCatalog>

  /**
   * 一张引导图的本机状态（零网络）：缓存命中给字节，没命中给 LQIP。
   */
  getAssetState(assetId: string): Promise<AssetState>

  /**
   * 取一张引导图：缓存命中直接回，未命中才按目录 SHA 下载并校验。
   * 失败时界面保留 LQIP / 旧图并给重试入口，不白屏。
   */
  loadGuideAsset(
    assetId: string,
    onTick?: (tick: DownloadTick) => void,
  ): Promise<AssetState>

  /**
   * 新数据世界的下载管道：把 catalog 里登记的一份从数据源拉进下载区 `mkp/`。
   * SHA 或大小对不上就整个拒绝——坏字节不落盘。
   *
   * `onTick` 可选：给了就看过程（一次调用一路事件），不给就是原来那个"点了等结果"。
   * 数据源地址不在 catalog 里，见 [`getPresetSource`]。
   *
   * `place`（缺省 `true`）：切片器配置下完**顺手放进它那个切片器的每个账号目录**，
   * 用户下完就能在切片器里选到。传 `false` = 这一次只要文件（界面「下载不放入」）；
   * 之后仍可在「查看放入情况…」里逐账号补放。MKP 预设与它无关（它走「使用」）。
   */
  downloadCatalogFile(
    fileName: string,
    onTick?: (tick: DownloadTick) => void,
    place?: boolean,
    opId?: string,
  ): Promise<DownloadReceipt>

  /**
   * 批量下载（并发在 Rust 侧做）。**一份失败不拖累别人** —— 按份给结局，
   * 界面因此能说清楚"八份成了、两份因为什么没成"，而不是一句抹平的"下载失败"。
   *
   * `place` 与单份同一条口径：缺省 `true`（下完放进切片器），`false` = 只落文件。
   */
  downloadCatalogFiles(
    fileNames: string[],
    onTick?: (tick: DownloadTick) => void,
    place?: boolean,
  ): Promise<DownloadOutcome[]>

  /**
   * 读一份**已经下载**的交付文件的正文（第三圈起，资产也从这里读）。
   *
   * 前端不碰文件系统，所以要有这一条；只认 catalog 登记过的落点，
   * 没下载就是 NOT_FOUND —— 那时界面该说"还没下载"，而不是渲染一个空壳。
   */
  readDownloadedText(fileName: string): Promise<string>

  /**
   * 当前数据源。`null` = 还没配（既没填过、也没有出厂默认值）——
   * 这时下载与检查更新都会拒绝执行并说明去哪儿配。
   *
   * 读者是**设置页**（「高级设置 → 预设数据源」）—— 普通用户不需要来这里：
   * 云端地址由构建方注入（Bootstrap 那一刀），这一格留的是开发 / 排查的后门。
   */
  getPresetSource(): Promise<PresetSource | null>

  /**
   * 换数据源：**先探一次，通了才落盘**（作者 2026-10-05：用户容易输错地址）。
   *
   * - 内置两个源（`mode = 'github' | 'gitee'`）：地址是程序自带的，不联网不探；
   * - `mode = 'custom'`：**数据源根**与 **`source.json` 地址两种都认**（用户复制来的
   *   通常就是后者），取不到就整次拒绝 —— 错地址留在设置里比"没配"更难查。
   */
  setPresetSource(mode: string, customUrl?: string | null, opId?: string): Promise<PresetSource>

  /**
   * 撤掉用户覆盖（回到内置默认 / 没配）：删掉这台机器上的那份设置，幂等。
   *
   * **"回到内置"只能靠删** —— [`setPresetSource`] 拒空地址（写空 = 第三种状态）；
   * 返回撤完之后生效的值（有内置给内置，没有就是 `null`），界面直接换账。
   */
  clearPresetSource(): Promise<PresetSource | null>

  /**
   * **前端自己那两格偏好的出厂档**（2026-11-18）。
   *
   * 切片器与「保存后的重新切片提示」住在 webview 的 localStorage，壳读不到，
   * 于是出厂值由后端从 `presets/client-defaults.toml` 的 `[Client]` 段递过来：
   * 启动时问一次，之后"没设过"就按它兜底。**前端不另写一份默认值**。
   */
  getClientDefaults(): Promise<ClientDefaultsDto>

  /**
   * 当前主题偏好。**没选过** ⇒ 出厂档（也是 `system`，但由后端按
   * `presets/client-defaults.toml` 解释 —— "没选过怎么解释"不归界面猜）。
   */
  getTheme(): Promise<ThemePref | null>

  /**
   * 换主题档位：**立即生效并落盘**（写 `run/app-state.json` 的 `theme` 格）。
   * 写完后端广播一次 AppState 变更 —— 界面不用"切完手动刷新"。
   */
  setTheme(theme: ThemePref): Promise<ThemePref>

  /**
   * 把**主窗的原生背景色**报给原生（2026-10-22）—— 参数是 CSS 颜色（`#rrggbb`）。
   *
   * 治的是 **macOS 上拖拽改窗口大小（live resize）时，右侧/底部露出一条白边**：
   *
   * - 这是 WebKit 的已知呈现 bug（`WebKit#323132` / `tauri#14288`）：窗口 bounds 先变，
   *   WebContent 进程的图层树后提交，中间那几帧盖不满新 bounds 的边；
   *   Tauri 官方已表态这个场景 wontfix，报告里那批"强推 frame / 保留内容"的手段实测都无效。
   * - 唯一可行的是**把露出的那层染成同色**。露的是 WKWebView 自己的白
   *   （`drawsBackground` 默认 true），所以必须走 `set_background_color`
   *   （它同时关掉 webview 的白底、设 `underPageBackgroundColor`、设窗口底色）。
   *
   * ★ 颜色**不存第二个源**：调用方读 `--bg-2` 传上来，真值仍然只有 `tokens.css`。
   * 失败不该挡任何事（外观兜底），调用方吞掉即可。
   */
  setWindowBackdrop(color: string): Promise<void>

  /**
   * 后处理记录的**自动清理**开着吗（2026-10-13）。
   *
   * 回的是**解析后的 `boolean`**：盘上那一格"没选过"是 `null`（真机上等于开着），
   * 而"没选过怎么解释"是后端的事 —— 界面不自己拿 null 去猜默认值
   * （猜出来的那一档迟早与真正执行清理的那一侧漂开）。
   */
  getAutoCleanHistory(): Promise<boolean>

  /**
   * 开关自动清理：**立即生效并落盘**（写 `run/app-state.json` 的 `autoCleanHistory` 格）。
   *
   * 打开 = 下一次检查（启动 / 后处理跑完）就按双限瘦身；关掉 = 旧记录从此不再被清
   * （**已经清掉的不会回来**）。清理全程静默，界面上不会有任何提示。
   */
  setAutoCleanHistory(enabled: boolean): Promise<boolean>

  /**
   * **自动检查软件更新**开着吗（2026-11-05；出厂 = 开）。
   *
   * 开 = 客户端成功拉到云端目录之后，顺路查一次 `release.json`；有新版在右上角
   * 通知里弹一条。**不进启动 / 首屏路径**，也不做定时轮询。查失败一律静默。
   * 关掉只影响这条顺路检查，设置页手动点「重新检查」照旧可用。
   */
  getAutoCheckUpdate(): Promise<boolean>

  /** 开关自动检查：立即生效并落盘（`run/app-state.json` 的 `autoCheckUpdate` 格）。 */
  setAutoCheckUpdate(enabled: boolean): Promise<boolean>

  /**
   * **联网功能**开着吗（出厂 = 开）。
   *
   * 关掉之后这个程序**一个字节都不出网**：预设 / 模型下载、目录检查、检查更新、
   * 匿名统计全停，命令一律回 `W_ONLINE_OFF_001`。闸在 `runtime::online`。
   */
  getOnline(): Promise<boolean>

  /** 开关联网功能：立即生效并落盘（`run/app-state.json` 的 `online` 格）。 */
  setOnline(enabled: boolean): Promise<boolean>

  /**
   * **更新渠道**（2026-11-20）：`stable` / `preview`。**没选过 = `stable`**。
   *
   * 落 `run/app-state.json` 的 `updateChannel` 格 —— 自动检查要按它挑清单，
   * 只记在前端的话重启就忘、自动检查永远只查正式版。
   */
  getUpdateChannel(): Promise<string>

  /** 换更新渠道：立即生效并落盘（认不出的值整次拒绝，不静默写成正式版）。 */
  setUpdateChannel(channel: string): Promise<string>

  /**
   * **复制出来的那一份跟不跟云端**（2026-10-20；出厂 = 关）。
   *
   * 回的是**解析后的 `boolean`**：盘上那一格"没选过"是 `null`，"没选过怎么解释"
   * 是后端的事 —— 界面不自己拿 null 去猜（与自动清理那一条同一条口径）。
   *
   * 关 ⇒ 复制件是独立的一份：预设页云端行不因它显示「有新版 / 更新」，
   * 参数页打开它时整段「云端更新」不画。
   */
  getCopiesFollowCloud(): Promise<boolean>

  /**
   * 开关「复制出来的也跟着云端更新」：**立即生效并落盘**
   * （写 `run/app-state.json` 的 `presets.copiesFollowCloud` 格）。
   *
   * 开 / 关会**立刻改变**云端行的三态与那颗「更新」—— 那一态由身份账本算，
   * 而账本的出口正看这一格，所以写完后端广播一次 AppState 变更。
   */
  setCopiesFollowCloud(enabled: boolean): Promise<boolean>

  /** 切换某一份本地预设的「跟随上游更新」绑定（后端持久化，不改文件字节） */
  setPresetUpdateBinding(
    identityId: string | null,
    path: string | null,
    binding: PresetUpdateBinding,
  ): Promise<PresetBindingResult>

  /** 显式把一份预设重新绑定到某个上游资产（需通过机型/版本/目录唯一性校验） */
  rebindPresetUpstream(
    identityId: string | null,
    path: string | null,
    assetKey: string,
  ): Promise<PresetBindingResult>

  /** 切换当前更新分支（与下载镜像分开） */
  setPresetBranch(branch: string | null): Promise<PresetSource>

  /** 列出当前数据源远端仓库的分支（设置页「更新分支」下拉用） */
  listPresetBranches(): Promise<string[]>

  /** 设置逻辑预设显示名（跨分支共享；不写实例文件） */
  setLogicalPresetName(logicalKey: string, name: string | null): Promise<{ displayName: string | null }>

  /**
   * **使用一份预设之后自动复制它的后处理脚本**（2026-11-01；出厂 = 开）。
   *
   * 回的是**解析后的 `boolean`**：盘上那一格"没选过"是 `null`，
   * "没选过怎么解释"是后端的事（与上面两条同一条口径）。
   *
   * ★ 这一档**不改任何产物**：它只决定"换上一份之后要不要顺手把它的后处理命令
   *   抄进剪贴板"这一个动作。判据的唯一读者是 `app/postprocess/autoCopy.ts`。
   */
  getAutoCopyScript(): Promise<boolean>

  /**
   * 开关「使用之后自动复制后处理脚本」：**立即生效并落盘**
   * （写 `run/app-state.json` 的 `presets.autoCopyScript` 格）。
   *
   * 开 ⇒ 只要「使用中」从一个文件换成另一个文件，就把**新的那一份**的后处理命令
   * 抄进剪贴板并发一条通知（通知口径与手动那颗「复制脚本」同一套，见
   * `app/postprocess/copyScript.ts`）。
   */
  setAutoCopyScript(enabled: boolean): Promise<boolean>

  /**
   * **下载之后自动设为使用中**（2026-11-18；出厂 = 开）。
   *
   * 回的是**解析后的 `boolean`**（与上面两条同一条口径）。
   *
   * ★ 只对 MKP 预设（云端 → MKP 配置那一行的「下载」）有意义：那一步本来就只把
   *   字节取到本机，开这一档后接着走「使用」。切片器配置的「生效」是放进切片器目录，
   *   下载时本来就会放，与这一格无关。
   */
  getAutoUseAfterDownload(): Promise<boolean>

  /**
   * 开关「下载之后自动设为使用中」：**立即生效并落盘**
   * （写 `run/app-state.json` 的 `presets.autoUseAfterDownload` 格）。
   */
  setAutoUseAfterDownload(enabled: boolean): Promise<boolean>

  /**
   * 设置页「后处理模式 / 校准与补偿 / 热床预涂胶」那几块的当前值（2026-10-17）。
   *
   * 回的是**解析后**的值（盘上 `null` 已经解成出厂档、量程已经夹住）——
   * 界面不自己拿 null 去猜默认值，与自动清理那一条同一条口径。
   *
   * `raw` 是盘上原样那一格：界面用它判断"这一项动过没有"。
   * `limits` 是后端那边量的量程，界面**不另写一份**在 TS 里。
   */
  /** 收落笔点位测试窗的「默认点位」：从随包预设现读 */
  getDebugAnchors(): Promise<DebugAnchorMachine[]>
  /** 「恢复默认」对话框要摆的两列（客户端壳那几项） */
  getClientPrefsView(): Promise<ClientPrefsView>
  /** 「恢复默认」：客户端壳那几项一起清回出厂（语言 / 主题当场生效） */
  resetClientPrefs(): Promise<unknown>
  getPostprocPrefs(): Promise<PostprocPrefsView>

  /**
   * 写后处理偏好：**整格覆盖**（界面手里就有全量，改一项传全量）。
   *
   * 传 `null`（或省略项）进来 = 那一项回到出厂档 —— 这是"整格覆盖"才能表达的。
   */
  setPostprocPrefs(prefs: PostprocPrefsWire): Promise<{ ok: boolean }>

  /**
   * **重置后处理状态**（2026-10-17）：治"钩子还在等答复、界面已经走了"留下的那一屏。
   *
   * 先让钩子那头别再等，再清界面这一侧的共享状态。回一句话 ——
   * 设置页原样摆出来，于是"点了没反应"与"本来就没东西"分得开。
   */
  resetPostProcessState(): Promise<string>

  /**
   * 打开**用户预设目录**（`presets-local/`）并把窗口喊到前台（2026-10-17）。
   *
   * 回的是那个目录的绝对路径 —— 界面上那一行可以把路径显示出来（用户要知道"东西放哪"）。
   * 目录不存在时后端会**先建一个空的**：新建的机器上它本来就该在，报"找不到"只会让人以为坏了。
   */
  openPresetFolder(): Promise<string>

  /** 清理整个软件的数据那一页用：只读返回数据根绝对路径与整棵树占用（字节）。 */
  getDataUsage(): Promise<DataUsage>

  /**
   * **清理整个软件的数据**（2026-11-01，作者：「还有一个清理数据的，就是只清理不卸载」）：
   * 把 `AppData` 那一整棵树删掉（预设、云端原文、归档、回收站、执行记录、偏好、日志），
   * **程序本体留着**，然后退出。
   *
   * ★ 这是「清理数据」框里**二级入口**（清理整个软件的数据）那一页的动作；
   *   框的默认清理是 [`MkpApi.clearReportHistory`]（只清执行记录，不退出程序）。
   * ★ 不可逆。清完**一定退出** —— 状态文件被删了，进程要是继续活着，界面上
   *   那个"当前状态"下一次任何写都会把刚清掉的文件原样写回去（= 清了个寂寞）。
   * ★ 失败**原样报错**（detail 里带 `E_SYS_CLEAR_DATA_001`）。
   *
   * 界面必须**两段式确认**之后再调它（先进入二级页，再按红色确认键）。
   */
  clearAppData(): Promise<void>

  /**
   * **卸载应用**（2026-10-17）：删程序本体，然后退出。
   *
   * `cleanData` 点名时**连数据一起删**（先在同一个命令里清数据、再删本体）——
   * 界面上那颗「卸载时一并删除数据」的开关说的就是这一句，
   * 两条路必须与界面上那几个字一致。
   *
   * ★ 不点名时**用户数据一个不碰**（预设 / 执行记录 / 备份原样留着）。
   * ★ 后端会先把 `.app` 删掉再 `exit`：删完这一下进程就没了。
   *   Windows 上交给一个 detach 的 `cmd` 等我们退出后再删（正在跑的 exe 删不掉）。
   * ★ 失败**原样报错**（detail 里带 `E_SYS_UNINSTALL_001`）——
   *   静默失败会让用户以为卸了，结果切片器下次还在调它。
   *
   * 界面必须**两段式确认**之后再调它（见设置页那个 3 秒回退的按钮）。
   */
  uninstall(cleanData: boolean): Promise<void>

  /**
   * 当前界面语言偏好（2026-10-25）。`null` = **还没选过** ⇒ 按"跟随系统"。
   *
   * ★ 只有文案跟着它换；**错误码 `code` 永远不变**（每句话必有码那条纪律）。
   */
  getLocale(): Promise<LocalePref | null>

  /**
   * 换界面语言：`system` / `zh-CN` / `en`。
   *
   * 写成功后后端广播一次 AppState，前端字典据此换一套文案 —— 不需要重启。
   * 认不出的档整次拒绝（不静默回落成中文）。
   */
  setLocale(locale: LocalePref): Promise<LocalePref>

  /**
   * 窗口这一族的两格账（2026-10-17）：置顶档位 + 在不在窄窗。
   *
   * 一次读齐是有意的 —— 它们同住 `run/app-state.json`、同一次广播，
   * 分两次读只会让"刚点完窄窗、置顶那格还是旧的"这种时序缝隙变多。
   */
  getWindowPrefs(): Promise<WindowPrefs>

  /**
   * 换置顶档位：**先落盘、再设窗口标志**，成功后广播一次。
   *
   * `onBbs` = 现在这一页是不是工艺页（`page` 档要用它算"该不该真置顶"）。
   * 页签的真值在前端，后端不复制一份。
   */
  setPin(pin: PinPref, onBbs: boolean): Promise<PinPref>

  /**
   * 切页之后重算一次"该不该置顶"（**不写盘、不广播**）。
   *
   * 为什么与 `setPin` 分开：切页是高频动作、且档位没变 —— 走写盘那条会把前端
   * 绕回自己的 effect 里。这一条只把已经选好的档落到窗口上。
   *
   * `askTop` = 后处理那一屏**正在等回答**、且设置页「等回答时置顶」开着。
   * 它与档位是**或**的关系：档位是 `off` 时它也能把窗浮上来；问句收掉之后
   * 前端带着 `false` 再调一次，窗口落回档位算出来的那一层。
   */
  applyPin(onBbs: boolean, askTop: boolean): Promise<boolean>

  /**
   * 进 / 出窄窗：宽 600、高 = 当前屏可用高 90%、贴右缘。
   *
   * 退出时回到**上一次手动摆放的位置与尺寸**（用户自己拖过 / 拉过的最后一次）；
   * 从没摆放过就是出厂尺寸居中。失败时后端把 `compact` 那格回滚 ——
   * 盘上不会出现"说着在窄窗、窗口其实没动"的状态。
   */
  setCompact(compact: boolean): Promise<boolean>


  /**
   * 已经下载到下载区的文件。盘就是底账：文件在且 SHA 对得上才算数，不查缓存。
   *
   * 时间三格全部来自**事件**（见 [`OnDiskFile`]）：`downloadedUnix`（下载事件）、
   * `replacedUnix`（替换事件）、`publishedAt`（这一版字节在云端发布的时刻）。
   */
  getDownloadedFiles(): Promise<OnDiskFile[]>

  /**
   * 有更新的文件：盘上在、但字节与目录不一致（目录更新带来新版本，或文件被动过）。
   * "更新"就是对这些再跑一遍 downloadCatalogFile——旧份自动归档。
   *
   * 时间口径与 [`getDownloadedFiles`] 相同（事件账）。
   *
   * **它只说"不一致"，不说"因为什么"** —— 分成哪两种（旧版本 / 查不出它是哪一版）
   * 看 [`getDeliveryTrust`]。
   */
  getStaleFiles(): Promise<OnDiskFile[]>

  /**
   * 盘上这几份交付预设**认得出是哪一版吗**（第三圈第 6 层）。**只列有事的**
   * （没下载 / 与目录一致的两种不出现）。
   *
   * 与 [`getStaleFiles`] 是同一个事实的两层：那一条说"与目录不一致"，这一条说
   * "那不一致的字节是不是我们发过的某一版"。**它与"云端有没有更新"也是两件事**。
   */
  getDeliveryTrust(): Promise<DeliveryTrust[]>

  /**
   * 归档区里有什么：云端文件换版本时**被换下来的那些旧版本**。
   *
   * 目录里已经没有的那几份，`machineId / versionId / kind` 如实给 `null`。
   * 删除见 [`deleteArchivedFile`]（作者裁决 2026-10-06：允许删）。
   */
  getArchivedFiles(): Promise<ArchivedFile[]>

  /**
   * 读归档区里某一份旧版本的正文（旧版 TOML）。
   * **只认归档区**：入参是 [`getArchivedFiles`] 给的那个相对路径；不是 UTF-8 就如实报错。
   */
  readArchivedText(path: string): Promise<string>

  /**
   * **删除本机下载区里那份交付预设文件**（作者裁决 2026-10-06：一切皆可删）。
   *
   * 删了它回到「未下载」，随时可以从云端重新下载（字节有目录 SHA 锚定，零数据损失）。
   * 它正在被使用 / 还有没保存的草稿：后端把使用中指针一并撤下、草稿一并丢弃
   * —— 确认框必须讲清这一步。幂等：本来就不在也照实成功。
   */
  deleteDeliveryFile(fileName: string): Promise<void>

  /**
   * **连同切片器目录里那份一起删掉**（[`deleteDeliveryFile`] 之后由调用方按用户勾选决定）。
   *
   * 删的是**这份预设自己那个切片器**每个账号目录里的同名文件；别的切片器、以及云端
   * （发布目录 / BBS 账号里的云端预设）一个字节不动。返回删掉了几份；本来就不在 = 0，
   * 不报错（删除的目标状态就是"不在"）。
   */
  removeSlicerCopies(fileName: string): Promise<number>

  /**
   * **删除归档区里的一份旧版本**（作者裁决 2026-10-06：允许删）。
   *
   * 入参是 [`getArchivedFiles`] 给的那个相对路径。**删了就找不回**
   * （云端只有最新版）—— 确认框必须讲清这个代价。
   * 版本链与事件账不动：那是历史事实，不是这份文件的附属。
   */
  deleteArchivedFile(path: string): Promise<void>

  /**
   * **用回归档里那一版**：把本机这一份换成旧版字节（已放入切片器的那份跟着换）。
   *
   * 只动本机：目录登记、版本链、事件账一个都不碰 —— 换回来之后这一份会被认成
   * 「旧版本」，点「下载」就能换回云端当前版。入参与 [`deleteArchivedFile`] 同一个。
   */
  restoreArchivedFile(path: string): Promise<void>

  /**
   * 当前使用的是哪一份（全局唯一）。null = 还没用任何一份，是合法状态不是错误。
   */
  getActivePreset(): Promise<ActivePreset | null>

  /**
   * 「使用这一份」。**两条线共用这一个入口**（第七层）：交付预设文件与用户自己那份
   * 都是真的 Preset —— "只读"是文件归属的属性，不是"能不能被使用"的属性。
   *
   * ```text
   * cloud  目录里有这一份 + 盘上字节与目录登记的当前版本逐字节一致
   *           （没下载 / 被改过 / 是旧版本 —— 都 reject，不会应用半份）
   * local      落点必须在 presets-local/ 那一格里 + 盘上真有这一份 + 是一份 TOML 预设
   * ```
   *
   * `origin` 缺省是 `cloud`（老调用点不用改）；`path` 只有用户线要给
   * （用户目录里可以自己分文件夹，所以认的是路径，不是文件名）。
   */
    applyActivePreset(
      fileName: string,
      origin?: ActiveOrigin,
      path?: string,
      contentId?: string | null,
      opId?: string,
    ): Promise<ActivePreset>

  /**
   * **把云端这一份预设取到本机** —— 云端表那两个动作（「下载」/「更新」）共用的那一条。
   *
   * 它做的两件事，都幂等：
   *
   * ```text
   *   ① 云端当前版的字节   没有（或盘上那份与目录对不上）→ 取回（同一条下载管道，旧份进 archive）
   *   ② 本地工作副本       presets-local/<原名>.toml 还没有 → 落一份（云端原文 + 来源记录）
   *                       已经在了 → **一个字节都不动**（我改过的东西不许被云端原件顶掉）
   * ```
   *
   * **不碰「当前使用」**：下载 / 更新是"把云端的取到我机器上"，使用是"把哪一份设为生效"——
   * 后者由本地表那颗按钮走 {@link applyPreset}。云端原件留在下载区，是内部数据。
   */
  /**
   * `renameIfTaken`（2026-10-10）：本机**已经有一份同名的**时怎么办 ——
   * 默认（不传 / `false`）**不动它**，返回 `takenBy` + `suggestedName`，由界面问用户；
   * 用户同意导入时传 `true`，这次**自动改一个没被占的名字**落一份新的
   * （原来那份一个字节不动；新那份的身份记的来源仍是云端这个条目）。
   */
  fetchCloudPreset(
    fileName: string,
    renameIfTaken?: boolean,
    releaseVersion?: string | null,
    opId?: string,
  ): Promise<FetchCloudResult>

  /**
   * 撤销使用。幂等：本来就没在用也不报错。
   */
  clearActivePreset(): Promise<void>

  /**
   * 检查更新：对远端目录比较指纹（本地 vs 远端的 revision）。
   */
  checkRemoteUpdate(): Promise<RemoteUpdateCheck>

  /**
   * 应用远端目录：旧目录归档、新目录生效。之后照常走「有更新」→ 下载，
   * 没有第三条更新路径。
   *
   * ★ 若远端这一代**读不懂**（`RemoteUpdateCheck.readable === false`），本命令
   * **不落盘、不归档、不采用**，返回 `NOT_SUPPORTED` —— "下载前拦"的落点。
   */
  applyRemoteUpdate(): Promise<void>

  /**
   * 当前客户端版本号（来自构建期 `CARGO_PKG_VERSION`，唯一真值）。
   *
   * 设置页「软件更新」块要显示"当前版本 → 最新版本"，这是它拿"当前版本"的唯一口子。
   */
  getAppVersion(): Promise<string>

  /**
   * 当前客户端的运行身份：版本号 + 构建类型 + 构建指纹。
   *
   * `buildKind` 由构建入口显式注入（`dev` / `installed` / `portable`），
   * 不从安装路径或调试文件推断。设置页把它摆在版本号旁边。
   */
  getClientIdentity(): Promise<ClientIdentity>

  /**
   * 关于框用的运行事实。值来自后端，标签与排版在前端文案表。
   */
  getAboutInfo(): Promise<AboutInfo>

  /**
   * 检查**软件**更新（`release.json`）—— 与预设数据链**完全分开**。
   *
   * 只读、不在启动/首屏路径上（设置页打开时才调；铁律：云端不参与首屏）。
   * 信息源不可达时**如实拒绝**（`IO` / `NOT_FOUND`），由调用方决定说还是略过。
   */
  checkSoftwareUpdate(): Promise<UpdateInfo>

  /* ---------- 应用内更新（第五刀） ---------- */

  /**
   * 读整份更新快照（**只读**：不联网、不写盘）。
   *
   * **不在首屏路径**：标题栏那枚图标在**用户开始下载之后**才订阅事件，
   * 平时只在切到设置页时问一次。
   */
  getUpdateSnapshot(): Promise<UpdateInfo>

  /**
   * 忽略某一版（标题栏面板那颗「忽略」）。**落盘**，不只住 localStorage。
   */
  ignoreUpdate(version: string): Promise<UpdateInfo>

  /**
   * 一次性迁移握手：把旧 localStorage 里的忽略版本交给后端。
   *
   * 前端**只有收到成功才删旧键** —— 中断了下次再来一遍，不会丢忽略记录。
   */
  migrateUpdateIgnored(value: string | null): Promise<UpdateInfo>

  /**
   * 开始下载安装包（**秒回**；进度靠 `software-update-progress` 事件）。
   *
   * `channel` = 用户点中的那一路（`'stable'` / `'preview'`）；不传 = 正式版
   * （标题栏 `UpdateIndicator` 仍按旧形状无参调用）。认不出的通道后端显式报错，
   * 不会悄悄下成正式版。
   */
  startUpdate(channel?: 'stable' | 'preview' | null): Promise<void>
  pauseUpdate(): Promise<void>
  resumeUpdate(): Promise<void>
  cancelUpdate(): Promise<void>
  /**
   * 装上去并重启：**本进程会退出**（正在运行的 `.app` 换不掉）。
   * 替换成没成，**下次启动**由快照的 `lastResult` 说清。
   */
  installUpdate(): Promise<void>

  /**
   * 在系统默认程序里打开一个 **http(s)** 链接。
   *
   * ★ 前端**不要**用 `<a target="_blank">`：Tauri 的 webview 没开 opener 权限，
   *   点了**什么都不发生**（0.0.2 的「查看更新」就是那样"点了没反应"的）。
   */
  openUrl(url: string): Promise<void>

  /**
   * **把一段文本写进系统剪贴板** —— 界面所有「复制」的落地。
   *
   * ★ 不走 `navigator.clipboard`：macOS 的 WebView 只在**用户手势还活着**的上下文里
   *   放行写入。「使用之后自动复制后处理脚本」那条链是从 AppState 广播里起的，
   *   手里没有手势 ⇒ 必被拒，而拒的时候抛的是 WebKit 的一串英文原话。
   *   写剪贴板是系统的事，由 Rust 那一侧做（`ipc::copy_text`）。
   */
  copyText(text: string): Promise<void>

  /* ---------- baseline + 对比台（2026-10-08） ---------- */

  /**
   * **云端版本列表**：这个云端预设云端登记过哪几版、哪几版这一机已经下过。
   *
   * 两条判据：云端登记过哪几版 = 当前目录 + 版本链（按内容摘要去重）；
   * 下过没有 = 隐藏 baseline 里有没有那一版的摘要。
   *
   * ★ **它不是"过时判定"**：不读用户预设的字节、不看来源记录，也**不会**说"你那份该更新了"。
   * `fileName` 给了就只返回那一个预设的版本。
   */
  getCloudVersions(fileName?: string | null): Promise<CloudVersion[]>

  /**
   * **读一份用户预设的参数**（对比台里的一列）。**只认 `presets-local/`**。
   *
   * 读不出来**不抛错**：返回空表 + `problem` 一句人话 —— 那一列如实说"这份读不出来"，
   * 而不是把整个对话框打掉。
   */
  readPresetParams(path: string): Promise<PresetParamValues>

  /**
   * **把改过的几项写回它自己那一份**（同一路径，**不产生第二份**）。
   *
   * 结构保真：逐项只换那个值（注释 / 键序 / inline table / 多行字面量 / 行尾一个字节不动），
   * 任何一项失败**整批不落**；空改动 / 算出来与原文一样**不写盘**。
   * baseline 与云端当前版永远不被写。
   */
  savePresetParams(path: string, edits: ParamEdit[]): Promise<void>

  /* ---------- 逐参数「云端更新」（2026-10-09） ---------- */

  /**
   * **这一份预设的云端更新账**：逐项给出「我 / 云端旧值 / 云端新值」与待处理标记。
   *
   * 云端那一版默认值住在**隐藏 baseline** 里（用户看不见）；"我上次处理到哪一版"
   * 记在逐参数决定账里 —— 所以云端连着发几版也能一次算清（比对的是
   * 「我处理到的那一版 → 当前版」，不需要云端提供中间版本）。
   *
   * `fetchMissing` = 允许为了拿到**云端当前版**的正文发一次网络请求。
   * ★ 2026-10-20：**打开某一份也不给 `true`** —— 作者裁定「没点更新之前不该知道
   * 逐项差异」。只有用户明确点了「更新 / 选择要更新的参数」那一刻才发这一次；
   * 其余时候 `cloudReady: false`，界面只说"云端有新版本"，不说改了哪几项。
   * 列表那种一屏几十行的读一律 `false`（启动零网络）。
   * 拿不到云端当前版正文时**不报错**：`cloudReady: false`，逐项新值给 `null`。
   *
   * **`null` = 这一份不认云端**（复制出来的那一份，且上面那个开关关着）——
   * 界面据此整段「云端更新」都不画，而不是画一个"零项待处理"
   * （那会让用户以为云端这一版没动过任何一项）。
   */
  getPresetParamSync(
    path: string,
    fetchMissing?: boolean,
    contentId?: string | null,
    opId?: string,
  ): Promise<PresetParamSync | null>

  /**
   * **落一批决定**（采用 / 保持），回来的是落完之后的那一份总账。
   *
   * 采用会**结构保真地**改文件里那几项（注释 / 键序 / 行尾一个字节不动），
   * 保持一个字节不动；两者都把这一项的水位推到云端当前版。
   * 云端当前版正文不在本机时，采用会如实报错（不许"记了水位、值却没写"）。
   */
  applyPresetParamDecisions(
    path: string,
    decisions: ParamDecision[],
    contentId?: string | null,
    opId?: string,
  ): Promise<PresetParamSync>

  /* ---------- 交互记录 + 导出诊断包 + 打开日志目录 ---------- */

  /**
   * **记一批界面动作**（进 `ui.log`）。
   *
   * 调用方是 `src/app/log/track.ts` 的批量队列（400 ms 一批），不是页面 ——
   * 页面只调 `track()`。失败一律吞掉：日志写不出去不该影响任何操作。
   */
  logUiEvents(events: UiEvent[]): Promise<void>

  /**
   * 打开导出框时读一次：包里会有什么（哪几份、多大、覆盖哪几天、
   * 附带几条后处理记录）。**不打包、不写盘**。
   */
  logExportPlan(): Promise<LogPlan>

  /** 导出框的默认落点（桌面；问不到桌面时退数据根 `exports/`） */
  defaultLogDir(): Promise<string>

  /**
   * **打开本机日志目录**（设置页「帮助与诊断」的「打开日志目录」）：
   * 在文件管理器里打开 `logs/`，返回该目录的绝对路径。目录不在时后端先建一个空的。
   */
  openLogFolder(): Promise<string>

  /**
   * **打一份日志包**：三条日志流逐行脱敏后进 zip，外加一份 `summary.txt`。
   *
   * 没有日志可导出时如实报 `E_LOG_EXPORT_002`，不产空包。
   */
  exportLogs(destDir: string): Promise<LogExport>

  /** 在文件管理器里选中那份日志包（导出成功之后那颗「打开位置」） */
  revealLogExport(path: string): Promise<void>
}

/** 一条界面动作。事件名是内部标识（`click` / `tab` / `api.fail` / `op.stage`…），不进界面。 */
export interface UiEvent {
  event: string
  /** 发生这件事时在哪一页（页签 id） */
  page?: string
  /** 细节，序列化后 ≤512 字 */
  detail?: string
  /** 一次完整用户操作的号（前端生成，显式传给同一次动作打出的多条命令） */
  opId?: string
  /** 操作类型：`preset.update` / `preset.download` / `preset.use` / `preset.source.switch` */
  action?: string
  /** 操作对象：文件名 / `custom` 这类简短标识 */
  target?: string
  /** 触发这个动作的界面对象（`data-debug-id`） */
  debugId?: string
  /** 阶段名（`op.stage` 行；各流程自定） */
  stage?: string
  /** 结果：`ok` / `failed` / `skipped` / `cancelled` */
  result?: string
  /** 失败或跳过的原因 */
  reason?: string
  /** 白名单字段的 JSON 串，≤512 字 */
  data?: string
}

/** 导出清单里的一份日志。 */
export interface LogFileInfo {
  name: string
  /** 哪一条流 */
  stream: 'app' | 'ui' | 'hook'
  /** `YYYY-MM-DD` */
  day: string
  bytes: number
}

/** 打开导出框时读到的清单。 */
export interface LogPlan {
  files: LogFileInfo[]
  bytes: number
  /** 有日志覆盖的第一天 / 最后一天；一份都没有时都是 `null` */
  from: string | null
  to: string | null
  /** 会一并附带的后处理记录条数（0..3） */
  reportCount: number
}

/** 一份打好的日志包。 */
export interface LogExport {
  /** zip 的绝对路径 */
  path: string
  files: number
  bytes: number
}

/** 方法名，报错时用来指出是哪个口子没接 */
export type MkpApiMethod = keyof MkpApi

/* ---------- 错误模型：与 src-tauri/src/error.rs 逐字段对齐 ---------- */

/**
 * 错误分类。值与 Rust 侧的 `ErrorCode`（serde SCREAMING_SNAKE_CASE）一一对应，
 * 那边有单元测试钉住字段名与取值 —— 两份声明之间没有编译器，只能靠测试对齐。
 */
export type ErrorCode =
  | 'NOT_FOUND'
  | 'PERMISSION_DENIED'
  | 'INVALID_ARGUMENT'
  | 'CORRUPTED'
  | 'SHA_MISMATCH'
  | 'IO'
  | 'NOT_IMPLEMENTED'
  | 'INTERNAL'
  /**
   * 客户端**读不懂**这一代数据：文件没坏、也不是下载失败，是能力不足。
   *
   * 与 `CORRUPTED` / `INTERNAL` 严格分开：那两个是"数据/程序出了问题"，这一档是
   * "这份数据是新结构，当前客户端还不具备读它的能力" —— 用户要做的是**去升级客户端**。
   */
  | 'NOT_SUPPORTED'
  /** 用户中途取消（备份 / 恢复的协作式取消，不是失败） */
  | 'CANCELLED'

/**
 * 跨 IPC 边界的错误。
 *
 * `message` 可以直接显示给用户（中文）；`detail` 是给开发看的技术细节；
 * `traceId` 是这次调用在日志里的编号 —— 界面要把它露出来，否则日志查不到人。
 */
export interface AppError {
  code: ErrorCode
  message: string
  traceId: string
  /**
   * **稳定错误码**（`E_*_NNN` / `W_*_NNN`）—— 与 `code` 那个英文类别不是一回事。
   *
   * 2026-10-19（作者：「不用错误码吗」）：作者定的"每一条用户能读到的句子都必须有码"，
   * 以前只落在后处理/钩子那条链上，客户端的交付、读写、更新这些没码 —— 用户把错贴给 AI
   * 时无码可贴。现在码由后端**拼在 message 里**（`AppError::text`），这一格是给
   * 需要单独拿码的人（面包屑、日志对账）用的。
   *
   * 缺失 = 这一条还没迁（那时 message 里也没有码）。
   */
  messageCode?: string
  detail?: string
}

/** 客户端构建类型：开发运行 / 安装版 / 绿色版。由构建入口显式注入。 */
export type ClientBuildKind = 'dev' | 'installed' | 'portable'

/** 后处理消费的证据级别：只有 `verified` 才能说"已验证消费"。 */
export type ConsumedLevel = 'unconsumed' | 'declared' | 'verified'

export interface ConsumedParam {
  name: string
  level: ConsumedLevel
}

/**
 * 客户端自己的能力清单（由客户端构建产物固定）。
 *
 * 发布方不得声明这些内容；这份清单只描述「我这个客户端能干什么」。
 */
export interface CapabilityManifest {
  version: string
  buildKind: ClientBuildKind
  /** 能读的结构版本（代码常量） */
  supportedSchemaVersions: number[]
  /** 已实现的功能能力（代码常量） */
  capabilities: string[]
  /** 能解析的字段路径（`toolhead.MKP_retract`） */
  parsed: string[]
  /** 参数页能编辑的字段 */
  editable: string[]
  /** 每个解析字段的消费级别 */
  consumed: ConsumedParam[]
  /** 能识别但不可完整处理（旧端投影） */
  projected: string[]
  /** 上面全部内容的 SHA-256 */
  contractHash: string
}

/** 当前客户端的运行身份（`get_client_identity`）。版本与构建类型是两件事。 */
export interface ClientIdentity {
  version: string
  buildKind: ClientBuildKind
  /** 档位 · 构建类型 · 提交 · 编译时刻，诊断用 */
  fingerprint: string
  /** 客户端自己的能力清单；旧后端不返回 ⇒ 视为「未上报」 */
  capabilities?: CapabilityManifest
}

/** 关于框显示的运行事实（只给值，不给文案）。 */
export interface AboutInfo {
  version: string
  buildKind: ClientBuildKind
  buildTier: string
  commit: string
  builtAt: string
  os: string
  arch: string
}

/** 运行时判断 reject 出来的东西是不是本结构。不是的话由 bridge 兜底成 INTERNAL */
export function isAppError(v: unknown): v is AppError {
  if (typeof v !== 'object' || v === null) return false
  const e = v as Record<string, unknown>
  return typeof e.code === 'string' && typeof e.message === 'string' && typeof e.traceId === 'string'
}
