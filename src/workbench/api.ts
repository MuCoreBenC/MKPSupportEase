/**
 * IPC 的薄封装 —— **只包 invoke，不做任何合并、推算、兜底**（doc §6 最后一句）。
 *
 * 这里的类型是 Rust 那边 DTO 的**手抄镜像**。手抄的代价是可能抄错，
 * 所以每个结构上标了对应的 Rust 类型名，出问题时能一眼找到对面。
 * 不用代码生成是因为这套契约只有一个消费者、而且会跟着界面一起改 ——
 * 生成器要维护的东西比它省下的多。
 *
 * # 一条纪律：前端不算业务
 *
 * 状态、文案、来源、能不能改、批量会落到哪几列，全部由后端算完给。
 * 前端只做三件事：把值画出来、把手势翻成 `Patch`、把撤销栈记在会话内存里。
 *
 * 判据很具体：**这个文件里不该出现任何 `if` 判状态词、不该拼中文句子**。
 * 需要一句话的时候，那句话应该已经在返回值里了（`reason` / `explain` / `need`）。
 */
import { invoke as tauriInvoke } from '@tauri-apps/api/core'

import { track } from '../app/log/track'

/* 主题档位的字面量与客户端是同一份契约（三个值的 id 由 Rust 那边的 ThemePref 钉着） */
import type { ThemePref } from '../api/contract'

/* ---------- 错误 ---------- */

/** `error::AppError`。与客户端共用同一套 —— trace id 也共用一条日志线 */
export interface AppError {
  code:
    | 'NOT_FOUND'
    | 'PERMISSION_DENIED'
    | 'INVALID_ARGUMENT'
    | 'CORRUPTED'
    | 'SHA_MISMATCH'
    | 'IO'
    | 'NOT_IMPLEMENTED'
    | 'INTERNAL'
  message: string
  traceId: string
  detail?: string
  /** 稳定码（`W_*` / `E_*`）。后端 `AppError::text_err` 会带上；
   *  界面按它分派特殊交互（例如"重新加载会丢草稿"要先问人） */
  messageCode?: string
}

/** Tauri 把 `Err(AppError)` 原样序列化过来，所以 catch 到的就是它 */
export function isAppError(e: unknown): e is AppError {
  return typeof e === 'object' && e !== null && 'code' in e && 'message' in e
}

/* 命令成败进 ui.log：只记命令名与错误码，不记参数（参数里可能有名字 / 路径）。
   高频轮询与日志搬运自己不记，省得成功刷屏。 */
const SILENT_OK = new Set([
  'log_ui_events', 'wb_txn_state', 'wb_book', 'wb_desk', 'wb_ui', 'wb_app_version',
])

async function invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    const out = await tauriInvoke<T>(command, args)
    if (!SILENT_OK.has(command)) track('api.ok', command)
    return out
  } catch (e) {
    const app = isAppError(e) ? e : null
    track('api.fail', `${command} ${app?.code ?? 'UNKNOWN'} ${app?.traceId ?? ''}`.trim())
    throw e
  }
}

/* ---------- 枚举。与 Rust 的变体一一对应 ---------- */

/** `domain::Level` —— 可写的两层 */
export type Level = 'machine' | 'version'
/** `domain::Origin` —— 有效值来自哪一层，比 Level 多一个出厂 */
export type Origin = 'factory' | 'machine' | 'version'
/** `wording::BuildState` */
export type BuildState = 'built' | 'stale' | 'neverBuilt' | 'noResources'
/** `wording::ArtifactState` */
export type ArtifactState = 'fresh' | 'stale' | 'missing'
/** `wording::SaveState` */
export type SaveState = 'saved' | 'dirty'
/** `wording::BbsAssign` */
export type BbsAssign = 'assigned' | 'optional' | 'archiveOnly'
/** `wording::AssetIdentity` —— 资产交付身份四态（作者 2026-10-03 定的模型） */
export type AssetIdentity = 'inBundle' | 'optional' | 'bundled' | 'archiveOnly'
/** `wording::BbsSource` */
export type BbsSource = 'own' | 'inheritedFromMachine'
/** `patch::Visibility` */
export type Visibility = 'menu' | 'archiveOnly'
/** `derive::CellKind` —— 三种，不是四种：「选中了升级成真控件」是前端的事 */
export type CellKind = 'notApplicable' | 'gcode' | 'value'
/** `registry::ValueType` */
export type ValueType = 'float' | 'int' | 'bool' | 'string'
/** `registry::UiComponent` —— `text` 是编辑器给的第六种（字符串清掉可选项后的自由文本） */
export type UiComponent = 'number' | 'switch' | 'segmented' | 'select' | 'gcode' | 'text'
/** `visibility::BlockScope` */
export type BlockScope = 'field' | 'section'
/** `preview::BulkKind` */
export type BulkKind = 'detaching' | 'changing' | 'noChange'

/* ---------- 默认配置（客户端偏好出厂值） ---------- */

/**
 * `workbench::app::defaults::DefaultsField` —— 一行默认值。
 *
 * `value` 只有三种形态：开关（boolean）、数字（number）、枚举（string）——
 * 后端也只认这三种，多一种就会在写盘前被拒。
 *
 * `section` 是 `Prefs` / `Client` 两段之一：**键名全局唯一**，界面按 `key` 找，
 * `section` 只在排查时看（它说的就是"这一格写在哪一段"）。
 */
export interface DefaultsField {
  section: string
  key: string
  label: string
  value: string | number | boolean
}

/** `workbench::app::defaults::DefaultsView` —— 整页：文件路径 + 两段里那些可配的键 */
export interface DefaultsView {
  path: string
  fields: DefaultsField[]
}

/* ---------- 启动 ---------- */

/** `workbench::Roots`。**唯一的数据根是 `presets/`**，没有第二候选、不 fallback */
export interface Roots {
  /** 开发源数据根（仓库里的 `workbench/`） */
  workbench: string
  /** 预设真相源（仓库里的 `presets/`） */
  presets: string
  /** 交付产物目录（仓库里的 `preset-data/production/delivery/`） */
  delivery: string
}

/** `app::Boot`。**预设根定位不到时也是一个成功返回**，界面要显示问题与数据根 */
export interface Boot {
  roots: Roots
  /** **真正的开场失败**（今天只剩「presets/ 定位不到」这一种）。null = 业务能跑 */
  problem: string | null
  detail: string | null
  /** 工作台子目录的职责（14.7）—— 谁写谁读、能不能当编辑对象，后端一句话说清 */
  storeDirs: { name: string; role: string }[]

}

/* ---------- 整本 ---------- */

/**
 * `derive::Badges`。
 *
 * 以前这里要分开数「一共几项」与「其中我们自己写了几项」（`baseOwn` / `overrideOwn`）：
 * 那时候每层各有两半。b04 Task 12 之后每层只有一张 `machineVariants` 拆出来的表，
 * 两个数是同一个 —— 于是只留 `items`
 */
export interface Badges {
  machines: number
  versions: number
  baseItems: number
  overrideItems: number
}

/** `derive::VersionNode`。`items` = 版本层这一版钉着几项值 */
export interface VersionNode {
  uid: string
  versionId: string
  name: string
  tag: string | null
  items: number
  build: BuildState
  bbsSource: BbsSource
  bbsCount: number
  recipeEmpty: boolean
  lastBuild: string | null
  orphanKeys: string[]
}

/** `derive::MachineNode`。`items` = 机型层这台钉着几项值 */
export interface MachineNode {
  id: string
  display: string
  icon: string | null
  items: number
  build: BuildState
  dimensionsMissing: boolean
  versions: VersionNode[]
}

/** `derive::BuildRow` */
export interface BuildRow {
  uid: string
  machineId: string
  machine: string
  name: string
  state: BuildState
  reason: string
  buildable: boolean
  disabledReason: string | null
  mkpFile: string | null
  bbsCount: number
  lastBuild: string | null
}

/** `derive::BookView` */
export interface BookView {
  machines: MachineNode[]
  badges: Badges
  dirtyCount: number
  save: SaveState
  artifact: ArtifactState
  lastBuild: string | null
  buildRows: BuildRow[]
  notices: string[]
  /** `wording::SnapshotState` —— 崩溃快照跟上了没有。**与 `save` 是两件事** */
  snapshot: SnapshotState
}

/** `wording::SnapshotState` */
export type SnapshotState = 'current' | 'pending' | 'failed'

/* ---------- 字段定义 ---------- */

/** `registry::SectionMeta` */
export interface SectionMeta {
  id: string
  label: string
  description: string | null
  order: number
}

/** `registry::TabMeta` —— 已过滤成「只留装参数的」 */
export interface TabMeta {
  id: string
  label: string
  order: number
  icon: string | null
  sections: SectionMeta[]
}

/** `app::ChoiceView` */
export interface ChoiceView {
  label: string
  /** 选项名的另外三册 —— 原样带回，回写不丢 */
  labelEn: string
  labelJa: string
  labelTw: string
  value: unknown
  /**
   * **显式全局弃用**（所有机型都不许写）—— 定义框那颗勾的状态。
   * 回写只认这一格与 `deprecatedMachines`，推定值不进载荷
   */
  deprecated: boolean
  /** **只在这些机型上**弃用（与 `deprecated` 叠加，空 = 不按机型弃用） */
  deprecatedMachines: string[]
  /** 推出来的弃用（选这一档放开的子参数全弃用）。**只显示、不回写** */
  derived: boolean
}

/** `registry::ShowOp` —— 实测只有三种 */
export type ShowOp = 'eq' | 'neq' | 'gt'

/** `registry::ShowWhen` */
export interface ShowWhen {
  key: string
  op: ShowOp
  value: unknown
}

/** `app::ParamView` */
export interface ParamView {
  key: string
  label: string
  /** 另外三册（2026-10-31）—— 定义框里能看见、也能改 */
  labelEn: string
  labelJa: string
  labelTw: string
  desc: string
  descEn: string
  descJa: string
  descTw: string
  tomlKey: string
  sectionId: string
  tabId: string | null
  order: number
  valueType: ValueType
  uiComponent: UiComponent
  defaultValue: unknown
  /** 已格式化好的显示文本。**前端不再格式化一遍** */
  defaultText: string
  min: number | null
  max: number | null
  step: number | null
  unit: string | null
  choices: ChoiceView[]
  showWhen: ShowWhen | null
  parentKey: string | null
  /** 空 = 不限机型 */
  machineFilter: string[]
  /** **全局弃用**（所有机型、所有版本都不许写） */
  deprecated: boolean
  /** **只在这些机型上**弃用（与 `deprecated` 叠加） */
  deprecatedMachines: string[]
  /**
   * **哪几册译文跟着旧中文一起过期了**（2026-11-02，键名形如 `labelEn` / `descJa`）。
   *
   * 作者：「我改了中文，但是其他没有改，这种能不能记录下来，让 AI 去改」——
   * 后端在 `set_param_meta` 里中文一变就登记，重写那一册才摘掉。
   * 空 = 没问题。**客户端不读这一格**；工作台用它标格 + 出待办清单。
   */
  staleTranslations: string[]
}

/** `app::SectionTarget` —— 「所属分组」下拉的一行 */
export interface SectionTarget {
  id: string
  label: string
  tabId: string
  tabLabel: string
  /**
   * 整块组件卡（`layout_schema` 的 `component`），`null` = 普通参数分组。
   *
   * 组件卡里也可能有参数（`tower-map` 那种），所以它出现在清单里但它**不能当
   * 搬家目标**（后端 `move_param` 拒收）—— 「所属分组」下拉要把它筛掉，
   * 分组抽屉反过来要把它显示出来（否则那张卡的卡头点了没反应）。
   */
  component: string | null
  /**
   * **整块卡**（`layout = 'component'`）：设置页那 11 张（外观 / 软件更新 / 卸载清理…）。
   * 客户端那边是固定长好的，工作台既不改它的名、也不列进分组抽屉
   * （作者 2026-11-01：「我的新版里面是另外的，好像是固定下来的，不需要在这里面去改」）。
   */
  standalone: boolean
}

/**
 * `registry::NewSection` —— 「保存这一趟顺手新建一个分组」。
 *
 * 它**不是**一次单独的写盘：跟着 `ParamMetaEdit` 一起交，后端在同一笔里
 * 把分组建出来、把参数放进去（取消 = 一个字都没动）。`id` 由前端给：
 * 撤销 / 重做会原样重放同一笔载荷，那时分组已经在了，后端按「确保它在」处理。
 */
export interface NewSection {
  /** 只许 a-z / 0-9 / `_`（它会进两份 TOML，也会进客户端目录） */
  id: string
  tabId: string
  /** 中文显示名；另外三册留空 = 回落中文 */
  label: string
}

/** `app::RegistryView` */
export interface RegistryView {
  updated: string
  tabs: TabMeta[]
  params: ParamView[]
  /**
   * 能装参数的分组（含暂时空掉的），按页签顺序。
   * 「所属分组」下拉用它，**不拿 params 反推** —— 空组搬空之后还得能搬回去
   */
  sections: SectionTarget[]
}

/**
 * `registry::ParamMetaEdit` —— 一次「参数定义」编辑的整包载荷（2026-10-03）。
 * 模态框一次保存改的可能不止一格，所以整包提交；`null` = **清空**那一格
 * （文件里删键），不是「不动」。
 */
export interface ParamMetaEdit {
  label: string
  desc: string
  /**
   * 另外三册（2026-10-31）。`undefined` = **不动**（后端 `None` 语义），
   * 空串 = 清掉那一册。定义框现在能编这六格。
   */
  labelEn?: string | null
  labelJa?: string | null
  labelTw?: string | null
  descEn?: string | null
  descJa?: string | null
  descTw?: string | null
  unit: string | null
  valueType: ValueType
  uiComponent: UiComponent
  defaultValue: unknown
  min: number | null
  max: number | null
  step: number | null
  parentKey: string | null
  showWhen: ShowWhen | null
  deprecated: boolean
  /** 只在这些机型上弃用（与 `deprecated` 叠加） */
  deprecatedMachines: string[]
  /** 可选项整表 —— 字符串枚举在这里编辑；其他类型原样带回（预设档不丢） */
  choices: ChoiceView[]
  /** 适用机型。空 = 不限机型 */
  machineFilter: string[]
  /**
   * 搬到哪个分组（`layout_schema` 的 section id）。`null` = 不动 ——
   * 后端把它读成「保持原位」，不是「搬回默认组」。
   * 带 `newSection` 时这一格被忽略（目标是那个新分组）
   */
  sectionId: string | null
  /**
   * 这一笔顺手新建的分组（`null` / 省略 = 不建）。
   *
   * 只在「真的选中了它」时才带 —— 建了又改选别的组，那些字一个都不会落盘
   */
  newSection?: NewSection | null
  /**
   * 组内顺序（`[params.layout].order`）。`null` = 不动。
   *
   * 客户端按同一个值排同一组里的参数，所以它是**数据**：上下箭头改的是它，
   * 后端还会顺带把 `layout_schema` 的 `items[]` 重排成同一顺序
   */
  order: number | null
}

/**
 * 参数台「编辑定义」交到外壳的一条（2026-10-03）。外壳把它压进撤销栈：
 * 撤销交 `before`、重做交 `after`，两份都是整包载荷，不用现算反向。
 */
export interface MetaApplied {
  label: string
  key: string
  before: ParamMetaEdit
  after: ParamMetaEdit
}

/**
 * `registry::SectionMetaEdit` —— 分组自己那一笔（名字 / 上下位置），2026-11-01。
 *
 * 位置只给**方向**：显示顺序在两个地方各存一份（注册表的数组次序给客户端，
 * `order` 给工作台卡片），怎么掰由后端一次写完才算得对 —— 前端算不出中点，
 * 也不该算。
 */
export interface SectionMetaEdit {
  /** 新名字（`null` = 不动）。**只写中文那一册**，另外三册留在原处 */
  label: string | null
  /** 往哪边挪一格（`null` = 不动） */
  move: 'up' | 'down' | null
  /**
   * 顺手新建这一组（`null` / 不传 = 不建）。
   *
   * 与 `ParamMetaEdit.newSection` 同一条口径：**幂等**（撤销 / 重做原样重放时
   * 按「确保它在」处理）。分组抽屉那颗「＋ 新增分组」走这条。
   */
  newSection?: NewSection | null
}

/**
 * `registry::TabMetaEdit` —— 页签自己那一笔（`wb_set_tab_meta`）。
 *
 * 与分组的 `SectionMetaEdit` 平行但**不同层**：页签的次序在 `[[tabs]]` 的数组里，
 * 分组的次序在 `[[tabs.sections]]` 的数组里。
 */
export interface TabMetaEdit {
  /** 新名字（`null` = 不动）。只写中文那一册 */
  label: string | null
  /** 往哪边挪一格（`null` = 不动） */
  move: 'up' | 'down' | null
}

/**
 * `registry::GroupMembersEdit` —— 一次**成员编辑**的载荷。
 *
 * 只交最终成员序列与一个名字：改名、归类、移出由后端一次算差集写完，
 * 不逐条重抄 `ParamMetaEdit` 整包定义，也是一次写盘一条撤销。
 */
export interface GroupMembersEdit {
  /** 分组层 = section id；页签层 = tab id */
  scope: 'section' | 'tab'
  id: string
  /** 新名字；null = 不动 */
  label: string | null
  /** 成员最终落到的分组 */
  sectionId: string
  /** 该组最终成员 key 序列；顺序值沿用这一组原有的槽位 */
  keys: string[]
  /** 这一笔顺手新建的分组（幂等） */
  newSections?: NewSection[]
  /** 该页签里分组的最终次序；界面给全量 id，后端规范化后重排 */
  sectionOrder?: string[]
}

/* ---------- 矩阵 ---------- */

/** `derive::ColRef` —— 前端勾了什么。**顺序无所谓**，后端按配方本重排 */
export interface ColRef {
  machineId: string
  versionUid: string | null
}

/** `derive::Col` */
export interface Col {
  key: string
  machineId: string
  versionUid: string | null
  level: Level
  machine: string
  label: string
  /** 这一列那一层钉着几项值 */
  items: number
}

/** `visibility::BlockedBy` —— `need` 是后端拼好的整句 */
export interface BlockedBy {
  key: string
  label: string
  need: string
  scope: BlockScope
}

/** `derive::Cell` */
export interface Cell {
  kind: CellKind
  text: string
  lines: number | null
  origin: Origin | null
  originLabel: string | null
  originExplain: string | null
  own: boolean
  dirty: boolean
  editable: boolean
  reason: string | null
  /** 根在前 */
  blocked: BlockedBy[]
  /** 点开灰格子时显示的整句。**后端拼好的**，前端不组装 */
  blockedNote: string | null
  /** 行上的短提示（C14）：「要 X 才可改」。与 `blockedNote` 同源不同场合 */
  blockedHint: string | null
  /** 「去改那一项」跳到哪个字段。`null` = 不给跳转按钮 */
  jumpTo: string | null
  /** 对照模式（C14 第四轮）：这一格的值与基准机型基底**不同**（绿底）。基准列恒 false */
  differs: boolean
  /** 差异格的悬停句（「机型基底是 X」）。后端拼好的 */
  diffTip: string | null
  /** 原始值。受控控件用它，不能拿格式化过的文本回填 */
  raw: unknown
  /**
   * **盘上那一份里，这一格的有效值** —— 用户看得见的那个数。
   *
   * 三层依次：版本覆盖 → 机型基底 → 出厂 `defaultValue`。`null` 只有一种情况：
   * 这一项在这台机型上不适用 / 已弃用。
   *
   * 它是「改没改」（`dirty`）与橙色 `↩ 保存值` 那颗按钮的唯一依据。**不要**改成
   * 「这一层钉着的值」：归并会把同值从版本层上提到机型基底，那时「你点的那一层
   * 没有钉」而「值确实变了」，两者必须以后者为准。
   *
   * **它不是「跟随」跟到的那个数**：跟随跟的是基底的当前值（`raw`），基底自己
   * 可能还有未保存的改动 —— 两个数不同时，`↩ 保存值` 与 `↶ 跟随` 各写各的。
   */
  rest: unknown
  /**
   * 盘上那一份里，**这一层自己钉着吗**。只决定还原怎么写：
   * - `true` ⇒ 写回 `rest` 那个值；
   * - `false` ⇒ 写 `null` 删键（挂回继承）。
   *
   * 不能只看 `rest` 有没有值：版本层继承机型层时 `rest` 有值但这层没钉，
   * 写一个值回去就把继承钉死了。
   */
  restPinned: boolean
  /**
   * 这一格挂哪档徽章：**跟不跟基底**（2026-11-02 两档定稿）。
   *
   * `null` = 基底列，不挂 —— 基底是根，谈不上跟不跟谁。
   * 判据只有一条：注册表 `[params.follows]` 里那句状态（`is_following`）——
   * **与值是否等于基底无关，与"这一层有没有自己的一行"也无关**（2026-11-03）。
   */
  badge: 'follow' | 'own' | null
  /** 这条参数**在这一列这台机型上**已弃用。`Row.deprecated` 是全机型口径 */
  deprecated: boolean
  /** 这台机型上不能写的选项值（后端算好的，含推定）。控件划线、手势前拦人都读它 */
  deadChoices: string[]
}

/** `derive::Row` */
export interface Row {
  key: string
  label: string
  desc: string
  unit: string | null
  sectionId: string
  /** 组的中文名。**与上一行不同就插一条分组表头** —— 分组是后端排出来的 */
  sectionLabel: string
  tabId: string | null
  /** 0 = 顶层，1 = 子项。只有两级 */
  depth: number
  parentKey: string | null
  parentLabel: string | null
  /** 「属于：X」 */
  parentNote: string | null
  /** 「受「X」控制」/「整组由「X」控制」。**与当前值无关**，灰之前就在 */
  controlNote: string | null
  gcode: boolean
  deprecated: boolean
  /**
   * 「改了影响谁」（C14 抽屉的作用域栏）。**配方台逐行给**；
   * 矩阵的行跨多台机型、答不出「哪一台」，是 null
   */
  impact: DeskImpact | null
  cells: Cell[]
}

/* ---------- 参数台 v2（`app::sheet`，2026-11-02） ---------- */

/**
 * 一列：机型基底（`versionUid === null`）或某个版本。
 *
 * `level` 由**后端**给出，前端不许从 `versionUid` 反推 —— 弄反 = 静默打破继承。
 */
export interface SheetCol {
  /** `A1` / `A1/STANDARD`。格子靠它与 `key` 拼成 `CellKey` */
  key: string
  machineId: string
  versionUid: string | null
  level: Level
  label: string
}

/** `registry::Choice` 里这一屏用得上的那几格 */
export interface SheetChoice {
  label: string
  value: unknown
  /** 全局弃用。**按机型弃用看 `SheetCell.deadChoices`**（后端算好的） */
  deprecated: boolean
}

/** 一行的定义。**没有值** —— 值在 `SheetCell` */
export interface SheetDef {
  key: string
  label: string
  desc: string
  unit: string | null
  sectionId: string
  /** 组的中文名。与上一行不同就插一条分组表头（分组是后端排的） */
  sectionLabel: string
  tabId: string | null
  depth: number
  parentKey: string | null
  parentLabel: string | null
  controlNote: string | null
  gcode: boolean
  /** 全局弃用。**这一列弃没弃用看 `SheetCell.deprecated`** */
  deprecated: boolean
  valueType: ValueType
  uiComponent: UiComponent
  min: number | null
  max: number | null
  step: number | null
  /** 出厂默认的显示文本（后端格式化） */
  defaultText: string
  choices: SheetChoice[]
}

/**
 * 一格。**只有保存态，没有「当前值」** —— 这是新页与旧 `Cell` 的唯一区别，
 * 也是「徽章乱跳」不可能再发生的原因：结构上没有第二个"现在是多少"可填。
 */
export interface SheetCell {
  key: string
  colKey: string
  /** 保存值 = BASE 在这一格的有效值（版本覆盖 → 机型基底 → 出厂）。`null` ⇒ 不可写 */
  saved: unknown
  /** BASE 里**这一层**自己钉着吗。只决定「还原」是写值还是删键，**不判脏** */
  savedPinned: boolean
  /** 保存值的显示文本（后端格式化；前端不拼字符串） */
  savedText: string
  /** 保存值来自哪一层（后端只说"哪张表里写着它"） */
  savedOrigin: Origin
  editable: boolean
  /** 这一列这台机型上已弃用 */
  deprecated: boolean
  /** 这一列这台机型上不许再选的档（含推定） */
  deadChoices: string[]
  /** 点开灰格子时的整句（「由「X」控制，需 Y」） */
  blockedNote: string | null
  /** 行上那句短提示（「要 X 才可改」）—— 行里放不下整句 */
  blockedHint: string | null
}

/** `app::sheet::ParamSheet` —— 新页整屏数据，一次取全 */
export interface ParamSheet {
  cols: SheetCol[]
  defs: SheetDef[]
  cells: SheetCell[]
  totalRows: number
  note: string | null
  emptyReason: string | null
}

/** `derive::DeskImpact` —— 版本层编辑 targets 只有自己，followers 是跟着基底的其它版本 */
export interface DeskImpact {
  /** 「A1 / 标准版」这种，直接可显示 */
  targets: string[]
  followers: string[]
}

/** `derive::Matrix` */
export interface Matrix {
  cols: Col[]
  rows: Row[]
  totalRows: number
  note: string | null
  /** 空的时候写出为什么空，不留白 */
  emptyReason: string | null
  /** 有任一勾选列与基准机型基底**不同**的行（C14 对照）。「仅显示差异」与状态列读它 */
  diffKeys: string[]
  /** 基准机型**没有**的参数行 —— 状态列写「本机无此项」 */
  notOwnKeys: string[]
}

/* ---------- 配方台（默认视角） ---------- */

/** `derive::Desk` —— 一个版本的分组列表（C14：列给全，右栏「各版本取值」直接用） */
export interface Desk {
  /** 左栏。**不随搜索变** */
  nav: DeskNavTab[]
  /**
   * 基底 + 这一机型所有版本，各一列。行的 `cells` 与它**一一对应** ——
   * 右栏「各版本取值」每层一行编辑控件，不用为选一个参数再问一次矩阵
   */
  cols: Col[]
  /** 请求的那一层在 `cols` 里的下标。正文那格 = `row.cells[cur]` */
  cur: number
  groups: DeskGroup[]
  /** 过滤前一共几项 */
  total: number
  note: string | null
  emptyReason: string | null
}

/** `derive::DeskNavTab` */
export interface DeskNavTab {
  id: string
  label: string
  count: number
  sections: DeskNavSection[]
}

/** `derive::DeskNavSection` */
export interface DeskNavSection {
  id: string
  label: string
  count: number
}

/** `derive::DeskGroup` */
export interface DeskGroup {
  sectionId: string
  label: string
  count: number
  /** 整组被 section 级条件关掉时的那一句。界面据此把整组收起来 */
  offNote: string | null
  items: DeskItem[]
}

/** `derive::DeskItem` —— 一项 + 挂在它下面的子项。**只有两级** */
export interface DeskItem {
  row: Row
  children: Row[]
  /** 这一项把自己下面那几个关掉了时的那一句 */
  offNote: string | null
}

/* ---------- 回收站 ---------- */

/** `store::TrashEntry` */
export interface TrashEntry {
  file: string
  deletedStamp: string
  machineId: string
  versionId: string
}

/* ---------- 预览 ---------- */

/* 移动预览（`MovePreview` / `InheritedChange` / `LostKey`）整组删了（b04 Task 12）：
   「把一个版本搬到另一台机型」现在归「机型与版本」页，`Patch::MoveVersion`
   与 `wb_preview_move` 一起没有了。剩下的只读推演只有批量（`BulkPreview`）。 */

/** `preview::BulkEffect` */
export interface BulkEffect {
  col: string
  machine: string
  label: string
  level: Level
  before: string
  after: string
  kind: BulkKind
  /** 这一列所属机型**基线的当前值**（人话） */
  base: string
  /**
   * 要写的值**恰好等于基线** ⇒ 这一列不钉住，改成「跟随基线」：
   * 值一样，但少一行 `machineVariants` + 一行 `follows`。
   */
  sameAsBase: boolean
  /**
   * 这一列的机型基线**也在这一批里** ⇒ 跟着基线走（写 `null`）。
   * 一批里把基线设成 1.2，跟随它的版本结果也是 1.2。
   */
  followsBase: boolean
}

/** `preview::BulkSkip` */
export interface BulkSkip {
  col: string
  machine: string
  label: string
  reason: string
  blocked: BlockedBy[]
}

/** `preview::BulkPreview`。`effects.length` 就是「N 列」那个 N */
export interface BulkPreview {
  key: string
  label: string
  allowed: boolean
  blockedReason: string | null
  effects: BulkEffect[]
  skipped: BulkSkip[]
}

/**
 * `preview::AttachPreview` —— **把这些列挂回跟随**会落到哪几列。
 *
 * 与 `BulkPreview` 是同一个问题的另一半：那个问"设成这个值"，
 * 这个问"让它重新跟着基线"（写 `null` = 让这一层重新跟随）。
 *
 * `effects` 里**包含本来就在跟随的列** —— 基线值要摊给人看：
 * 全部已在跟随时也不能只剩一句"本来就是继承来的"。
 */
export interface AttachPreview {
  key: string
  label: string
  allowed: boolean
  blockedReason: string | null
  /** 勾选里的每一列版本（适用的、没被条件关着的），含已在跟随的 */
  effects: AttachEffect[]
  skipped: BulkSkip[]
}

export interface AttachEffect {
  /** 列的 key（机型 id 或版本 uid） */
  col: string
  machine: string
  label: string
  level: Level
  /** 这一层现在的值（人话）—— 已在跟随的，就是它跟随到的基线值 */
  before: string
  /**
   * 挂回之后这一层**显示的值** = 这一层不跟随继承到的那个（机型基线 → 出厂默认）。
   * 与 `BulkEffect.base` 同一处取值 —— 两种预览对"基线是多少"必须同一个数。
   */
  after: string
  /** 这一层**本来就在跟随**（写下去是空操作，只是把基线值摊出来） */
  following: boolean
  /** 挂回去**值会不会变**（归一化后的值比较，不比格式化文本） */
  changes: boolean
}

/** `app::DiffLine` */
export interface DiffLine {
  target: string
  level: Level | null
  owner: string
  key: string | null
  label: string
  before: string
  after: string
  kind: string
  /**
   * **这一笔落在哪一份文件**（相对预设根）。
   *
   * 值改动一律 `registry/param_registry.toml`（三层取值都在那张表的
   * `[params.machineVariants]` 下）；可见性 → `assets/assets.toml`；套餐 → `bundles.toml`。
   * 「改了什么」按它过滤 —— 之前拿文件名去猜归属，`param_registry` 猜不出任何 owner，
   * 于是切到那一栏永远显示 0 格（作者 2026-11-02 报的就是这个）。
   */
  file: string
  /**
   * **来源标签**（2026-11-03）：`user` / `promoted` / `copy` / `empty` /
   * `unknown` / `structural`。
   *
   * 作者定稿要「平铺 + 标签」：改一次 Z 连带写三个版本键，四条全列出来，
   * 只有一条是 `user`，其余是 `promoted` —— 一眼看出哪条是自己点的。
   * 界面照 `WHY_LABEL` 显示人话，**不自己推断来源**。
   */
  why: string
}

/**
 * 来源标签 → 界面上那两个字。
 *
 * 唯一出口：`HistoryModal` 只查这张表，不在渲染里写 if。
 * 加新来源（`Why` 每加一个变体）时只改这里一处 —— 后端 `Why::suffix()`
 * 与它说的必须是同一件事，改一处忘另一处就会一屏两个说法。
 */
export const WHY_LABEL: Record<string, string> = {
  user: '用户修改',
  /* **2026-11-03 起不再单独显示**：它是"我们为保住这个值多写了几个版本键"的
     存储解释，用户不关心。后端已统一归成 `follows`；留在这里只为兼容老数据。 */
  promoted: '随基线生效',
  copy: '复制快照',
  empty: '空表清理',
  unknown: '来源不明',
  structural: '改定义',
  /* 跟着基线变。**这一种涵盖"写没写版本键"两种情况** —— 那是存储细节，
     用户看到的都是"我改了基线，这一圈跟着变"。 */
  follows: '随基线生效',
  inherited: '随基线生效',
}

/* ---------- 写 ---------- */

/**
 * `domain::Patch`。**`value: null` = 删键 = 挂回继承**，不是「值设成空」。
 *
 * `kind` 是 serde 的内部标签，所以这里也用它做可辨识联合。
 *
 * b04 Task 12 之后结构手势就归了「机型与版本」页走草稿（保存后写入）（REPORT §7）；
 * 2026-10-06 状态机修正又删掉了第四种 `markBuilt` —— 生成记录是**台账**
 * （`workbench/built.json`），由生成事务直接落盘，从来不进草稿。
 */
export type Patch =
  | { kind: 'setValue'; level: Level; owner: string; key: string; value: unknown | null }
  | { kind: 'setVisibility'; fileId: string; visibility: Visibility }
  | { kind: 'setBundle'; bundleId: string; presets: string[]; bbs: string[] }

/** `app::ApplyResult` */
export interface ApplyResult {
  view: BookView
  /** 撤销这次操作要提交的 patches，**倒序**。为空 = 没有可撤销的改动（不给撤销按钮） */
  inverse: Patch[]
  /** 顺带带回来的那一页。**省掉 apply 之后再问一次**（一次手势一次派生） */
  desk: Desk | null
  matrix: Matrix | null
}

/**
 * `app::Refresh` —— 写完顺带刷哪一页。
 *
 * 注意 `page` 是判别字段（Rust 那边 `tag = "page"`）
 */
export type Refresh =
  | { page: 'desk'; machineId: string; uid?: string | null; tab?: string | null; query?: string }
  | { page: 'matrix'; cols: ColRef[]; tab?: string | null; query?: string }

/** `app::SaveResult` */
/**
 * 统一编辑事务的状态（2026-10-31）。
 *
 * 一条 `op` = 一次编辑，标签是给人看的（撤销提示 / 保存清单）。
 * `dirtyCount` 覆盖**全部**编辑类型：开关、文本、尺寸、禁区、增删版本、套餐、资产、参数值。
 */
export interface TxnOp {
  label: string
  at: string
  files: { rel: string; before?: number; after?: number }[]
}

/**
 * 一笔命令的回执（2026-11-02）：**只是给"去日志里找这次点击"用的号**。
 *
 * 一次点击会打七八行日志（写队列 → IPC → 值进影子树 → 参数定义已改 → 派生 → 事务），
 * 每行都带同一个 `req=`。状态栏把这个号显示出来，作者复制去日志里 grep 就是完整一条线。
 */
export interface CommandReceipt {
  /** 请求号（`r0000002a`） */
  req: string
  /** 命令名（`wb_apply_draft`），与日志里的写法一致 */
  command: string
  /** 成功还是报错。报错时日志里有同一个号的 `warn` */
  ok: boolean
}

export interface TxnState {
  dirty: boolean
  dirtyCount: number
  canUndo: boolean
  canRedo: boolean
  ops: TxnOp[]
  /**
   * 撤销栈顶那一条：标签 + 它改了几处。
   *
   * 「未保存改动」框的「撤销这一笔（N 处）」读它 —— 与 `onUndo` 真会弹掉的是同一条。
   */
  topOp: TopOp | null
  /** 刚跑完那一笔的回执；`null` = 这一轮没跑过命令（取走即清，不会重复） */
  receipt: CommandReceipt | null
}

/** `app::TopOp` */
export interface TopOp {
  label: string
  /** 这一笔改了几处字段（同一格合并之后的条数） */
  fields: number
  /**
   * 这一笔属于哪几份（`A1` / `A1:STANDARD` / `bundles`…，2026-11-14）。
   * 空 = 说不清（崩溃恢复那条合成 op）—— 界面不拿它拦。
   */
  owners: string[]
}

/**
 * `app::UndoOutcome` —— 撤销 / 重做的结果（2026-11-14）。
 *
 * 只回 `TxnState` 的话，界面说不清「撤了哪一条」与「为什么没撤」；
 * 而右下角那条提示与拒绝说明要的正是这两句。
 */
export interface UndoOutcome {
  state: TxnState
  /** 真撤 / 真重做了哪一条；`null` = 栈空或被拒 */
  done: TopOp | null
  /** 被作用域闸拦下时，栈顶那一笔（界面指名道姓说"是它的"） */
  refused: TopOp | null
}

export interface SaveResult {
  view: BookView
  /**
   * 旧 uid → 新 uid。b04 Task 12 之后**永远是空的** —— 会改 uid 的那两条
   * （新建、移动版本）都归「机型与版本」页了。留着是为了不动这个返回值的形状
   */
  remap: Record<string, string>
}

/* ---------- 校验三档 ---------- */

/** `issues::Severity`。分档的判据是「挡不挡生成」，不是「严不严重」 */
export type Severity = 'block' | 'todo' | 'hint'

/** `issues::View` —— 去哪儿处理 */
export type IssueView = 'params' | 'menu' | 'build' | 'fields' | 'stock' | 'fallback'

/** `issues::Where`。一条说不清去哪儿的问题**等于没报** */
export interface IssueWhere {
  view: IssueView
  machineId: string | null
  uid: string | null
  key: string | null
}

/**
 * `issues::IssueAction` —— 这一条能不能就地修。
 *
 * 后端说，前端不按 id 猜：`fixable` 才带就地按钮，`none` 只告知，
 * 其余给「去处理」。判据只在一处，加新检查项不必改视图。
 */
export type IssueAction = 'goto' | 'rerun' | 'fixable' | 'needsDecision' | 'none'

/** `issues::Issue` */
export interface Issue {
  id: string
  severity: Severity
  title: string
  /** 「怎么办」。不是把标题换个说法重复一遍 */
  detail: string
  at: IssueWhere
  action: IssueAction
}

/** `issues::Report`。`blocks > 0` = 生成该全禁用 */
export interface IssueReport {
  issues: Issue[]
  blocks: number
  todos: number
  hints: number
  /** 零问题时的那一句。**不留白** */
  emptyHint: string
}

/* ---------- 生成 / 恢复 / 发布 ---------- */

/**
 * 内嵌目录重算的结局（`wb_regen_embedded_catalog`）。
 * `changed=false` = 盘上那份已经是最新的，一个字节都没写。
 */
export interface EmbeddedCatalogReport {
  changed: boolean
  files: number
  revision: string
}

/** `build::Scope` —— 三个生成入口 */
export type BuildScope = 'stale' | 'all' | { picked: string[] }

/** `receipt::StepRow` —— 事务里的一步 */
export interface ReceiptStep {
  /** 步骤键（文案在前端查表，后端不写死句子） */
  key: string
  ok: boolean
  detail: string
}

/**
 * `receipt::Counts` —— **按真实写入结果计数**（2026-11-01）。
 *
 * `written` 只数"真写了盘"的。`written 0 / total 9` 到底意味着
 * "9 份都没变"（正常）还是"9 份都失败"（坏事），只有把 `unchanged` /
 * `failed` 分开才答得出来 —— 这也是它取代旧 `{written,total}` 的原因。
 */
export interface ReceiptCounts {
  written: number
  unchanged: number
  failed: number
  total: number
}

/**
 * `receipt::GenerationReceipt` —— **一次生成留下的结构化结果**（2026-11-01）。
 *
 * 工作台模态框、CLI 的 JSON、AI 的报告读的都是它：不是三套说法。
 *
 * **落应用数据目录**（`workbench/receipts/<id>.json`，不进仓库、只留最近 50 份）：
 * 关掉工作台之后仍能查"上一次生成做了什么、为什么失败"（`wb.receipts()`）。
 * 它只记**生成**这一件事 —— 保存 / 发布 / 外部改文件都不在这里。
 */
export interface GenerationReceipt {
  /** `GEN-20261101-001` */
  id: string
  /** 生成时刻（UTC，与产物头同一个时钟） */
  stamp: string
  status: 'passed' | 'failed'
  steps: ReceiptStep[]
  delivery: ReceiptCounts
  assets: ReceiptCounts
  baseline: ReceiptCounts
  files: string[]
  error: string | null
  /** 生成时**沿用**的发布线（`null` = 账本读不出来 / 老回执） */
  catalogId?: string | null
  /** 生成时**沿用**的序号 —— 生成不分配号（`null` = 同上） */
  publishTag?: string | null
}

/** `build::PublishTagView` —— 当前发布 Tag（只读，不分配） */
export interface PublishTagView {
  catalogId: string
  /** 已经发出去的 Tag；`null` = 这条线还没发布过 */
  serial: string | null
  /** 下一次发布会拿到的 Tag；`null` = 没有任何目录/账本信号 */
  nextTag: string | null
  /** 账本与盘上目录是不是同一代 */
  inSync: boolean
}

/**
 * `serial_strip::TagStripView` —— 页头那行里不用联网的两格。
 * 目录已无序号：显示的是正式 Tag（如 `preset-v0.19.1.8`），没发过就是 `null`。
 */
export interface TagStripView {
  /** 盘上最新 Tag；`null` = 还没发布过 */
  devTag: string | null
  /** 本机下载记录里最新 Tag；`null` = 一份带 Tag 来源记录的下载都没有 */
  localTag: string | null
  /** 认出来几份带来源记录的下载 */
  localFiles: number
}

/** `serial_strip::CloudTagView` —— 云端一格 */
export interface CloudTagView {
  platform: string
  /** `ok` / `unconfigured` / `unreachable` */
  state: 'ok' | 'unconfigured' | 'unreachable'
  /** 远端最新 Tag；`null` = 没发过 */
  serial: string | null
  publishedAt: string | null
  /** 读不到时的原因（只做 tooltip） */
  detail: string | null
}

/** `build::GenerateReport` */
export interface GenerateReport {
  stamp: string
  written: string[]
  /** 算出来和现在的文件一模一样，所以没重写。**要显式说出来** ——
   *  不说的话「点了生成但文件时间没变」看起来像失败了 */
  unchanged: string[]
  skipped: [string, string][]
  /** 生成事务回执（`null` = 还没进事务就被拦下了） */
  receipt: GenerationReceipt | null
  // 没有生成记录字段：台账（built.json）由生成事务直接落盘，生成完成 = 台账已是这一代
}

/** `build::DiffState` —— 点生成会怎样 */
export type DiffState = 'added' | 'modified' | 'unchanged'

/** `build::DiffLineKind` */
export type DiffLineKind = 'context' | 'added' | 'removed'

/** `build::DiffLine`（**行级文本 diff**，与上面 `app::DiffLine` 那条字段级差异不是一回事） */
export interface PreviewDiffLine {
  kind: DiffLineKind
  text: string
  /** 1 起（`removed` 记旧版行号，其余记新版） */
  no: number
}

/** `build::PreviewFile` —— 一份产物的预演 */
export interface PreviewFile {
  uid: string
  fileName: string
  state: DiffState
  /** `unchanged` 时是整份正文（全 `context`）—— 「完整」视图要看原文，「对比」视图才说"不会重写" */
  lines: PreviewDiffLine[]
  added: number
  removed: number
  /**
   * 谁写的：`generate` = 这次生成会重算；`publish` / `software` = **本次生成不动**
   * （manifest / source 归发布、release.json 归软件发布链）—— 界面据此说"不碰它"
   */
  stage: DeliveryStage
}

/** `build::PreviewReport` —— **只算不写**，生成前确认那一步 */
export interface PreviewReport {
  /** **产物**（`mkp/presets/*.toml`）—— 一份一个版本 */
  files: PreviewFile[]
  /**
   * **附属文件**（content 那三份 + `catalog.json`）：生成不只写 toml，它同时重算目录与清单。
   * `uid` / `fileName` 都是交付根相对的路径。单独一格 —— 发布闸数渲染产物时读的是 `files`
   */
  aux: PreviewFile[]
  skipped: [string, string][]
  /** 会写盘的**产物**份数（added + modified） */
  toWrite: number
  /** 不变的**产物**份数 */
  unchanged: number
  /** 非空 = 生成会被拒（与 generate 同一道闸），界面照它压按钮 */
  blocked: string | null
}

/* ---------- 未保存改动的逐行 diff（`wb_shadow_diff`，2026-11-02） ---------- */

/** `txn::FileState` —— 方向是「盘上 → 影子」：`added` = 保存会新建这份 */
export type ShadowFileState = 'added' | 'modified' | 'removed'

/**
 * `domain::shadow_diff::ShadowFileDiff` —— 一份文件的文本 diff。
 *
 * 行的形状与生成前确认框**同一条**（`PreviewDiffLine`），所以红绿底、语法上色、
 * 行号口径、右侧概览条全部复用 `DiffLines` / `DiffRuler`，不另养一套。
 */
export interface ShadowFileDiff {
  /** 相对预设根的路径（`registry/param_registry.toml` / `machines/A1.toml` …） */
  rel: string
  /** `added` = 保存会新建 / `modified` 改写 / `removed` 删掉 */
  state: ShadowFileState
  /**
   * 行级差异（含未变的上下文行），**就是 LCS 原样**：删的行在前、增的行在后。
   * 渲染与生成前确认同一套（`DiffLines` 的 `view="diff"`）—— 上红下绿两行。
   *
   * 曾有一层"配对"（把删+增折成一行「旧 → 新」），2026-11-02 按作者要求删掉：
   * 折起来在长行上读不动，他要的就是「上面红、下面绿」。
   */
  lines: PreviewDiffLine[]
  added: number
  removed: number
  /** 非文本（webp / png 那批）：只有"变了"，没有行 */
  binary: boolean
}

/**
 * `domain::shadow_diff::ShadowDiff` —— **盘上的 `presets/` ↔ 影子树**。
 *
 * 摊开的就是"点一次右上角保存会改掉的字节"。`files` 空 = 没有未保存的改动。
 */
export interface ShadowDiff {
  files: ShadowFileDiff[]
  shadowRoot: string
  realRoot: string
}

/** `build::RevertChange` */
export interface RevertChange {
  key: string
  label: string
  before: string
  after: string
}

/** `build::RevertPreview` —— **只算不写**，patches 交给 applyDraft */
export interface RevertPreview {
  uid: string
  allowed: boolean
  blockedReason: string | null
  patches: Patch[]
  changes: RevertChange[]
  /** 原本继承来的、会从此脱钩的那几项。**不许闷着改** */
  detaching: string[]
}

/** `build::PublishReport` */
export interface PublishReport {
  stamp: string
  root: string
  files: number
  /**
   * 这次发出去的目录登记的**最低正式客户端版本**（结构规则表里对当前结构签名那条）。
   *
   * `null` 只该出现在「这一代还没登记」时 —— 那种情况发布闸 ⑫ 会先拦住。
   * **不编一个版本号出来**（要登记就得有人去规则表里签字）
   */
  minimumClient: string | null
  todos: number
  hints: number
}

/* ---------- 发布闸（`app::audit`，第二刀） ---------- */

/**
 * `audit::AuditStatus` —— 一项的结论四态。
 *
 * ★ `skipped` **不许当 `pass` 画**：它说的是「这一项今天还没跑」。
 * 把"没实现"画成绿勾，比画成红叉更危险（作者定的口径）
 */
export type AuditStatus = 'pass' | 'fail' | 'warn' | 'skipped'

/** `audit::AuditSeverity` —— 分量。**只有 `blocker` 红了才拦发布** */
export type AuditSeverity = 'blocker' | 'warning'

/** `audit::AuditItem` —— 发布闸里的一行（一项检查） */
export interface AuditItem {
  /** 稳定 id（`docs/PUBLISH-ARCHITECTURE.md` §5.2）。界面按它 key 住，列表不会每次重排 */
  id: string
  name: string
  status: AuditStatus
  severity: AuditSeverity
  /** 一句话说清「红了是什么、在哪」。通过时也写（那时的结论） */
  details: string
  affectedFiles: string[]
  /** 界面上那颗「去修」的入口 */
  fixHint: string
  /** 兼容详情（结构签名、范围、字段级判定理由） */
  compatDetail?: string[]
}

/**
 * `audit::PublishAudit` —— 一次发布闸的全部结果。
 *
 * **这是"能不能往下走"的唯一答案来源**：`canPublish` 为假时，任何 commit / push / PR
 * 都不许发生。界面不许自己再算一遍（那正是这把刀要治的老病根）
 */
export interface PublishAudit {
  items: AuditItem[]
  /*
   * ★ 这三个数数的是**工作区里 `presets/` 的未提交改动**，不是"这次要发什么"
   *   （2026-10-29 作者：「0 改动就代表没东西可发，这是完全不对的」）。
   *   工作区干净时它们恒为 0，而目录身份 / 账本 / manifest 定稿照样要变 ——
   *   要发什么看下面那四格。
   */
  filesAdded: number
  filesChanged: number
  filesRemoved: number
  /** 这一代要写的发布线（`support-ease`）。空串 = 账本读不出来，说不出 Tag */
  catalogId: string
  /** 这一代要写的正式 Tag；`null` = 读不出来（资源类发布不分配新预设批次号） */
  publishTag: string | null
  /** 统一派生出的本次发布类别：`params` / `resources` / `none` */
  releaseKind?: 'params' | 'resources' | 'none' | null
  /** 发布账本现在存在吗 —— `false` = 首次发布，会新建一本 */
  ledgerExists: boolean
  /** 目录现在的发布线（`null` = 老目录 / 还没发过，这次会从"无"变成"有"） */
  identityNow: string | null
  /** 目录现在的正式 Tag */
  tagNow: string | null
  /**
   * **什么都不用发**：盘上这一代与已发布的那一号完全相同（账本说"同一代"）。
   *
   * `true` 时发布会被事务判成 `noChange`（零写入、序号不推进）——
   * 闸要提前说出来，别让人点了按钮才发现什么都没发生。
   */
  nothingToPublish: boolean
  /**
   * 这一代结构要求的**最低正式客户端版本**（`presets/structure-signatures.toml` 里登记的）。
   *
   * `null` = ⑫ 没给出答案（签名没登记 / 规则表读不出来）—— 那种情况 ⑫ 已经是 Blocker，
   * `canPublish` 已经是 false。**不编一个版本号出来**
   */
  minVersion: string | null
  canPublish: boolean
}

/* ---------- 发布事务（`app::publish_tx`，第三刀下半） ---------- */

/**
 * `publish_tx::PublishStage` —— 一次发布事务走到哪一步了。
 *
 * ★ 这是**工作台自己的发布状态模型**：GitHub 的 PR / Gitee 的 MR / 各自的 CI 方言
 * 在后端就被收敛成这一档（见 `ReviewState` / `ChecksSummary`）。前端**不认识任何平台方言**。
 */
export type PublishStage =
  | 'blockedAudit'
  /** **没有可发的变化**：盘上这一代与已发布的第 N 号完全相同 —— 零写入、序号不推进 */
  | 'noChange'
  | 'generated'
  | 'committed'
  | 'pushed'
  | 'reviewOpened'
  | 'statusRead'

/** `platform::ReviewState` —— PR/MR 的统一状态（方言已收敛） */
export type ReviewState = 'open' | 'merged' | 'closed' | 'unknown'

/** `platform::ChecksSummary` —— CI 汇总的统一档 */
export type ChecksSummary = 'pending' | 'passed' | 'failed' | 'none' | 'unknown'

/** `platform::RemoteReview` —— 一份 PR/MR 的平台无关快照 */
export interface RemoteReview {
  platform: string
  number: number
  url: string
  state: ReviewState
  checks: ChecksSummary
  title: string
  head: string
  base: string
}

/** `publish_tx::ChangeSummary` —— 这次发布改了几份（按目录里登记的指纹算） */
export interface ChangeSummary {
  added: number
  changed: number
  removed: number
  unchanged: number
}

/** `publish_tx::FileChange` —— 单份文件的指纹变化（`before` 空 = 新增；`after` 空 = 删除） */
export interface FileChange {
  path: string
  before: string | null
  after: string | null
}

/**
 * `publish_tx::MirrorStatus` —— 镜像跟没跟上。
 *
 * ★ `notSynced`（2026-11-05）：正常合并不推镜像，同步由 GitHub Actions 负责。
 *   这一档是「尚未同步」，**不是「已一致」** —— 界面不许把它画成绿的。
 */
export type MirrorStatus = 'pushed' | 'upToDate' | 'skipped' | 'notSynced' | 'failed'

/**
 * `publish_tx::MirrorSync` —— 合并之后把主线推给**第二个云端源**的结果。
 *
 * ★ 它回答的是「**客户端读的那个源**跟上了没有」—— 与平台上的 PR 状态是两件事。
 * 一次发布只开一条 PR（代码主线仍只走 GitHub），合完由这一步把数据面铺到另一个源上。
 */
export interface MirrorSync {
  platform: string
  repositoryUrl: string
  branch: string
  status: MirrorStatus
  detail: string
}

/** `publish_tx::MergeOutcome` —— 「合并」这一步的完整结论（评审状态 + 镜像同步） */
export interface MergeOutcome {
  review: RemoteReview
  mirror: MirrorSync | null
}

/** `publish_tx::PublishTxReport` —— 一轮发布事务的结果（阶段的快照） */
export interface PublishTxReport {
  stage: PublishStage
  auditPassed: number
  auditFailed: number
  generated: number
  unchanged: number
  committedPaths: string[]
  review: RemoteReview | null
  branch: string | null
  /** 这次发布提交的短 sha（没有提交 = null，如实说） */
  commit: string | null
  files: number
  summary: string
  /** 本次发布时刻（= 写进目录 `publishedAt` 的那一个）。审计没过 = null */
  publishedAt?: string | null
  /** **这一代是第几号**（`catalog.publishTag`）。审计没过 / 预演前可能没有；资源类发布为 null */
  publishTag?: string | null
  /** 本次发布的机械分类：`params` / `resources` / `none` */
  releaseKind?: 'params' | 'resources' | 'none' | null
  /** 本次发布之后的预设批次号（资源类发布保持上一个批次号） */
  presetTag?: string | null
  /** 这条发布线是谁（`catalogId`） */
  catalogId?: string | null
  /** 本次发布的目录指纹（交付面 catalog 的 `revision`）。没走到生成 = null */
  revision?: string | null
  /** 这次改了几份（新增 / 修改 / 删除 / 未变化）。没走到生成 = null */
  changes?: ChangeSummary | null
  /** 逐份明细（只含新增 / 修改 / 删除那几份；未变化的不列） */
  changedFiles?: FileChange[]
}

/** `publish_tx::TxOptions` —— 发布事务的开关（一般用默认：一次点击走完全程） */
export interface TxOptions {
  /** 只审计 + 生成 + 定稿 + 报"会提交什么"，不 commit / push / 建 PR */
  dryRun?: boolean
  /**
   * **内容一字未改时仍然重发、并推进序号**（默认 `false`）。
   *
   * 默认不发：什么都没改就点一次发布，若照样 +1，序号就成了噪声
   * （客户端每收到一个新号都要重比字节，用户看到"有新版"其实什么都没变）。
   */
  republish?: boolean
  /** 提交推送之后要不要建 PR/MR（默认 true） */
  openReview?: boolean
  /** 目标分支（PR 的 base）；空 = main */
  base?: string
  /** 发到哪个平台（`github` / `gitee`）；不填 = 自动挑（见发布账户配置） */
  platform?: string | null
  /**
   * **人类确认位**（2026-11-05 硬约束）：真发布必须显式给 `true`，内核缺了直接拒绝。
   * 工作台那颗「确认发布」按钮是它的唯一来源；预演（`dryRun`）不需要。
   */
  confirmed?: boolean
}

/**
 * `history::PublishRecord` —— 一条发布回执（`<appDataDir>/publish-history.json` 里的一条）。
 *
 * ★ 它是**写入那一刻的快照**：PR/MR 的状态之后会变。要看现在走到哪，拿编号去
 * `publishStatus` **手动刷新**（作者定死：状态是"看一看"，不做轮询）。
 */
export interface PublishRecord {
  at: string
  /**
   * 走到 / 停在哪一阶段。写入时是 `PublishStage` 的线上名；读的时候按字符串收 ——
   * 将来版本写了新阶段，不该让整份历史读不出来（界面自己回落成"认不出"）
   */
  stage: string
  branch: string | null
  commit: string | null
  review: RemoteReview | null
  files: number
  generated: number
  auditPassed: number
  auditFailed: number
  summary: string
  /**
   * **那一次发的是第几号**（2026-10-29）。号是客户端判新旧的唯一依据，
   * 翻历史时少了它就答不出"上一版是几号"。老记录没有这两格 ⇒ `null`，不编。
   */
  catalogId?: string | null
  publishTag?: string | null
  /**
   * 合并之后「把主线同步到第二个云端源」的结论。
   *
   * `null` = 这一条写下来的时候还没走到合并那一步。★ 它**不由刷新改写** ——
   * 刷新拿到的是平台上的 PR 状态，与"镜像跟没跟上"是两件事。
   */
  mirror?: MirrorSync | null
  /**
   * 这条回执住在哪个数据根：`workbench`（本进程那棵）/ `cli`（命令行那棵）。
   * `npm run presets -- publish` 写的是后者 —— 不合并就等于"那次发布没发生"。
   */
  source?: string
}

/** `history::PublishHistoryView` —— 回执日志（最新在前，多根合并） */
export interface PublishHistory {
  historySchema: number
  records: PublishRecord[]
  /** 这次实际读了哪几个数据根 */
  roots: string[]
}

/* ---------- 第四刀：发布**软件版本**（与「交付预设」两条链，各有各的类型） ---------- */

/**
 * `release::state::Phase` 的线上名 —— 发布内核 2.0 的阶段。
 *
 * 与旧内核那 14 个动作名（versionBumped / infoReviewOpened…）是两套：阶段的推进单位是
 * 「冻结 → 构建 → 暂存 → 清单 → 核验 → 封版」，不再是一条条动作。
 * 老回执里仍会有旧名字（历史不重写），所以 labels.ts 两张表都留着。
 */
export type ReleasePhase =
  | 'preparing'
  | 'frozen'
  | 'building'
  | 'staged'
  | 'manifestMerged'
  | 'verified'
  | 'sealed'

/** 单个平台走到哪（`release::state::PlatformStage`）。 */
export type PlatformStage = 'missing' | 'partial' | 'staged' | 'published'

/** `platform::RemoteAsset` —— 远端一份资产的身份（只读展示用） */
export interface RemoteAssetRef {
  name: string
  size?: number
  sha256?: string
  url: string
}

export interface ReleaseArtifactState {
  name: string
  kind: string
  giteeStaged: RemoteAssetRef | null
  githubStaged: RemoteAssetRef | null
  giteePublished: RemoteAssetRef | null
  githubPublished: RemoteAssetRef | null
}

/** 一个平台的「平台 × 源」那一行 */
export interface ReleasePlatformState {
  id: string
  label: string
  builtBy: string
  stage: PlatformStage
  giteeDone: boolean
  githubDone: boolean
  artifacts: ReleaseArtifactState[]
}

export interface ReleaseManifestState {
  present: boolean
  version: string | null
  sameVersion: boolean
  missing: string[]
  complete: boolean
}

/** `release::state::ReleaseState` —— 这一代发布到哪一步（只读，从远端现读） */
export interface ReleaseStateView {
  version: string
  channel: 'stable' | 'preview'
  tag: string
  stagingTag: string
  sourceCommit: string | null
  phase: ReleasePhase
  platforms: ReleasePlatformState[]
  manifest: ReleaseManifestState
  conflicts: string[]
  sealBlockers: string[]
  next: string
}

/** `platform::RemoteRelease` —— 建好的 Release（网页地址是用户点开的那一页） */
export interface RemoteRelease {
  platform: string
  id: number
  tagName: string
  url: string
}

/** `release::build::ArtifactInfo` —— 回执里的安装包 */
export interface ArtifactInfo {
  name: string
  size: number
  path: string
}

/** `release::PreflightItem` —— 工作台那一栏的一格 */
export interface PreflightItem {
  id: string
  label: string
  /** `pass` / `fail` */
  status: string
  detail: string
}

/** `release::ReleasePreflight` —— 只读：能不能在**工作台**发（2.0 起恒为 false） */
export interface ReleasePreflight {
  items: PreflightItem[]
  canRelease: boolean
  currentVersion: string
  tag: string
  branch: string
  hasAccount: boolean
  devWatcherPid: number | null
}

/** `release_history::ReleaseRecord` —— 一条软件版本发布回执 */
export interface ReleaseRecord {
  at: string
  stage: string
  version: string
  tag: string
  branch: string | null
  commit: string | null
  review: RemoteReview | null
  release: RemoteRelease | null
  artifact: ArtifactInfo | null
  infoBranch: string | null
  infoReview: RemoteReview | null
  summary: string
  /**
   * 这条回执住在哪个数据根：`workbench`（本进程那棵）/ `cli`（命令行那棵）。
   *
   * 工作台的 appDataDir 带 `-Workbench` 后缀，命令行固定用 `SupportEase` ——
   * 两条入口都会发版，账各记各的目录，读的时候并起来。缺这一格 = 老形状。
   */
  source?: string
}

/** `release_history::ReleaseHistoryView` —— 软件版本发布历史（**最新在前**，多根合并） */
export interface ReleaseHistory {
  historySchema: number
  records: ReleaseRecord[]
  /** 这次实际读了哪几个数据根 */
  roots: string[]
}

/** `version_id::VersionOpen` —— 有落点才给按钮；`key` 是白名单键，前端只传它 */
export interface VersionOpen {
  key: string
  label: string
}

/** `version_id::VersionCell` —— 一格读数：值 / 缺失原因 / 出处 / 怎么去 */
export interface VersionCell {
  value?: string
  error?: string
  /** 这个读数从哪来：`.app` 路径 / 打包目录 / Release 地址 */
  at?: string
  /** 有可打开的位置才有 */
  open?: VersionOpen
}

/** `version_id::VersionIdentity` —— 四个号 + 这个二进制自己的号 */
export interface VersionIdentity {
  /** 这个工作台二进制自报的号（编译期常量）—— **不是**安装包版本 */
  build: string
  installed: VersionCell
  packaged: VersionCell
  published: VersionCell
  developing: VersionCell
}

/** `version_id::LocalPackage` —— 本地打包目录里的一份安装包 */
export interface LocalPackage {
  version: string
  file: string
  bytes: number
  /** 文件 mtime（ISO8601） */
  at: string
}

/** `platform::ReleaseSummary` —— 一个 Release 的摘要（列表用） */
export interface ReleaseSummary {
  tag: string
  name: string
  prerelease: boolean
  assets: number
  /** 资产总字节数；**平台不报就没有**（Gitee 的附件 API 不返回 size） */
  bytes?: number
  at: string
  url: string
}

/** `version_id::RemotePackages` —— 某个平台上的 Release 清单；读不到带原因 */
export interface RemotePackages {
  platform: string
  releases: ReleaseSummary[]
  error?: string
}

/** `version_id::ReleasePackages` —— 本地留了几份、云端各平台攒了多少版 */
export interface ReleasePackages {
  local: LocalPackage[]
  remote: RemotePackages[]
}

/** `release_ledger::LedgerStatus` —— 对账结论 */
export type LedgerStatus = 'both' | 'tagOnly' | 'recordOnly'

/** `release_ledger::LedgerRow` —— 对账表的一行 */
export interface LedgerRow {
  version: string
  tag: string | null
  at: string
  commit: string | null
  receiptAt: string | null
  receiptStage: string | null
  status: LedgerStatus
}

/** `release_ledger::ReleaseLedger` —— git tag × 回执 × 开发号 */
export interface ReleaseLedger {
  developing: string
  developingFrozen: boolean
  latestTag: string | null
  receipts: number
  rows: LedgerRow[]
}

/** `git::CommitRow` —— 本分支最近的一条提交（**本机仓库视图**，不代表线上已合并） */
export interface CommitRow {
  short: string
  author: string
  at: string
  subject: string
}

/** `credentials::CredentialStatus` —— **只有"有没有"+尾号，没有 Token 原值** */
export interface CredentialStatus {
  platform: string
  configured: boolean
  hint: string | null
}

/**
 * `publish_tx::PlatformAccountView` —— 一个平台在设置页里的完整视图。
 *
 * `repositoryUrl` / `username` 来自 `<appDataDir>/publish-account.json`（配置）；
 * `hasToken` / `tokenHint` 来自本机凭据文件 credentials.json（**只有真假 + 尾号，没有原值**）。
 */
export interface PlatformAccountView {
  platform: string
  repositoryUrl: string
  username: string
  hasToken: boolean
  tokenHint: string | null
}

/** `publish_tx::PublishAccount` —— 设置页「发布账户」那块读的现状（GitHub / Gitee 对称） */
export interface PublishAccount {
  /** 每个平台一格 */
  platforms: PlatformAccountView[]
  /** 当前工作目录的远端 URL（给用户对照"是不是这个仓库"） */
  remoteUrl: string | null
  /** 当前远端是否与已配置的某个平台一致（发布前的一致性提示） */
  remoteMatchesConfig: boolean
  /** 当前分支 */
  branch: string | null
}

/**
 * `dev_source::PortConflict` —— **谁占着关键端口**（起之前该处理掉的那个）。
 *
 * 客户端 dev 已经在跑时，新起的这一份必撞在它的 vite 端口上（`Port 5321 is in use`），
 * 而那一份没法被重新指源 —— 所以起之前先把占用者摆出来，问一句要不要停。
 */
export interface PortConflict {
  port: number
  /** 这个端口是干什么的（后端给的，界面不自己拼） */
  role: string
  /** 占着它的进程；认不出身份时 null（那时不许编一个名字出来） */
  pid: number | null
  process: string | null
  /** 那句话人话 —— **事实只有一处**：后端写好，界面直接摆出来 */
  text: string
}


/**
 * `devsim::DevScene` —— **开发台**上一个可点的场景。
 *
 * 清单**由后端给**（`wb_dev_devsim_scenes`）：界面照着它分类摆按钮，不自己维护一份
 * —— 加一档只改 Rust 那一处。后处理那一组现在就能点；后面几组（导入 / 文件冲突 /
 * 校验更新 / 浮出的条）先摆出来标 `ready: false`，点了给一句"还没做"。
 */
/**
 * **开发台 · 故障注入**的一档（`app::devfault::DevFault`）。
 *
 * 与 [`DevScene`] 的分工：那是"打开一格界面"，这是"让某个 API 方法失一次真"。
 * ★ `method` 是**客户端那边**的方法名（camelCase，`MkpApiMethod`）——
 * 装的是方法不是某个框，于是**所有**走它的界面一起中。
 */
export interface DevFault {
  /** 稳定 id（`delivery-stale` 之类） */
  id: string
  /** 装在哪个 API 方法上（camelCase，客户端 `MkpApiMethod` 名） */
  method: string
  /** 行上的名字 */
  label: string
  /** 一句话说清它什么时候真出现 / 装了之后会看到什么 */
  note: string
  /** 分组键 */
  group: string
  /** 组名（人话） */
  groupLabel: string
}

export interface DevScene {
  /** 稳定 id（`postprocess-success` 之类） */
  id: string
  /** 分组键（`postprocess` / `import` / `file` / `trust` / `float`） */
  group: string
  /** 组名（人话） */
  groupLabel: string
  /** 行上的名字 */
  label: string
  /** 一句话说清它会演什么 / 什么时候真出现 */
  note: string
  /** 能点吗。`false` = 这一档还没做（不是坏了） */
  ready: boolean
  /** 层类（人话）：`后处理` / `标题栏` / `菜单` / `模态框` / `提示条` —— 同类只留最后点的 */
  slotLabel: string
}

/**
 * **开发台 · 运行真实后处理**的回执（`app::devreal::DevRunAck`，2026-10-19）。
 *
 * ★ `gcode` 是**副本**的落点，不是你选的那一份：真后处理是原地覆盖输入的，
 * 所以后端先复制一份再跑 —— 源文件一个字节不动，于是"能反复跑"成立。
 * 想看产物就去这个路径（或客户端「最近处理」那条记录）。
 */
export interface DevRunAck {
  /** 真被处理的那一份（副本，在客户端内部根的 `run/dev-run/` 下） */
  gcode: string
  /** 用的预设（原样，不复制 —— 预设是只读输入） */
  preset: string
}

/**
 * **开发台 · 真实后处理测试矩阵**的一档（`app::devmatrix::MatrixCase`，2026-10-19）。
 *
 * 六档 = 小文件成功 / 大文件成功 / 硬失败 / 机型不匹配 / 挪塔碰撞 / 取消。
 * `expect` 是这一档**期望的真结局**（稳定串），判定由后端按 `_meta.json` 的真凭据做。
 */
export interface MatrixCase {
  id: string
  label: string
  /** 这一档"凭什么触发什么" */
  note: string
  /** `success` / `hard-fail` / `collision` / `mismatch` / `cancelled` */
  expect: string
  /** 需要人在客户端窗口里真操作（不代答） */
  human: boolean
  /** 夹具都在（false = 点了只报"夹具不在"） */
  ready: boolean
  /** 输入说明（预设名 + 件名） */
  input: string
}

/** 一档跑完的判定（该档目录里的 `verdict.json`）。 */
export interface MatrixVerdict {
  caseId: string
  /** `passed` / `failed` */
  status: string
  /** 一句话结论 —— 里面带的是**判据本身**（哪个字段说明通过） */
  note: string
  /** 这一档的临时根（产物与执行记录都在里面） */
  dir: string
  startedAt: string
  elapsedMs: number
}

/** 矩阵一次拿到的全貌。 */
export interface MatrixState {
  cases: MatrixCase[]
  /** 最近 10 个档目录的判定（新的在前） */
  runs: MatrixVerdict[]
  /** 现在正在跑哪一档（空闲 = null） */
  current: string | null
}

/**
 * `dev_source::DevSourceStatus` —— 工作台「本地测试源（开发）」那颗按钮的读数。
 *
 * ★ `running` 是**后端每次现问子进程**得到的（`try_wait`），不是前端记的一个布尔：
 * 那个进程可能是人在终端里 Ctrl+C 掉的。
 *
 * ★ **端哪一份（`source`）与地址（`url`）也由后端给**：地址随源不同（「当前交付」
 * 要带 `/delivery` —— 真交付那份的 `source.json` 写着 `filesRoot: ".."`），
 * 界面照报，不自己拼一遍路径。
 */
export interface DevSourceStatus {
  running: boolean
  /** 包装层（Windows 上是 cmd）的 PID；不在跑时 null */
  pid: number | null
  /**
   * 客户端「自定义地址」里该填的那一串。**在跑时是那一份的地址**（当前交付带
   * `/delivery`），没起过时是默认地址当兜底 —— 界面照后端说的报。
   */
  url: string
  /** 在跑（没在跑时：上次起）的是哪一份；**从没起过 = null** */
  source: DevSourceKind | null
  /** 它端的是哪个目录（不在跑且没起过时是空串）—— 给排查用 */
  sourceRoot: string
  /** 它在哪个仓库根下跑（命令的 cwd） */
  repoRoot: string
  /** 实际跑的那条命令（给人对账用） */
  command: string
  /** 不在跑时的原因（退出码那句 / "本来就没在跑"）；在跑时 null */
  note: string | null
  /** **起之前该处理掉的占用者**（不在跑的时候才有）。空 = 端口干净 */
  conflicts: PortConflict[]
  /** 那一行（2026-11-06 起**只有一条**，不是选项）：名字 / 在哪儿 / 填什么地址 / 齐没齐 */
  sources: SourceOption[]
  /** 仓库里的开发版本（`src-tauri/Cargo.toml`，全仓唯一真值） */
  devVersion: string
  /** 最近一次已发布的号（git tag）；一个都没发过 = null */
  publishedVersion: string | null
  /** 安装包自己报的版本（`.app/Contents/Info.plist`）；没编过 = null */
  buildVersion: string | null
  /** 当前开发版本（`version.toml`）—— 主区那一格 */
  devVersionText: string
  /** 最近一次成功交付；null = 还没交付过 */
  lastDelivered: DeliveredDto | null
  /** 最新的本地安装包（生成过就有，**不代表已交付**） */
  package: PackageDto | null
  /** 盘上真有什么（不存在就 `exists: false`，不摆假行） */
  files: DeliveryDiskFile[]
  /** 三格版本身份 + 结论。**判定在后端**，界面只按 `level` 上色 */
  checks: CheckRow[]
}

/**
 * `publish_snapshot::PublishSnapshotStatus` —— 本地测试源里那份"发布快照"的状态。
 *
 * 后端判定、前端只摆按钮：`active` 决定能不能模拟/还原，`applied` 决定要不要提示还原。
 */
export interface PublishSnapshotStatus {
  active: boolean
  /** 拍快照的时刻（ISO8601） */
  takenAt: string | null
  /** 拍快照时的开发版本 */
  baseVersion: string | null
  /** 最近一次模拟发布的号；没模拟过 = null */
  simulatedVersion: string | null
  /** 模拟发布有没有写进覆盖层 */
  applied: boolean
  /** 快照里有没有安装包 */
  hasPackage: boolean
  /** 快照里那支安装包的名字 */
  package: string | null
  /** 给界面摆的一句话（事实只有一处） */
  note: string
}

/** `publish_snapshot::SnapshotApplyProgress` —— 真编那一趟的后台进度 */
export interface SnapshotApplyProgress {
  running: boolean
  /** preparing / bumping / building / manifest / done / failed */
  stage: string
  /** 编译日志最后一行 */
  tail: string
  finished: string | null
  error: string | null
}

/** `dev_source::CheckRow` —— 一条结构化诊断（作者 2026-11-06：不要红字长句） */
export interface CheckRow {
  item: string
  value: string
  /** `ok` / `warn` / `error` / `block` */
  level: string
}

/** `preview_tx::PreviewPlan` —— 交付前先看一眼：会不会拦、会提交什么 */
export interface PreviewPlan {
  version: string
  nextVersion: string
  tag: string
  ok: boolean
  blockedBy: string[]
  /** **会被本次提交**的文件（已跟踪的改动；绝不 add -A） */
  deliverable: string[]
  /** **未跟踪**的文件 —— 构建可能读到它们却不在任何提交里，所以阻断 */
  strangers: string[]
  branch: string
  /** 上一趟没跑完时的一句话（`null` = 上一趟跑完了） */
  resume: string | null
  /** `version.toml` 与四处派生文件是否一致 */
  consistent: boolean
}

/** `preview_tx::PreviewProgress` —— 交付进行中的实时状态 */
export interface PreviewProgress {
  running: boolean
  /** `preparing` / `committing` / `building` / `tagging` / `recording` / `rolling` */
  stage: string
  /** 日志最后一行（编译时是 `Building [=====> ] 515/520`） */
  tail: string
  /** 跑完时的阶段（`rolled` / `failed` / `blocked`） */
  finished: string | null
  error: string | null
}

/** `preview_tx::PreviewReport` —— 一趟交付的结果 */
export interface PreviewReport {
  version: string
  nextVersion: string
  tag: string
  commit: string | null
  stage: string
  message: string
  log: string
}

/** `dev_source::DeliveredDto` —— 最近一次成功交付（tag 是冻结事实，账本是交付记录） */
export interface DeliveredDto {
  version: string
  tag: string
  commit: string
  at: string
  /** 账本里有没有这一版的 `ok`（false = tag 打了但没记账，可补） */
  recorded: boolean
}

/** `dev_source::PackageDto` —— 最新的本地安装包 */
export interface PackageDto {
  name: string
  size: number
  path: string
  version: string
  /** 这一版**有没有 tag**。false ⇒ 只是生成过，不算已交付 */
  frozen: boolean
}

/** `dev_source::DeliveryFile` —— 交付面上一个真实文件（别与交付集合那个 `DeliveryFile` 混淆） */
export interface DeliveryDiskFile {
  name: string
  /** 盘上实际大小；不存在 = null */
  size: number | null
  exists: boolean
  /** 清单类文件才有的那一格 */
  version: string | null
}

/**
 * `dev_source::SourceKind` —— 测试源端哪一份。
 *
 * - `delivery`：**当前交付**（`preset-data/production/delivery/`）—— 演"云端发了新**预设**"
 * - `local-release`：**本地发布**（叠上 `target/local-release/` 里那份软件清单）——
 *   演"云端发了新**软件**"，客户端「检查更新」看到的就是那一版（2026-11-06 加）
 *
 * 2026-10-30 退役的是夹具那两代（`v1` / `v2`）：端真产物、发布序号在响应里 +1
 * 就够演"云端发了下一版"，还不会和源漂移。
 */
export type DevSourceKind = 'delivery'

/** `dev_source::SourceOption` —— 那个选项，一行一份 */
export interface SourceOption {
  kind: DevSourceKind
  /** 行上的名字（现在是「当前交付」） */
  label: string
  /** 这一份是干什么用的（那句话由**后端**给，界面不重写一遍） */
  note: string
  /** 服务根（端的是这个目录） */
  root: string
  /** 客户端要填的那一串（**每一份不一样**） */
  url: string
  /** 齐了吗。不齐时点「启动」会被如实拒绝 */
  ready: boolean
  /** 不齐的话：缺什么 + 怎么补 */
  missing: string | null
}

/* ---------- 状态词 ---------- */

/** `words::Word`。`explain` 写「改了会怎样」，不是「这个状态怎么算的」 */
export interface Word {
  label: string
  explain: string | null
}

/**
 * `words::Words` —— **状态词的唯一出处**。
 *
 * 键就是枚举序列化出来的那个值，所以 `words.build[node.build].label` 直接能用。
 * 前端**不许**再写一份 `{ stale: '待生成' }`：那样 Rust 改了措辞界面还是老词，
 * 而且没有任何东西会报错。
 */
export interface Words {
  build: Record<BuildState, Word>
  artifact: Record<ArtifactState, Word>
  save: Record<SaveState, Word>
  bbsAssign: Record<BbsAssign, Word>
  /** 资产交付身份四态（进套餐 / 可选 / 随包 / 仅归档） */
  identity: Record<AssetIdentity, Word>
  bbsSource: Record<BbsSource, Word>
  origin: Record<Origin, Word>
  level: Record<Level, Word>
  visibility: Record<Visibility, Word>
  bulkKind: Record<BulkKind, Word>
  placeholder: Record<
    'blank' | 'notApplicable' | 'undeclared' | 'unconfigured' | 'unsupported',
    string
  >
  disabled: Record<
    | 'detachNothing'
    | 'detachReady'
    | 'blockedByCondition'
    | 'notApplicable'
    | 'bulkRefusesGcode'
    | 'buildBlocked'
    | 'publishBlocked'
    | 'buildNothingToDo'
    | 'buildNoResources'
    | 'nothingToSave'
    | 'nothingToUndo'
    | 'notUndoable'
    | 'deprecatedWriteBlocked'
    | 'deleteAssetInUse',
    string
  >
  empty: Record<
    | 'noIssues'
    | 'trashEmpty'
    | 'noDisabledFallback'
    | 'matrixNoMatch'
    | 'matrixNoCols'
    | 'matrixSearchSpansAllTabs'
    | 'selectBundle'
    | 'selectAsset',
    string
  >
  /**
   * 关联那一组里**不带变量**的那几句。
   * 带变量的整句在后端就拼好了（`Row.controlNote` / `Cell.blockedNote`）——
   * 前端不拿模板填空，模板一分两处迟早分岔
   */
  relate: Record<'goFixIt' | 'showAnyway' | 'foldBack', string>
  /** 崩溃快照三态。**与 `save` 不是一回事** */
  snapshot: Record<SnapshotState, Word>
  /**
   * 参数台一格的状态：**只有两档 —— 跟不跟随基底**（2026-11-02 作者定稿）。
   *
   * 「出厂默认 / 机型默认 / 本版修改」那三分已退役：它们答的是"值从哪来"，
   * 而作者看屏幕时问的是"我改过它没有"。
   * 「改了还没保存」不在这两档里 —— 徽章不随保存状态跳，
   * 未保存由那一格的还原按钮 + 右上角「未保存 N」表达。
   */
  paramStatus: Record<'follow' | 'own', Word>
  /**
   * 检查三档的中文标签（阻断 / 待办 / 提示）。**唯一出口** ——
   * 检查卡与导航徽标都读它，不在视图里再写一遍 `block → '阻断'`
   */
  severity: Record<Severity, Word>
  /** 「已弃用」参数级那一枚（C14 §五）。判据来自上游注册表的 `deprecated` */
  paramDeprecated: Word
  /** 「已弃用」选项级那一枚。判据是后端推出来的（这一档放开的参数全弃用） */
  paramDeprecatedChoice: Word
  /** 对照矩阵状态列三档（C14 第四轮） */
  matrixRow: Record<'notOwn' | 'diff' | 'same', Word>
}

/* ---------- 命令 ---------- */

/* ---------- 机型与版本（`app::machines`） ---------- */

/** `machines::BrandView` —— 品牌从"机型下拉里的一个字符串"升成一等条目（2026-10-03） */
export interface BrandView {
  id: string
  /** 显示名（`拓竹 (Bambu Lab)`）。空 = 没填过，界面回落显示 id */
  name: string
  /** 品牌图 = **资产 id**（不是文件名）。`null` = 没配，消费侧回落内置字标 */
  logo: string | null
  /** **这个品牌下的机型**（反查，后端算）。机型 `brand` 字段写着它的 id */
  machines: string[]
}

/** `machines::VersionView` —— 版本卡上那几格 */
export interface VersionView {
  id: string
  name: string
  /** 各语言显示名。可空，客户端按语言挑、空则回落 `name` */
  nameEn: string | null
  nameTw: string | null
  nameJa: string | null
  recommendedBundle: string | null
  tag: string | null
  /** 各语言角标。可空 */
  tagEn: string | null
  tagTw: string | null
  tagJa: string | null
  description: string | null
  /** 各语言说明。可空 */
  descriptionEn: string | null
  descriptionTw: string | null
  descriptionJa: string | null
  /** **模型地址**（http(s) URL）。可空 */
  descriptionUrl: string | null
  /** **描述图片**（资产库 assetId 列表）。空数组 = 没配图 */
  descriptionImages: string[]
  /**
   * **备注**（2026-10-07）：客户端预设列表的**副标题**显示的就是这一句。
   * `null` = 没写（客户端回落路径文本）。可空 —— 客户端「副标题不要位置文案」的正文。
   */
  remark: string | null
  /**
   * 这一版专属的外观图（**资产 id**）。`null` = 回落机型图（`MachineView.image`）——
   * 界面上要说明白那是回落，不是"没配"
   */
  image: string | null
  /** 参数正文已补（14.4）。false = 纯继承基底，界面标「参数源待补」，**不隐藏该版本** */
  hasRecipe: boolean
  /**
   * 哪几册译文跟着中文一起过期了（2026-11-14，形如 `nameEn` / `tagJa`）。
   * 空 = 一册都不欠 —— 多语言框按它给那几格标「与中文不一致」。
   */
  staleTranslations?: string[]
}

/*
 * 机型尺寸六组（`presetdata::Dimensions`）—— 字段名与外层契约 `src/api/contract.ts`
 * 的 `MachineDimensions` 一一对应（后端注释里写死的那条口径），中间没有翻译层。
 */

/** 床身尺寸，mm */
export interface BedSize {
  width: number
  depth: number
}

/** 喷头可达范围，mm */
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

/** 机型标记 */
export interface MachineFlags {
  /** G-code 里用来认机型的那行注释 */
  gcodeMarker: string
  hasSecondFan: boolean
}

/**
 * 一台机型的尺寸（六组）。
 *
 * ★ **六组在文件里是全有或全无**（后端 `load_dimensions` 的口径）：`[dimensions]`
 * 在，六个子表就都得在。所以这里六个字段都不是可选的 —— 界面上「没配尺寸」
 * 是整张表缺席（`MachineView.dimensions === null`），不是某几组缺。
 */
export interface MachineDimensions {
  bedSize: BedSize
  movementRange: MovementRange
  edgeZone: number
  glueArea: GlueArea
  calibration: CalibrationPoints
  flags: MachineFlags
}

/** 一块禁区（画布上的一个多边形）。机器坐标 mm：原点在床身前左角、y 向上 */
export interface ZonePolygon {
  /** `[x, y]` 点对。**点序是有环序的** —— 不许排序 */
  points: [number, number][]
}

/** `machines::MachineView` */
export interface MachineView {
  id: string
  /** 人看的名字。实测有机型的 `name` 是空串而 `display` 才是给人看的 */
  display: string
  name: string
  brand: string
  defaultBundle: string | null
  externalAliases: string[]
  image: string | null
  icon: string | null
  /**
   * **启用 / 停用**（2026-10-30）。`false` = 停用 —— 不进目录（客户端不显示）、
   * 后处理拒绝。这一页照常列出来，只是打上「已停用」
   */
  enabled: boolean
  /** 有没有 `[dimensions]` —— 界面上要能看出「这台还没配尺寸」 */
  hasDimensions: boolean
  /** **`[dimensions]` 的逐格视图**（尺寸卡六组）。`null` = 这台没配尺寸 */
  dimensions: MachineDimensions | null
  /** 禁区块数。0 = 这台没有禁区文件 */
  zoneCount: number
  /** **禁区的原始点**（画布要用）。空数组与 `zoneCount === 0` 是同一件事 */
  zones: ZonePolygon[]
  versions: VersionView[]
  /** 它自己那个 toml 文件名（`A1.toml`）。**给人看的**，让「我在改哪个文件」不用猜 */
  file: string
}

/** `machines::MachineList` */
export interface MachineList {
  brands: BrandView[]
  machines: MachineView[]
  /** 数据根的绝对路径 */
  root: string
}

/** `machines::VersionAssetView` —— 归属某版本的资产，以及谁在引用它 */
export interface VersionAssetRef {
  id: string
  machines: string[]
  bundles: string[]
}

/* ---------- 资产库（`app::assets` / `presets::assets`） ---------- */

/**
 * `presets::AssetKind` —— 资产类型集合（闸 G-3：切片器维度**开放**，模型保留）。
 *
 * 四个取值而不是三个：`image` 与 `icon` 是两种消费方式（一个是机型图、一个是矢量标记）。
 * **没有 `mkpPreset`** —— 那份路径由命名规则算出，不建条目（doc §12.5）。
 *
 * `image`（整机图）2026-10-03 回到台账（第三刀的剥离已作废）：它用
 * `delivery = 'bundled'` 表达「不进交付预设那一档、但工作台可管可换图」。
 *
 * `guide`（引导图）2026-10-16 进台账（`type = 'guide'`，bundled —— 图片引导那两张：
 * 「改 .3mf 默认打开方式」的浅 / 深截图）。★ 当天那一刀 Rust 侧（`AssetKind::Guide`）
 * 与 AssetsPage 都加了，**漏了这里** —— `tsc -b` 撞在 `cur.kind === 'guide'` 上
 * （TS2367 零交集），顺手补齐。
 */
export type AssetKind = 'image' | 'icon' | 'model' | 'slicerProfile' | 'mkPreset' | 'guide' | 'calibrationTable'

/**
 * **加投影的旋钮**（`frame.rs` 的 `FrameParams`）。
 *
 * 四边留白各占一格：**左右各自独立**、上下各自独立（早先左右共用一个 `insetX`，
 * 拖动时必然联动）。上下两格在"锁定画布"那条路里只表示"余量怎么分"的比值。
 *
 * 后端会再夹一次范围 —— 这里给的范围只是"输得进去"，安全边界在后端。
 */
export interface FrameParams {
  /** **左**留白比例，0~0.45（占画布宽） */
  insetX: number
  /** **右**留白比例，0~0.45（占画布宽） */
  insetRight: number
  /** 上留白比例，0~0.45（一般比 `insetBottom` 小） */
  insetTop: number
  /** 下留白比例，0~0.45（阴影落在这边） */
  insetBottom: number
  /** 内容圆角（像素） */
  radius: number
  /**
   * 圆角平滑度 0~1：`n = 2 + 4*smooth`。
   * 0 = 纯圆弧（Figma 普通圆角），0.5 = 苹果那种连续曲率，1 更鼓
   */
  smooth: number
  /**
   * **自由画布**：画布 = 内容 + 四边留白（内容 1:1 不缩放，输出比例不跟原图绑）。
   * 关掉则画布锁成原图尺寸，四边只能"钉住一边、另一边吃余量"。
   */
  freeCanvas: boolean
  /** 阴影模糊半径（像素） */
  blur: number
  /** 阴影向下偏移（像素，可为负） */
  offsetY: number
  /** 阴影浓度 0~1（接触阴影那一层） */
  alpha: number
  /** 环境光（大而淡的那一层）：模糊半径 */
  blurAmbient: number
  /** 环境光：向下偏移 */
  offsetAmbientY: number
  /** 环境光：浓度 0~1 */
  alphaAmbient: number
}

/**
 * 出厂那套观感（与 `FrameParams::default()` 同一个数）——「桌面 2x」那一套：
 * 左右留白 15%、上 19% / 下 36.9%，圆角 48px、平滑 0.28；
 * 接触阴影 12/4/34%、环境光 40/18/20%。
 */
export const FRAME_PARAMS_DEFAULT: FrameParams = {
  insetX: 0.15,
  insetRight: 0.15,
  insetTop: 0.19,
  insetBottom: 0.369,
  radius: 48,
  smooth: 0.28,
  freeCanvas: true,
  blur: 12,
  offsetY: 4,
  alpha: 0.34,
  blurAmbient: 40,
  offsetAmbientY: 18,
  alphaAmbient: 0.2,
}

/**
 * 把一份**可能来自旧版**的参数补齐成当前形状。
 *
 * 调参台那套预设存在 `localStorage`，字段可能是旧版写下的（只有 `insetY`、
 * 或者左右共用一个 `insetX`、没有 `smooth` / `freeCanvas`）。
 * 后端 `deny_unknown_fields`，多一个少一个都拒 —— 所以在界面上就归一，
 * 别让"点一条旧预设"变成一次报错。
 *
 * - 旧 `insetY` → 上下两格（老观感就是均分）
 * - 旧 `insetX`（左右共用）→ 右边跟着左边，原来是对称的
 * - 没有 `smooth` → 0.5（n=4，与旧渲染逐像素一致）
 * - 没有 `freeCanvas` → 打开（这是现在的默认观感）
 */
export function normalizeFrameParams(raw: unknown): FrameParams {
  const src = (raw ?? {}) as Record<string, unknown>
  const num = (v: unknown, fallback: number): number =>
    typeof v === 'number' && Number.isFinite(v) ? v : fallback
  const legacyY = num(src.insetY, Number.NaN)
  const insetX = num(src.insetX, FRAME_PARAMS_DEFAULT.insetX)
  return {
    insetX,
    insetRight: num(src.insetRight, insetX),
    insetTop: num(src.insetTop, Number.isFinite(legacyY) ? legacyY : FRAME_PARAMS_DEFAULT.insetTop),
    insetBottom: num(
      src.insetBottom,
      Number.isFinite(legacyY) ? legacyY : FRAME_PARAMS_DEFAULT.insetBottom,
    ),
    radius: num(src.radius, FRAME_PARAMS_DEFAULT.radius),
    smooth: num(src.smooth, FRAME_PARAMS_DEFAULT.smooth),
    freeCanvas: src.freeCanvas === false ? false : FRAME_PARAMS_DEFAULT.freeCanvas,
    blur: num(src.blur, FRAME_PARAMS_DEFAULT.blur),
    offsetY: num(src.offsetY, FRAME_PARAMS_DEFAULT.offsetY),
    alpha: num(src.alpha, FRAME_PARAMS_DEFAULT.alpha),
    blurAmbient: num(src.blurAmbient, FRAME_PARAMS_DEFAULT.blurAmbient),
    offsetAmbientY: num(src.offsetAmbientY, FRAME_PARAMS_DEFAULT.offsetAmbientY),
    alphaAmbient: num(src.alphaAmbient, FRAME_PARAMS_DEFAULT.alphaAmbient),
  }
}

/** 加投影那条链的进度事件名（`frame.rs` 的 `FRAME_PROGRESS_EVENT`） */
export const FRAME_PROGRESS_EVENT = 'frame-progress'

/** 一条加投影进度：`fraction` 已经是 0~1 的全局值 */
export interface FrameProgress {
  /** `decode` / `resize` / `mask` / `shadow` / `compose` / `encode` / `done` */
  step: string
  fraction: number
}

/**
 * 这次渲染的**几何**（`frame.rs` 的 `FrameLayout`）。
 *
 * 四边留白是**实际值**（像素），不是参数里那四个百分比 —— 取整与余量都在后端落定。
 * `width/height` 是**画布**：自由画布时它比原图大（`srcWidth/srcHeight` 才是原图），
 * 锁定时两者相等。
 */
export interface FrameLayout {
  /** 画布像素 */
  width: number
  height: number
  /** 原图像素（自由画布时画布比它大） */
  srcWidth: number
  srcHeight: number
  contentWidth: number
  contentHeight: number
  left: number
  right: number
  top: number
  bottom: number
  /** 内容相对原图的缩放（自由画布恒为 1） */
  scale: number
  /** 画到内容框上的圆角（内容坐标，已乘 scale）与平滑度 —— 参考线照着它画 */
  radius: number
  smooth: number
}

/** 预览的返回：图 + 几何 */
export interface FramePreview {
  /** base64 无损 WebP（不带 `data:` 前缀） */
  image: string
  layout: FrameLayout
}

/**
 * **量留白**的返回（`frame.rs` 的 `FrameMeasure`）：从一张已经带好留白的图
 * 反推四边边距与圆角。四个 `inset*` 是**占画布**的比例，可直接套进 `FrameParams`。
 *
 * 只量留白与圆角，不推阴影 —— 两层模糊 + 偏移 + 浓度从一张成品图反解是欠定的。
 */
export interface FrameMeasure {
  width: number
  height: number
  left: number
  top: number
  right: number
  bottom: number
  insetX: number
  insetRight: number
  insetTop: number
  insetBottom: number
  /** 圆角像素 */
  radiusPx: number
  /** 圆角占**内容短边**的比例（跨尺寸套用要用它） */
  radiusRatio: number
  /** 平滑度 0~1 */
  smooth: number
  /** 四角拟合的半径分歧（像素）；大了说明量不准 */
  cornerDev: number
  /**
   * **反推出来的阴影**（两层：接触 + 环境）。
   *
   * 只在我们这套两层高斯模型内最像 —— macOS 原生窗口阴影是系统多层合成，
   * 所以一定要看 `dev`（残差），大了就是"不像，别全信"。
   */
  shadow: {
    blur: number
    offsetY: number
    alpha: number
    blurAmbient: number
    offsetAmbientY: number
    alphaAmbient: number
    /** 拟合残差（阴影不透明度尺度上的 RMSE）；> 0.05 就该标"不像" */
    dev: number
  }
  /** 内容按什么认出来的：`alpha`（透明边）/ `color`（同色底） */
  basis: 'alpha' | 'color'
}

/** `assets::CompressOptions` —— 预览与落盘共用同一套 */
export interface CompressOptions {
  /** `png` / `webp`（有损）/ `webp-lossless` / `jpg` */
  format: string
  /** `keep` 不动尺寸 · `scale` 按长边 · `exact` 指定宽高 */
  mode: string
  maxSide: number | null
  width: number | null
  height: number | null
  lockRatio: boolean
  /** 有损编码的质量 1~100（jpg / 有损 webp）；无损格式传 null */
  quality: number | null
  /** **目标最大体积（KB）**；null = 不限 */
  targetKb: number | null
  /** **压到源文件的百分之几**（1~100）；与 `targetKb` 同时给时取更严的那个 */
  targetPercent: number | null
}

/** `assets::CompressPreview` —— 预览那张图 + 它压完的真实像素与体积 */
export interface CompressPreview {
  /** base64（前端拼 `data:` 用） */
  data: string
  width: number
  height: number
  bytes: number
}

/** `assets::FamilyEntry` —— 同族里的一张（带尺寸 / 体积 / 格式 / 时间） */
/** 一次拖入里某一份文件的结果（逐份汇报，绝不因一份失败丢整批） */
export interface AssetImportItem {
  sourceName: string
  savedRel: string | null
  status: 'imported' | 'duplicate' | 'renamed' | 'rejected'
  reason: string | null
}

/** 待使用区的一张图（`guides/source/` 下、还没被台账资产引用） */
export interface PendingImage {
  rel: string
  url: string
  name: string
  width: number
  height: number
  bytes: number
  format: string
  modified: number
}

export interface FamilyEntry {
  rel: string
  url: string
  /** `原图` / `当前` / `派生` */
  tag: string
  width: number
  height: number
  bytes: number
  /** `png` / `webp` / `jpg` / `gif` */
  format: string
  /** 落盘时间（Unix 毫秒） */
  modified: number
}

/** `assets::AssetView` —— 资产域①层的一条定义（`presets/assets.toml`） */
export interface AssetView {
  id: string
  kind: AssetKind
  /** 归属机型；不属于任何机型时是 null */
  machineId: string | null
  /** 归属版本（只 `mkPreset` 类有）—— 界面拿它跳到那一版 */
  versionId: string | null
  /** **显示名（一律真名）**：MKP 预设 = 版本名、切片器 = 文件名，其余 = 登记名。
   *  界面上显示这一格 */
  display: string
  /** 台账登记的名字（不是显示真源，详情卡里作对照） */
  name: string
  /** **产物文件名**（只 MKP 预设类有，如 `A1-standard.toml`）：后端按命名规则现算，
   *  台账里不存、前端**不许自己拼**。其余类恒空串（真名走 `path` 末段 / `display`） */
  productName: string
  /**
   * 相对**资产源根**（`presets/assets/`）的一段 —— 工作台读的是源，与交付档位无关。
   * 它同时就是 `/assets/` 那条 URL 的后半截（`url` 由后端拼，前端只 encode）
   */
  path: string
  /** `/assets/<path>`。**用之前过 `assetUrl()`** —— 路径里可能有空格 */
  url: string
  /** 切片器（今天只有 `bbs`）与它下面的档位；只有 `slicerProfile` 才有 */
  slicer: string | null
  profile: string | null
  /** 文件在不在。还没搬的话是 false —— 那是状态，不是错 */
  present: boolean
  /** 切片器三根轴之二：喷嘴。后端从路径的 `0.4mm` 那段派生；只有切片器条目有 */
  nozzle: string | null
  /** 三根轴之三：层高。后端从文件名尾部派生（`… 0.10.json` → `0.10`） */
  layer: string | null
  /** **交付身份四态**（进套餐 / 可选 / 随包 / 仅归档；判定在后端一处：
   *  归档 > 随包 > 进套餐 > 可选） */
  identity: AssetIdentity
  /** 交付档位（作者 2026-10-03）：`download` = 客户端按需下载（默认）、
   *  `bundled` = **随包不下载**（整机图：工作台可管可换图，客户端不下载不更新） */
  delivery: 'download' | 'bundled'
  /** **生成状态**（只 `mkPreset` 类有，与生成页同一套判据）：没生成过 = 待生成；
   *  生成过、参数改完还没重新生成 = **待更新**。其余四类恒 null */
  buildState: 'built' | 'stale' | 'neverBuilt' | 'noResources' | null
  /**
   * **它属于哪个分组**（2026-10-16）。没进组 = 两个 `null`。
   *
   * ★ 由**后端**从台账 `[[groups]]` 算好再发过来 —— 前端不自己推"谁跟谁一组"
   * （那会让"哪几张共用一份标注"有两套算法）
   */
  groupId: string | null
  groupName: string | null
  /** 它在这个组里演什么（`light` / `dark` / …）。没进组或没写角色 ⇒ null */
  role: string | null
  /**
   * **同族的其它版本**（2026-12-02）：加投影 / 标注派生出来的那几张，相对资产根。
   *
   * `path` 是**当前选用的那张**；这里只留档，切换只是把两者对调，不动任何文件。
   */
  variants: string[]
  /** 资产文件的实际修改时间（毫秒时间戳，`modified` 在后端按文件 mtime 算） */
  modified?: number | null
  /**
   * **校准身份状态**（2026-10-19）。只有模型类、且台账声明了预期或文件里真带标记时才有；
   * 图 / 图标 / 切片器预设一律 `null`。
   *
   * ★ 与上面那个 `identity`（交付身份四态）毫无关系 —— 那是"怎么到客户端手里"，
   * 这是"这份 3MF 是哪一种校准件"。
   */
  calibration: CalibrationStatus | null
}

/**
 * 一份校准素材的身份校验（`assets::CalibrationStatus`）。
 *
 * 结论来自 Rust 的 `calibration_asset::read_identity` —— 与
 * `npm run check:calibration-assets` 同一个实现，前端不自己拆 3MF。
 */
export interface CalibrationStatus {
  /** 台账里声明的预期身份；没声明 = null */
  expected: string | null
  /** 文件里实际写的原值（照实，不归一）；没有那条 metadata = null */
  actual: string | null
  /** 预期与实值一致（或没声明预期但值合法） */
  ok: boolean
  /** 读不到 / 值非法 / 与预期不符的原因 */
  problem: string | null
}

/** `assets::GroupView` —— 一个分组在界面上的样子（资产库页的分组管理器用） */
export interface GroupView {
  id: string
  name: string
  members: GroupMemberView[]
}

/** `assets::GroupMemberView` —— 分组里的一名成员（带显示名，管理器直接画） */
export interface GroupMemberView {
  asset: string
  display: string
  role: string
}

/** 一次改名的输入（`assets::AssetRenameInput`）：一条资产 + 它**新的显示名** */
export interface AssetRenameInput {
  id: string
  display: string
}

/**
 * 改名计划里的一行（`assets::RenameRowView`）。
 *
 * **预览与落盘是同一份计划**（后端同一个 `plan_renames`）：这里说能改，落盘就不会
 * 被同一件事拒。切片器那几条的 `oldPath` / `newPath` 就是盘上那份文件的旧 / 新名字。
 */
export interface AssetRenameRow {
  id: string
  /** 查不到这条资产时是 null（那一行只有 `problem` 有话说） */
  kind: AssetKind | null
  old: string
  new: string
  oldPath: string | null
  newPath: string | null
  /** 这一行真的会变（新名字与旧的逐字相同 = 不用动） */
  changed: boolean
  /** 改不了的原因；null = 可以改 */
  problem: string | null
}

export interface AssetRenamePlan {
  rows: AssetRenameRow[]
  /** 每一行都能改，且至少有一条真会变 */
  ok: boolean
}

/**
 * 一个框（**百分比**，相对整张图）—— 与客户端 `GuideMark.at` 同形
 */
export interface AnnoBox {
  left: number
  top: number
  width: number
  height: number
}

/** 一条标注画出来什么样（全可选；一个都不写 = 站点缺省：圆角 8 / 线宽 2 / 编号 18） */
export type AnnoLabelPos = 'top' | 'right' | 'bottom' | 'left'

export interface AnnoStyle {
  radius?: number
  stroke?: number
  badge?: number
  /** 框旁标签的字号（屏幕 px） */
  labelSize?: number
  /** 框旁标签贴在框的哪一侧（缺省 top） */
  labelPos?: AnnoLabelPos
}

/** 独立文字在图上左上角的位置（百分比） */
export interface AnnoPoint {
  left: number
  top: number
}

/** 图上独立的一段文字（不绑框；左上角定位，可换行） */
export interface AnnoText {
  text: string
  at: AnnoPoint
  /** 字号（屏幕 px）；缺省 16 */
  size?: number
}

/** 图上的一块标注（`step` = 框角上那颗编号，一份里不许重号） */
export interface AnnoMark {
  step: number
  at: AnnoBox
  /** 给自己看的名字（只进导出那行注释，不进客户端契约） */
  note?: string
  /** 烧进成品图的框文字（贴在编号右边；空 = 只有编号） */
  label?: string
  style?: AnnoStyle
}

/**
 * **池子里的一份标注**（2026-12-06 作者：「有一个池子放所有标注」）。
 *
 * 标注不隶属某张图：**谁在用**记在 `assetIds` 里（资产 id，不是路径）。
 * 一张图当前用的就是"`assetIds` 里有它的那一份"；同一份可被多张引用（跨组也行）。
 *
 * ★ **改动即新份**：被多张共用的这份一被编辑，保存时后端会另存一份新的（只挂当前这张），
 * 原来那份照旧给其它图用 —— 见 `wb_anno_write`。
 */
export interface AnnoDoc {
  annoSchema: number
  /** 池子里的主键，同时是文件名（`annotations/<id>.anno.json`） */
  id: string
  /** 给人看的名字；可重命名（不动 id、不动文件名） */
  name: string
  /** **谁在用**（资产 id；空 = 没人用，可清理） */
  assetIds: string[]
  /** 量这份标注时图的原生尺寸 —— 换图 / 重裁之后对一下就知道"框会飘" */
  size: { w: number; h: number }
  marks: AnnoMark[]
  /** 图上独立文字（旧源稿没有这一格 ⇒ 空） */
  texts?: AnnoText[]
  /** 后端盖的时间（前端不造时间） */
  updatedAt: string
}

/** `annotation::AnnoPoolEntry` —— 标注池里的一条（界面列的） */
export interface AnnoPoolEntry {
  id: string
  name: string
  /** 这份标注量在多大的图上 —— 复用到别的图之前先对一下（不一样框会飘） */
  size: { w: number; h: number }
  markCount: number
  updatedAt: string
  /** 引用它的资产（只列台账里**还在**的） */
  assets: AnnoUse[]
  /** 台账里**不在了**的引用条数（删图片留下的痕迹） */
  missing: number
  /** **没人用**：没有任何还活着的资产引用它 —— 可以清理 */
  orphan: boolean
}

/** 谁在用：一张引用某份标注的图 */
export interface AnnoUse {
  id: string
  display: string
}

/** `annotation::AnnoView` —— 读回来的样子：源稿 + 它在资产根里的落点 */
export interface AnnoView {
  /** **没有源稿是合法状态**（还没拖过）⇒ `null` */
  doc: AnnoDoc | null
  /** 相对资产根的落点，例如 `annotations/open-with.anno.json`（没有标注时为空串） */
  path: string
  /** **标注台该显示的那张图**（相对资产根）= **原图**，不是台账那条成品图。
   *  台账 `path` 指成品 `.rendered.webp`（框已烧进像素），在它上面再画框就是"框上叠框" */
  sourceImage: string
  /** **客户视角该看的那张**（相对资产根）—— 这份标注烧出来的成品落点。
   *  与台账那条不是一回事：台账可能指着原图，那条客户端拿到的是没框的原图 */
  renderedImage: string
}

/** `presetdata::tutorials::TutorialPage` —— 图片教程的一页（序号 = 数组位置 + 1） */
export interface TutorialPage {
  /** 台账里 `type = 'guide'` 的资产 id */
  asset: string
  /** 对应第几步（1 起，指向 steps）；缺省 = 没有对应步骤 */
  step?: number
  /** 只在这个平台露图：`macos` / `windows`；缺省 = 跟教程级 */
  platform?: string
  /** 行内小缩略图（工艺页放在文字段落里）；缺省 = 常规图 */
  inline?: boolean
  caption: string
  captionEn?: string
  captionJa?: string
  captionTw?: string
}

/** `presetdata::tutorials::TutorialStep` —— 编号步骤（正文 + 可选小字） */
export interface TutorialStep {
  text: string
  textEn?: string
  textJa?: string
  textTw?: string
  note?: string
  noteEn?: string
  noteJa?: string
  noteTw?: string
}

/** `presetdata::tutorials::TutorialItem` —— 「要改的项」一行（工艺页用） */
export interface TutorialItem {
  key: string
  kind?: string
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

/** `presetdata::tutorials::TutorialSection` —— 一个样式小节（混合树 / 普通支撑） */
export interface TutorialSection {
  id: string
  label: string
  labelEn?: string
  labelJa?: string
  labelTw?: string
  items: TutorialItem[]
}

/** `presetdata::tutorials::TutorialProfile` —— 一个方案（下拉选项，如 0.2 / 0.4 喷嘴） */
export interface TutorialProfile {
  id: string
  label: string
  labelEn?: string
  labelJa?: string
  labelTw?: string
  sections: TutorialSection[]
}

/** `presetdata::tutorials::Tutorial` —— 一扇模态框图片教程（四语文案）；工艺页也走这条 */
export interface Tutorial {
  id: string
  /** 工作台里显示的名字 */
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
  profiles?: TutorialProfile[]
  /** 工作台显隐开关：工艺页顶部「喷嘴方案」下拉这一行是否显示；缺省 = 显示 */
  profilesVisible?: boolean
  steps: TutorialStep[]
  pages: TutorialPage[]
}

/** `workbench::app::tutorials::TutorialsView` */
export interface TutorialsView {
  path: string
  tutorials: Tutorial[]
}

/** `workbench::app::calib_strokes::CalibStroke` */
export interface CalibStroke {
  x1: number
  y1: number
  x2: number
  y2: number
}

/** `workbench::app::calib_strokes::CalibWalkOptDoc` */
export interface CalibWalkOptDoc {
  roundTrip: boolean
  rightAngle: boolean
  noDwell: boolean
  showPath: boolean
  strokeSpeed: number
  travelSpeed: number
  firstLayer: number
  strokeZ: number
  liftZ: number
  dwell: number
  order: 'seq' | 'hfirst' | 'vfirst'
  strokeOffsets?: number[]
}

/** `workbench::app::calib_strokes::RingGridDoc` —— 圆环阵列参数 */
export interface RingGridDoc {
  centerX: number
  centerY: number
  columns: number
  rows: number
  spacing: number
  radius: number
  fillGap: number
  offsetStepX: number
  offsetStepY: number
  segments: number
  order: string
  start: string
}

/** `workbench::app::calib_strokes::RectGlueDoc` —— 第 7 盘矩形涂胶参数 */
export interface RectGlueDoc {
  rectW: number
  rectH: number
  count: number
  centerX: number
  centerY: number
  pitch: number
  offsetStep: number
  reserveRight: boolean
  loopInset: number
  fillInset: number
  fillStep: number
}

/** Z 涂胶的一排小方格（`workbench::app::calib_strokes::ZGlueRowDoc`） */
export interface ZGlueRowDoc {
  x: number
  y: number
  spacing: number
  count: number
  offsets: number[]
}

/** Z 偏移涂胶格子参数（`workbench::app::calib_strokes::ZGlueDoc`） */
export interface ZGlueDoc {
  squareW: number
  squareH: number
  shiftX: number
  shiftY: number
  rows: ZGlueRowDoc[]
  legacy?: boolean
  /** Δ = 挤出盒左下 − 3MF 网格最小角；仅用于顶视显示换算，不写回档表 */
  meshDatumX?: number
  meshDatumY?: number
}

/** `workbench::app::calib_strokes::CalibBoardDoc` —— 按盘存的一份线条 / 圆环阵列 / 矩形涂胶 / Z 格子 */
export interface CalibBoardDoc {
  key: string
  strokes?: CalibStroke[]
  ringGrid?: RingGridDoc
  rectGlue?: RectGlueDoc
  zGlue?: ZGlueDoc
}

/** `workbench::app::calib_strokes::CalibStrokesDoc` */
export interface CalibStrokesDoc {
  opt: CalibWalkOptDoc
  boards: CalibBoardDoc[]
}

/** `workbench::app::calib_strokes::CalibStrokesView` */
export interface CalibStrokesView {
  path: string
  doc: CalibStrokesDoc
}

/** 正式档表里被后处理消费的走法字段（`workbench::app::calib_apply::WalkFields`） */
export interface CalibWalkFields {
  roundTrip: boolean
  rightAngle: boolean
  noDwell: boolean
  liftZ: number
  strokeOffsets: number[]
}

/** 一条线的差异（`Option` 缺省不序列化） */
export interface CalibStrokeChange {
  index: number
  before?: CalibStroke
  after?: CalibStroke
}

export interface CalibWalkChange {
  key: string
  before: string
  after: string
}

export interface CalibApplySource {
  draftPath: string
  draftSha256: string
  assetId: string
  plate: string
  profileId: string
}

export interface CalibApplyTarget {
  formalPath: string
  previousSha256?: string
  sha256: string
  otaPath: string
  otaSha256: string
}

/** 台账里的一次正式应用（只含元数据与变更摘要；完整版本在 git） */
export interface CalibApplyRecord {
  appliedAt: string
  source: CalibApplySource
  target: CalibApplyTarget
  strokeCount: number
  changedStrokeCount: number
  changes: CalibStrokeChange[]
  walkChanges: CalibWalkChange[]
  kind?: string
  ringChanges?: CalibWalkChange[]
  rectChanges?: CalibWalkChange[]
  zChanges?: CalibWalkChange[]
}

/** 单个映射盘（EASE 线条盘 / 圆环盘 / Z 涂胶盘）的草稿与正式状态 */
export interface CalibBoardState {
  boardKey: string
  profileId: string
  kind: string
  draftExists: boolean
  draftStrokeCount: number
  draftRingExists: boolean
  draftDiffersFromFormal: boolean
  draftChangedStrokeCount: number
  draftWalkDiffers: boolean
  draftChangedRingCount: number
  draftRectExists: boolean
  draftChangedRectCount: number
  draftZExists: boolean
  draftChangedZCount: number
  canApply: boolean
  formalValid: boolean
  formalError: string | null
}

export interface CalibRuntimeInfo {
  source: string
  sha256: string
  matchesFormal: boolean
  fallbackReason: string | null
}

export interface CalibDeliveredInfo {
  catalogPath: string
  expectedSha256: string | null
  matchesFormal: boolean
}

export interface CalibState {
  formalPath: string
  formalExists: boolean
  formalSha256: string | null
  formalValid: boolean
  formalError: string | null
  formalStrokeCount: number
  formalMatchesOta: boolean
  otaPath: string
  otaExists: boolean
  otaSha256: string | null
  draftPath: string
  draftExists: boolean
  draftSha256: string | null
  draftError: string | null
  draftEase1Exists: boolean
  draftStrokeCount: number
  draftDiffersFromFormal: boolean
  draftChangedStrokeCount: number
  draftWalkDiffers: boolean
  mappedBoardKey: string
  profileId: string
  boards: CalibBoardState[]
  /** 正式档表里各 Z 涂胶盘的当前格子参数（按 boardKey 索引） */
  zGlueByBoard: Record<string, ZGlueDoc>
  runtime: CalibRuntimeInfo
  delivered: CalibDeliveredInfo
  historyCount: number
  canApply: boolean
  warnings: string[]
}

export interface CalibApplyPreview {
  boardKey: string
  profileId: string
  kind: string
  draftPath: string
  draftSha256: string
  formalPath: string
  formalSha256: string
  otaPath: string
  otaSha256: string | null
  candidateFormalSha256: string | null
  candidateOtaSha256: string | null
  strokeCountBefore: number
  strokeCountAfter: number
  currentStrokes: CalibStroke[]
  nextStrokes: CalibStroke[]
  currentRingGrid: RingGridDoc | null
  nextRingGrid: RingGridDoc | null
  currentRectGlue: RectGlueDoc | null
  nextRectGlue: RectGlueDoc | null
  currentZGlue?: ZGlueDoc | null
  nextZGlue?: ZGlueDoc | null
  currentWalk: CalibWalkFields
  nextWalk: CalibWalkFields
  changes: CalibStrokeChange[]
  walkChanges: CalibWalkChange[]
  ringChanges: CalibWalkChange[]
  rectChanges: CalibWalkChange[]
  zChanges?: CalibWalkChange[]
  changedStrokeCount: number
  valid: boolean
  validationError: string | null
  unchanged: boolean
  formalMatchesOta: boolean
  runtime: CalibRuntimeInfo
  runtimeMatchesCandidate: boolean
  delivered: CalibDeliveredInfo
  deliveredMatchesCandidate: boolean
  warnings: string[]
}

export interface CalibApplyResult {
  recordIndex: number
  appliedAt: string
  draftSha256: string
  previousFormalSha256: string | null
  formalSha256: string
  otaSha256: string
  kind: string
  changes: CalibStrokeChange[]
  walkChanges: CalibWalkChange[]
  ringChanges: CalibWalkChange[]
  rectChanges: CalibWalkChange[]
  zChanges?: CalibWalkChange[]
  warnings: string[]
  state: CalibState
}

export interface CalibHistoryEntry {
  index: number
  isCurrent: boolean
  inGit: boolean
  gitCommit: string | null
  record: CalibApplyRecord
}

export interface CalibHistoryView {
  formalPath: string
  currentFormalSha256: string | null
  entries: CalibHistoryEntry[]
}

export interface CalibHistoryVersion {
  index: number
  formalSha256: string
  found: boolean
  inGit: boolean
  fromWorkingTree: boolean
  gitCommit: string | null
  profileId: string
  kind: string
  strokes: CalibStroke[]
  ringGrid: RingGridDoc | null
  rectGlue: RectGlueDoc | null
  zGlue?: ZGlueDoc | null
  walk: CalibWalkFields | null
  note: string | null
}

/** `annotation::RenderedShot` —— 「生成预览」烘出来的一张（**没落盘**，只回字节） */
export interface RenderedShot {
  /** 输入用哪张原图（相对资产根） */
  original: string
  /** 成品该落在哪（相对资产根）—— 预览时只当标识（保存时后端照这个写） */
  out: string
  /** webp 字节的 base64（前端 `new Blob` 成 `blob:` URL 去预览） */
  bytesB64: string
}

/** `assets::AssetList` */
export interface AssetList {
  assets: AssetView[]
  /** **分组登记**（2026-10-16）—— 管理器要的那张表，**全量**、不随筛选变 */
  groups: GroupView[]
  /** 资产根的绝对路径 */
  root: string
  /** 喷嘴轴候选值。从全部切片器条目取，**不随筛选变** —— 选中一个值不能让别的选项消失 */
  nozzles: string[]
  /** 层高轴候选值。同上 */
  layers: string[]
  /** 过滤前一共几条 —— 页脚「筛出 X / Y 个」的 Y */
  total: number
  /** 全量里的「可选」条数（页脚读数，不随筛选变） */
  optionalCount: number
  /** 全量里的「仅归档」条数（页脚读数，不随筛选变） */
  archiveCount: number
}

/** `assets::AssetUsageView` —— 「谁在用它」（Task 9.4，套餐那一档 Task 10） */
export interface AssetUsageView {
  id: string
  /** 直接引用它的机型 */
  machines: string[]
  /** 引用它的套餐（`assetRefs` 写着这个 id 的）。**归属不是引用** ——
   *  `p1s-icon` 归 P1S，但借它当图标的是另外两台 */
  bundles: string[]
}

/**
 * `assets::HashCheck` —— 盘上字节与**交付目录登记**的核对结果。
 *
 * 登记值只有一处：`preset-data/production/delivery/catalog.json` 的 `files[]`（发布 / 生成时对真字节
 * 算的那一份）。台账 `presets/assets.toml` 不存哈希 —— 那不是第二份真相，是没有。
 *
 * - `notInDelivery`：随包 / 图片类，目录不会登记它；
 * - `notRegistered`：进交付集合，但目录里还没这一条（没生成过 / 目录不在）；
 * - `match` / `mismatch`：登记值与实际字节一致 / 已漂移（改了文件、目录还没重算）；
 * - `missing`：文件不在，没得比。
 */
export type HashCheck =
  | 'notInDelivery'
  | 'notRegistered'
  | 'match'
  | 'mismatch'
  | 'missing'

/**
 * `assets::AssetInspectView` —— **资产检查面板**（第四刀，选中一条才问）。
 *
 * 它不并进 [`AssetView`]（列表里那一条）：最贵的两格（`sha256` / `bytes`）要读真实
 * 字节（模型 3.2 MB），而列表每次筛选 / 搜索词一变就重取 —— 把哈希算进列表就是
 * "每敲一个字读几 MB"。所以与 `assetUsage` 同一形状：**选中才问**。
 *
 * 两条线各说各的落点：普通资产 = 源文件（`presets/assets/<path>`）；`mkPreset` =
 * 生成产物（`fileName` 是产物名、`absPath` 是产物文件、`productPath` 相对仓库根）。
 * **文件不存在时 `absPath` 同时就是"期望路径"** —— 界面按 `exists` 换标题。
 */
export interface AssetInspectView {
  id: string
  /** 文件创建时间（RFC3339 / UTC，界面按本机时区显示）；文件系统给不出 = null */
  created: string | null
  /** 文件最后修改时间（同上）。改了文件这一格会变，sha256 也跟着变 */
  modified: string | null
  /** 交付目录 `preset-data/production/delivery/catalog.json` 登记的 SHA-256；没登记 = null */
  registeredSha256: string | null
  /** 同上：登记的大小（字节） */
  registeredSize: number | null
  /** 盘上字节与交付目录登记的核对结果 */
  hashCheck: HashCheck
  /** 真实文件名（盘上那个名字）。普通资产 = `path` 的文件名；`mkPreset` = 产物名 */
  fileName: string
  /** 盘上绝对路径（普通 = 源文件；`mkPreset` = 产物文件）。**文件不存在时它是期望路径** */
  absPath: string
  /** 文件在不在这条链的期望位置 */
  exists: boolean
  /** 文件大小（字节）；不存在时 null */
  bytes: number | null
  /** **源文件字节**的 SHA-256（小写 hex，与交付侧同一算法）；不存在时 null */
  sha256: string | null
  /** 图片像素尺寸 / viewBox（webp / png / svg 读得出时给）；非图片或读不出 = null */
  width: number | null
  height: number | null
  /** 格式（小写扩展名：`webp` / `svg` / `3mf` / `json` / `toml`…） */
  format: string | null
  /** 产物**相对仓库根**的一段（仅 `mkPreset`）：`preset-data/production/delivery/mkp/presets/<产物名>` */
  productPath: string | null
  /** **校准身份**（2026-10-19）：3MF 才有，其余 null。写完身份后重新拉一次就是最新值 */
  calibration: CalibrationStatus | null
  /** 生成时的 Git 来源快照；不在 git 仓库或算不出路径时为 null */
  sourceSnapshot: AssetSourceSnapshot | null
  /** 校准档表 ↔ 3MF 只读关联（2026-12-24）：3MF 列配套档表，档表列配套 3MF */
  calibrationTableLinks: CalibTableLink[]
}

/** 一条「3MF ↔ 校准档表」只读关联 */
export interface CalibTableLink {
  assetId: string
  name: string
  sha256: string | null
  dateLabel: string | null
  via: string
  isCurrent: boolean
}

/** 一份资产的 Git 来源快照（与后端 `runtime::source_snapshot::AssetSourceSnapshot` 同形） */
export interface AssetSourceSnapshot {
  assetId: string | null
  logicalKey: string | null
  repository: string | null
  platform: string | null
  gitRef: string | null
  commit: string | null
  dirty: boolean
  repoPath: string
  sha256: string | null
}

/** `bundles::BundleRefView` —— 套餐里一个 `assetRef`，join 资产域后的解析结果（P4） */
export interface BundleRefView {
  id: string
  /** 资产类型。前端按它把 refs 分成 MKP / 切片器两组（MKP 预设 2026-10-03 进了资产库） */
  kind: AssetKind
  /** 能不能解析到一条真实资产。加载期解析不到是 error，真数据上恒 true */
  resolvable: boolean
  /** 是不是 BBS 预设。每条套餐至少一条 true（MKP 与 BBS 成套配发） */
  isBbs: boolean
  /** 资产域登记的名字。解析不到时是空串 */
  name: string
  /** **产物文件名**（只 MKP 预设类有，如 `A1-standard.toml`）—— 后端按命名规则现算，
   *  台账里不存、前端**不许自己拼**（那会变成第二份规则）。其余类恒空串 */
  productName: string
  /** 文件在不在。**MKP 预设按生成状态判**（产物不在资产根里） */
  present: boolean
  /** **生成状态**（只 `mkPreset` 类有，与生成页 / 资产库同一套判据），其余类恒 null */
  buildState: 'built' | 'stale' | 'neverBuilt' | 'noResources' | null
  /** 交付身份（在菜单 / 仅归档）。**含草稿态** —— 刚设还没保存的也看得见 */
  visibility: Visibility
}

/** `bundles::BundleUserView` —— 指向这份套餐的一个版本（一版一套的主指向） */
export interface BundleUserView {
  machineId: string
  versionId: string
}

/** `bundles::BundleView` —— 套餐域①层的一条定义（`presets/bundles.toml`，唯一真源） */
export interface BundleView {
  id: string
  display: string
  machineId: string
  assetRefs: BundleRefView[]
  /** 上一次改动日期（迁移照抄旧值；真改动由后端盖上当天） */
  updatedAt: string | null
  /** **一版一套**：`recommendedBundle` 指着这份套餐的版本 */
  users: BundleUserView[]
  /** `defaultBundle` 指着它的机型 —— 生成侧「版本没自己指」时回退的那一档 */
  defaultFor: string[]
}

/** `bundles::BundleList` */
export interface BundleList {
  bundles: BundleView[]
  /** 过滤前一共几份 —— 页脚「筛出 X / Y 个」的 Y */
  total: number
}

/**
 * 资产 URL。后端给的前缀只有一处（`/assets/`），这里只负责**编码一次** ——
 * 实测 BBS 文件名里有空格（`MKPProcess A1 0.2 0.10.json`）。
 */
export const assetUrl = (url: string) => encodeURI(url)

/** `catalog::VersionField` —— 版本身上可改的那几格。`id` 不在里面（改 ID = 删+加） */
export type VersionField =
  | 'name'
  | 'nameEn'
  | 'nameTw'
  | 'nameJa'
  | 'recommendedBundle'
  | 'tag'
  | 'tagEn'
  | 'tagTw'
  | 'tagJa'
  | 'description'
  | 'descriptionEn'
  | 'descriptionTw'
  | 'descriptionJa'
  | 'descriptionUrl'
  | 'descriptionImages'
  | 'remark'
  | 'image'

/** `catalog::MachineField` —— 机型身上可改的那几格。`id` 不在里面（它是文件名） */
export type MachineField = 'display' | 'brand' | 'name' | 'image' | 'icon' | 'enabled'

/** `delivery::DeliveryStage` —— 一份交付文件是谁写的 */
export type DeliveryStage = 'generate' | 'publish' | 'software'

/**
 * `delivery::DeliveryState` —— 一份交付文件现在的状态。
 *
 * 与 `BuildState`（参数快照指纹）是两件事：那个判"配方改完还没重新生成"；
 * 这个判"盘上字节与交付目录登记的对不对得上" —— 改 3MF 不会动任何版本的
 * `BuildState`，但会让对应条目变 `pending`。
 */
export type DeliveryState = 'missing' | 'upToDate' | 'pending' | 'removed' | 'unmanaged'

/**
 * `delivery::DiffKind` —— 相对当前源重算后逐字节比较出来的结论。
 * 界面状态徽标只认这一格，不再由 `stage` 或"文件在不在"推断。
 */
export type DiffKind = 'added' | 'modified' | 'removed' | 'same' | 'unmanaged' | 'frozen'

/** `delivery::FileDiff` —— 一份文件的比较结论与首处差异 */
export interface FileDiff {
  rel: string
  kind: DiffKind
  beforeSize: number | null
  afterSize: number | null
  firstDiff: string | null
  group: string
}

/** `delivery::DeliveryGroup` —— 后端算好的分组摘要；前端只按 allSame 决定折叠 */
export interface DeliveryGroup {
  id: string
  label: string
  total: number
  modified: number
  added: number
  removed: number
  unmanaged: number
  allSame: boolean
}

/**
 * `delivery::DeliveryPendingReason` —— pending 的**原因**。
 *
 * 三把尺子分开说：`build` 配方快照旧（①卡那句「待更新」）、`registry` 目录登记
 * 没跟上（生成一次才重算目录）、`content` 重新渲染的字节不同（模板 / 注释改过）。
 */
export type DeliveryPendingReason = 'build' | 'registry' | 'content'

/** `delivery::DeliveryFile` —— 交付集合里的一份（「交付预设」卡展出用） */
export interface DeliveryFile {
  /** 相对交付根的路径（`mkp/presets/A1-standard.toml`、`content/bundles.json`…） */
  rel: string
  /** 盘上有这一份没有 */
  exist: boolean
  /** 字节数（不存在 = 0） */
  size: number
  /** 谁写的：生成时重算 / 发布时定稿 / 软件发布链 */
  stage: DeliveryStage
  /** 与目录登记的关系（见 [`DeliveryState`]） */
  state: DeliveryState
  /** 目录里登记的大小（没登记 = null） */
  registeredSize: number | null
  /** pending 的原因（null = 不是 pending） */
  pendingReason: DeliveryPendingReason | null
  /** 逐字节比较出来的真实结论 —— 状态徽标读它，不读 stage */
  diff: DiffKind
  /** 分组 id（见 DeliveryGroup） */
  group: string
}

/**
 * `delivery::DeliveryDrift` —— 目录登记与盘上真字节对不上的一条（A 类载荷，
 * 如 `assets/models/*.3mf`）。改了 3MF 之后生成页那句提示就是数它。
 */
export interface DeliveryDrift {
  /** `catalog.path`（发布根相对，如 `assets/models/ZOffset_Calibration_ext.3mf`） */
  path: string
  /** 目录登记的大小（没登记 = null） */
  registeredSize: number | null
  /** 盘上实际大小（取不到 = null） */
  actualSize: number | null
  /** 为什么算漂移 */
  reason: 'missing' | 'size' | 'bytes' | 'noExpectation'
}

/**
 * `delivery::DeliveryStatus` —— 「生成与发布」页的一整套交付读数。
 *
 * 页面外只摆汇总，点开明细才看全部 —— 作者 2026-10-19：「后续预设会越来越多，
 * 不可能都显示出来」。
 */
export interface DeliveryStatus {
  /** 交付集合里的每一份（含全部 `mkp/presets/*.toml` 与附属 JSON） */
  files: DeliveryFile[]
  /** 与目录登记不一致的每一条 —— 非空 ⇒ `catalog.json` 待重新生成 */
  drift: DeliveryDrift[]
  /**
   * **待更新 / 未生成**的版本 uid（TOML 里 state !== 'upToDate'）。
   *
   * 包含两类：配方指纹对不上的（`BuildState::Stale`）、以及**重新渲染后字节
   * 与盘上不同**的（模板/注释变化）——后者是 `BuildState` 看不见的。
   */
  pendingUids: string[]
  /** `catalog.json` 的盘上修改时间（RFC3339 / UTC；没有 = null） */
  catalogModified: string | null
  /** `manifest.json` 的盘上修改时间（同上） */
  manifestModified: string | null
  /** `catalog.json` 读不出来时的原话（正常 = null） */
  catalogError: string | null
  /** 逐份逐字节比较的结论（含待删除、未纳管与发布独占档） */
  diffs: FileDiff[]
  /** 分组摘要：有变化的组该展开，全一致的组可折叠成带数字的摘要 */
  groups: DeliveryGroup[]
  /** 发布凭据是否已失效（只读诊断，重算归发布定稿） */
  manifestStale: boolean
  /** 失效条目，逐条点名 */
  manifestReasons: string[]
}

/* ---------- 交付定稿检查（②，只读） ---------- */

/**
 * `build::FinalizeState` —— 交付定稿检查的四态。**后端说了算**，前端不重算。
 *
 * · `matched`        —— manifest 与当前交付文件逐条一致
 * · `stale`          —— 有 SHA / size 不一致（manifest 还停在上一次发布那一代）
 * · `pendingPublish` —— 凭据齐了，但目录按当前源重算过、还没发过新版（同一个号）
 * · `identityFailed` —— source / catalog / 账本的关系有问题（看 `checks`）
 */
export type FinalizeState = 'matched' | 'stale' | 'pendingPublish' | 'identityFailed'

/** `build::FinalizeEntry` —— 定稿后 manifest 里的一条（新旧两套值都在） */
export interface FinalizeEntry {
  /** 发布根相对（`delivery/mkp/presets/A1-standard.toml`） */
  relativePath: string
  id: string
  sha256: string
  size: number
  /** 盘上那份 manifest 登记的值（null = 这一条是新增的） */
  beforeSha256: string | null
  beforeSize: number | null
}

/** `build::FinalizeManifest` —— 定稿会把 `manifest.json` 写成什么 */
export interface FinalizeManifest {
  rel: string
  state: DiffState
  entries: FinalizeEntry[]
  /** 有几条 sha / size 与盘上那份不同（含新增） */
  changedEntries: number
  lines: PreviewDiffLine[]
  added: number
  removed: number
}

/** `build::FinalizeIssueKind` —— 这一条能不能在这里修 */
export type FinalizeIssueKind = 'fixable' | 'source' | 'identity' | 'info'

/** `build::FinalizeAction` —— 这一条上能点的那个动作（写盘动作只有 `updateCredentials`） */
export type FinalizeAction = 'updateCredentials' | 'locateSource' | 'checkIdentity' | 'none'

/** `build::FinalizeIssue` —— ② 的一条问题。分类与可否自动修都由后端说 */
export interface FinalizeIssue {
  id: string
  title: string
  kind: FinalizeIssueKind
  /** 「怎么办」，不是把标题换个说法 */
  detail: string
  action: FinalizeAction
  /** 涉及的文件（界面只数份数） */
  files: string[]
  /** 「定位源问题」落到哪一页 / 哪一版（null = 反查不到，只展示路径） */
  at: IssueWhere | null
}

/**
 * `build::FinalizePreview` —— 交付检查的返回值。**命令本身只读**：
 * 不写盘、不分配序号、不碰账本。`tagNextPublish` 只是算术，不是分配结果。
 */
export interface FinalizePreview {
  state: FinalizeState
  /** true = 没有可修 / 需处理的问题（`info` 不算），可以进正式发布 */
  ready: boolean
  /** 逐条问题：能的直接修，不能的说去哪修 */
  issues: FinalizeIssue[]
  /** 凭据失效的逐条原因（后端原话） */
  reasons: string[]
  /** 复用发布闸 ⑬⑭ 的两格：source 正确 / manifest 与交付集合一致 */
  checks: AuditItem[]
  catalogId: string
  /** 盘上这一代目录的号（null = 还没发过） */
  tagOnDisk: string | null
  /** 下一次正式发布会拿到的号（纯算术） */
  tagNextPublish: string | null
  /** 定稿后的 manifest（算不出来 = null，原因在 planError） */
  manifest: FinalizeManifest | null
  planError: string | null
}

/** `build::CredentialUpdate` —— 「更新发布凭据」的回执（更新后重新检查的那一份也在） */
export interface CredentialUpdate {
  /** false = 盘上那份本来就是最新的，一个字节都没写 */
  written: boolean
  /** 这次重算进 manifest 的条目数 */
  entries: number
  /** 有几条 SHA / size 与原来那份不同 */
  changed: number
  preview: FinalizePreview
}

/** `build::BaselineDiffEntry` —— 基线 diff 的一条（b05 Task 14.9）。两侧哈希前 16 位，不同就是变了 */
export interface BaselineDiffEntry {
  fileName: string
  status: 'same' | 'changed' | 'missingBaseline'
  productSha: string
  baselineSha: string | null
}

/**
 * 关窗 / 退出时的确认请求（后端 `workbench::CLOSE_REQUEST_EVENT`，同一串）。
 *
 * 有没保存的改动时，红叉与 Cmd+Q 都会被后端拦下并发这一条 —— 前端弹一次
 * 「还有 N 处没保存」，问完再走 [`wb.closeNow`]。
 */
export const WB_CLOSE_EVENT = 'wb://close-requested'

export const wb = {
  open: () => invoke<void>('wb_open'),
  /**
   * 「关窗那件事问完了」——保存或放弃之后由它收尾。
   *
   * 必须先立牌再退：`app.exit(0)` 会再触发一次 `ExitRequested`，后端凭这块牌子放行，
   * 不会再问一遍。
   */
  closeNow: () => invoke<void>('wb_close_now'),
  boot: () => invoke<Boot>('wb_boot'),
  /**
   * 盘上的 `presets/` 跟这个会话手里那一份对不上了吗（外部改过 / 别处写过）。
   * 只回答"要不要重新加载"——重载仍然是人的动作（会话里可能正开着草稿）
   */
  presetsChanged: () => invoke<boolean>('wb_presets_changed'),
  /**
   * **这个二进制**自报的版本号（编译期常量，只读）。**不是**安装包版本 ——
   * 界面上要说清；要"装的是哪一版"看 [`wb.versionIdentity`] 的 `installed`
   */
  appVersion: () => invoke<string>('wb_app_version'),
  /** 版本身份四格（只读）：已安装 / 本地已打包 / 最新已发布 / 当前开发 */
  versionIdentity: () => invoke<VersionIdentity>('wb_version_identity'),
  /**
   * 发布包清单（只读）：本地留了几份、云端各平台攒了多少版。
   * 只读 —— 清理由是照这份清单由人 / AI 去做的事
   */
  releasePackages: () => invoke<ReleasePackages>('wb_release_packages'),
  /**
   * 打开某一格对应的位置（`installed` / `packaged` / `published`）。
   * ★ 只传**白名单键**：具体路径由后端重算，前端没有机会指定任意路径。
   */
  openVersionLocation: (which: string) =>
    invoke<void>('wb_open_version_location', { which }),
  /**
   * 发布对账（只读）：git tag × 回执 × 当前开发号。
   * 缺回执 / 缺 tag 的行由后端给 `status`，前端不重算
   */
  releaseLedger: () => invoke<ReleaseLedger>('wb_release_ledger'),
  words: () => invoke<Words>('wb_words'),

  /** 默认配置：读 `presets/client-defaults.toml` 的两段（`[Prefs]` + `[Client]`，影子树优先） */
  defaultsView: () => invoke<DefaultsView>('wb_defaults_view'),

  /**
   * 默认配置：改一格。
   *
   * 写的是**影子树**里的那一份（草稿），右上角「保存改动」才进真仓库；
   * 撤销 / 重做走结构编辑那条栈，与改机型显示名同一套。
   */
  defaultsApply: (key: string, value: string | number | boolean) =>
    invoke<DefaultsView>('wb_defaults_apply', { key, value }),

  /**
   * 界面偏好：**主题档位**（`light` / `dark` / `system`）。`null` = 还没选过 ⇒ 跟随系统。
   *
   * ★ 命令就是客户端那两条（`ipc::prefs`），但**落点是工作台自己那棵数据根**
   * （identifier = `SupportEase-Workbench`）—— 两个应用各记各的一档，不互相读。
   */
  theme: () => invoke<ThemePref | null>('get_theme'),
  /** 换档：立即生效并落盘。返回值是**存下去的那一档**（认不出的字符串会被后端整次拒绝） */
  setTheme: (theme: ThemePref) => invoke<ThemePref>('set_theme', { theme }),

  book: () => invoke<BookView>('wb_book'),
  registry: () => invoke<RegistryView>('wb_registry'),
  /**
   * 改一条参数的**定义**（名称 / 说明 / 单位 / 值类型 / 控件 / 范围 / 步进 /
   * 出厂默认 / 属于 / 前置条件 / 弃用）。**走草稿（保存后写入）**（与机型尺寸那套一致），
   * 不走参数草稿 —— 定义与值在撤销语义上不是一件事。返回重读后的注册表
   */
  setParamMeta: (key: string, edit: ParamMetaEdit) =>
    invoke<RegistryView>('wb_set_param_meta', { key, edit }),
  /**
   * **整组重排**：提交这一组参数的最终次序（key 数组），顺序值由后端算。
   *
   * 与 `setParamMeta` 分开是刻意的：那条改的是「这条参数是什么」，载荷是整包定义，
   * 拿它挪别人的位次就得把别人的定义原样重抄一遍。这条只回答「按什么次序摆」，
   * 一次写盘、一条撤销。`keys` 必须与该分组现有的参数**完全相等**（少/多/重复一律拒）。
   */
  setSectionOrder: (sectionId: string, keys: string[]) =>
    invoke<RegistryView>('wb_set_section_order', { sectionId, keys }),
  /**
   * **一次成员编辑**：改名 + 把别处参数归类进来 / 把本组参数移出去。
   * 只交最终成员序列，差集与搬运由后端算；确认只进草稿，右上角「保存」才落盘。
   */
  editGroup: (edit: GroupMembersEdit) =>
    invoke<RegistryView>('wb_edit_group', { edit }),
  /**
   * **清掉译文台账里的几格**（逃生通道，2026-11-02）。
   *
   * 台账平日的摘法只有一条：`setParamMeta` 里"这一笔把值改了"。可译文也能从别的
   * 路写好 —— 直接改文件、或按 `scripts/stale-translations.mjs` 的清单整批改。
   * 那种"改"后端看不见，标记就永远摘不掉，所以这条**点名清**：清哪几格由调用方说，
   * 判据不在这里重算（放宽"必须值变"会让撤销/重做也清账，那是另一个 Bug）。
   *
   * 只动台账、不碰译文本身。名字写错一个整笔拒收。
   */
  clearStaleTranslations: (key: string, keys: string[]) =>
    invoke<RegistryView>('wb_clear_stale_translations', { key, keys }),
  /** 分组自己的那一笔（改名 / 上下移一格）。撤销走服务器侧那条栈，前端不记反向 */
  setSectionMeta: (sectionId: string, edit: SectionMetaEdit) =>
    invoke<RegistryView>('wb_set_section_meta', { sectionId, edit }),
  /**
   * **删掉一个分组**。组里的参数不会被删：后端先落到同一页签末尾的「未归类」再删组，
   * 组件卡与条件分组仍然拒收。同样是编辑事务里的一笔 —— 进草稿，等右上角「保存」。
   */
  removeSection: (sectionId: string) =>
    invoke<RegistryView>('wb_remove_section', { sectionId }),
  /**
   * **新建一个页签**。两份 TOML 各加一段 `[[tabs]]`，顺手在那下面建一个空分组
   * （否则点进去是一屏空白，参数没处放）。同样只进草稿，等右上角「保存」。
   */
  addTab: (tabId: string, label: string) =>
    invoke<RegistryView>('wb_add_tab', { tabId, label }),
  /** 页签自己的那一笔（改名 / 上下移一格） */
  setTabMeta: (tabId: string, edit: TabMetaEdit) =>
    invoke<RegistryView>('wb_set_tab_meta', { tabId, edit }),
  /**
   * **删掉一个空页签**。带参数或带功能卡的拒收 —— 参数没有第二个去处，只能先搬走。
   */
  removeTab: (tabId: string) => invoke<RegistryView>('wb_remove_tab', { tabId }),
  matrix: (cols: ColRef[], tab: string | null, query: string, baseMachineId?: string | null) =>
    invoke<Matrix>('wb_matrix', { cols, tab, query, baseMachineId: baseMachineId ?? null }),
  trash: () => invoke<TrashEntry[]>('wb_trash'),
  ui: () => invoke<Record<string, unknown>>('wb_ui'),
  saveUi: (ui: Record<string, unknown>) => invoke<void>('wb_save_ui', { ui }),

  /**
   * 机型与版本清单。**这一页唯一的读入口**，不走 `wb_apply_draft` ——
   * 清单与参数值不共用状态机
   */
  machines: () => invoke<MachineList>('wb_machines'),

  /**
   * 资产库清单（P4）。条目来自 `presets/assets.toml`（资产域①层），
   * 类型 / 三根轴 / 交付身份 / 搜索在后端筛；选项表不随筛选变
   */
  assets: (
    kind: string | null,
    slicer: string | null,
    nozzle: string | null,
    layer: string | null,
    identity: string | null,
    query: string | null,
    /** 只看某一个分组（组 id）。与 `ungrouped` **二选一**，都不给 = 不过滤 */
    group: string | null,
    /** 只看没进任何组的那些 */
    ungrouped: boolean | null,
  ) =>
    invoke<AssetList>('wb_assets', {
      kind,
      slicer,
      nozzle,
      layer,
      identity,
      query,
      group,
      ungrouped,
    }),

  /** 删一条资产。反查守卫在后端：有人引用整次拒绝（界面把它转成拦截页） */
  removeAsset: (assetId: string) => invoke<AssetList>('wb_remove_asset', { assetId }),

  /**
   * **改名预览**（只读）：这一批改完长什么样、哪一行拦得住。
   *
   * 与 [`renameAssets`] 是同一个判据 —— 前端不自己推文件名、也不自己判重名。
   */
  renameAssetsPreview: (items: AssetRenameInput[]) =>
    invoke<AssetRenamePlan>('wb_rename_assets_preview', { items }),

  /**
   * **改名**（2026-11-19）：切片器换文件名、其余换台账 `name`，MKP 预设拒收。
   *
   * 机型 / 套餐 / 版本图 / 品牌 logo / 分组全按 **id** 引用资产（id 不改），
   * 显示名从 `path` / `name` 派生 ⇒ 一处改完全都跟上。**一条命令 = 一条撤销**，
   * 保存才落盘（与别的结构编辑同一条）。
   */
  renameAssets: (items: AssetRenameInput[]) =>
    invoke<AssetList>('wb_rename_assets', { items }),

  /** 改一条资产的交付档位（download ↔ bundled）。走草稿（保存后写入）；mkPreset 不许随包 */
  /**
   * **补标 / 改写 / 移除一份校准 3MF 的身份**（2026-10-19）。
   *
   * `value = null` ⇒ 移除那条 `MKPSE:Calibration`。
   *
   * 写的是**盘上那份真文件**（后端走 `calibration_asset`，与检查脚本同一个实现），
   * 写完重新读盘回全新清单 —— 前端拿到的是实测结果，不是乐观更新的界面状态。
   */
  setCalibrationIdentity: (assetId: string, value: string | null) =>
    invoke<AssetList>('wb_set_calibration_identity', { assetId, value }),

  setAssetDelivery: (assetId: string, delivery: 'download' | 'bundled') =>
    invoke<AssetList>('wb_set_asset_delivery', { assetId, delivery }),

  /**
   * **加投影的预览**：后端算出带圆角 / 留白 / 阴影的那张图，回 base64 + 几何。
   * 一个盘都不写 —— 与标注台「拍照不存相册」同一档。
   * `sourceRel` 指定同族里的某一张当底图（空/省略 = 当前选用那张）。
   */
  framePreview: (assetId: string, params: FrameParams, maxDim?: number, sourceRel?: string) =>
    invoke<FramePreview>('wb_frame_preview', { assetId, params, maxDim, sourceRel }),

  /** **这一族里有哪几张、各多大**（族员按文件名约定现算，不写台账） */
  assetFamily: (assetId: string) => invoke<FamilyEntry[]>('wb_asset_family', { assetId }),

  /**
   * **拖入图片进原图档案**（`guides/source/`，原字节、原名，不改台账）
   * `paths` 是真机拖拽事件给到的本地绝对路径。
   */
  assetImport: (paths: string[]) =>
    invoke<AssetImportItem[]>('wb_asset_import', { paths }),

  /** 浏览器兜底：HTML5 drop 只有 File 字节（`data` 为 base64，不带 `data:` 前缀） */
  assetImportBytes: (items: { name: string; data: string }[]) =>
    invoke<AssetImportItem[]>('wb_asset_import_bytes', { items }),

  /** **待使用区**：`guides/source/` 里还没被任何台账资产引用（按干名）的图片 */
  pendingImages: () => invoke<PendingImage[]>('wb_pending_images'),

  /**
   * **待使用图片设组并登记为正式资产**：
   * 每张复制一份同字节工作件到 `guides/` 并登记成 `guide`，按顺序进 `groupId` 已有组
   * 或新建以 `groupName` 命名的组；返回最新资产清单。
   */
  pendingAdoptGroup: (rels: string[], groupId: string | null, groupName: string) =>
    invoke<AssetList>('wb_pending_adopt_group', { rels, groupId, groupName }),

  /** **压缩/换格式**：`srcRel` 为空表示用当前那张；`useAfter` 为真才把台账指过去 */
  assetCompress: (assetId: string, srcRel: string, opts: CompressOptions, useAfter: boolean) =>
    invoke<AssetList>('wb_asset_compress', { assetId, srcRel, opts, useAfter }),

  /** **不落盘的预览**：只在内存里出图，关掉弹窗丢掉即可 */
  assetCompressPreview: (assetId: string, srcRel: string, opts: CompressOptions) =>
    invoke<CompressPreview>('wb_asset_compress_preview', { assetId, srcRel, opts }),

  /** **删一个派生件**（原图与当前那张后端会拒） */
  variantDelete: (assetId: string, rel: string) =>
    invoke<AssetList>('wb_asset_variant_delete', { assetId, rel }),

  /** **任意字节的预览**（调参台用）：`data` 是 base64 原图字节 */
  framePreviewBytes: (data: string, params: FrameParams, maxDim?: number) =>
    invoke<FramePreview>('wb_frame_preview_bytes', { data, params, maxDim }),

  /** **量留白**（台账里那条资产）：回四边像素与三个比例，不写盘；`sourceRel` 选同族某张 */
  frameMeasure: (assetId: string, sourceRel?: string) =>
    invoke<FrameMeasure>('wb_frame_measure', { assetId, sourceRel }),

  /** **量留白**（任意字节，调参台用） */
  frameMeasureBytes: (data: string) =>
    invoke<FrameMeasure>('wb_frame_measure_bytes', { data }),

  /**
   * **加投影并采用**：基于同族里选定的源图写 `<源干名>.frame.webp`，旧当前图进同族，
   * `path` 指向新图；`sourceRel` 空/省略 = 当前选用那张。
   */
  frameApply: (assetId: string, params: FrameParams, sourceRel?: string) =>
    invoke<AssetList>('wb_frame_apply', { assetId, params, sourceRel }),

  /** **切换同族里当前选用的那张**：只改台账那一格，文件一个都不动 */
  setAssetVariant: (assetId: string, rel: string) =>
    invoke<AssetList>('wb_set_asset_variant', { assetId, rel }),

  /**
   * **新建或改写一个分组**（2026-10-16）。走草稿（保存后写入），回一份新清单。
   *
   * 分组 = "哪几张图归在一起"（各自一份标注），登记在台账 `[[groups]]` 里 ——
   * 跟资产一起入库、跟仓库走、编进 catalog（客户端按 `role` 挑图，不认文件名）。
   * 坏值（跨目录 / 一图两组 / id 不能当文件名）后端整次拒绝。
   *
   * `order` = 这一组在列表里排第几位（0 起）：**`[[groups]]` 的数组位置就是界面上的序号**。
   * 不给就是"改写留在原位、新建接末尾"。
   */
  setGroup: (
    id: string,
    name: string,
    members: { asset: string; role: string }[],
    order?: number,
  ) => invoke<AssetList>('wb_set_group', { id, name, members, order: order ?? null }),

  /** 删掉一个分组。**成员原地变回"未分组"** —— 资产一条不动 */
  removeGroup: (id: string) => invoke<AssetList>('wb_remove_group', { id }),

  /**
   * 「标注台」读**源稿**（2026-10-16）—— 图上那些框"能再编辑的那一份"。
   *
   * 住在 `presets/assets/<同类目录>/<对>.anno.json`（与图**同层**、随仓库走、**不进交付目录**）。
   * 浅 / 深两张共用一份 ⇒ 落点抹掉浅深后缀（`open-with-light` / `-dark` ⇒ `open-with`）。
   * **没有源稿是合法状态**（`doc === null`：第一次打开、或还没拖过）—— 不是错误。
   */
  annoRead: (assetId: string) => invoke<AnnoView>('wb_anno_read', { assetId }),

  /**
   * 「标注台」写**源稿**（入库的那一份）**＋同趟烘成品图**。路径由后端从台账派生（前端只给 id），
   * `updatedAt` 由后端盖章；坏值（负坐标 / 伸出图外 / 重号 / 样式离谱）**整次拒绝**，
   * 不写下去 —— 宁可报错，也不在仓库里留一份"看着有、其实读不了"的。
   *
   * `displayScale` = **这份成品图的参考显示比例**（客户端把这张图显示多大，即
   * `314 / 图宽` —— 标注台的 `refScale`）—— 与标注台当前缩放**无关**：
   * 同一份标注换视角 / 换窗口保存，烧出来一模一样。
   */
  /**
   * **标注池**：所有标注 + 谁在用。`orphan` = 没人用（删过图片留下的那些），可清理。
   */
  annoPool: () => invoke<AnnoPoolEntry[]>('wb_anno_pool'),

  /** **换一份标注**：这张图从旧那份里划掉、挂到 `annoId` 那份上，并重烘它的成品图 */
  annoUse: (assetId: string, annoId: string, displayScale: number) =>
    invoke<AnnoView>('wb_anno_use', { assetId, annoId, displayScale }),

  /** 给一份标注改名（id 与文件名不动） */
  annoRename: (annoId: string, name: string) =>
    invoke<void>('wb_anno_rename', { annoId, name }),

  /** 删掉一份**没人用**的标注（还有人用后端会拒） */
  annoRemove: (annoId: string) => invoke<void>('wb_anno_remove', { annoId }),

  annoWrite: (assetId: string, doc: AnnoDoc, displayScale: number) =>
    invoke<AnnoView>('wb_anno_write', { assetId, doc, displayScale }),

  /** 「图片教程」：读 `presets/tutorials.toml`（整份，含四语言原文） */
  tutorialsRead: () => invoke<TutorialsView>('wb_tutorials_read'),

  /** 「图片教程」：整份替换写回源文件（校验失败一个字节都不写） */
  tutorialsWrite: (tutorials: Tutorial[]) =>
    invoke<TutorialsView>('wb_tutorials_write', { tutorials }),

  /** 「校准路径」草稿：读 `presets/calib-strokes.toml`（不存在是合法空态） */
  calibStrokesRead: () => invoke<CalibStrokesView>('wb_calib_strokes_read'),

  /** 「校准路径」草稿：整份替换写回源文件 */
  calibStrokesWrite: (doc: CalibStrokesDoc) =>
    invoke<CalibStrokesView>('wb_calib_strokes_write', { doc }),

  /** 校准档表状态（只读）：草稿 / 正式配置 / OTA 副本 / 运行时 / 交付目录 */
  calibState: () => invoke<CalibState>('wb_calib_state'),

  /** 「应用为正式配置」预演（只读、零写入）：校验 + 差异 + 一致性提示 */
  calibApplyPreview: (boardKey: string) =>
    invoke<CalibApplyPreview>('wb_calib_apply_preview', { boardKey }),

  /**
   * 确认应用：乐观锁 = 预演时看到的草稿 SHA 与正式 SHA；
   * 通过后写正式配置 + 同字节 OTA 副本 + 追加台账。
   */
  calibApplyConfirm: (boardKey: string, draftSha256: string, formalSha256: string) =>
    invoke<CalibApplyResult>('wb_calib_apply_confirm', { boardKey, draftSha256, formalSha256 }),

  /** 应用台账列表（只读）：标明是否当前正式配置、是否已进 git */
  calibApplyHistory: () => invoke<CalibHistoryView>('wb_calib_apply_history'),

  /** 取某条应用记录的正式配置内容（按记录的正式 SHA 先查工作区、再查 git 历史） */
  calibHistoryVersion: (index: number) =>
    invoke<CalibHistoryVersion>('wb_calib_history_version', { index }),

  /**
   * 「生成预览」—— 按 `displayScale`（**参考显示比例**，同上）烘一张成品图，
   * **只回字节、一个盘都不写**（作者：「它生成一个预览的，然后我在客户视角下去看没问题了。
   * 我点保存它就存进去，不然它就只是一个临时的……拍一张照只是不存回我们的相册」）。
   */
  annoRender: (assetId: string, doc: AnnoDoc, displayScale: number) =>
    invoke<RenderedShot[]>('wb_anno_render', { assetId, doc, displayScale }),

  /**
   * 套餐清单（P4）。条目来自 `presets/bundles.toml`（唯一真源），refs join 资产域、
   * 指向按一版一套分两档报；`query` 是 id / 显示名的子串筛选
   */
  bundles: (query: string | null) => invoke<BundleList>('wb_bundles', { query }),

  /**
   * 换一份套餐的文件清单（P4 套餐内容编辑）。**走草稿（保存后写入）**，不走参数草稿 ——
   * 悬空引用 / 「没有一条 BBS」在后端拦；MKP 预设也在 `assetIds` 里
   * （2026-10-03 进资产库，`type = 'mkPreset'`，**文件在不在都能选**）；
   * `updatedAt` 由那次写盖上当天
   */
  setBundleRefs: (bundleId: string, assetIds: string[]) =>
    invoke<BundleList>('wb_set_bundle_refs', { bundleId, assetIds }),

  /** 新建一条套餐。**至少一条 BBS**（成套配发），id 不许与现有撞（大小写不敏感） */
  addBundle: (id: string, machineId: string, display: string, assetIds: string[]) =>
    invoke<BundleList>('wb_add_bundle', { id, machineId, display, assetIds }),

  /** 编辑一条套餐：改 id 与/或显示名。**改 id 连带重指机型文件里的引用** */
  renameBundle: (bundleId: string, newId: string, display: string | null) =>
    invoke<BundleList>('wb_rename_bundle', { bundleId, newId, display }),

  /** 复制一条套餐：内容照抄、id 必须是新的；复制出来的那份没人指着 */
  copyBundle: (bundleId: string, newId: string, display: string | null) =>
    invoke<BundleList>('wb_copy_bundle', { bundleId, newId, display }),

  /** **把一批版本指到这份套餐**（多选 + 确认）。不限机型；已经指着它的跳过。
   *  走草稿（保存后写入），界面在确认前先摆影响预览 */
  assignBundleVersions: (bundleId: string, uids: string[]) =>
    invoke<BundleList>('wb_assign_bundle_versions', { bundleId, uids }),

  /** 删一条套餐。被机型默认或版本指着时整次拒绝并点名（界面转拦截页） */
  removeBundle: (bundleId: string) => invoke<BundleList>('wb_remove_bundle', { bundleId }),

  /**
   * 「谁在用它」。**删资产之前先问这一条** —— 删掉一张还被机型引用着的图，
   * 界面上只表现为「那台机型的图没了」。删除守卫在数据层（`Presets::remove_asset`）
   */
  assetUsage: (assetId: string) => invoke<AssetUsageView>('wb_asset_usage', { assetId }),

  /**
   * **资产检查面板**的数据（第四刀）：真实文件名 / 绝对路径 / SHA-256 / 尺寸 / 格式 /
   * 大小 / 产物路径。只读；选中一条问一次（理由见 [`AssetInspectView`]）
   */
  assetInspect: (assetId: string) => invoke<AssetInspectView>('wb_asset_inspect', { assetId }),

  /**
   * 「在访达中显示」：打开系统文件管理器**并选中**这一条。
   * **前端只传资产 id** —— 路径由后端自己算（不给前端传任意路径的机会）；
   * 只读、只开窗口、不碰任何状态。文件不在时后端如实拒绝（附期望路径）
   */
  revealAsset: (assetId: string) => invoke<void>('wb_reveal_asset', { assetId }),

  /** 「复制路径」：这一条资产的**绝对路径**（文件不在也照给） */
  assetAbsPath: (assetId: string) => invoke<string>('wb_asset_abs_path', { assetId }),

  /**
   * 加一台机型 = **新建一个 `presets/machines/{ID}.toml`**。
   * 已存在的文件**绝不覆盖**（后端用 `create_new` 原子地占路径）
   */
  addMachine: (id: string, brand: string, display: string) =>
    invoke<MachineList>('wb_add_machine', { id, brand, display }),

  /**
   * 改版本的一格。`value = null` = **清空**，而清空在文件里是**删掉那一行**，
   * 不是写 `tag = ''` —— 后者读成「填过，填了个空」，和「还没填」是两件事
   */
  setVersionField: (
    machineId: string,
    versionId: string,
    field: VersionField,
    value: string | null,
  ) => invoke<MachineList>('wb_set_version_field', { machineId, versionId, field, value }),

  /** 改机型自己的一格。`display` / `brand` 不许清空 */
  setMachineField: (machineId: string, field: MachineField, value: string | null) =>
    invoke<MachineList>('wb_set_machine_field', { machineId, field, value }),

  /**
   * 改品牌的一格（`name` / `logo`）。走草稿（保存后写入），与机型那一套一致。
   * `logo = null` 是**清空**（删键，消费侧回落内置字标）；`name` 不许清空
   */
  setBrandField: (brandId: string, field: 'name' | 'logo', value: string | null) =>
    invoke<MachineList>('wb_set_brand_field', { brandId, field, value }),

  /** 新建一个品牌（id + 显示名；品牌图后配）。**走草稿（保存后写入）**，撞名（含仅大小写不同）当场拒 */
  addBrand: (id: string, name: string) => invoke<MachineList>('wb_add_brand', { id, name }),

  /**
   * **把一台机型挪到另一个品牌下**。只改机型文件的 `brand` 一格（品牌侧是反查）。
   * 目标品牌不存在时如实拒 —— 打错一个字会在盘上留下一个悬空的归属
   */
  moveMachineToBrand: (machineId: string, brandId: string) =>
    invoke<MachineList>('wb_move_machine_to_brand', { machineId, brandId }),

  /**
   * **写一台机型的整张 `[dimensions]`**（六组一起）。走草稿（保存后写入）。
   * 校验在后端：床身宽深必须为正、数字必须有限；全零的可选组由后端写零值（不删子表）
   */
  setMachineDimensions: (machineId: string, dimensions: MachineDimensions) =>
    invoke<MachineList>('wb_set_machine_dimensions', { machineId, dimensions }),

  /**
   * **写一台机型的禁区**。空数组 = 删掉 `forbidden_zones/<id>.toml`
   * （清空是删文件，不是留一个空文件）。每块 ≥ 3 点、块数 ≤ 32 由后端把关
   */
  setMachineZones: (machineId: string, zones: ZonePolygon[]) =>
    invoke<MachineList>('wb_set_machine_zones', { machineId, zones }),

  /**
   * 删这个版本会一起清掉哪些参数记录。**删之前先问这一条。**
   * 返回的是字段 key（`wiping.wiper_x` 这种）—— 那是用户能据以行动的单位
   */
  versionOrphans: (machineId: string, versionId: string) =>
    invoke<string[]>('wb_version_orphans', { machineId, versionId }),

  /** 这一版还挂着哪些资产、谁在引用 —— 删版本会连带删掉它们，确认框里要先摆出来 */
  versionAssets: (machineId: string, versionId: string) =>
    invoke<VersionAssetRef[]>('wb_version_assets', { machineId, versionId }),

  /** 删一个版本。**不可逆**，所以界面上是两步确认 */
  removeVersion: (machineId: string, versionId: string) =>
    invoke<MachineList>('wb_remove_version', { machineId, versionId }),

  /**
   * 改一个版本的 id（**主键**）。参数四张表与归属资产一起搬到新 id；
   * 产物名按新 id 变、旧产物留盘，这一版会判「待重新生成」。
   * 有未保存的参数改动时后端拒绝（先保存再改）
   */
  setVersionId: (machineId: string, oldVersionId: string, newVersionId: string) =>
    invoke<MachineList>('wb_set_version_id', { machineId, oldVersionId, newVersionId }),

  /**
   * 加一个版本。**立刻落盘，没有草稿也没有撤销** ——
   * 逆操作是「删掉那个版本」，所以不为它建一套中间态。
   * 返回的是**重读盘之后**的清单，界面看到的就是落盘的结果
   */
  addVersion: (machineId: string, id: string, name: string) =>
    invoke<MachineList>('wb_add_version', { machineId, id, name }),

  /** 默认视角：一个版本的分组列表 */
  desk: (machineId: string, uid: string | null, tab: string | null, query: string) =>
    invoke<Desk>('wb_desk', { machineId, uid, tab, query }),

  /**
   * **参数台 v2 的整屏数据**（只读，2026-11-02）。
   *
   * 与 `matrix` 并行存在：返回值里**没有「当前值」**，只有 `saved`（保存值）与
   * `savedPinned`。所以新页只能算 `draft ?? saved` —— 值和保存值不可能再被折叠成
   * 同一份数据（旧页三次「徽章乱跳」的病根）。
   */
  paramSheet: (cols: ColRef[], tab?: string | null, query?: string, baseMachineId?: string | null) =>
    invoke<ParamSheet>('wb_param_sheet', {
      cols,
      tab: tab ?? null,
      query: query ?? null,
      baseMachineId: baseMachineId ?? null,
    }),
  previewBulk: (key: string, value: unknown, cols: ColRef[]) =>
    invoke<BulkPreview>('wb_preview_bulk', { key, value, cols }),
  previewAttach: (key: string, cols: ColRef[]) =>
    invoke<AttachPreview>('wb_preview_attach', { key, cols }),
  diffDraft: () => invoke<DiffLine[]>('wb_diff_draft'),

  /**
   * **未保存改动的逐行 diff**：盘上 `presets/` ↔ 影子树。只读。
   *
   * 与 `diffDraft` 并列：那个答"我动了哪些格子"，这个答"文件因此变成什么样"。
   * 每次打开现取一份 —— 影子是被编辑的那个，缓存它就是演出过期内容。
   */
  shadowDiff: () => invoke<ShadowDiff>('wb_shadow_diff'),

  /**
   * **唯一的写入口。** `label` 是给撤销按钮显示的一句话
   * （`撤销：A1 基底 · X 轴偏移`），所以它必须是人话，不是命令名。
   *
   * `refresh` 说「顺带把哪一页给我」：给了就不用在这之后再问一次 ——
   * 一次手势一次 IPC、后端一次派生
   */
  applyDraft: (label: string, patches: Patch[], refresh?: Refresh) =>
    invoke<ApplyResult>('wb_apply_draft', { label, patches, refresh: refresh ?? null }),
  save: () => invoke<SaveResult>('wb_save'),
  /**
   * 重新加载 = 按磁盘上的 `presets/` 重建会话。
   *
   * `discardDrafts` 必须显式为 `true` 才能在有未保存草稿时执行；
   * 否则后端返回 `W_WB_RELOAD_DRAFTS_001`，由界面问人。默认不丢东西。
   */
  reload: (discardDrafts?: boolean) =>
    invoke<Boot>('wb_reload', { discardDrafts: discardDrafts ?? null }),
  discard: () => invoke<BookView>('wb_discard'),
  /* —— 统一编辑事务（2026-10-31）：撤销/重做/状态在服务器侧，前端只按结果重取 —— */
  txnState: () => invoke<TxnState>('wb_txn_state'),
  /*
   * 撤销 / 重做（2026-11-14）。
   *
   * `scope` = 当前页面认的归属 token（`A1` / `A1:FAST261111` / `bundles`…）。
   * 给了就**只撤属于它的一条**：栈顶不是它 ⇒ 一格不动，回 `refused` 让界面说清楚
   * （作者：「我点了我当前这个版本，我撤销它可以撤销到我其他版本的」）。
   * 不给 = 不看作用域（命令行 / 老调用）。
   */
  txnUndo: (scope?: string[]) => invoke<UndoOutcome>('wb_txn_undo', { scope: scope ?? null }),
  txnRedo: (scope?: string[]) => invoke<UndoOutcome>('wb_txn_redo', { scope: scope ?? null }),
  /**
   * **只退一行**（「改了什么」表格里那颗行内撤销）。
   *
   * 传的是那一行的 `level` / `owner` / `key`（`DiffLine` 上现成的三个字段）——
   * 后端按这一格找到旧值写回去，同笔里别的格子一个都不动、也不按撤销栈顺序。
   */
  revertField: (level: string | null, owner: string, key: string) =>
    invoke<UndoOutcome>('wb_revert_field', { level, owner, key }),

  preflight: () => invoke<IssueReport>('wb_preflight'),
  /**
   * 内嵌目录的**修复动作**（检查卡那条「内嵌目录落后」的待办）：
   * 按当前 `presets/` 重算 `src-tauri/src/runtime/catalog.generated.json`。
   * 内容一样就不写 —— 与生成「没变不重写」同一口径。
   */
  regenEmbeddedCatalog: () => invoke<EmbeddedCatalogReport>('wb_regen_embedded_catalog'),
  /** 生成前预演：**只算不写**，界面上「点生成 → 看 diff → 确认」的中间那一步 */
  generatePreview: (scope: BuildScope) =>
    invoke<PreviewReport>('wb_generate_preview', { scope }),
  generate: (scope: BuildScope, force?: boolean) =>
    invoke<GenerateReport>('wb_generate', { scope, force: force ?? null }),
  /** 历次生成的回执（新的在前；应用数据目录，按份数自动清理） */
  receipts: (limit?: number) =>
    invoke<GenerationReceipt[]>('wb_receipts', { limit: limit ?? null }),
  /**
   * **当前发布序号**（只读）：页头常驻显示，不用点进发布闸。
   * 取账本与 `catalog.json` 的最大值；不写盘、不分配号。
   */
  publishTag: () => invoke<PublishTagView>('wb_publish_tag'),
  /**
   * 页头那行序号的**盘上 + 本机**两格（只读盘，不联网）。
   * 本机那格读的是客户端那棵树里 `[mkp_source]` 记的号。
   */
  serialStrip: () => invoke<TagStripView>('wb_tag_strip'),
  /**
   * 页头那行序号的**云端**一格：现拉远端 `preset-data/production/delivery/catalog.json`。
   * 没配 / 拉不到都回 `state`，不抛错 —— 一格读数不该让整页弹框。
   */
  cloudTag: (platform: 'github' | 'gitee') =>
    invoke<CloudTagView>('wb_cloud_tag', { platform }),
  revertPreview: (uid: string) => invoke<RevertPreview>('wb_revert_preview', { uid }),
  /**
   * **发布闸**（第二刀）：十五项逐项结果。
   *
   * ★ 与工作台点【发布】是**同一个 Rust 核心**（`audit::publish_audit`）——
   * 界面只负责画，不负责判。`canPublish` 为假时**不许**往下走
   */
  publishAudit: () => invoke<PublishAudit>('wb_publish_audit'),
  /**
   * **发布事务**（第三刀下半）：唯一对外的发布动作。
   *
   * ★ 它内部串完 `审计 → 生成 → 定稿 → 本地 git → 平台 PR/MR` —— 前端**不再有**
   * 独立的「生成」「创建 PR」按钮。返回的是**阶段快照**（走到哪、停在哪、为什么）。
   * 不给 `opts` 就是默认全开（一次点击走完全程）。
   */
  publish: (opts?: TxOptions) => invoke<PublishTxReport>('wb_publish', { opts: opts ?? null }),
  /** 发布账户现状（只读）：每个平台的仓库地址 / 用户名 / 有无 Token */
  publishAccount: () => invoke<PublishAccount>('wb_publish_account'),
  /** 存一个平台的**发布目标**（仓库地址 + 用户名，进 publish-account.json；**不含 Token**） */
  setPublishAccount: (platform: string, repositoryUrl: string, username: string) =>
    invoke<PlatformAccountView>('wb_set_publish_account', { platform, repositoryUrl, username }),
  /** 存一个平台的 Token（**只进不出**：写凭据文件，返回里没有原值） */
  setPublishToken: (platform: string, token: string) =>
    invoke<PlatformAccountView>('wb_set_publish_token', { platform, token }),
  /**
   * **显式取出**一个平台的 Token 明文 —— 设置页那颗「眼睛」的唯一用途（作者 2026-10-07）。
   *
   * ★ 与 `publishAccount()` 那条状态面**分家**：`PlatformAccountView` 里从来没有 token 字段
   * （判据 `credentials_never_echo_the_token`），这里是另一条**只有人点眼睛才走**的出口。
   * 没配 / 读不出来 = `null`（不抛错）。
   */
  getPublishToken: (platform: string) =>
    invoke<string | null>('wb_get_publish_token', { platform }),
  /** 清一个平台的发布账户（配置 + 凭据一起清；幂等） */
  clearPublishAccount: (platform: string) =>
    invoke<PlatformAccountView>('wb_clear_publish_account', { platform }),
  /** **手动回读**一份 PR/MR 的状态（快照 + 手动刷新；不做后台轮询） */
  publishStatus: (number: number) => invoke<RemoteReview>('wb_publish_status', { number }),
  /**
   * **合并**一份 PR/MR（squash）—— 人在回执屏上**显式点过**才调。
   *
   * ★ 口径（作者 2026-10-04 拍）：一律 squash；**不强制等 CI** —— "CI 没跑完 / 已经红了"
   * 的二次确认在界面做，这里不重复设闸。合完返回**回读后的真状态**（应落到 `merged`）。
   */
  mergeReview: (number: number, platform?: string | null) =>
    invoke<MergeOutcome>('wb_merge_review', { number, platform: platform ?? null }),
  /**
   * **手动补同步**：把 GitHub main 补推到 Gitee main。
   * 正常路径是 GitHub Actions 自动镜像；这条只在人主动点「手动补同步」时才调，
   * 结果（已推 / 已是同一版 / 未配置 / 失败）如实回显，不许静默当成功。
   */
  syncMirror: () => invoke<MirrorSync>('wb_sync_mirror'),
  /** 发布历史（只读）：最近若干次「交付预设」事务的回执，**最新在前** */
  publishHistory: () => invoke<PublishHistory>('wb_publish_history'),
  /** 在系统浏览器里打开一个 **http(s)** 链接（回执屏的「查看 PR」；别的形状后端会拒） */
  openExternal: (url: string) => invoke<void>('wb_open_external', { url }),
  /** 在文件管理器里打开一个**目录**（路径由后端 DTO 给，界面不自己拼） */
  openPath: (path: string) => invoke<void>('wb_open_path', { path }),
  /** 交付前看一眼（只读）：会不会拦、会提交哪些文件 */
  previewPreflight: () => invoke<PreviewPlan>('wb_preview_preflight'),
  /** 生成并交付当前预览版本（= 授权这一趟的本地 commit + tag，不推送） */
  /** 派一趟交付到后台，**立刻返回**（进度靠 `previewProgress` 轮询 / 事件） */
  previewDeliver: () => invoke<void>('wb_preview_deliver'),
  /** 当前交付进度（不阻塞） */
  previewProgress: () => invoke<PreviewProgress>('wb_preview_progress'),

  /* 「发布快照」：只动 target/local-release 覆盖层，不碰 preset-data/production/delivery、不打 tag */
  /** 当前快照状态（只读） */
  publishSnapshotStatus: () => invoke<PublishSnapshotStatus>('wb_publish_snapshot_status'),
  /** 拍一份当前状态的快照（已有快照会拒绝） */
  publishSnapshotTake: () => invoke<PublishSnapshotStatus>('wb_publish_snapshot_take'),
  /**
   * 派一趟真编到后台：抬号 → 编译安装包 → 写本地清单，立刻返回。
   *
   * `version` 留空 = 快照基准 +1；填 `14` / `0.0.11-preview.14` 就按指定号模拟。
   * 必须比基准新，后端当场拒（客户端只认严格更新的版本）。
   */
  publishSnapshotApply: (version?: string) =>
    invoke<PublishSnapshotStatus>('wb_publish_snapshot_apply', { version: version ?? null }),
  /** 真编进度（不阻塞，界面轮询） */
  publishSnapshotProgress: () => invoke<SnapshotApplyProgress>('wb_publish_snapshot_progress'),
  /** 还原到拍快照时的状态，并删掉快照 */
  publishSnapshotRestore: () => invoke<PublishSnapshotStatus>('wb_publish_snapshot_restore'),
  /** 丢掉快照：不还原，直接清掉登记与产物（这一版要留着继续做时用） */
  publishSnapshotDiscard: () => invoke<PublishSnapshotStatus>('wb_publish_snapshot_discard'),

  /**
   * **发布软件版本的闸**（第四刀）—— **只读**，一个字节都不写，点几次都没副作用。
   *
   * ★ 它与「交付预设」的闸（`publishAudit`）是**两道不同的闸**：这道看的是
   * 分支 / 工作区 / 版本号一致 / tag 有没有被占 / 平台支不支持软件 Release。
   */
  releasePreflight: (version?: string | null) =>
    invoke<ReleasePreflight>('wb_release_preflight', { version: version ?? null }),
  /** 这一代发布到哪一步（只读；发布只在命令行那一条路上） */
  releaseState: (version?: string | null) =>
    invoke<ReleaseStateView>('wb_release_state', { version: version ?? null }),
  /** 软件版本发布历史（**与 `publishHistory` 不是同一本账** —— 两条链分开记） */
  releaseHistory: () => invoke<ReleaseHistory>('wb_release_history'),
  /** 本分支最近提交（发布历史第三栏；只读、不联网，`limit` 后端夹到 1..=20） */
  recentCommits: (limit?: number) =>
    invoke<CommitRow[]>('wb_recent_commits', limit === undefined ? {} : { limit }),
  /**
   * **发布提示词**（只读）：一句话说清走哪条命令、它会自己判断什么。
   */
  releasePrompt: () => invoke<string>('wb_release_prompt'),

  /**
   * **本地测试源（开发）** —— 起 / 停 / 查那颗按钮背后的 `npm run preset-source:dev`。
   *
   * ★ 它**只起服务**（`127.0.0.1:8787`），**不碰客户端**（作者 2026-10-08 裁决：
   * 「这不就是单开一个服务吗？我自己输入这个地址就可以」）—— 地址由人去客户端
   * 「设置 → 高级设置 → 预设数据源 → 自定义地址」填一次（保存即生效）。
   * 想连客户端 dev 一起起：那在命令行里，`npm run dev:test-update`。
   *
   * ★ `start` **同一份幂等**（已经在端它就不动）、**换了源则换源重启**（先整棵收掉
   * 再以新的起 —— 一次点击一件事）；那一份还没派生 / 还没生成时**如实拒绝**，
   * 而且是在**杀掉手上那一份之前**就拒绝（选错了不该把正在跑的服务带下水）；
   * 被占着时**如实拒绝**并点名那个端口（`conflicts` 摆着是谁）；
   * `stop` 收掉**整棵进程树**，把端口让出来。三条都**不写任何配置**。
   *
   * ★ 端的只有 **`delivery` = 当前交付**（就是你刚生成出来的那一份），于是
   * 「改参数 → 生成 → 客户端检查更新 → 看到本地新版」这条闭环在本地整条走得通。
   * 端出去时发布序号**自动 +1**（见 `dev_source` 的
   * `BUMP_ENV`）—— 客户端看到的就是正常的"云端发了下一版"。
   */
  devSourceStatus: () => invoke<DevSourceStatus>('wb_dev_source_status'),
  /* ★ 2026-11-06：不再收"端哪一份"—— 只有一条（当前交付），本地发布那层由后端
     按"目录里有没有清单"自动叠。参数留着会让人以为还有得选。 */
  devSourceStart: () => invoke<DevSourceStatus>('wb_dev_source_start'),
  devSourceStop: () => invoke<DevSourceStatus>('wb_dev_source_stop'),
  /**
   * **停掉占着某个端口的那个进程**（那张卡上的「停掉它」）。
   *
   * ★ 把当时看到的 `pid` 一起交回去 —— 后端**重新问一次"这个端口现在是谁的"**，
   * 对不上就拒绝动手（PID 会被复用）。端口上没人了时幂等成功。
   */
  devSourceClearConflict: (port: number, pid: number | null) =>
    invoke<DevSourceStatus>('wb_dev_source_clear_conflict', { port, pid }),

  /**
   * **开发台**（`app::devsim`）—— 客户端界面触发器。
   *
   * `devSimScenes` 列清单（界面照它分类摆按钮），`devTrigger` 把「显示哪一格」发给
   * **客户端进程**（走 hook 那条 loopback）—— **真正的客户端窗口**显示那一格并置顶。
   * 不读 G-code、不跑管线、**不落任何记录**；客户端没开时如实报错（不拉进程）。
   *
   * 只在 workbench 构建里存在（正式包编不到）。
   */
  devSimScenes: () => invoke<DevScene[]>('wb_dev_devsim_scenes'),
  devTrigger: (scene: string) => invoke<void>('wb_dev_trigger', { scene }),

  /**
   * **开发台 · 故障注入**（`app::devfault`，2026-10-19）—— 与上面那两条是
   * **相反的两件事**：那是"打开一格界面"（不动后端），这是"让后端失一次真"（不动界面）。
   *
   * `devFaults` 列清单；`devFaultArm(id)` 把那一档错装到它对应的 **API 方法**上 ——
   * 客户端进程**按 id 自己造那条错**（真值同一份代码），于是客户端里**所有**走这个
   * 方法的界面都会真的报错：真组件 / 真按钮 / 真文案 / 真错误码。
   * `devFaultClear()` 卸下，客户端恢复。
   *
   * 只在 workbench 构建里存在。
   */
  devFaults: () => invoke<DevFault[]>('wb_dev_faults'),
  devFaultArm: (id: string) => invoke<void>('wb_dev_fault_arm', { id }),
  devFaultClear: () => invoke<void>('wb_dev_fault_clear'),

  /**
   * **开发台 · 运行真实后处理**（`app::devreal`，2026-10-19）—— 与上面两块**都不重叠**：
   * 场景表是"打开一格界面"（不动后端），故障注入是"让后端失一次真"（不动界面），
   * 这一条是**真的跑一趟管线**。
   *
   * 选一份预设 + 一份测试 G-code ⇒ 起一个**真的钩子子进程**（`--Toml` + `--Gcode`，
   * 与切片器注册的那一行同形）⇒ **客户端窗口**跑真预检、真进度、真问句、真落盘、真归档。
   * 界面上**没有任何预览标记**（`preview` 恒 false），那几颗真业务按钮（停止 / 后台运行 /
   * 强制继续 / 终止）**点了真的有用** —— 真有一条钩子进程连着。
   *
   * ★ **不加协议变体、不改产品逻辑**：复用真机那条入口即可（见 `app::devreal` 模块头）。
   * ★ 命令**立刻返回**，不等那一趟跑完 —— 进度看客户端窗口。
   * ★ 返回的 `gcode` 是**副本**落点（真后处理原地覆盖，源文件不动）。
   * ★ 客户端没开 / 文件不对：如实报错，不替你拉进程、不替你猜文件。
   *
   * 只在 workbench 构建里存在。
   */
  devRunReal: (toml: string, gcode: string) => invoke<DevRunAck>('wb_dev_run_real', { toml, gcode }),

  /**
   * **开发台 · 真实后处理测试矩阵**（`app::devmatrix`，2026-10-19）。
   *
   * 与上面「单趟」是同一件事的两种用法：单趟 = 你自己挑两份文件跑一次；
   * 矩阵 = **六档确定性输入**，一键串行跑，每档一个**独立临时根**，跑完按真凭据判定。
   *
   * ★ 判定只读该档目录里那条执行记录（`user/gcode_history/<日期>/<id>_meta.json`）的
   * `error` / `cancelled` / `relocation` —— 不看退出码猜、不由界面"认为"成功。
   * 尤其是**碰撞档**：没有 `relocation` 就判失败（撞没撞由记录说话）。
   * ★ **问句档不代答**：机型不匹配 / 挪塔碰撞 / 取消要你在客户端窗口里真操作，
   * `current` 会一直指着那一档，直到你答完或它超时。
   * ★ 数据全落 `<repo>/target/dev-run/matrix/`，正式数据目录一个字节不动；
   * 代价是这一趟**不进报告页/历史**（客户端在自己那棵树找不到记录）。
   */
  devMatrixCases: () => invoke<MatrixCase[]>('wb_dev_matrix_cases'),
  devMatrixState: () => invoke<MatrixState>('wb_dev_matrix_state'),
  /** 传空数组 = 跑全部；立刻返回，进度轮询 `devMatrixState` */
  devMatrixStart: (ids: string[]) => invoke<void>('wb_dev_matrix_start', { ids }),
  /** 清空矩阵临时根（有任务在跑会拒绝）；返回删掉几个目录 */
  devMatrixClear: () => invoke<number>('wb_dev_matrix_clear'),

  /**
   * 复制已有版本（b05 Task 14.3 / doc §4.3 第 2–5 步）：**只写版本定义**。
   * 除 id 与名称外各格照抄模板（套餐指向、三册译名、角标、说明、备注、版图）——
   * `tag` / `description` 不给就是照抄。返回刷新后的清单
   */
  copyVersion: (machineId: string, templateVersionId: string, id: string, name: string, tag?: string, description?: string) =>
    invoke<MachineList>('wb_copy_version', {
      machineId, templateVersionId, id, name,
      tag: tag ?? null, description: description ?? null,
    }),

  /**
   * 复制参数正文（b05 Task 14.5 / doc §4.3 第 7 步）：取模板版本的**完整有效配方**
   * 钉成新版本的显式覆盖 —— **复制为独立版本，后续修改互不影响**。
   * 缺失的参数不伪造（模板有效配方里没有的键继续继承 defaults）。
   * 返回写入的键数。**前提**：新版本定义已存在（先 copyVersion）
   */
  copyRecipe: (machineId: string, templateVersionId: string, newVersionId: string) =>
    invoke<number>('wb_copy_recipe', { machineId, templateVersionId, newVersionId }),

  /**
   * 对照基线 diff（b05 Task 14.9 第①步，**只读**）：九份产物 vs 基线目录，
   * `status` ∈ `same | changed | missingBaseline`。**人看过这份清单再点同步**
   */
  baselineDiff: () => invoke<BaselineDiffEntry[]>('wb_baseline_diff'),
  /**
   * 同步对照基线（b05 Task 14.9 第②步，**显式写入动作**）：落点闸在
   * `preset::sync_baseline` 内部（只认真 fixtures 或系统临时目录）。
   * 内容相同的跳过，返回真正写入的份数
   */
  syncBaseline: () => invoke<number>('wb_sync_baseline'),

  /**
   * 交付目录的残留清单（b05 Task 13.4）：「不在本次交付集合内」的文件。
   * **发布被残留拦下时先看这一条** —— 残留会被消费端真的下载到
   */
  distStrays: () => invoke<string[]>('wb_dist_strays'),
  /**
   * 清理残留（b05 Task 13.5）：走 `workbench/.trash/delivery/` 回收（保留相对路径），
   * **不直接删**。清理完重新发布即可
   */
  cleanDistStrays: () => invoke<number>('wb_clean_dist_strays'),
  /**
   * **交付读数**（只读）：交付集合里每一份的现况（已生成 / 待更新 / 未生成）、
   * 目录登记漂移（改了 3MF 之后的那条提示）与两份清单的时间。
   *
   * 名单就是发布闸判残留用的那份集合 —— 界面不另拼一份"大概有这些"
   */
  deliveryFiles: () => invoke<DeliveryStatus>('wb_delivery_files'),
  /**
   * 看一份交付文件的**盘上原文**（只读）。只认交付集合里的路径；
   * 盘上还没有（还没生成 / 还没发布）时如实报错
   */
  deliveryFile: (rel: string) => invoke<string>('wb_delivery_file', { rel }),
  /**
   * **交付检查**（②，只读）：交付文件具不具备定稿条件、定稿会把 `manifest.json`
   * 改成什么、每条问题能不能在这里修。
   *
   * ★ 它**不是**发布阶段：不写 `manifest.json` / `source.json`、不动账本、
   * 不推进 `publishTag`、也不要求工作区干净。真正的确立身份只在发布事务里。
   */
  finalizePreview: () => invoke<FinalizePreview>('wb_finalize_preview'),
  /**
   * **更新发布凭据**（②，唯一会写盘的那一步）：按盘上真字节重算 SHA / size 并写回
   * `manifest.json`。
   *
   * ★ 只动这一份：不写 `source.json`、不重算 `catalog.json`、不推进 `publishTag`、
   * 不提交 Git。交付集合没收敛 / 目录不是当前代时后端**整笔拒绝**，一个字节都不写。
   */
  updatePublishCredentials: () => invoke<CredentialUpdate>('wb_update_publish_credentials'),

  /**
   * 写系统剪贴板：与客户端同一条 Rust 命令（`copy_text`）。
   *
   * ★ 不用 `navigator.clipboard`：它要看用户手势，先 await 过 IPC 的按钮会被拒
   *   （见 `ipc::copy_text` 的头注）。
   */
  copyText: (text: string) => invoke<void>('copy_text', { text }),
}
