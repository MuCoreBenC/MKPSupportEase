/*
 * 预设（去标题 + 列随类型变 + 常驻操作列 + 两种「生效」分开）。
 *
 * # 版面
 *
 * ```
 * ┌MKP 配置│切片器配置┐ ┌本地│云端┐ [搜索…]                            ← 第一排（两档一致）
 * MKP   ┌● 已应用 A1.toml · A1 │ ▽ A1 ▾┐  共 4 项 │ 云端 9 · 本地 6    ← MKP 第二排
 * 切片器 ┌▽ 喷嘴 0.2 · 层高 0.12 │ ▽ A1 ▾┐  共 27 项 │ 仓库 27 · 本机 9 + 本地 5  ← 切片器第二排
 * 名称            机型   版本    时间   来源   操作
 * A1.toml         A1    标准版  09-14  云端   已应用
 * ├────────────────────────────────────────────┤
 * 右键任意一行还有…                                              ← 页脚（只剩右键提示）
 * ```
 *
 * **融合 pill（G07-1 收编，A44 三轮定稿；2026-10-04 进产品）**：原来的「机型下拉
 * （`PresetPicker`）+ 已应用状态条 + 定位按钮」三件并成一颗 PresetStatusPill ——
 * 左拍「● 已应用 A1.toml · A1」是信息（带「已应用」两个字，作者第二轮点名保留），
 * **点它 = 定位**：清掉机型筛选、把正在生效那行滚到眼前闪一下，不写「定位」两个字
 * （作者第三轮）；右拍「▽ A1 ▾」是**机型筛选**（漏斗菜单，有「全部机型」一档）——
 * 机型是**筛选**，不是切换（作者第二轮纠正：「这个是个筛选的……不能再用抽屉了」）。
 * 三个事实（在生效的是谁 / 怎么找回它 / 看哪个机型）融进一颗件，机型信息从此只出现
 * 这一次 —— `PresetPicker` 下拉整个退场。
 *
 * 切片器没有「已应用」，早先因此没做成 pill（机型筛单独住筛选区第一行）。
 * 作者 2026-10-10 裁决：「我希望做成 MKP 那样的」—— 切片器档也有了自己的那颗
 * （`PresetSlicerPill`）：左拍「▽ 喷嘴 0.2 · 层高 0.12」（点开同时给两组）、
 * 竖线、右拍机型筛选（同一个 `PresetMachineFilter`）。原先那三颗常驻下拉
 * （机型 / 喷嘴 / 层高；作者：「它 3 个筛选感觉很讨厌，特别讨厌」）随之退役；
 * 两档第二排从此同构：左一颗 pill、右边顶到右线的计数台账。
 *
 * **「撤销应用」恢复（作者 2026-10-10 裁决，推翻 2026-10-04 的那一条）**：正在使用的
 * 那一行，右键菜单里那一格**不再是灰掉的「在用」，而是可点的「取消使用」** ——
 * 作者：「它需要一个取消使用的按钮，而不是说这个灰色的在用」。走的还是照旧在的
 * `clear_active_preset`（`data.clearApply`）：撤下的只是"哪一份在生效"这个指向，
 * **磁盘上一个字节都不动**；撤完 pill 左拍回到「还没有使用任何预设」。
 *
 * **计数与台账的住处（2026-10-04 定稿）**：MKP 档恒住工具栏第二排（pill 右边，
 * 台账顶到右线）—— 工具栏恒两排：第一排 类型分段 / 位置分段(右) / 搜索，第二排
 * pill + 计数台账，不再随窗宽换摆法。页脚与右键提示同行；切片器的筛选排本来就满
 * （喷嘴 / 层高 chips），它的计数与台账任何档都住页脚。
 *
 * **「参数对比」的入口 = 右键两下（2026-10-10 作者规格）**：顶部那颗常驻按钮退役
 * （作者：「参数对比几个字，我们去掉了……答案是右键选择一个，然后再选择另外一个，
 * 就去对比」）—— 右键第一份点「参数对比」、再右键另一份点「与「X」对比」就开台，
 * 那两份直接选中（台子本身照旧：打开后还能勾第三份）。工具栏第二排从此只剩
 * pill + 台账两样，而且**这一排不折行**（`.tbRow`）：窄窗先收 pill 的左拍
 * （文件名省略号吸收），台账永远与 pill 同一行、顶到右线。pill 的宽**不封死**：
 * 随窗口宽窄变、也随文件名长短变（作者第三轮：「那个最大的长度宽度啊，它可以随着
 * 这个软件窗口的变化而变化，反正这个不能换行就是了」）；**右拍筛选一寸不让**。
 *
 * **页面里没有「预设」这两个字** —— 顶栏已经把「预设」高亮了，页面里再写一遍是重复。
 *
 * 上一版表格上方有**四条**横带（页头 / 机型版本 / 分段 / 提示），每条都 `flex-shrink: 0`，
 * 挤掉的全是表格 —— mini 档实测表格只剩 40px，表头自己就 34px，一行都露不出来。
 * 这一轮前三条压成一条工具条（窄档折两行），删掉的四样各有理由：
 *
 *   「预设」标题                 顶栏已经高亮了「预设」，重复
 *   副标题「本地的就是本地的…」  那是设计说明，不是数据。规则要靠界面本身说清
 *   「待下载 N 个」              它按机型算，而当前这张表是「MKP · 本地」—— 两个口径，
 *                                数字和眼前的表对不上，那就是噪音。云端表每行自己标
 *                                「未下载 / 已下载」，够了
 *   「演示：当成本地有」开关      作者说删
 *
 * 右上角那个数是**当前这张表的真计数**（筛后）：「共 N 项」。不是「本地 4 · 云端 9」那种
 * 两个口径并排 —— 眼前只有一张表，报第二张表的数只会让人去对一个看不见的东西。
 * 搜索框里原来还有一枚「命中 N 条」，和「共 N 项」是同一个数，删掉了：同一个数字写两遍，
 * 哪天算法改了就会有一处忘记跟。
 *
 * 它右边那格台账：**两个数跟着当前类型档走**（MKP 档数 MKP 的、切片器档数切片器的；
 * 图标 / 模型不归这一页，哪个数里都没有它们）—— 全 catalog 的数字混进某一档的语境里
 * 只会让人对不上（作者 2026-10-02 点名「仓库 9」）。MKP 档是「交付预设 · 我的」，
 * 切片器档是「仓库 · 本机 · 本地」。
 *
 * # 本地 / 云端是**两张互不相干的表**（两种类型都有这一对，2026-10-09 恢复）
 *
 *   本地表  我这台机器上真有的东西 —— 没有网也看得见、改得动、用得上。
 *           MKP：只有你自己那份本地文件（`presets-local/`）；切片器：云端副本 + 本地文件
 *   云端表  云端现在提供什么 —— MKP：目录里每一份预设一行，按来源记录说"我这边怎么样"
 *           （未获取 / 本地已有 / 有新版），动作是「下载」/「更新」（都**不改当前使用**）；
 *           切片器：菜单上的云端文件，行尾标「已下载 / 未下载」。仅归档的一处都不出现
 *
 * 两张表各回答一个问题，不合流。MKP 档里一个云端条目同时出现在两张表上不是重复：
 * 云端那一行说"云端有这个、我要不要拿"，本地那一行说"我手上这份能不能用"。
 *
 * # 两种类型的「生效」是两件不同的事
 *
 * ```
 * MKP     生效 = 设为当前配置       applyPreset()    在用 / 未使用     操作 [使用]
 * 切片器   生效 = 放进切片器目录     copyToSlicer()   已放入 / 未放入   操作 [放入]
 * ```
 *
 * 切片器 profile 光下到本机没用 —— 它得躺在切片器自己的 profile 目录里才生效。
 * 这两个写在**假后端只改内存，刷新页面还原**，所以提示条里把这一句说出来。
 *
 * # 这一页说的话，逐个交代来源
 *
 *   文件清单 / 路径 / 类型   `api.getPresetFiles()`                      真（20 个）
 *   套餐内 / 可单下          `PresetFileInfo.delivery`                   真（14 默认 / 6 可选）
 *   属于哪个机型版本         `api.getVersionFiles()` + `machineIds`      真（就是「版本」那一列）
 *   本机有哪些云端文件       `api.getLocalFiles()`                       **演示集合**（假后端没有文件系统）
 *   我自己的文件             `api.getLocalPresetFiles()`                  真（**本地文件**：扫 `presets-local/`，盘当底账）
 *   本地那份的正文           `api.readLocalPresetText()`                  真（只读；抽屉里看，读不出来照实说）
 *   已应用                   唯一底账 run/active-preset.json  真（**全局唯一**，落 Internal 根，刷新还在）
 *   已放入切片器             `api.getSlicerCopied()`                     真（扫每个账号目录，起始 1 个）
 *   喷嘴 / 层高              `PresetFileInfo.{nozzle,layerHeight}`       真（**只有切片器有，所以只有切片器那张表里有这两列**）
 *   时间 / 大小              `PresetFileInfo.{modifiedText,sizeText}`    **假后端按 path 稳定推的演示值**，前端一行不编
 *                            （交付行的大小是**真值**：catalog 登记的那个字节数）
 *   与出厂不同 N 项          `getMachineParams` 里 origin === 'variant'  真（按已应用那个机型+版本算）
 *   暂不支持                 `VersionFiles.incomplete` + `missing[]`     真（只有 A2L）
 *   应用 / 复制              应用：唯一底账一个口（交付行合流，IPC 落 run/）
 *                            复制：`api.copyToSlicer()`，改假后端内存、刷新还原
 *   置顶                     localStorage `STORAGE.clientPresetsPinned`  **纯前端**，真的能用
 *   展开详情（点行）          上面那些字段的汇总                          **纯前端**，真的能用
 *   **下载 / 更新**（MKP 云端行） `api.fetchCloudPreset()`                真（取回云端当前版 + 落一份你的本地文件；
 *                            两个词是同一条路，差别只在本地有没有 / 换没换版。**不改当前使用**）
 *   **下载 / 更新**（交付行） `api.downloadCatalogFile()` → 下载管道          真（落 `mkp/`；**过程水位**照说，
 *                            需更新时走**同一条管道** —— 旧份自动归档，没有第二个命令）
 *   **批量**（云端表那一行）   **退役**（作者 2026-10-10：云端与本地一样，只逐份下载 / 更新）——
 *                            能力照旧在数据层（`fetchCloudPreset` / `downloadPresetBatch`），没有界面入口
 *   交付行的状态              `getDownloadedFiles` + `getStaleFiles`        真（三个读合起来才够四态：
 *                            + `getDeliveryTrust` —— 未下载 / 已下载 / 旧版本 / 内容异常，
 *                            见 `PresetFileState`）
 *   **编辑文件**（本地文件）  `api.beginTextEdit()` + `commitTextDraft()`  真（初稿 = **盘上那份文件的字节**：
 *                            `putTextDraft` 边改边存；保存 = **整份原子写回本地那份自己**（不产生第二份）。
 *                            **盘上那份直到点保存才被碰** —— 判据逐字节盯着；
 *                            参数页未保存的改动**不进来**（两条草稿分开存，2026-10-10））
 *   **重命名 / 删除**（本地文件） `api.renameLocalPreset()` / `deleteLocalPreset()` 真（第十层：只动名字，
 *                            字节一个不动；使用中指针与该份草稿跟着改名。删=进回收站，可恢复；
 *                            正在使用 / 还有草稿的不给删 —— 原因原话来自后端）
 *   **复制**（本地文件）      `api.copyLocalPreset()`                        真（第十一层：本地文件 → 本地文件，
 *                            按字节复制、来源记录原样带过去；名字由程序起 `<原名> copy.toml`
 *                            （重名依次 `copy 2`…，见 `duplicateNameOf`）；不覆盖、不碰使用中指针与草稿）
 *   **导入（第十二层）**      `FileImportProvider`（App 层）               真（通用导入入口 ——
 *                            **拖拽进窗口**；重名开改名那一格。工具栏的「导入文件…」
 *                            按钮已退役（作者 2026-10-04：几乎不需要导入），选择器能力照旧在 App 层）
 *   **下载**（云端行）        `api.downloadFiles()`                       抛未实现，界面照实说（不编假进度条）
 *   **在 Finder 中显示**（本地文件） `api.revealInFolder()`                  真（第十三层：打开系统文件管理器**并选中**；
 *                            平台话术在 Windows 上是「在文件资源管理器中显示」。之后复制 / 压缩 / 发人随用户）
 *   **复制链接**
 *                            ——                                         **契约里连签名都没有**，就地说缺什么
 *
 * 数据与判定都在 `presetTree.ts`（纯函数）与 `usePresetData.ts`（三态加载 + 两张表），
 * 这个文件只管版面与动作。
 *
 * # 提示条那一格是约定
 *
 * 表格上方那一条：**以后所有提示与错误都走这个位置**，一次只显示一条，后来的替换前面的，
 * 带一个 × 手动关。不做自动消失 —— 「契约里还没有这个方法」这种话消失了就等于没说过。
 */

import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
/* 内联自定义属性（`--scrollbar-pad`）要一个 `as CSSProperties` —— 见 `.editBody` 那一处 */
import type { CSSProperties } from 'react'
import { api, errorText, isAppError } from '../../api'
import { startOp, type OpHandle } from '../log/op'
import { msg, useT, useText } from '../../i18n'
import type { StringKey, Text, Tr, Vars } from '../../i18n'
import type {
  ArchivedFile,
  DeletedPresetRecord,
  LocalPresetFile,
  PresetFileHistoryPresetRef,
  PresetTextChanged,
  PresetTextMissing,
  RecoveryEntry,
  ReplaceLegacyResult,
  UpdateReason,
} from '../../api'
import { longStatText } from '../store/package'
/*
 * 这一页那几个框**统一用居中模态框**（作者 2026-10-10：「他全部都用这个右侧的抽屉，
 * 这完全不对，改成模态框」）。挂载点不变 —— 仍挂在 `.main` 里，遮罩只盖内容区，
 * 底栏与窗口右下角的 resize 手柄照旧点得着（Modal 自己那条约定）。
 */
import { HeadNote, Modal } from '../../components/modal'

/**
 * **「这一行为什么不能删」**（`undefined` = 能删）。
 *
 * 提在模块级、把 `tr` 当参数，是为了让引用它的那个 effect 能老实声明依赖：
 * 以前它是组件里的一个闭包，effect 只能靠 `eslint-disable` 闭嘴
 * —— 那正是"依赖漏声明"最容易藏身的地方（2026-10-28 扫 lint 时抓出来的）。
 *
 * 云端仓库文件（`asset`）的本地副本不给删：它们走资源那一套命令，删了没人补得回来。
 */
function removeWhyNotOf(tr: Tr, row: PresetTableRow): string | undefined {
  return row.origin === 'asset' ? tr('presets.page.why.remove') : undefined
}
/* 通用导入入口（第十二层，停在 App 层）：这一页消费它的 revision（拖拽导入照常生效） */
import { useFileImport } from '../import/useFileImport'
import { useDevPreview } from '../dev/useDevPreview'
import { usePresetUsage } from '../state/usePresetUsage'
/* 设置页那一格的唯一状态源：「复制出来的也跟着云端更新」与「下载之后自动使用」 */
import { deliveryMutated } from '../state/deliveryState'
import { presetPrefEnabled, usePresetPref } from '../state/presetPrefs'
import { useActionGuard } from './useActionGuard'
/* 「正文草稿被别处作废」那一嗓子（参数页保存时发）：编辑器还开着就按新内容重开 */
import {
  draftMutated,
  lastTextDraftDroppedPath,
  useTextDraftDrop,
} from '../state/draftState'
import { FieldLayer } from '../../components/field'
import { Switch } from '../../components/switch'
import { ContextMenu, useContextMenu } from '../../components/menu'
import type { ContextMenuEntry } from '../../components/menu'
import type { IconName } from '../../components/Icon'
import type { Density } from '../../hooks/useDensity'
import {
  comboOf,
  FOOT_MENU_HINT_KEY,
  REVEAL_LABEL_KEY,
} from '../../hooks/usePlatform'
import Icon from '../shell/icons'
/* 工具栏那颗刷新走**全站字形表**（`components/Icon` 的 `refresh`）——
   外壳那套 `shell/icons` 只有导航与窗口那几枚，没有它 */
import Glyph from '../../components/Icon'
/* 「按下沉、松开回位」—— 全站一套手感（见那个文件的头注） */
import { pressDown, pressUp } from '../shared/press'
import { useClientKnownFields, useClientVersion } from '../shared/clientVersion'
/* 下载过程与逐份结局的措辞（`shared/download.ts`）—— 同一件事一处文案 */
import { tickText } from '../shared/download'
/* 「复制后处理脚本」全站那一份（与标题栏 MKP 字标、首页那颗同一个出口）—— 见那个文件的文件头 */
import { copyPostProcessScript } from '../postprocess/copyScript'
/* 全站通知（右上角那三格通知中心）："改动没保存"这类跨一步的话要说得比提示条响
   —— 没有 index，全站都按这个文件引（与 `copyScript` / `PageSettings` 一致）。
   `dismiss` 给下面那个"只留一条"的小封装用 */
import { dismiss, notify } from '../notify/notify'
/* 「右键某一份预设 → 打开它的参数」那一屏（2026-10-09）。它里面就是参数页本身 */
import PresetParamsModal from '../params/PresetParamsModal'
/* 多选底栏那颗「备份选中」复用设置页同一个备份框（整库备份+三开关，见 BackupModal） */
import BackupModal from '../settings/BackupModal'
import CompareModal from './CompareModal'
import ReplaceLegacyModal from './ReplaceLegacyModal'
import HistorySnapshotsModal from './HistorySnapshotsModal'
import PresetTransactionsModal from './PresetTransactionsModal'
import PlacementsModal from './PlacementsModal'
import TextDiffModal from './TextDiffModal'
import PresetScopeBar from './PresetScopeBar'
import PresetStatusPill, { PresetSlicerPill } from './PresetStatusPill'
import PresetTable from './PresetTable'
import ComboField from './ComboField'
import {
  ARCHIVE_DRAWER,
  ARCHIVE_TIME,
  ARCHIVE_WHY,
  ASSET_USE_TEXT,
  /* 撞名那一格的文案（a04：不覆盖、不静默，问用户要不要导入 + 自动改名） */
  IMPORT_TAKEN_TEXT,
  EDIT_TEXT,
  HEAD_LOCKED,
  LOCAL_COPY,
  LOCAL_DRAWER,
  LOCAL_RENAME,
  PARAMS_TEXT,
  RESTORE_DEFAULT_NAME,
  defaultNameAvoiding,
  defaultNameOf,
  duplicateNameOf,
  isMainCopy,
  localCountOfAxis,
  treeCountOfAxis,
  STATUS_TEXT,
  UNSUPPORTED_TEXT,
  /* 「下载」那个词只有一处（`UPDATE_ACTION_TEXT`）—— 右键菜单与操作列那颗按钮不许各写一个 */
  UPDATE_ACTION_TEXT,
  sizeTextOf,
  /* 重命名框：主名与后缀拆开（后缀灰色贴在行尾、不可改） */
  splitFileName,
  CLOUD_STATE_TEXT,
  downloadedReleasesByFileOf,
} from './presetTree'
import { derivePresetStateOf } from './presetDerivedState'
import type {
  LocateLink,
  LocateTarget,
  PresetKindAxis,
  PresetScopeAxis,
  PresetLocalRow,
  PresetTableRow,
} from './presetTree'
import { usePresetData, usePresetPage } from './usePresetData'
/* 正文的**语法着色**（自己写的词法，不引插件）—— 见那一份的文件头 */
import { splitHeader, tomlTokens } from './tomlPaint'
import { diffSummary, lineDiff } from './textDiff'
/* 「滚到某一行」：全仓那一套（演 transform），见那个文件的头注 */
import {
  highlightElement,
  LOCATE_TOTAL_MS,
  locateIntoView,
} from '../../components/scroll/locate'
import s from './PagePresets.module.css'


/**
 * 「云端」那颗刷新在走时**转起来的那一圈**（作者 2026-11-11：「加一下旋转的动画呀」）。
 *
 * ★ 动效走 **WAAPI**（`element.animate()`），不走 CSS animation —— WKWebView 上
 *   CSS 动画不播，全站都这么绕（同 `PresetTable` 的 `BusySpin`、`postprocess/HANDOVER.md` §4）。
 * ★ 先 `cancel()` 上一轮：同一个元素上叠两轮，停下时可能停在半路。
 * ★ `prefers-reduced-motion` 时干脆不转 —— 不转的双箭头照样读得出"这是刷新"。
 * ★ **只转里面那一层**（图标自己），按钮的圆在这一圈之外，不跟着甩。
 */
function RefreshSpin({ busy }: { busy: boolean }) {
  const ref = useRef<HTMLSpanElement | null>(null)

  useEffect(() => {
    const el = ref.current
    if (el === null || !busy) return
    if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) return
    el.getAnimations().forEach((a) => a.cancel())
    const anim = el.animate([{ transform: 'rotate(0deg)' }, { transform: 'rotate(360deg)' }], {
      duration: 900,
      iterations: Infinity,
      easing: 'linear',
    })
    return () => anim.cancel()
  }, [busy])

  return (
    <span ref={ref} className={s.tbRefreshSpin} aria-hidden>
      <Glyph name="refresh" size={14} />
    </span>
  )
}

/**
 * 刷新那一颗的四种回执（**长在按钮自己身上**，见 `refreshAll`）。
 *
 *   `busy`   正在取 —— 图标转着，胶囊上写「刷新中…」
 *   `same`   本地与云端都没变化 —— 「已刷新」
 *   `synced` 云端目录换过了 —— 「已更新」
 *   `failed` 读失败 —— 「刷新失败」，原因在页脚那条
 *
 * 同一颗按钮同时刷新本地盘与云端目录，本地 / 云端两页签共用这一套状态。
 */
type RefreshPhase = 'idle' | 'busy' | 'same' | 'synced' | 'failed'

/** 每档在胶囊上写哪一句：都是短句 —— 它紧挨着「本地 │ 云端」，不抢第二排的位 */
const REFRESH_LABEL_KEY: Record<Exclude<RefreshPhase, 'idle'>, StringKey> = {
  busy: 'presets.page.refresh.running',
  same: 'presets.page.refresh.same',
  synced: 'presets.page.refresh.synced',
  failed: 'presets.page.refresh.failedShort',
}

/**
 * 胶囊上那**四条候选文案**。四条都画、只有当前那条可见（其余 `opacity: 0` 叠在同一格里，见 CSS 的
 * `.tbRefreshLabel`）—— 格子取最长那句，于是「刷新中…」换成「已刷新」时
 * **一个像素都不跳**。同一套做法见 `PresetScopeBar` 的 `.optText`。
 *
 * 换档时两条**交叉淡化**（旧的淡出、新的淡入，120ms）—— 不是"啪"地替换掉。
 */
const REFRESH_LABEL_KEYS: readonly StringKey[] = Object.values(REFRESH_LABEL_KEY)

/** 文案 → 它在胶囊里的第几格（交叉淡化按它找那两个孩子） */
const REFRESH_LABEL_INDEX = new Map<StringKey, number>(
  REFRESH_LABEL_KEYS.map((key, i) => [key, i]),
)

/**
 * 回执在胶囊上留多久，然后收回图标。
 *
 * 作者 2026-11-11：「缩回去的好快呀，我很难去再次点击」→ 1.8s 太急；
 * 又「有时候很快、有时候要等很久」→ 去掉"指针停着就不收"那套（它的时长取决于
 * 鼠标在不在上面，看着就是随机）。现在**从回执出现算起固定 4 秒**，
 * 这段时间内点空白 / 点别处也会立刻收回（见那条 document 监听）。
 */
const REFRESH_HOLD_MS = 4000

/** 展开 / 收回的时长（**单调缓动，不带过冲** —— 果冻那套已经撤掉） */
const REFRESH_WIDTH_MS = 260

/** 宽度变化小于这个像素就不值得播动画（字体渲染的亚像素抖动） */
const MIN_WIDTH_DELTA = 0.5

/**
 * 去重窗口：**10 秒内再点只重演云端这边的结果，不再问云端**；本地盘仍重新扫。
 *
 * 作者 2026-11-11：「有的人就是喜欢点一下这个刷新动画看一看」—— 看动画可以，
 * 不能每点一下都真发一趟网络。只有成功的结局（已刷新 / 已更新）进这个窗口；
 * 失败不缓存，再点就是真重试。
 */
const REFRESH_DEDUPE_MS = 10_000

/**
 * 「检查中…」至少留这么久，才许换成结果。
 *
 * 本地那一趟 `checkRemoteUpdate` 常常几十毫秒就回来了 —— 弹簧还没弹完就换字，
 * 看着就是"字在抖 / 卡一下"（作者 2026-11-11 报的手感就是它）。留够一段，
 * 让"弹开 → 落定 → 换字"三拍分得开；本地真快也只是多等这一会儿，不碍事。
 */
const REFRESH_MIN_BUSY_MS = 420

interface Props {
  density: Density
  /**
   * 右键「在 BBS 预设查看器中打开」的出口。外壳（App）给的 ——
   * 切 tab 的状态住在那一层，这一页只负责把目标文件名交出去。
   */
  onOpenBbs?: (name: string) => void
  /**
   * 「此预设需要更新版 SupportEase」那句提示里「去更新」的出口：跳到设置页的软件更新块。
   *
   * ★ 跳转的出口由外壳给（页签状态住在那儿），这一页只说"我要去设置"。
   *   注意这条链是**读不懂数据**（要升级客户端），与设置页那条"有没有新版本"是两条链 ——
   *   这里只把用户送过去，不替设置页说话。
   */
  onOpenSettings?: () => void
  /**
   * 从工艺页跳过来（2026-10-13）：那一档里"还没下载"的几份点一下就落到这儿 ——
   * **带上一点意图**：切到「切片器配置 → 云端」那一栏（下载在那儿），
   * 不然用户落在一张跟下载无关的表上还得自己找。
   *
   * 与 `PageBbs` 那一侧的 `pending`（预设页 → 工艺页）同一个形状：`nonce` 管"再点一次也要重新触发"。
   */
  pending?: {
    nonce: number
    /** 要定位的那一份本地文件名（首页版本胶囊跳转）；不填 = 切片器 → 云端 */
    locate?: string
  } | null
}

/* 四档同一句（与参数页搜索框同一条规矩）：跨任何分界，框里的字都不换。
   文案走字典：常量只求值一次，放句子会被冻住 —— 这里存键，渲染处 tr(...) */
const PLACEHOLDER_KEY: StringKey = 'presets.page.searchPlaceholder'

/*
 * 「在文件管理器里显示」在这一页的话术（第十三层）：作者写的是「在 Finder 中显示」，
 * Windows 上那是文件资源管理器 —— 标签按平台换，动作同一条。
 *
 * ★ 2026-10-10 作者嫌长（「文案太长了」）：Windows 上从「在文件资源管理器中显示」
 *   压成「显示所在文件夹」（动作没变，只是不再把那台程序的全名印在按钮上），
 *   macOS 跟着压成「在访达中显示」。
 */
/*
 * 这两个平台常量 2026-10-30 收回 `usePlatform`（那里是平台真值的唯一出口，
 * 详情卡 `PresetTable` 也要用同一份）—— 这里改成导入，不再自己探一遍。
 */

/**
 * **「切换自动换行」那个键怎么写**（2026-10-21 作者：「Windows 下就用 ALT 啊，
 * macOS 它会有自己的字体，就可以用呀」）。
 *
 * `⌥` 这个字形 Windows 的界面字体里没有，会掉成 `~` —— 作者两轮截图里那句
 * "~z 切换自动换行" 就是它，看着像个错字。那就按平台给各自的键名：Windows 写
 * `Alt+Z`（键帽上印的就是这个），macOS 仍是 `⌥Z`（那边字体有这一格，也是苹果的印法）。
 */
const WRAP_KEY = comboOf('wrap')

/**
 * 从 `TOML parse error at line 23, column 1` 里挑出**行号**（界面只说"第 23 行附近"）。
 *
 * 作者 2026-10-21：「不要写得这么技术」—— 原文一句太长、还带 column / expected，
 * 塞进 `title` 里留给要排查的人，屏幕上只留行号。
 */
function problemLineOf(problem: string): number | null {
  const m = /line (\d+)/i.exec(problem)
  return m === null ? null : Number(m[1])
}

/**
 * 标题格那句话（`HeadNote`）：只说**一句短的**、给用户看的。
 *
 * 三种状态共用这一格（2026-10-17 的规矩：提示一律进标题右边），只换颜色与措辞：
 *   读不动（第 N 行）> 少了设置（用默认值）> 与最初那份不同 > 一致。
 * 长的说明（缺哪几项、改了哪几项）在底栏那条「与默认值对比」里展开，不进这一格。
 */
function headNoteOf(
  e: {
    problem: string | null
    missing: PresetTextMissing[]
    changed: PresetTextChanged[]
  },
  tr: (key: StringKey, vars?: Vars) => string,
): { text: string; tone: "error" | "note" | "ok" } {
  if (e.problem !== null) {
    const at = problemLineOf(e.problem)
    return {
      text: at === null
        ? tr('presets.page.headNote.problem')
        : tr('presets.page.headNote.problemAt', { line: at }),
      tone: 'error',
    }
  }
  if (e.missing.length > 0) {
    const first = e.missing[0]
    const at = first.line === null ? '' : tr('presets.page.headNote.missingAt', { line: first.line })
    const more = e.missing.length > 1 ? tr('presets.page.headNote.missingMore', { count: e.missing.length }) : ''
    return { text: tr('presets.page.headNote.missing', { label: first.label, at, more }), tone: 'error' }
  }
  if (e.changed.length > 0) {
    return { text: tr('presets.page.headNote.changed', { count: e.changed.length }), tone: 'note' }
  }
  return { text: tr('presets.page.headNote.same'), tone: 'ok' }
}

/**
 * 着色 token → 类名。**一处映射**：词法在 `tomlPaint.ts`、颜色在这一页的 CSS，
 * 中间就这一张表（加一种 token 只动这三个地方）。
 */
const TOKEN_CLASS = {
  comment: s.tCmt,
  table: s.tTable,
  key: s.tKey,
  string: s.tStr,
  number: s.tNum,
  bool: s.tBool,
  punct: s.tPunct,
} as const

/**
 * 页面上那一句话：做了什么 / 缺什么。`bad` 的那一种是「没接上」，不是「操作失败」。
 *
 * `lines` 是**一次动作里逐份的结局**（批量下 3 份、2 份没成）：主句说总数，
 * 明细一行一份。为什么不用一条长句拼起来：那种句子没人读得完，而且拼起来之后
 * 「哪一份坏了」这唯一有用的信息就淹了。
 */
interface Note {
  /** [`Text`]：存键（`msg`），渲染时才翻 —— 这条会一直躺着，换语言得跟着换字 */
  text: Text
  bad: boolean
  lines?: Text[]
}

/*
 * 「有未保存的改动」通知停留时长（2026-10-16）：原来跟「复制后处理脚本」一档（5200），
 * 作者当晚看过说「这个通知太短暂了，时间可以延长一点」→ **9000**。
 * 它是一条"要去行动"的话（去保存），得留够读完再走一趟的工夫。
 *
 * ★ 现在它上面还挂着一颗动作按钮（`EDIT_TEXT.discard`）—— 9000 对一条"要去读"的话够，
 *   对一颗"要去点"的按钮偏紧（`notify.ts` 里带动作的那类默认是 0 = 不自己走）。
 *   先照作者定的 9000 不动：真机上看过嫌它走得快，改成 0 是一句话的事。
 */
const UNSAVED_NOTICE_MS = 9000

/* 「文件头改不了」那一句：一次短促的说明，不是"要去行动"的话 —— 说完就走 */
const HEAD_LOCKED_MS = 2600

/*
 * 撤销 / 重做历史**按 path 记在模块级**（2026-10-16 作者：「我这次再次进来，有没有那种
 * 可以做到还保留撤销重做的呀」）——组件 state 会随关闭 / 组件重挂丢，这里不会（不重启就一直在）。
 *
 * 每格：`undo`/`redo` 两个文本快照栈 + `head`（写下这一格时手上的正文）。
 * 重开时只认 `head === 读到的草稿正文` 的缓存；对不上（草稿被保存 / 被别处动过）就丢掉。
 * 作废、保存、参数页覆盖这几条路都不用显式清 —— 文本一换，`head` 自己就对不上了。
 */
const textHistCache = new Map<string, { undo: string[]; redo: string[]; head: string }>()

/**
 * 「有未保存的改动」**屏幕上只留一条** —— 关窗那条（"刚才…"）与重开那条（"上次…"）
 * 说的是同一件事；不动手的话两条会叠在一起（2026-10-16 截图里就是这样，像在重复念叨）。
 * 新的一条上来先把旧的那条 `dismiss` 掉。
 *
 * ★ 2026-10-16 下半场：这一条上多了一颗**放弃修改**（作者：「我希望这个时候那个通知的话，
 *   他可以给我就是选择那个放弃保存的那种……用户不知道退出编辑模式就是取消上一次的修改」）。
 *   于是它不再只是"一句通知"：改动落地（保存）或作废（退出编辑模式 / 放弃修改）之后
 *   必须**收掉**它，否则它会继续待在右上角说一件已经不存在的事 —— 三处都调
 *   `clearUnsavedNotice`。
 *
 * `onDiscard` 由调用方给（它要按"此刻模态框开没开"走两条不同的路，见 `discardNowRef`）。
 */
let unsavedNoticeId: string | null = null
function clearUnsavedNotice() {
  if (unsavedNoticeId === null) return
  dismiss(unsavedNoticeId)
  unsavedNoticeId = null
}

function notifyUnsaved(text: Text, onDiscard: () => void) {
  clearUnsavedNotice()
  unsavedNoticeId = notify({
    kind: 'warn',
    title: msg('presets.page.notify.unsavedTitle'),
    text,
    ttl: UNSAVED_NOTICE_MS,
    actions: [{ label: msg(EDIT_TEXT.discard), onClick: onDiscard }],
  })
}

/**
 * 「文件头改不了」（`HEAD_LOCKED`）：试了一次没改成，说一句就走。
 *
 * 按住 `Backspace` 会连发（每一个键都判一次），所以**卡片已经在屏幕上就不再发一条**
 * —— 同一句话重复入队只会让它闪。ttl 到了把 id 落回 `null`，下一次再试还能说。
 */
let headLockedNoticeId: string | null = null
function notifyHeadLocked() {
  if (headLockedNoticeId !== null) return
  const id = notify({
    kind: 'warn',
    title: msg(HEAD_LOCKED.title),
    text: msg(HEAD_LOCKED.text),
    ttl: HEAD_LOCKED_MS,
  })
  headLockedNoticeId = id
  window.setTimeout(() => {
    if (headLockedNoticeId === id) headLockedNoticeId = null
  }, HEAD_LOCKED_MS + 200)
}

/**
 * **把文件头原样钉回去**：万一有一条路绕过了按键那道闸（输入法合成、拖放文本进来），
 * 头被动过的这一刻把它换回来、只留正文（`cur` = 改之前的文本、`next` = 改之后的）。
 *
 * 分界怎么重新认：先看正文第一行（`[toolhead]` 那种）在改后的文本里还在不在 ——
 * 在就**从它那儿切**（用户可能正好把头尾那个换行删了，"头 = 连续注释行"会连着把
 * 紧挨的 `[表]` 一起吞掉，那就把一个表头弄丢了）；找不到才退回按行切。
 */
function keepHead(cur: string, next: string): string {
  const before = splitHeader(cur)
  if (next.startsWith(before.head)) return next
  const first = before.body.split('\n')[0]
  const at = first === '' ? -1 : next.indexOf(first)
  return before.head + (at >= 0 ? next.slice(at) : splitHeader(next).body)
}

/**
 * 「编辑文件」里的「恢复默认值」：正文回到最初那一版，但**当前归属与脱离标记留着**。
 *
 * 头（`# machine:` / `# variant:`）走 [`keepHead`]；尾（`[mkp_source]`）整段从当前文本
 * 搬回来 —— 那里记着永久脱离标记和原始云端归属，基线镜像里没有这两格。
 * 只恢复参数字段的那一颗在参数页底栏，两边分工不同。
 */
function keepOwnIdentity(cur: string, next: string): string {
  const withHead = keepHead(cur, next)
  const tailAt = cur.indexOf('[mkp_source]')
  if (tailAt < 0) return withHead
  const bannerAt = cur.lastIndexOf('# ===== 来源记录', tailAt)
  const tail = cur.slice(bannerAt >= 0 ? bannerAt : tailAt)
  const nextTailAt = withHead.indexOf('[mkp_source]')
  const body = nextTailAt >= 0 ? withHead.slice(0, nextTailAt) : withHead
  const nextBannerAt = body.lastIndexOf('# ===== 来源记录')
  const bodyOnly = nextBannerAt >= 0 ? body.slice(0, nextBannerAt) : body
  return `${bodyOnly.trimEnd()}\n\n${tail}`
}

/**
 * 第 `lines` 行（从 0 数）在文本里的**起始字符下标**；超出末尾就给 `text.length`。
 *
 * 「进编辑模式时光标落在眼下这一屏的第一行」用它（见 `editAreaOpen` 那个 effect）：
 * 滚动位置是**像素**、caret 是**字符下标**，中间得靠行号换算一次。
 * 软折行视图里一个逻辑行占好几屏行 —— 换算会偏，但那只影响 caret 落点（视图位置
 * 不靠它，靠 `scrollTop` 原样搬），偏一点也就是光标在附近。
 */
function offsetOfLine(text: string, lines: number): number {
  let at = 0
  for (let i = 0; i < lines; i += 1) {
    const nl = text.indexOf('\n', at)
    if (nl === -1) return text.length
    at = nl + 1
  }
  return at
}

export default function PagePresets({ density, onOpenBbs, onOpenSettings, pending }: Props) {
  const tr = useT()
  /* 存在 state 里的那些话（提示条 / 草稿出错 / 改名出错）在这里摊开：语言一换就重翻 */
  const say = useText()
  /*
   * 通用导入入口（第十二层）停在 App 层；这一页拿 `revision`
   * （导入落进 `presets-local/` 之后整屏重读，「本地文件」立刻以磁盘为准）。
   * 导入的入口是**拖拽**（把文件拖进窗口，App 层接）—— 工具栏上的「导入文件…」
   * 按钮已退役（作者 2026-10-04：几乎不需要导入）；选择器能力（pickFiles）
   * 照旧住在 App 层，只是这里不再有触发它的界面。
   */
  const imp = useFileImport()
  const data = usePresetData(imp.revision)
  const page = usePresetPage(data)
  /*
   * 右键菜单的 onSelect 捕获的是打开菜单那一刻的 row。下载完成后那一份已经翻成"本地已有"，
   * 但旧闭包里的 row 还是"未下载"，菜单却重新变亮可点。动作入口从这里读当帧的表来重判，
   * 表由 `usePresetPage` 按最新底账算出，与行 / 菜单 / 详情共用同一套判据。
   */
  const pageRef = useRef(page)
  pageRef.current = page
  /*
   * 搜索框的两个 ref（**必须住在这儿**：本组件后面有提前 return，hook 不能跟在后面）
   * —— 见 `searchNode` 那段注：非受控输入 + 防抖筛表。
   */
  const searchRef = useRef<HTMLInputElement>(null)
  const searchTimer = useRef(0)
  /*
   * 外部把 `page.query` 改掉（切范围复位、点 ×、ESC）时写回 DOM —— 非受控输入框
   * 自己不认 state，得有人把"真值"递进去。反向不成立：打字只走防抖那条路。
   */
  useEffect(() => {
    const el = searchRef.current
    if (el === null) return
    if (el.value !== page.query) el.value = page.query
  }, [page.query])
  /* 卸载时把没到点的防抖撤掉，别对着已卸载的页面 setState */
  useEffect(
    () => () => {
      if (searchTimer.current !== 0) window.clearTimeout(searchTimer.current)
    },
    [],
  )

  /*
   * 工艺页跳过来那一下（见 `Props.pending`）：落到「切片器配置 → 云端」——
   * 那是"还没下载"的那几份被取回来的地方。顺手清掉机型筛选与搜索词，
   * 与 `locateRow` 同一个理由：**目标行被筛没就等于没把人送到位**。
   * 依赖用 `pending?.nonce`（与 BBS 页那一侧同一条口径）：同一个意图再点一次也要重新触发。
   */
  const presetsIntent = pending?.nonce ?? null
  /*
   * 依赖**只认那个 nonce**：`page` 那几个 setter 每帧都是新对象，把它们放进依赖就会
   * 变成"每次渲染都把档位按回切片器那一栏"—— 用户切回去的手会被按回来。
   */
  useEffect(() => {
    if (presetsIntent === null) return
    if (pending?.locate !== undefined) {
      /* 首页版本胶囊跳过来：落到本地 MKP 表并清掉筛选（不然目标行可能被筛没）；
         等本地数据到位的那一拍由下面 `pendingLocate` 那条 effect 滚过去闪一下 */
      page.setKind('mkp')
      page.setScope('local')
      page.setQuery('')
      data.pickMachine('')
      page.setSourceFilter('all')
      return
    }
    page.setKind('slicer')
    page.setScope('cloud')
    page.setQuery('')
    data.pickMachine('')
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [presetsIntent])
  /*
   * **对比台的候选**：读得出来的「本地预设」（MKP 预设）。
   * 读不出来的那份不给 —— 比一份读不懂的文件只会得到一行"读不出来"；
   * 别的类型（`.json`）也不给：这一台子比的是参数。`useMemo` 是必需的（对比台按它重置选择）。
   */
  const compareFiles = useMemo(
    () => data.local.filter((f) => f.kind === 'mkp_preset' && f.state !== 'unreadable'),
    [data.local],
  )
  /*
   * 历史弹窗的「已下载」按**云端文件名 + 那一份 provenance 的发布版本**认：
   * 同一版被一个文件下过，不等于整批同版文件都下过（作者截图里整列都亮了）。
   */
  const downloadedByFile = useMemo(
    () => downloadedReleasesByFileOf(data.local, data.localIndex),
    [data.local, data.localIndex],
  )
  /* 可写：`mountPage` 这个 callback ref 要往回填（`useRef<T>(null)` 的 current 是只读的） */
  const rootRef = useRef<HTMLDivElement | null>(null)
  /*
   * **模态框的遮罩要盖住整页**（2026-10-10 作者：「遮罩覆盖了，除了最上面的标题、
   * 就是有红绿灯的那个标题除外，其他所有地方遮罩」）。
   *
   * 框自己不知道该怎么盖 —— 它只有 `absolute inset: 0`，盖多大取决于挂在谁里面。
   * 这一页的根（`.page`）正好就是"顶栏页签以下那一整块"（工具栏 + 内容 + 页脚），
   * 所以把这一层的元素交给 `Modal` 的 `host`，遮罩 portal 过去就刚好铺满那一块，
   * 而带红绿灯的标题栏在它上面、不被盖。
   */
  const [pageEl, setPageEl] = useState<HTMLDivElement | null>(null)
  const appVersion = useClientVersion()
  /* 客户端能解析哪些字段：能力清单上报；没上报 ⇒ null（参数页按「认识」处理不误锁） */
  const clientKnownFields = useClientKnownFields()
  const mountPage = (el: HTMLDivElement | null) => {
    rootRef.current = el
    setPageEl(el)
  }
  /**
   * 上一次「定位」的叫停函数（2026-11-04）。连着定位两行时先叫停上一条滚动 / 高亮。
   * 时序与绿底都在 `components/scroll/locate` 里，这里只留一个句柄。
   */
  const stopLocate = useRef<(() => void) | null>(null)
  /**
   * 文件记录里点「定位」时，同时记住「原文件行 → 被定位的源预设行」：
   * 原行铺同款绿底常亮、目标行绿底呼吸，两行之间用箭头指向目标；同寿（15 秒）。
   */
  const [locateLink, setLocateLink] = useState<LocateLink | null>(null)
  const stopOriginHighlight = useRef<(() => void) | null>(null)
  const locateLinkTimer = useRef<number | null>(null)

  useEffect(
    () => () => {
      if (locateLinkTimer.current !== null) window.clearTimeout(locateLinkTimer.current)
      stopOriginHighlight.current?.()
      stopLocate.current?.()
    },
    [],
  )

  /* 一个列表一个菜单。两张表同时只显示一张，所以一份就够 */
  const menu = useContextMenu<PresetTableRow>()
  /*
   * 展开详情的那一行（rowKey）。**点行就是展开** —— 右键菜单里那个「查看详情」
   * 2026-10-10 删掉了（作者：「既然我点击了它就是展开，那就没必要查看详情了呀，
   * 这些功能重复了」）。同一时刻只开一行 —— 与参数页的 expandedKey 同构。
   */
  const [expandedKey, setExpandedKey] = useState<string | null>(null)
  /*
   * **跳出本表去看母本时，手上那张卡要跟着回来**（2026-10-30 作者：
   * 「原本的展开还是展开……它就只是上下滚动然后去定位，我再切换回来，
   * 就还是保持我原本的位置」）。
   *
   * 麻烦在本地行的行键里带机型（`local:<机型>:<路径>`，见 `presetTree` 的 `localRows`），
   * 而定位要先清掉机型筛选（不然目标行可能被筛没）⇒ 同一行的键**当场就换了**，
   * 存着的 `expandedKey` 再也对不上，切回来那张卡就没了。
   * 所以换筛选之前把那一行的 `path` 记下来，等本地表再画出来时按路径接回去。
   * 云端行的键（`preset-cloud:<ref>`）不带机型，根本不用记。
   */
  const [keepOpenPath, setKeepOpenPath] = useState<string | null>(null)
  /*
   * 详情卡里「后处理 N 次」读的那本账（本机学习账 `run/usage.json`）。
   * 拿 `expandedKey` 当刷新信号：这一页是常驻的（六页签都在 DOM 里），只靠挂载读一次
   * 会一直显示旧的；每开一行重读一遍 —— 刚跑完一趟后处理回来，展开就看见新数。
   */
  const usage = usePresetUsage(expandedKey)
  /* 把 `keepOpenPath` 记下的那张卡接回来：本地表重新画出来时按路径认出同一行、换上新键 */
  useEffect(() => {
    if (keepOpenPath === null || page.scope !== 'local') return
    const hit = page.local.rows.find((r) => r.path === keepOpenPath)
    if (hit === undefined) return
    setExpandedKey(hit.rowKey)
    setKeepOpenPath(null)
  }, [keepOpenPath, page.scope, page.local.rows])
  /*
   * 设置页那一格「复制出来的也跟着云端更新」（2026-10-20，出厂关）：
   * 关着时复制 / 导入出来的那几份**不挂「有新版」** —— 作者：
   * 「我设置里面没开，它就不应该把那些复制出来的也显示……它就只显示那一个」。
   */
  const copiesPref = usePresetPref('copiesFollowCloud')
  /*
   * 读不到 / 读失败时不猜它会跟随云端：只按「不跟随」保守展示（不把 false 写回偏好）。
   * 真正的设置错误在设置页那一行照实显示。
   */
  const copiesFollowCloud = presetPrefEnabled(copiesPref)
  /* 页面级派生出口：所有入口拿同一份状态，不各自从 row 拼条件 */
  const stateOf = (row: PresetTableRow) =>
    derivePresetStateOf(tr, row, copiesFollowCloud, appVersion)
  const openHistory = (row: PresetTableRow) => {
    const path = row.scope === 'local' ? row.path : (row.localPath ?? null)
    if (path === null) return
    setHistoryTarget({
      fileName: row.fileName,
      path,
      identityId: row.scope === 'local' ? (row.identityId ?? null) : null,
      generatedText: row.generatedText ?? null,
      scope: row.scope,
    })
  }
  /*
   * 设置页「下载后自动使用」（2026-11-18，出厂开）：云端表 MKP 那一行点「下载」之后，
   * 取回本机就接着设为使用中 —— 与首页那颗「下载并使用」的第二步同一件事。
   */
  const autoUsePref = usePresetPref('autoUseAfterDownload')
  /*
   * 只有明确读到「开」才在下载后自动设为使用中；还没读到 / 读失败时**不自动动**
   * （不拿出厂 true 猜一个副作用），同一份状态也在设置页照实显示。
   */
  const autoUseAfterDownload = presetPrefEnabled(autoUsePref)
  const [note, setNote] = useState<Note | null>(null)
  /*
   * 「云端」那一颗刷新现在**自己说话**（作者 2026-11-11）：图标 →（变宽）检查中… →
   * 已是最新 / 已更新 → 收回图标。回执不再借页脚横幅 —— 那一格太不显眼。
   */
  const [refreshPhase, setRefreshPhase] = useState<RefreshPhase>('idle')
  const refreshBtnRef = useRef<HTMLButtonElement | null>(null)
  /** 上一帧按钮的宽度（px）：变宽 / 收窄都从它出发（FLIP，见下面的 layout effect） */
  const refreshWidthRef = useRef<number | null>(null)
  /** 回执留多久再收回图标（回到 `idle` 只走这个定时器） */
  const refreshHoldRef = useRef(0)
  /** 这一下点下去的时刻（算"检查中…"已经过了多久，见 `REFRESH_MIN_BUSY_MS`） */
  const refreshStartRef = useRef(0)
  /** 「按下沉」那一层缩放演在槽上（按钮的 `transform` 归宽度动画，见 refreshNode 的注释） */
  const refreshSlotRef = useRef<HTMLSpanElement | null>(null)
  /** 胶囊上那行字（展开那几百毫秒里它是**淡进来**的，不跟着宽度抖，见 layout effect） */
  const refreshLabelRef = useRef<HTMLSpanElement | null>(null)
  /** 上一档那句文案：换档时拿它找"淡出的是哪一句"（交叉淡化，见 layout effect） */
  const refreshLabelPrevRef = useRef<StringKey | null>(null)
  /** 上一次真跑成功的那一趟（时刻 + 结局）：10 秒内的重复点击直接复用云端结局，不再问云端 */
  const refreshLastRef = useRef<{ at: number; outcome: 'same' | 'synced' } | null>(null)
  /** 点了几次：只认**最新那一次**的结局（「检查中」再点一下会重新问，旧那趟作废） */
  const refreshGenRef = useRef(0)
  /** 正在播的那段宽度动画 —— 下一次开工前先把它收掉 */
  const refreshAnimRef = useRef<Animation | null>(null)

  /*
   * 按钮在两个页签一直画着：挂载时把静止宽记下来。
   *
   * ★ 不这么做的话，第一次展开时 `refreshWidthRef` 还是 `null`（那个 layout effect
   *   只在档位变的时候跑）⇒ 没有起点，弹簧直接变成"啪"地一下变宽 ——
   *   作者 2026-11-11 报的「第一次根本没有动画」就是这一条。
   */
  const setRefreshBtn = useCallback((el: HTMLButtonElement | null) => {
    refreshBtnRef.current = el
    if (el === null) {
      /* 按钮卸载：交叉淡化的"上一句"也一起忘掉，下次挂载时别拿旧键找新孩子 */
      refreshLabelPrevRef.current = null
      return
    }
    refreshWidthRef.current = el.getBoundingClientRect().width
  }, [])

  /*
   * 展开 / 收回：先让 React 把新那一版摆进布局，量出**这一帧的自然宽**，再从上一帧
   * 的宽度**平滑**动画过去（260ms，单调缓动，**没有过冲、没有挤压** ——
   * 作者 2026-11-11 把弹簧果冻那套撤掉了：「它和我再次点击有点冲突」）。
   *
   * ★ 走 WAAPI：WKWebView 上 CSS transition 不播（同全站那几处）。
   * ★ 系统开了「减弱动态效果」就不动 —— 宽度直接到位。
   * ★ 它住在这段（组件顶部的 hook 段）：这一页有早退分支，摆到下面就是条件调用。
   */
  useLayoutEffect(() => {
    const btn = refreshBtnRef.current
    if (btn === null) return
    /* 上一轮还在跑：拿屏上**此刻**的宽度当起点，别跳回记忆里的旧值 */
    const live = refreshAnimRef.current === null ? null : btn.getBoundingClientRect().width
    refreshAnimRef.current?.cancel()
    refreshAnimRef.current = null
    const to = btn.getBoundingClientRect().width
    const from = live ?? refreshWidthRef.current
    refreshWidthRef.current = to
    const reduce = window.matchMedia('(prefers-reduced-motion: reduce)').matches

    /*
     * **换档 → 文案交叉淡化**（作者 2026-11-11：「检查中变已是最新，是瞬间替换，
     * 很不明显看到文字消失又出现」）：旧那句 1→0、新那句 0→1，两条同时走 120ms。
     *
     * 只有展开 / 收窄的档位变化不够 —— 换文案时宽度根本不变，所以这一段放在
     * "宽度要不要演"的判断**之前**。
     */
    const label = refreshLabelRef.current
    const nextKey = refreshPhase === 'idle' ? null : REFRESH_LABEL_KEY[refreshPhase]
    const prevKey = refreshLabelPrevRef.current
    if (!reduce && label !== null && nextKey !== null && prevKey !== null && prevKey !== nextKey) {
      const kids = label.children
      const out = kids[REFRESH_LABEL_INDEX.get(prevKey) ?? -1]
      const into = kids[REFRESH_LABEL_INDEX.get(nextKey) ?? -1]
      out?.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 100, easing: 'ease-out' })
      into?.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 100, easing: 'ease-out' })
    }
    refreshLabelPrevRef.current = nextKey

    if (from === null || Math.abs(to - from) < MIN_WIDTH_DELTA) return
    if (reduce) return
    const anim = btn.animate(
      [{ width: `${from}px` }, { width: `${to}px` }],
      { duration: REFRESH_WIDTH_MS, easing: 'cubic-bezier(.22,.68,.2,1)' },
    )
    refreshAnimRef.current = anim
    /*
     * 收窄时**保住白底细边**（`data-closing`）：`data-open` 一摘，胶囊立刻变透明，
     * 那条收窄动画就成了"看不见的动画"（作者 2026-11-11：「缩回的时候动画丢失了」）。
     */
    if (to < from) btn.dataset.closing = 'on'
    /*
     * ★ **字不跟着宽度抖**：内容钉在右线（右线不动，见 refreshNode 里「[字][图标]」），
     * 展开时字先不显示，等宽度基本定下来再淡进来 —— 它从头到尾不横移。
     */
    if (to > from && label !== null) {
      label.animate([{ opacity: 0 }, { opacity: 1 }], {
        duration: 120,
        /* 等宽度基本走完再淡进来：早了会被左缘"擦着"露出来，看着像字在动 */
        delay: 200,
        fill: 'backwards',
      })
    }
    /* 动画不带 fill：结束就回到 CSS 的宽度（同一个值）；收个尾只管清引用与 `data-closing` */
    void anim.finished.then(
      () => {
        if (refreshAnimRef.current !== anim) return
        refreshAnimRef.current = null
        delete btn.dataset.closing
      },
      () => {
        /* 被下一段顶掉了：`data-closing` 由它管，这里不动 */
      },
    )
  }, [refreshPhase])

  /*
   * **点空白 / 点别处就收起来**（作者 2026-11-11）。
   *
   * 只监听回执那几档：检查中不打断（那一下本来就不许点）。capture 阶段接，
   * 免得别的控件在冒泡里 `stopPropagation` 把这一下吃掉。
   */
  useEffect(() => {
    if (refreshPhase === 'idle' || refreshPhase === 'busy') return
    const onDown = (e: PointerEvent): void => {
      const slot = refreshSlotRef.current
      if (slot !== null && e.target instanceof Node && slot.contains(e.target)) return
      setRefreshPhase('idle')
    }
    document.addEventListener('pointerdown', onDown, true)
    return () => document.removeEventListener('pointerdown', onDown, true)
  }, [refreshPhase])

  /* 卸载时把定时器与那段动画带走 */
  useEffect(
    () => () => {
      window.clearTimeout(refreshHoldRef.current)
      refreshAnimRef.current?.cancel()
    },
    [],
  )

  /*
   * **参数对比台**：独立常驻工具，统一支持当前预设（本地）、回收站（只读来源）与
   * 删除记录（墓碑只展示不可选）。右键菜单只有一个「参数对比」入口，点开后预选
   * 当前行，进入台子后自己再加来源（最多三列）。
   */
  const [compareOpen, setCompareOpen] = useState(false)
  const [historyOpen, setHistoryOpen] = useState(false)
  const [historyTarget, setHistoryTarget] = useState<{
    fileName: string
    path: string
    identityId: string | null
    generatedText: string | null
    /** 原行来自哪张表：只有本地行才能在本地表里一起高亮 + 连箭头 */
    scope: PresetScopeAxis
  } | null>(null)
  /** 打开对比台时要预选的来源键（本地 path 或 `recovery:<id>`）；`[]` = 台子按默认规则选 */
  const [comparePreselect, setComparePreselect] = useState<string[]>([])
  /** 对比台的回收站候选（只读来源）与删除记录（墓碑只展示） */
  const [compareRecovery, setCompareRecovery] = useState<RecoveryEntry[]>([])
  const [compareDeleted, setCompareDeleted] = useState<DeletedPresetRecord[]>([])
  /** 打开对比台那一刻现读的本地预设（避免刷新前的旧列表漏掉刚替换的新版） */
  const [compareLiveFiles, setCompareLiveFiles] = useState<LocalPresetFile[] | null>(null)
  /** 旧版预设替换更新（两阶段模态框） */
  const [replaceAsk, setReplaceAsk] = useState<{
    path: string
    fileName: string
    cloudFile: string | null
    oldModified: boolean
    reasons: UpdateReason[]
  } | null>(null)
  const [replaceBusy, setReplaceBusy] = useState(false)
  const [replaceResult, setReplaceResult] = useState<ReplaceLegacyResult | null>(null)
  const [replaceError, setReplaceError] = useState<string | null>(null)
  /** Detached 预设的「重新绑定上游」对话框 */
  const [rebindAsk, setRebindAsk] = useState<{
    row: PresetTableRow
    value: string
    busy: boolean
    error: string | null
  } | null>(null)

  /* ---------------- 开发台（只在开发构建里收得到事件；见 `../dev/useDevPreview`） ----------------
   * 认领「重命名」与「参数对比台」两格。只摆出来给看，不动真业务
   * （框里的输入 / 按钮照旧走原来的 handler）。 */
  const devRename = useDevPreview('rename')
  useEffect(() => {
    if (!devRename.on) return
    /* 用一份**本机真有的**本地行（有就用真名，没有才摆一个只够画框的假 row）——
       真行的话"取消 / 确定"照旧能走真路，假 row 那一条被下面的守卫挡住 */
    const real = data.local[0]
    const row = (real ?? {
      kind: 'local',
      scope: 'local',
      origin: 'local',
      fileName: 'A1_MINI-fast.toml',
      path: 'presets-local/A1_MINI-fast.toml',
    }) as unknown as PresetTableRow
    setRenaming({
      row,
      name: splitFileName(row.fileName).stem,
      ext: splitFileName(row.fileName).ext,
      busy: false,
      error: null,
    })
    return () => setRenaming(null)
  }, [devRename.on, data.local])
  const devCompare = useDevPreview('compare')
  useEffect(() => {
    if (devCompare.on) setCompareOpen(true)
  }, [devCompare.on])
  /* 删除确认的认领（2026-10-20 起那个框是**居中的模态框**，不再长在菜单里）：
     挑一条**能删的行**把框摆出来，挑不到就什么都不做。
     ★ 拿 `page.local.rows`（= 下面的 `table`）—— 它在上面的 early return 之前就有了。 */
  const devDelete = useDevPreview('delete-confirm')
  useEffect(() => {
    if (!devDelete.on) return
    const row = page.local.rows.find((r) => removeWhyNotOf(tr, r) === undefined)
    if (row !== undefined) setRemoveAsk([row])
    return () => setRemoveAsk(null)
  }, [devDelete.on, page.local.rows, tr])
  /*
   * **右键「打开参数」那一份**（2026-10-09）。`syncFirst` = 直接把「选择要更新的参数」
   * 那一屏打开（用户点的是那条直路：他已经知道有云端更新等着处理 ——
   * 所以那条路进页面时就把云端新版取回来了，见 `PageParams` 里那个 effect）。
   */
  const [paramModal, setParamModal] = useState<{
    target: {
      path: string
      fileName: string
      machineId: string
      versionId: string
      contentId?: string | null
      identityId?: string | null
      releaseVersion?: string | null
      fieldManifestPaths?: string[] | null
      clientKnownFields?: string[] | null
      /** 更新决策：与外面详情卡同一派生，决定按钮说「更新」还是「重建来源」 */
      updateDecision?: import('../../api/contract').UpdateDecision | null
      /** 每实例绑定：暂停 / 独立不显示云端更新横幅 */
      updateBinding?: import('../../api/contract').PresetUpdateBinding | null
      originDetached?: boolean | null
    }
    syncFirst: boolean
    /** 从行上「未保存」徽章进来：弹窗打开后自己滚到第一条改动项 */
    locateUnsaved: boolean
  } | null>(null)
  /**
   * 「查看放入情况」那个框（2026-11-10）：记的是**哪一份**，每个账号目录的实况由框自己
   * 现读（`getSlicerPlacements`）—— 盘是底账，框开着的时候用户也可能去访达删掉一份。
   */
  const [placements, setPlacements] = useState<{ fileName: string } | null>(null)
  /*
   * 行内按钮、右键菜单与详情卡的动作共用这一套在途守卫。
   * `busy` 给界面画禁用态，`enter` 是同步账，挡住下一次渲染之前的连点。
   * 不做全表遮罩：各行动作各记各的，两行可以同时在跑。
   */
  const { isBusy, enter, leave } = useActionGuard()
  /*
   * 批量入口 2026-10-10 退役（作者：「这个可以去掉的……跟本地的一样就可以」）：
   * 云端表的呈现与本地表一致，只在行上逐份下载 / 更新，不再有整批按钮。
   * 能力照旧在数据层（`fetchCloud` / `downloadPresetBatch`），只是没有界面入口。
   */

  /*
   * **只读正文抽屉**在看哪一份。`null` = 关着。
   *
   * 两边共用一个抽屉，因为它俩要的是同一件事：取出一份文本、只读地看。
   *   `archive` 云端那一侧的旧版本（先列出一份文件的那几个旧版本，再挑一份看）
   *   `local`    本地文件的那一份（就一份，打开直接读）
   *
   * 正文单独一个状态：读它要问后端（前端不碰文件系统），而且**会失败** ——
   * 失败要如实说，不许显示一段空正文假装它是空的。
   */
  const [viewer, setViewer] = useState<
    | { kind: 'archive'; fileName: string; rows: ArchivedFile[] }
    | { kind: 'local'; fileName: string; path: string }
    /* 已经下载到本机的那一份正文（切片器配置那一档，「更新信息」右侧那颗「查看」） */
    | { kind: 'delivered'; fileName: string }
    | null
  >(null)
  /*
   * 归档删除的**两段式确认**（抽屉里不弹居中模态框：这里就一份一份地删，两段式更轻）：
   * 记"哪一份的删除按钮已经点过第一下"。点到别的份 / 关抽屉都退回。
   */
  const [confirmingArchive, setConfirmingArchive] = useState<string | null>(null)
  const [body, setBody] = useState<{
    path: string
    text: string | null
    error: string | null
    loading: boolean
  } | null>(null)
  /*
   * 归档正文区的三档（只对归档那一条有效）：
   *   `old`      归档里这一版（`body`）
   *   `current`  本机正在用的那一版（`readDownloadedText` —— 就是目录登记的那版）
   *   `diff`     两者行级对比（`lineDiff`，与「与默认值对比」同一个纯函数）
   * 「看正文」进来默认第一档，三档都只读。
   */
  const [previewTab, setPreviewTab] = useState<'old' | 'current' | 'diff'>('old')
  /*
   * 「正在用的」那份正文。`null` = 还没读过（按需读，打开抽屉不预取 ——
   * 这一份可能根本没下载，读不出来要照实说）。
   */
  const [currentBody, setCurrentBody] = useState<{
    text: string | null
    error: string | null
    loading: boolean
  } | null>(null)
  /* 「用回这版」的两段式：第一下变字，第二下才真做（与删除同一形态） */
  const [confirmingRestore, setConfirmingRestore] = useState<string | null>(null)

  /*
   * **编辑器**（「编辑文件」那条链）。`null` = 没在改。
   *
   * 初稿是**盘上那份文件的字节**（参数页未保存的改动不在里面 —— 两条草稿分开存，
   * 见契约 `PresetTextDraft`）；编辑期间只动**正文草稿**，保存那一刻才整份写回。
   * `draftError` 是"草稿自动落盘失败了"那一行：它安静地待在抽屉里，不占提示条
   * （用户可能还在打字，提示条会闪）。
   */
  const [editing, setEditing] = useState<{
    /** 改的是哪一份（文件名）—— 副标题与提示读它 */
    fileName: string
    /** 盘上那份的落点（相对用户根）—— 保存提示里"写回哪去了"读它 */
    path: string
    text: string
    draftError: Text | null
    /**
     * **这份正文现在的 TOML 语法错**（2026-10-21，`null` = 能解析）。
     *
     * 打开那一刻后端校一遍：手滑敲坏一个键名时，用户在这里**当场**看见"第几行错了"，
     * 而不是等切片器拉起钩子才收到一句"预设解析失败"。文案指路「恢复默认值」。
     */
    problem: string | null
    /**
     * **相对最初那份少了哪些参数**（2026-10-21）：`key（中文名）`。
     *
     * 与 `problem` 是两件事：语法合法、但某一项被粘进了行尾注释（真机那次
     * `z_calibration_mode` 就是这样）—— 切片时静默退回默认值，不提示就没人发现。
     */
    missing: PresetTextMissing[]
    /** 与最初那份相比变了值的参数（空 = 一致） */
    changed: PresetTextChanged[]
  } | null>(null)

  /** 「与默认值对比」那一屏开着没有（2026-10-21：IDE 那种左右红绿） */
  const [diffOpen, setDiffOpen] = useState(false)

  /**
   * **编辑模式**（2026-10-16，作者：「点进去之后，它一开始只是显示……点了之后才出现」）：
   * 打开先只读（`<pre>` 画着色，textarea 不出现），底栏只有「进入编辑模式」；
   * 进了编辑模式才有 撤销 / 重做 / 放弃并退出 / 保存。
   * 与参数对比台、修改参数弹窗是**同一套框架**（只读 → 进编辑 → 作废/保存），
   * 两颗按钮的词取自 `EDIT_TEXT`（`presetTree.ts`）。
   */
  const [editMode, setEditMode] = useState(false)

  /**
   * **撤销 / 重做**（本地文本快照栈）。粒度 = 一次「打字停顿」（就是草稿落盘那一拍，
   * 700ms）——不按每击键分格：撤销回退的是"一段字"，不是一个个字母。
   * 与参数对比台的本地栈同一个路数（那边编辑的是一份、这里一份正文）。
   */
  const [undoStack, setUndoStack] = useState<string[]>([])
  const [redoStack, setRedoStack] = useState<string[]>([])
  /**
   * 这回文本变化是**撤销 / 重做自己造的**（true）还是用户敲的（false）。
   * 落盘那一拍据此决定要不要往撤销栈推快照 —— 自己造的变化再推一条，
   * 撤销就会来回跳（撤销本身成了可撤销的一步）。
   */
  const histJumpRef = useRef(false)
  /** 上一次真正落到临时文件里的正文。用它判断"值不值得再存一次" */
  const savedTextRef = useRef<string>('')
  /**
   * **这份文件的原文**（它最初落到盘上时的那一份）——「恢复默认值」那颗退回的地方。
   * 打开编辑器时预读一次（`readLocalOriginText`）；`null` = 没有原始备份（按钮禁用，
   * 不猜、不编一个"默认"出来）。见 Rust `runtime::baseline` 的原文镜像一段。
   */
  const [originText, setOriginText] = useState<string | null>(null)
  /**
   * **打开那一刻的两样快照** —— 关窗时用它判"有没有没保存的改动"
   * （作者 2026-10-16：「我如果没保存的时候关闭了模态框也需要有通知」）：
   * `openDirtyRef` = 打开时后端答的"草稿已经和盘上不一样"；`openTextRef` = 打开时的正文。
   * 关窗那一下：`openDirty || text !== openText` ⇒ 有没保存的改动，喊一声。
   * `exitEdit`（作废）会把 `openDirtyRef` 落回 `false` —— 改动都作废了，关窗不该再喊。
   */
  const openTextRef = useRef('')
  const openDirtyRef = useRef(false)
  /**
   * 通知上那颗「放弃修改」**此刻该走哪条路**：模态框还开着 ⇒ 底栏那颗「放弃并退出」；
   * 已经关了 ⇒ 只把草稿丢掉。每次渲染后刷新（见 `exitEdit` 后面那一个 effect 里的说明）。
   */
  const discardNowRef = useRef<() => void>(() => {})

  /*
   * **撞名那一格**（a04）：云端那份要落下来时，本机已经有一份同名的了 ——
   * 不覆盖、也不静默丢掉，问用户"要不要导入"；同意就**自动改一个没被占的名字**
   * 落一份新的（原来那份一个字节不动）。`null` = 没有在问。
   */
  const [takenAsk, setTakenAsk] = useState<{
    fileName: string
    existingPath: string
    suggestedName: string
    busy: boolean
  } | null>(null)

  /*
   * **删除确认（居中模态框）**—— 2026-10-20 作者：「我不喜欢这种……这个点开了之后，
   * 我右键在哪里，它就跟随在哪里了，就点不出右键菜单了」。
   *
   * 原来那个确认层是右键菜单的**内部态**：框就摆在鼠标落点、替换掉菜单列表，
   * 而且"点外面不关"（不可逆的事必须显式选）⇒ 它压着鼠标，用户想右键别处也点不出菜单。
   * 现在改成与「撞名导入」同一个居中模态框：位置固定、遮罩盖住内容区、Esc / 取消可退，
   * 右键菜单点完就关。`null` = 没有在问。
   *
   * ★ 2026-10-29：**一格改成一份名单**（批量删除）。单份删除 = 长度为 1 的名单，
   *   问句与代价照旧；批量时同一个框说"这 N 份"、并按来源把代价分开数。
   */
  const [removeAsk, setRemoveAsk] = useState<PresetTableRow[] | null>(null)
  /**
   * 删除确认框里那个勾：**同时把切片器目录里那份也删掉**（2026-11-10 作者：
   * 「删除的时候弹窗可以勾选同步删云端的吗」）。
   *
   * 云端删不了 —— 发布目录只读、BBS 账号里的云端预设也不归本程序删；能删的是**本机
   * 切片器目录里那份**，而它正是"删了还在"的来源。默认不勾（删别人的目录要用户自己点）。
   * 只对**单份、切片器配置、而且盘上至少一处真有那一份**的行出现（见 `slicerCopyOf`
   * 与 `removeSlicerAny`）。
   */
  const [alsoSlicerOn, setAlsoSlicer] = useState(false)
  /**
   * 那个勾**该不该出现**：这一份在本机**任一切片器**的账号目录里至少有一处真有它。
   *
   * 不能只看 `row.live`：那一格是状态列的「已放入」，判的是**自己那一档每一处都有** ——
   * 只放进两个账号、`default` 还空着的那份写着「未放入」，可盘上那两份删完照样留在
   * 切片器里；反过来，副本只落在另一个切片器（OrcaSlicer）里时它也是 `false`。
   * 勾是"还有东西要一起删"的提示，所以按**盘上有没有**给。
   *
   * `null` = 还没读到（框先出来、勾晚一格）/ 不是切片器配置。
   */
  const [removeSlicerAny, setRemoveSlicerAny] = useState<{
    fileName: string
    any: boolean
  } | null>(null)
  /** 框现在问的是哪一份 —— 读盘那一下回来时对一眼，关框 / 换一行之后的结果不许落进来 */
  const removeAskFileRef = useRef<string | null>(null)

  /*
   * **通用多选**（2026-12-16：从“批量删除”拆出来，备份也要用）。
   *
   * 入口只有一条：右键菜单的「多选…」（本地表那一档）—— 它把**右键的那一行先勾上**
   * 再进多选，用户不用再找一遍自己要动的那一份。进了多选：
   *   · 表最左多出一列复选框，**点行 / 按住拖行 = 勾 / 取消**（不再展开）；
   *   · 页脚那一格换成操作条（已选几项 / 备份选中 / 移入回收站 / 退出）；
   *   · Esc 退出。
   *
   * 拖选口径（作者定）：起点那一下切换状态，拖过的可选项统一应用同一状态；
   * 不可操作的行跳过、既不勾也不中断。为什么不做"⌘/Ctrl + 点行多选"：这一页
   * 平时点行是展开详情（作者定死的），修饰键会把同一指击变成三件事；显式多选无歧义。
   */
  const [selecting, setSelecting] = useState(false)
  /** 勾上的行（`rowKey`）。换表 / 退出就清空 —— 不跨表留着一堆看不见的选中 */
  const [selectedKeys, setSelectedKeys] = useState<string[]>([])
  /**
   * 这一趟多选是想干什么：批量（备份 / 移入回收站）还是参数对比。
   * 不另开第二套选择界面，只换底栏提示（对比模式下会告诉用户选完点下方「对比」）。
   */
  const [selectPurpose, setSelectPurpose] = useState<'bulk' | 'compare'>('bulk')
  /** 多选底栏那颗「备份选中」：复用设置页同一个备份框（整库+三开关） */
  const [backupOpen, setBackupOpen] = useState(false)
  /**
   * 批量删除跑到第几份（`null` = 没在跑）。进度**写在页脚那条上**，
   * 不写在回执横幅里 —— 多选时横幅被操作条压着，写在那边等于没写。
   */
  const [bulkAt, setBulkAt] = useState<{ index: number; total: number } | null>(null)

  /*
   * 换了表（类型 / 位置）就退出多选：勾着的行是**另一张表**里的，留着它们只会让
   * 「已选 3 项」说一件眼前看不见的事。
   */
  useEffect(() => {
    setSelecting(false)
    setSelectedKeys([])
    setSelectPurpose('bulk')
  }, [page.scope, page.kind])

  /* Esc 退出多选。删除确认框开着时让给它（Modal 自己关自己，别一脚退两层） */
  useEffect(() => {
    if (!selecting) return
    const onKey = (e: KeyboardEvent) => {
      /* 批量正在跑的时候不给退（退了操作条就没了，删到一半没人看得见） */
      if (e.key !== 'Escape' || removeAsk !== null || bulkAt !== null) return
      setSelecting(false)
      setSelectedKeys([])
      setSelectPurpose('bulk')
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [selecting, removeAsk, bulkAt])

  /*
   * ★ 2026-10-11（a04）：**「更新」不再弹确认层**。
   *
   *   点「更新」= 我没改过的项静默跟上新版；**我改过的项一个字节不动** ——
   *   它们留给「修改参数」那条杠（云端改了 N 项 —— 你改过的不会被顶掉）逐项处理：
   *   行内「用新值 / 保持本地」、或杠上的「逐项挑选」。
   *
   *   为什么不弹框问（作者在 lab 原型里定稿的口径，见 `lab/preset-identity-and-update-spec.md` §4）：
   *   更新是"把云端的东西拿下来"这一件事，不该在点它的时候打断用户做决定；
   *   而"我改过的那几项要不要动"是**改参数**的时候才该回答的问题 —— 所以那件事在参数页。
   *   a03 的那一格（`PresetUpdateModal`）在 a04 已删。
   */
  /** 正文下面那一层**着色**（`<pre>`）：滚动时由 textarea 把它一起搬 */
  const paintRef = useRef<HTMLPreElement>(null)
  /*
   * 正文的着色结果（行 → token）。只在正文变了才重算 —— 每敲一个字就重新分词，
   * 对几十行的预设来说便宜得很，但没必要每帧都做。
   */
  const paintedLines = useMemo(
    () => (editing === null ? [] : tomlTokens(editing.text)),
    [editing],
  )

  /**
   * **行号槽**（`2026-10-16` 作者：「有没有说给这些东西加上行号呀？就左侧出现行号」）。
   *
   * 它自己不滚（CSS 里 `overflow: hidden`）—— `scrollTop` 只由 `syncScroll` 喂，
   * 所以永远和正文同一格（正文那两层谁是滚动容器都不影响它）。
   *
   * 为什么值得加：预设行"用不了"的那句原因就是按行报的
   * （`state_detail`：「TOML 语法不对（第 3 行第 1 列）」）—— 没有行号，用户得自己数。
   */
  const numsRef = useRef<HTMLDivElement>(null)
  const areaRef = useRef<HTMLTextAreaElement>(null)
  /*
   * 行号文本（一行一个数）。跟着**行数**走，不跟着内容走 —— 正文里打字不该重算这一串。
   * ★ 不折行是前提：一个逻辑行 = 屏幕上一行，行号才一一对得上（见 CSS 那条 ★★）。
   *   末行是"空行"（正文以 `\n` 结尾）时它也占一个号，与着色层画出那一行一致。
   */
  const numsText = useMemo(
    () => paintedLines.map((_, i) => i + 1).join('\n'),
    [paintedLines],
  )

  /**
   * **软折行开不开**（作者 2026-10-16 第三轮：「有没有按那个 ALT Z 去换行啊，
   * 苹果上面的好像是 option Z 吧」）。
   *
   * 口径是那条 ★★ 立下的：默认**不折**（小窗口里长行折了续行不像注释，行号也对不上号）；
   * 想看得全就自己按一下。编辑器界的老规矩（VS Code / 记事本都是这个键）。
   *
   * 不落盘：它是"怎么看"的偏好，跟窗口宽度一样属于当下这一眼 —— 关掉重开回到默认
   * （不折行）。真要记住它，将来接 `useSessionState` 一句话的事。
   */
  const [softWrap, setSoftWrap] = useState(false)
  const applySoftWrap = useCallback(
    (next: boolean) => {
      setSoftWrap(next)
      setNote({
        text: next ? msg('presets.page.softWrap.on') : msg('presets.page.softWrap.off'),
        bad: false,
      })
    },
    [],
  )

  /**
   * **⌥Z 要在整个模态框里都灵** —— 这是 2026-10-16 作者报的那个"按了没反应"。
   *
   * 原来只挂在 `textarea` 的 `onKeyDown` 上 ⇒ **只读态**（没有 textarea）与
   * "焦点在底栏按钮 / 正文以外"的时候，按下去什么都不发生。作者看到的正是这个：
   * 打开模态框先落在只读态，那会儿 ⌥Z 本来就该能用（说明行就在那儿写着）。
   *
   * 挂在 `document` 上、**只在编辑文件这个模态框开着时**接（`editing === null` 直接返回）；
   * 认 `altKey`（苹果上就是 option）+ `z`，且不带 ⌘/Ctrl —— **⌘Z 是撤销，绝不抢**。
   * 只读态在模态框里选中文字按 ⌥Z 也照切（那是"看"的偏好，不是编辑动作）。
   */
  useEffect(() => {
    if (editing === null) return
    const onKey = (e: KeyboardEvent) => {
      /*
       * ★★ 判 `e.code === 'KeyZ'`，**不看 `e.key`** —— 苹果上按住 option 再敲 Z，
       *    `e.key` 会变成 `'Ω'`（option 是字符选择键：⌥Z 打出来的就是 Ω），
       *    拿 `e.key.toLowerCase() === 'z'` 去比永远不成立 —— 作者截图里那个 "Ω"
       *    就是这么来的（按对键了、判错了）。`e.code` 是**物理键位**，与修饰键无关，
       *    VSCode 这类编辑器认的也是它。
       */
      if (!e.altKey || e.metaKey || e.ctrlKey) return
      if (e.code !== 'KeyZ') return
      e.preventDefault()
      e.stopPropagation()
      applySoftWrap(!softWrap)
    }
    /* 捕获阶段接：抢在别的 keydown 处理之前（它只认一个组合键，不碍别人） */
    document.addEventListener('keydown', onKey, true)
    return () => document.removeEventListener('keydown', onKey, true)
  }, [editing, softWrap, applySoftWrap])

  /**
   * **滚动同步**：正文滚了，另外两层跟着 —— 着色层（画字的）与行号槽。
   *
   * 编辑态由 `textarea` 当滚动容器；只读态由那层 `<pre>` 自己当（`data-ro` 才 `overflow: auto`）。
   * 两条路都调这一个函数。
   *
   * ★★ 行号那层**只搬纵向**（作者 2026-10-16 截图：横向一滚，行号跟着飘、正压在正文底下
   *   那串数字/字上）。它本来就不该横着动 —— 行号要永远钉在左边当刻度。
   *   横向只搬给着色层（两层的字必须逐像素对上）。
   */
  const syncScroll = (el: HTMLTextAreaElement | HTMLPreElement) => {
    const nums = numsRef.current
    if (nums !== null) nums.scrollTop = el.scrollTop
    const paint = paintRef.current
    if (paint !== null) {
      paint.scrollTop = el.scrollTop
      paint.scrollLeft = el.scrollLeft
    }
  }

  /**
   * **触控板两指左右划**（2026-10-16 作者第三轮：「现在编辑模式下，双指触摸板呀，
   * 左右拖动还是不行」）。
   *
   * 为什么原生不管用：`overflow: hidden scroll` 只在**这一层自己**是滚动容器时才有横向滚，
   * 而这里 `<textarea>` 铺在上面、`<pre>` 铺在下面 —— **两次滚动都打不到该动的那一层**：
   *   · 打在上面那层 textarea 上：它是 `wrap="off"`，横向**内容**不溢出（它只滚纵向）；
   *   · 打在下面那层 pre 上：`pointer-events: none`（它不接事件）。
   * 于是"看起来能滚、实际上不动" —— 这正是作者看到的现象。
   *
   * 解法（开源编辑器都是这一手：Monaco / CodeMirror / VSCode 的 `ScrollableElement`
   * 都是**自己接管 wheel**）：在这一层上接 `wheel`，把**带横向分量**的那一份
   * 按滚动容器自己的方式搬过去。
   *   · `deltaX`（触控板两指横划、⇧滚轮、鼠标横向滚轮）→ `scrollLeft`；
   *   · 只有在**真横着滚**的时候才 `preventDefault`（纵向仍交给浏览器，
   *     不然整页的纵向手感会被破坏 —— 而纵向本来就是原生滚动，不用接）。
   * `scrollLeft` 一改就派发 `scroll` 事件，`onScroll` 那条链照旧把另外两层带上。
   */
  /*
   * 这一次 wheel 攒下来的横向距离。**不直接写 `scrollLeft`** —— 触控板一划会连发
   * 十几个 wheel（每个几像素），逐个同步写会让合成器/渲染器被顶在同一个像素帧里，
   * 手上就是"不太流畅"。攒到下一帧再一次性搬过去。
   */
  const wheelDxRef = useRef(0)
  const wheelRafRef = useRef(0)

  const onWheel = (e: React.WheelEvent<HTMLElement>) => {
    /*
     * ★★ **纵向一律放行**（作者 2026-10-16：「怎么感觉没有那个预览模式下流畅啊」）：
     *   这一层上接 `wheel` 之后，**每次事件都要走一遍 React 的合成层** ——
     *   纵向如果也在这儿被"过一手"（哪怕只是判一下再返回），滚起来就比原生那条路钝。
     *   第一版就是 `deltaX` 与 `⇧+纵向` 都接，纵向的顺滑跟着被拖累了。
     * ⇒ 这里只认**纯横向那一种**（触控板两指横划 / 鼠标横向滚轮）；
     *   `⇧ + 滚轮` 是浏览器自己把 `deltaY` 改写成 `deltaX` 的，不用我们换。
     */
    const dx = e.deltaX
    if (dx === 0) return
    /*
     * **一帧一次**（`requestAnimationFrame` 合并）：触控板划一下连发十几个 wheel，
     * 每个都直接写 `scrollLeft` 会让浏览器在每个事件里做一次样式/绘制 —— 手上就是"不跟手"。
     * 攒着，到下一帧统一搬（同 Monaco / CodeMirror 那条 `ScrollableElement` 的路子）。
     */
    wheelDxRef.current += dx
    if (wheelRafRef.current !== 0) return
    wheelRafRef.current = window.requestAnimationFrame(() => {
      wheelRafRef.current = 0
      const d = wheelDxRef.current
      wheelDxRef.current = 0
      const cur = editMode ? areaRef.current : paintRef.current
      if (cur === null || d === 0) return
      const limit = cur.scrollWidth - cur.clientWidth
      cur.scrollLeft = Math.max(0, Math.min(limit, cur.scrollLeft + d))
      syncScroll(cur)
    })
  }

  /**
   * **横向滚动条多高，正文就得在底下让出多高** —— 2026-10-16 作者问「别人不是用触摸板的，
   * 是怎么左右滑动的？」，最终形态是**让系统画它自己那条**（与 VSCode 同一个长相：
   * macOS 上是覆盖式的，不滚看不见、一滚浮出来、零占位 —— 见 CSS 里那一段）。
   *
   * 但**别的平台**（Windows / Linux 的 WebView）那条是**占位**的：横向槽在框内，
   * 会盖住最后一行的尾巴。所以这里量一下 `offsetHeight - clientHeight`：
   *   · 覆盖式（macOS，含 Tauri 的 WKWebView）= 0 ⇒ `--scrollbar-pad` 为 0，什么都不变；
   *   · 占位式 = 十几像素 ⇒ 补到正文那两层的 `padding-bottom` 上（**只动内衬**，
   *     行高没被碰，行号那一列照旧与正文同一格）。
   *
   * `ResizeObserver` 认的是元素盒子的变化 —— 滚动条出现 / 消失会改 `clientHeight`，
   * 这条回调就会再走一遍（算出同一个值就不 setState，不会打转）。
   */
  const [scrollbarPad, setScrollbarPad] = useState(0)
  useEffect(() => {
    const el = editMode ? areaRef.current : paintRef.current
    if (el === null) return
    const read = () => {
      const h = el.offsetHeight - el.clientHeight
      setScrollbarPad((cur) => (cur === h ? cur : h))
    }
    read()
    const ro = new ResizeObserver(read)
    ro.observe(el)
    return () => ro.disconnect()
  }, [editMode, editing])

  /*
   * **文件头那一段在正文里的长度**（字符数）—— 它锁着，不许手改（见 `HEAD_LOCKED`）。
   * 分界规则在 `tomlPaint.ts` 的 `splitHeader`（开头连续的注释 / 空行，到第一个 `[表]` 为止）。
   *
   * ★ 跟着**当前文本**算，不记"打开时那一份的头"：`恢复默认值` 会把正文整份换成最初那份
   *   （头可能不一样），锁要跟着换过去。
   */
  /*
   * **只读态读到哪**（`top` / `left`，像素）—— 点「进入编辑模式」那一刻从下面那层
   * `<pre>` 上抄下来，编辑态开场照它摆回去（见下面那个 effect）。
   * 只读态与编辑态是**两个不同的滚动元素**，光靠 CSS 接不过来。
   */
  const readScrollRef = useRef({ top: 0, left: 0 })

  /*
   * **哪几行有问题**（2026-10-21 作者：「比如说这种换行了呀，你可以把它标成红色啊」）：
   * 语法错那一行 + 每一项缺参数所在的行（粘行时就是"上一行"）—— 正文里直接标出，
   * 不用用户自己数行号。
   */
  const badLines = useMemo(() => {
    const set = new Set<number>()
    if (editing === null) return set
    const at = editing.problem === null ? null : problemLineOf(editing.problem)
    if (at !== null) set.add(at)
    for (const m of editing.missing) if (m.line !== null) set.add(m.line)
    return set
  }, [editing])

  /*
   * 标题格那一句（`HeadNote`，2026-10-17 定的：所有提示都进标题右边那一格）。
   * 只放一句短的，长说明在底栏那条「与默认值对比」里展开。
   */
  const editNote = editing === null ? null : headNoteOf(editing, tr)

  const headLen = useMemo(
    () => (editing === null ? 0 : splitHeader(editing.text).head.length),
    [editing],
  )

  /*
   * **进编辑模式那一下**（2026-10-21 两轮）。
   *
   * 第一轮（「我只看到我的输入的光标在动，但是那些文字内容完全没动」）：
   * `<textarea autoFocus>` 把 caret 钉在索引 0，而索引 0 正落在**锁住的文件头**里
   * （`splitHeader` 把开头那连续几行注释整段算头，几百个字符）—— 进了编辑模式以后
   * 第一下打字 / Backspace 全被 `headLockedAt` 挡掉，屏幕上只剩一个在闪的光标。
   *
   * 第二轮（「它会帮我滚动到最上面，不是很喜欢」）：第一版把 caret 摆在正文第一行、
   * 还顺手把头滚出视野 —— 于是**在只读态滚到第 81 行的人，一点进编辑模式就被拉回顶部**。
   * 现在改成"接着看"：
   *   · 视图位置由 `readScrollRef` 从只读态那层 `<pre>` 接过来（按钮上记，见 JSX），
   *     一个字都不动；
   *   · caret 落在**眼下这一屏的第一行**（且不早于正文起点）—— 视野不动，但直接打字
   *     就落在眼前，第一轮那个坑也没回来。
   */
  const editAreaOpen = editMode && editing !== null
  /*
   * **手上那份正文的镜像**（给下面那个每帧对齐用）。在渲染时就同步，不用 effect——
   * 差值必须"当前"，晚一帧就会把刚同步过的那一次再判一次。
   */
  const textMirrorRef = useRef('')
  textMirrorRef.current = editing === null ? '' : editing.text
  useEffect(() => {
    if (!editAreaOpen) return
    const el = areaRef.current
    if (el === null) return
    const lh = Number.parseFloat(window.getComputedStyle(el).lineHeight)
    const { head } = splitHeader(el.value)
    const { top, left } = readScrollRef.current
    /* 滚动位置是像素、caret 是字符下标：先按行高折成行号，再折成那一行的起点 */
    const firstLine = Number.isFinite(lh) && lh > 0 ? Math.floor(top / lh) : 0
    const at = Math.max(head.length, offsetOfLine(el.value, firstLine))
    /* `preventScroll`：聚焦本身别把视图拽走（落点由下面那几行摆） */
    el.focus({ preventScroll: true })
    el.setSelectionRange(at, at)
    /*
     * `setSelectionRange` 在 caret 落于视口外时仍会滚一下 —— 摆完再把这四个数字按回去；
     * 着色层与行号自己搬（不调 `syncScroll`：那会把 effect 的依赖拉进一个每帧新函数）。
     */
    el.scrollTop = top
    el.scrollLeft = left
    const paint = paintRef.current
    if (paint !== null) {
      paint.scrollTop = top
      paint.scrollLeft = left
    }
    const nums = numsRef.current
    if (nums !== null) nums.scrollTop = top
  }, [editAreaOpen])

  /**
   * **每帧对一次：手上的正文必须等于 textarea 里那一份**（2026-10-21）。
   *
   * 作者报的是「我换行了，它这个前端没有实时刷新吧……显示的和实际内容位置错了」：
   * 光标下去了（textarea 里真有那个换行），可画字的 `<pre>` 还是上一份 —— 因为
   * 那一层的字是 `color: transparent` 的，**用户看不到 textarea 里的字**，只能看到
   * pre 画的旧内容，于是就"错位"。
   *
   * 为什么不能只靠 `onChange`：它是**唯一**回写点，但并不是每条编辑路径都会响 ——
   * 输入法合成、某些 WebView 的原生编辑、拖放、扩展改值，都可能把字塞进 DOM 而不
   * 经过它。漏一次，state 就与 DOM 分叉，pre 从此画的是旧的（而光标按新的走）。
   *
   * ⇒ 编辑态开着一帧对一次（`requestAnimationFrame`）。一致时**什么都不做**
   * （不 setState、不重渲染）；不一致就按 `keepHead` 的规矩补一次。
   * 比"再挂一个事件"可靠：不管从哪个空子进来，下一帧都对上。
   */
  useEffect(() => {
    if (!editAreaOpen) return
    let raf = 0
    const tick = () => {
      const el = areaRef.current
      if (el !== null) {
        /*
         * ① 滚动也一起对。`scroll` 事件是**合成器滚完之后**才派发的，差的那一帧
         *    正好是"字与光标错位"最显眼的时刻（拖滚动条 / 触控板快划时）。
         *    每帧比两个数字，不等才写 —— 不相等才写就不会引起额外布局。
         */
        const paint = paintRef.current
        if (paint !== null) {
          if (paint.scrollTop !== el.scrollTop) paint.scrollTop = el.scrollTop
          if (paint.scrollLeft !== el.scrollLeft) paint.scrollLeft = el.scrollLeft
        }
        const nums = numsRef.current
        if (nums !== null && nums.scrollTop !== el.scrollTop) nums.scrollTop = el.scrollTop
        /*
         * ② 正文：与 `onChange` 同一个口径（`keepHead` 保头）。
         * ★ 比在 **setState 之前**（拿镜像比），不能在 updater 里比：updater 里返回
         *   同一个对象虽然语义上"没变"，但只要这一帧还有别的待处理更新，React 就
         *   照样排一次渲染 —— 每帧排一次就是 60 次/秒的常驻重渲染（实测会撞
         *   「Maximum update depth exceeded」）。先比后 set，稳定时是真的什么都不做。
         */
        const dom = el.value
        const held = textMirrorRef.current
        if (dom !== held) {
          const fixed = keepHead(held, dom)
          if (fixed !== held) {
            textMirrorRef.current = fixed
            setEditing((cur) => (cur === null ? cur : { ...cur, text: fixed }))
          }
        }
      }
      raf = window.requestAnimationFrame(tick)
    }
    raf = window.requestAnimationFrame(tick)
    return () => window.cancelAnimationFrame(raf)
  }, [editAreaOpen])

  /**
   * **这次动作会不会动到文件头**（`from` = 这次要改写的区间在正文里的起点）——
   * 会就拦下并说一句（`HEAD_LOCKED`）。
   *
   * 判的是**将要被改写的区间**而不是光标位置：`Backspace` 没有选区时删的是光标
   * **左边**那一格，所以它的起点要减一（`Delete` 删的是右边那一格）。不改内容的键
   * （方向键 / Home / End / ⌘A / ⌘C / ⌘Z）在调用处就被筛掉了，压根不走这儿。
   */
  const headLockedAt = (e: { preventDefault: () => void }, from: number): void => {
    if (headLen === 0 || from >= headLen) return
    e.preventDefault()
    notifyHeadLocked()
  }

  /*
   * **重命名那一口框**（第十层）。2026-10-10 起这里只剩它一件事 ——
   * 「另存为一份新的」变成了右键菜单里的**「复制」**：名字由程序起
   * （`duplicateNameOf`），点一下就得一份，不再弹框问名字。
   *
   * ★ 2026-10-10 又一轮（作者：「它不要显示这个后缀，后缀我不希望它能改……
   *   把后缀灰色放到右侧，吸附在右边」）：输入框里**只装主名**（`name`），
   *   后缀（`ext`，含点）单独拆出来、灰色贴在行尾 —— 提交时原样拼回去。
   *   框里那两段说明也撤了（作者：「只改名字，这些文案不需要」「他正在使用，
   *   也不需要」）—— 这一格只剩「打名字 + 确定」。
   *
   * 名字的门槛（空 / 路径 / 后缀 / 不覆盖）仍全在后端，这里不重复判断；
   * 失败原话留在这口框里（不弹提示条，别把用户刚打的字顶掉）。
   */
  const [renaming, setRenaming] = useState<{
    row: PresetTableRow
    /** **主名**（不含后缀）—— 那一枚后缀单独在 `ext` 里、不可改 */
    name: string
    /** 后缀（含点，如 `.toml`；拆不出来就是空串）。提交时原样拼回去 */
    ext: string
    busy: boolean
    /** 上一句"为什么改名没成"的**详情**（存键，渲染时由 `rename.failed` 套进去） */
    error: Text | null
  } | null>(null)



  /*
   * 「定位」：把目标行滚到视口中央，然后**这一行自己**亮一下绿。
   *
   * ★ 2026-11-01（作者看截图定的）：「这个绿色的不是背景的，你把它做成背景的」——
   *   那块绿原来是页面根上一块绝对定位的 div，每帧量行的位置再摆过去，浮层与列表
   *   两条独立的运动，滚起来必然差半拍。现在它是行自己的底色，行怎么动它怎么动。
   *
   * ★ 2026-11-04 收口：滚 / 落位补测 / 绿底 / **停 10 秒淡出**全部交给共用件
   *   （`components/scroll/locate`）。这一页不再管时序、不再挂 `data-flash`、
   *   也不再自己 import 底层滚动函数。原先 `data-flash` + `transition` 那套（淡入
   *   160 / 停 1000 / 淡出 620）与工作台那套 `@keyframes` 一并退休 —— 作者：
   *   「大家都用一样的」。
   *
   * 三个入口共用（状态条「定位已应用」、来源格「复制自 X → 定位」、右键定位）。
   */
  const clearLocateLink = useCallback(() => {
    if (locateLinkTimer.current !== null) {
      window.clearTimeout(locateLinkTimer.current)
      locateLinkTimer.current = null
    }
    stopOriginHighlight.current?.()
    stopOriginHighlight.current = null
    setLocateLink(null)
  }, [])

  const flashRow = useCallback(
    (row: HTMLElement, opts?: { onDone?: () => void }) => {
      /* 连着定位两行：先叫停上一条（滚动动画 + 绿底 + 双行关联一起收） */
      clearLocateLink()
      stopLocate.current?.()
      stopLocate.current = locateIntoView(row, opts)
    },
    [clearLocateLink],
  )

  /*
   * 状态条上的「定位」。
   *
   * 全局只有一个「已应用」，机型筛选可能正好把它筛没了 —— 作者不愿意看到
   * 「筛完之后不知道哪套在生效」。点它清掉机型筛选（已应用一定在本地 MKP 表里），
   * 等重画完把那一行滚到视口中央。它替代了原来页脚那个「已应用 … →」按钮：
   * 客户端不知道「基底 / 出厂」这些工作台的概念，页脚那句话整个搬走了。
   */
  const locateApplied = () => {
    menu.close()
    page.setKind('mkp')
    page.setScope('local')
    data.pickMachine('')
    /* 在用的那份可能来自别的来源 —— 不放开来源筛选就找不到它 */
    page.setSourceFilter('all')
    window.setTimeout(() => {
      const row = rootRef.current?.querySelector('tr[data-live="true"]') as HTMLElement | null
      if (row !== null) flashRow(row)
    }, 60)
  }

  /*
   * **首页版本胶囊跳过来的定位**（`pending.locate`）：目标行是那一份本地预设。
   * 数据可能还没读回来（懒加载后首次挂载 / 刚切到本页）—— 等 `data.local` 里找得到它
   * 再滚过去闪一下；找不到就停在清完筛选的本地 MKP 表上（不猜一个行键，同 `goLocal`）。
   * 一次跳转只闪一下（按 `nonce` 记账，同一次跳转里 `data.local` 变几次都不重复闪）。
   */
  const pendingLocate = pending?.locate ?? null
  const pendingLocateNonce = pending?.nonce ?? null
  const pendingLocateSeen = useRef<number | null>(null)
  useEffect(() => {
    if (pendingLocateNonce === null || pendingLocate === null) {
      pendingLocateSeen.current = null
      return
    }
    if (pendingLocateSeen.current === pendingLocateNonce) return
    const file = data.local.find((f) => f.fileName === pendingLocate)
    if (file === undefined) return
    pendingLocateSeen.current = pendingLocateNonce
    /* 行键按「全部机型」那一档算（与 `locateRow` 同一条规则） */
    const rowKey = `local::${file.identityId ?? file.contentId ?? file.path}`
    window.setTimeout(() => {
      const row = rootRef.current?.querySelector(
        `tr[data-rowkey="${CSS.escape(rowKey)}"]`,
      ) as HTMLElement | null
      if (row !== null) flashRow(row)
    }, 60)
  }, [pendingLocateNonce, pendingLocate, data.local, flashRow])

  /*
   * **来源定位**（「复制自 X」那一格点过来）：切到来源所在的表（local / cloud、
   * 必要时换类型档）、清掉机型筛选与搜索词（不然目标行可能被筛没）、
   * 滚过去亮一下 —— 用户要的是"看见我从哪复制来的"，缺一步都到不了那个效果。
   *
   * ★ **不展开、也不收起**（2026-10-30 作者两句话定死）：
   *   第一句「点击了这些跳转过去的，不要展开呀」⇒ 目标行**绝不**展开；
   *   第二句「我原本是展开的，就没必要去取消它……原本的那个状态不用改变——
   *   它就只是上下滚动，然后去定位，我再切换回来还是保持我原本的位置」
   *   ⇒ **不碰 `expandedKey`**：他手上那张卡原地开着，跳过去只是滚 + 闪，
   *   切换回来（本地 ⇄ 云端）那张卡还在原处。
   *
   *   （上一版两次都改错方向：先 `setExpandedKey(target.rowKey)` 把目标炸开，
   *   再一律 `null` 把手里那张也收了 —— 都不是他要的。）
   *
   * 行键按「全部机型」那一档算（local 行的键里带机型筛选，见 `originCellOf`）；
   * 类型轴只在目标说得出类型时才切（认不出类别的那份两张表里都有，不动当前档）。
   * 60ms 与 `locateApplied` 同一个数：等 React 把换轴 + 清筛选的重画落完盘再找行。
   */
  const locateRow = (target: LocateTarget, fromKey: string | null = null) => {
    menu.close()
    clearLocateLink()
    /*
     * 清机型筛选会把本地行的行键换掉（键里带机型）——**先**把手上开着的那张卡
     * 按路径记下来，等本地表再画出来时由上面的 effect 接回去。
     */
    const openRow =
      expandedKey === null ? undefined : page.local.rows.find((r) => r.rowKey === expandedKey)
    if (openRow !== undefined) setKeepOpenPath(openRow.path)
    page.setScope(target.scope)
    if (target.kind !== null) page.setKind(target.kind)
    data.pickMachine('')
    page.setQuery('')
    /* 目标行可能在另一个来源下 —— 同上，放开来源筛选才送得到 */
    page.setSourceFilter('all')
    /* `expandedKey` **一个字都不动** —— 见上面那段：只滚 + 闪，不动他手上那张卡 */
    window.setTimeout(() => {
      const row = rootRef.current?.querySelector(
        `tr[data-rowkey="${CSS.escape(target.rowKey)}"]`,
      ) as HTMLElement | null
      if (row === null) return
      const linkFrom = fromKey !== null && fromKey !== target.rowKey ? fromKey : null
      if (linkFrom === null) {
        flashRow(row)
        return
      }
      /*
       * 文件记录里的「定位」：等滚动到位、目标行开始亮绿时，再一起亮起原行并把
       * 两行用箭头连起来（箭头指向目标行）；二者与定位高亮同寿，自动淡出。
       */
      flashRow(row, {
        onDone: () => {
          const root = rootRef.current
          if (root === null) return
          const fromRow = root.querySelector(
            `tr[data-rowkey="${CSS.escape(linkFrom)}"]`,
          ) as HTMLElement | null
          if (fromRow === null) return
          stopOriginHighlight.current?.()
          /* 原行常亮当参照，只有箭头指向的目标行呼吸（视觉焦点在落点） */
          stopOriginHighlight.current = highlightElement(fromRow, { breathe: false })
          setLocateLink({ fromKey: linkFrom, toKey: target.rowKey, nonce: Date.now() })
          if (locateLinkTimer.current !== null) window.clearTimeout(locateLinkTimer.current)
          locateLinkTimer.current = window.setTimeout(() => {
            locateLinkTimer.current = null
            stopOriginHighlight.current?.()
            stopOriginHighlight.current = null
            setLocateLink(null)
          }, LOCATE_TOTAL_MS)
        },
      })
    }, 60)
  }

  /**
   * 文件记录弹窗里点「定位」：按记录里的来源预设引用在本地表找到那一行，
   * 关掉记录框后复用来源定位（清筛选、滚动、高亮），并把原来打开记录的那一行
   * 一起高亮、用箭头指向被定位的来源行。
   */
  const locateHistorySource = (ref: PresetFileHistoryPresetRef) => {
    const file = data.local.find(
      (f) =>
        (ref.identityId != null && f.identityId === ref.identityId) ||
        (ref.path != null && f.path === ref.path),
    )
    if (file === undefined) return
    const localKeyOf = (f: LocalPresetFile) =>
      `local::${f.identityId ?? f.contentId ?? f.path}`
    const targetKey = localKeyOf(file)
    const origin =
      historyTarget?.scope === 'local'
        ? data.local.find(
            (f) =>
              (historyTarget.identityId !== null &&
                f.identityId === historyTarget.identityId) ||
              f.path === historyTarget.path,
          )
        : undefined
    const fromKey = origin === undefined ? null : localKeyOf(origin)
    setHistoryTarget(null)
    locateRow(
      {
        scope: 'local',
        kind: file.kind === null ? null : 'mkp',
        rowKey: targetKey,
        fileName: file.fileName,
      },
      fromKey,
    )
  }

  /**
   * 云端那份 MKP 条目在**本地表**里那一行的行键（还没下载 ⇒ `null`）。
   *
   * 云端行的键认 `fileName`、本地文件行的键认**路径**，中间那道转换只有 `localIndex`
   * 给得出（`cloudSource` 就是"从云端哪条下来的"）—— 这正是云端行那三态认亲的同一本账。
   * 行键按「全部机型」那一档算，因为 `goLocal` 会把机型筛选清掉。
   */
  const localFileRowKey = (fileName: string): string | null => {
    const hit = data.localIndex.find((e) => e.cloudSource === fileName)
    if (hit === undefined) return null
    /* 本地行键认内容身份（全部机型那一档机型段为空）；老文件没有才退回路径 */
    const local = data.local.find((f) => f.path === hit.path)
    return `local::${local?.identityId ?? local?.contentId ?? hit.path}`
  }

  /*
   * **云端行 → 本地表**（2026-10-16 作者：「云端的右键菜单需要一个切换到本地的，
   * 懒得点那个本地的切换」）。
   *
   * ★ **只是切过去，不展开详情**（作者当天补的第二句：「还有切换到本地的，
   *   不要展开详细」）—— 上一版顺手 `setExpandedKey`，结果切过去那一行是炸开的，
   *   一屏里多出一大块他没要看的详情。所以下面**没有** `setExpandedKey`，
   *   只滚过去 + 闪一下：那一下闪光已经足够回答"是这一行"。
   *
   * 另两件事，与上面「来源定位」同一套手势：
   *   ① 切到本地表；
   *   ② 清掉机型筛选与搜索词 —— 不清的话目标行可能正好被筛掉，切过去看见一张空表，
   *      那比不切更让人糊涂。
   *
   * 滚过去那一行要先认出它，账本与云端行那三态是**同一本**（`localIndex`）：
   * MKP 档的本机副本是「本地文件」行，键形如 `local::<内容身份>`（`localFileRowKey`）；
   * 切片器档那一行在本地表里与云端**同形**（都是 `<机型>:<路径>`），原样带过去。
   * **认不出就不滚**（还没下载、正好不在列表里）—— 列表照常在那儿，不猜一个行键。
   */
  const goLocal = (row: PresetTableRow) => {
    menu.close()
    page.setScope('local')
    /* 目标可能来自别的来源 —— 不放开来源筛选就找不到它 */
    page.setSourceFilter('all')
    data.pickMachine('')
    page.setQuery('')
    const rowKey = page.kind === 'mkp' ? localFileRowKey(row.fileName) : `${row.machineId}:${row.path}`
    if (rowKey === null) return
    window.setTimeout(() => {
      const hit = rootRef.current?.querySelector(
        `tr[data-rowkey="${CSS.escape(rowKey)}"]`,
      ) as HTMLElement | null
      if (hit !== null) flashRow(hit)
    }, 60)
  }

  /*
   * 切机型 / 分段之前先关菜单：它指向的那一行可能已经不在了，
   * 停在一个不存在的行上的菜单，点哪一项都是在对空气动手。
   */
  const pickMachine = (machineId: string) => {
    menu.close()
    data.pickMachine(machineId)
  }


  const setKind = (next: PresetKindAxis) => {
    menu.close()
    page.setKind(next)
  }

  const setScope = (next: PresetScopeAxis) => {
    menu.close()
    page.setScope(next)
  }

  // ——————————————————————————————————————————————————————————
  // 菜单里的动作
  // ——————————————————————————————————————————————————————————

  /**
   * **复制链接**（2026-10-09 接通）：交付预设下载链接由后端按**当前数据源**算 ——
   * 与下载管道同一个寻址出口，复制到的链接就是下载时取的那个地址。
   * 拿到就进剪贴板（`api.copyText` → Rust 那一侧写）；没配数据源 / 算不出来照实说，
   * 不编一个假 URL。
   */
  const copyLink = (row: PresetTableRow) => {
    api.getFileUrl(row.fileName).then(
      (url) => {
        void api.copyText(url).then(
          () => setNote({ text: msg('presets.page.link.copied', { name: row.fileName }), bad: false }),
          () => setNote({ text: msg('presets.page.link.clipFailed'), bad: true }),
        )
      },
      (e: unknown) => setNote({ text: msg('presets.page.link.fetchFailed', { detail: errorText(e) }), bad: true }),
    )
  }

  /**
   * **把云端这一版落到「behind 这一份本地文件」上**（两条入口共用的一段）。
   *
   * 云端行那颗「更新」与本地行那颗「更新」都走这里 —— 区别只在"更新谁"由调用方定。
   *
   * 三步：
   *   ① 读逐参数三方账（`presetSync`，允许后端顺手把云端新版字节取回来）；
   *   ② **没有要改值的项** ⇒ 直接「应用 0 项」：值一个不动，云端的注释 / 新字段 /
   *      时间戳与来源记录跟着新版走 —— 「有新版」就此消失（原来这一步什么都不写，
   *      于是注释级换版永远挂着「有新版」）；
   *   ③ **有要改值的项** ⇒ 顺势打开「修改参数 → 选择要更新的参数」那一屏，
   *      由用户勾（采用云端新值）/ 不勾（保持我的值）后一次落下去。
   *
   * `behind` = 要更新的那一份本地文件；`fileName` = 它对应的云端文件名（文案用）。
   *
   * ★ 定义写在两个调用方**前面**（`const` 有暂时性死区：写在后面调用方拿不到）。
   */
  /**
   * 更新失败要当场自愈：重读本地列表 + 草稿摘要再说话。拒绝理由可能是上一帧的
   * 草稿状态（文件被别处换过、草稿正文陈旧），刷新完用户立刻能放弃再点，不必重启。
   */
  const reportUpdateFailure = (e: unknown) => {
    draftMutated()
    void data.refreshLocal().catch((refreshError: unknown) => {
      setNote({
        text: msg('presets.page.update.failedWithRefresh', {
          detail: errorText(e),
          refresh: errorText(refreshError),
        }),
        bad: true,
      })
    })
    setNote({ text: msg('presets.page.update.failed', { detail: errorText(e) }), bad: true })
  }

  const applyCloudUpdate = async (
    behind: LocalPresetFile,
    fileName: string,
    op: OpHandle,
  ): Promise<void> => {
    /*
     * ② 读逐参数三方账。`fetchMissing: true` 允许后端**顺手把云端新版字节取回来**
     * （内部基准，**不动本地这份文件**）—— 所以这里不需要先「下载」一遍。
     *
     * ★ 这一处是"全应用为看差异发网络"的**两个入口之一**（另一个是参数页那颗按钮），
     * 因为用户到这一步已经点了「更新」（作者 2026-10-20：不点就别替他去取）。
     */
    let sync: Awaited<ReturnType<typeof data.presetSync>>
    try {
      sync = await data.presetSync(behind.path, true, op.id)
    } catch (e) {
      op.skip('sync_read', 'sync_read_failed')
      op.skip('empty_apply', 'sync_read_failed')
      op.skip('params_modal', 'sync_read_failed')
      op.end('failed', 'sync_read_failed')
      throw e
    }
    op.stage('sync_read', {
      cloudReady: sync?.cloudReady === true,
      pending: sync?.entries.filter((e) => e.pending).length ?? 0,
    })
    /*
     * `null` = 这一份不认云端（复制出来的那一份）。账本已经把它滤掉了，
     * 正常走不到这里 —— 万一走到（数据刚被别处改过），也**不许当成"零项待处理"**，
     * 那样会让人以为云端这一版没动过任何一项。
     */
    if (sync === null) {
      op.skip('empty_apply', 'not_cloud_bound')
      op.skip('params_modal', 'not_cloud_bound')
      setNote({
        text: msg('presets.page.update.noLocalMatch', { name: fileName }),
        bad: true,
      })
      op.end('failed', 'no_local_match')
      return
    }
    if (!sync.cloudReady) {
      op.skip('empty_apply', 'cloud_not_ready')
      op.skip('params_modal', 'cloud_not_ready')
      setNote({
        text: msg('presets.page.update.cloudNotReady', { name: fileName }),
        bad: true,
      })
      op.end('failed', 'cloud_not_ready')
      return
    }
    const pending = sync.entries.filter((e) => e.pending)
    /*
     * ③a **没有要改值的项** ⇒ 直接「应用 0 项」（= 把这一版收进来）：
     *    值一个不动，云端的注释 / 新字段 / 时间戳与来源记录跟着新版走 ——
     *    「有新版」就此消失（原来这一步什么都不写，于是它永远挂着）。
     */
    if (pending.length === 0) {
      try {
        await data.applyParamDecisions(behind.path, [], op.id)
      } catch (e) {
        op.skip('empty_apply', 'apply_failed')
        op.skip('params_modal', 'apply_failed')
        op.end('failed', 'apply_failed')
        throw e
      }
      op.stage('empty_apply', { pending: 0 })
      op.skip('params_modal', 'no_pending_changes')
      /*
       * ★ **措辞要说实话**（2026-10-29 作者截图：提示"已经是最新"，行上却仍挂着「更新」）。
       *
       * 这一趟写的是来源记录 + **发布线与序号**（`param_sync::apply_at` 里 `remaining == 0`
       * 那一支）。而目录还没有发布身份时（`catalogId` / `publishTag` 都是空），那两格
       * 没东西可写 ⇒ 判定仍是 `unverified` ⇒ 按钮还在。这时候说"已经是最新"就是在骗人：
       * 内容确实按云端处理完了，但**基线记不下来**。
       */
      const line = data.delivery.catalogLine
      setNote({
        text:
          line === null
            ? msg('presets.page.update.zeroPendingNoLine', { name: behind.fileName })
            : msg('presets.page.update.zeroPending', { name: behind.fileName }),
        bad: false,
      })
      op.end('ok')
      return
    }
    /*
     * ③b **有要改值的项** ⇒ 顺势打开「修改参数」并把「选择要更新的参数」那一屏带开
     *    （`syncFirst`）：那一屏里逐项勾，勾上的采用、没勾的保持 —— 用户看着定，
     *    不再替他静默采用任何一项。
     *
     * ★ 2026-10-20：那一屏的「应用」**只写进草稿**（一次撤销能整批退回来），
     *   真正落盘要用户在那张参数页上点「保存」—— 作者：「应该保存的时候才算真的用，
     *   跟编辑一样」。所以这里放人进去就够了，不再有"点一下当场改写文件"的路径。
     */
    const machineId = behind.machineId ?? behind.basedOnMachineId
    const versionId = behind.versionId ?? behind.basedOnVersionId
    if (machineId === null || versionId === null) {
      op.skip('empty_apply', 'pending_changes_require_pick')
      op.skip('params_modal', 'unknown_attribution')
      setNote({
        text: msg('presets.page.update.unknownAttribution', { name: behind.fileName }),
        bad: true,
      })
      op.end('failed', 'unknown_attribution')
      return
    }
    op.skip('empty_apply', 'pending_changes_require_pick')
    op.stage('params_modal', { pending: pending.length })
    setParamModal({
      target: {
        path: behind.path,
        fileName: behind.fileName,
        machineId,
        versionId,
        contentId: behind.identityId ?? behind.contentId ?? null,
        identityId: behind.identityId ?? null,
        updateDecision:
          behind.presetState !== undefined
            ? behind.presetState.primaryAction === 'rebuild'
              ? 'replaceLegacy'
              : behind.presetState.status === 'cannotLocate'
                ? 'cannotLocate'
                : 'normalUpdate'
            : (behind.updateDecision ?? null),
      },
      syncFirst: true,
      locateUnsaved: false,
    })
    setNote({
      text: msg('presets.page.update.askPick', { name: behind.fileName, count: pending.length }),
      bad: false,
    })
    op.end('ok', 'awaiting_user_pick')
  }

  /**
   * **本地行那颗「更新」**（2026-10-20 作者：「这个下面应该加一个更新按钮，就是说有新的时候
   * 就出现一个更新按钮。我点了之后，它就跟云端一样更新了，就不用跳转到云端那边去更新」）。
   *
   * 与云端行那颗走**同一段落地逻辑**（[`applyCloudUpdate`]）—— 区别只在"更新谁"由这一行
   * 自己说了算：就是**这一份**（不再按云端文件名去账本里找"第一份落后的"）。
   * 于是同一云端条目下有好几份时，从哪个行点就更新哪个行。
   */
  /** 旧版预设点更新：走「移入回收站并更新」两阶段模态框，不直接改旧文件。 */
  const askReplaceLegacy = (local: LocalPresetFile, cloudFile: string | null) => {
    menu.close()
    setReplaceError(null)
    setReplaceResult(null)
    setReplaceBusy(false)
    setReplaceAsk({
      path: local.path,
      fileName: local.fileName,
      cloudFile,
      oldModified: local.legacyModified === true,
      reasons: local.updateReasons ?? [],
    })
  }

  /** 后端机械决策优先；旧后端/演示缺这一格时退回旧 `legacy` 口径。 */
  const updateDecisionOf = (local: LocalPresetFile): 'normalUpdate' | 'replaceLegacy' | 'cannotLocate' => {
    /* 后端统一状态机优先：动作与原因只认这一份结论。 */
    if (local.presetState !== undefined) {
      if (local.presetState.primaryAction === 'rebuild') return 'replaceLegacy'
      if (local.presetState.status === 'cannotLocate') return 'cannotLocate'
      return 'normalUpdate'
    }
    if (local.updateDecision === 'replaceLegacy' || local.updateDecision === 'cannotLocate') {
      return local.updateDecision
    }
    if (local.updateDecision === 'normalUpdate') return 'normalUpdate'
    return local.legacy === true ? 'replaceLegacy' : 'normalUpdate'
  }

  const runUpdateLocal = (row: PresetLocalRow) => {
    /*
     * 按钮显示条件是 `updateStatusOf().action === 'update'`：本地行上 `outdated` 与
     * `unchanged` 都给更新（后者用于补齐注册表新键）。
     * `elsewhere` / `unverified` / `inconsistent` 等档位不许并，但要给回话，不静默早退。
     */
    if (!stateOf(row).needsUpdate) {
      setNote({
        text: msg('presets.page.update.notAllowed', { name: row.fileName }),
        bad: true,
      })
      return
    }
    const local = data.local.find((f) => f.path === row.path)
    if (local === undefined) {
      setNote({ text: msg('presets.page.update.gone', { name: row.fileName }), bad: true })
      return
    }
    const decision = updateDecisionOf(local)
    if (decision === 'cannotLocate') {
      setNote({
        text: msg('presets.page.update.cannotLocate', { name: local.fileName }),
        bad: true,
      })
      return
    }
    if (decision === 'replaceLegacy') {
      askReplaceLegacy(local, local.cloudFile ?? null)
      return
    }
    /* 连点的第二下丢掉（见 `useActionGuard`）—— 两次更新会各写一遍盘 */
    if (!enter('update', row.rowKey)) return
    const cloudName = row.basedOnCloud ?? row.fileName
    const op = startOp({
      action: 'preset.update',
      target: row.fileName,
      debugId: 'preset.detail.update',
    })
    setNote({ text: msg('presets.page.update.running', { name: row.fileName }), bad: false })
    void applyCloudUpdate(local, cloudName, op)
      .catch(reportUpdateFailure)
      .finally(() => leave('update', row.rowKey))
  }

  /** 切换云端更新：只改后端绑定状态（Following ↔ Paused），保留来源、参数与历史。 */
  const toggleFollowUpstream = (row: PresetTableRow) => {
    menu.close()
    const target = row.updateBinding === 'following' ? 'paused' : 'following'
    api
      .setPresetUpdateBinding(row.identityId ?? null, row.path ?? null, target)
      .then(
        () => {
          deliveryMutated()
          void data.refreshLocal()
        },
        (e: unknown) => setNote({ text: errorText(e), bad: true }),
      )
  }

  /** 设为独立预设（`detached`）：解除与云端的更新关系 —— 文件、参数、来源记录都不动，只是不再检查/提示云端更新。
      非独立两档都能进来（跟随时直接设为独立，暂停时同样）；反过来要再跟云端走「关联云端预设…」。 */
  const makeIndependent = (row: PresetTableRow) => {
    menu.close()
    api
      .setPresetUpdateBinding(row.identityId ?? null, row.path ?? null, 'detached')
      .then(
        () => {
          deliveryMutated()
          void data.refreshLocal()
        },
        (e: unknown) => setNote({ text: errorText(e), bad: true }),
      )
  }

  /** Detached 预设：打开「重新绑定上游」对话框（后端校验逻辑键 / 机型版本 / 目录唯一性）。 */
  const openRebind = (row: PresetTableRow) => {
    menu.close()
    setRebindAsk({
      row,
      value: row.sourceAssetKey ?? row.upstream?.assetKey ?? '',
      busy: false,
      error: null,
    })
  }

  const confirmRebind = () => {
    const ask = rebindAsk
    if (ask === null || ask.busy) return
    const assetKey = ask.value.trim()
    if (assetKey === '') {
      setRebindAsk({ ...ask, error: tr('presets.rebind.label') })
      return
    }
    setRebindAsk({ ...ask, busy: true, error: null })
    api
      .rebindPresetUpstream(ask.row.identityId ?? null, ask.row.path ?? null, assetKey)
      .then(
        () => {
          setRebindAsk(null)
          deliveryMutated()
          void data.refreshLocal()
          setNote({
            text: msg('presets.page.rebind.saved', { name: ask.row.fileName }),
            bad: false,
          })
        },
        (e: unknown) => {
          setRebindAsk((cur) => (cur === null ? cur : { ...cur, busy: false, error: errorText(e) }))
        },
      )
  }

  /**
   * **云端行的「更新」**（2026-10-10 作者规格；2026-10-20 改过一遍走法）。
   *
   * 「更新谁」：**来源记录指向这个云端条目、还没跟上当前版的那一份本地文件**
   * （同一云端条目下我可能有好几份 —— 取列表里第一份落后的；复制件不在账本里，
   * 永远不会被当成"要更新的那一份"）。找到之后交给 [`applyCloudUpdate`] 落地。
   *
   * ★ 定义写在 [`applyCloudUpdate`] **后面**：`const` 有暂时性死区，反过来拿不到。
   */
  const runUpdate = (row: PresetTableRow) => {
    if (row.scope !== 'cloud') return
    /* 与本地行那颗「更新」共用一把锁：同一行上两条入口都是"更新这一份" */
    if (!enter('update', row.rowKey)) return
    const fileName = row.fileName
    void (async () => {
      setNote({ text: msg('presets.page.update.running', { name: fileName }), bad: false })
      /*
       * ① 更新的是**本地那一份**：它跟这个云端条目的关系**只看身份账本**
       * （`cloudSource` 对上它），而且还没跟上当前版（`basedOn !== 'current'`）。
       * **先读一遍本地列表**：更新对象要在动手之前定下来。
       */
      const [localPresets, index] = await Promise.all([
        api.getLocalPresetFiles(),
        api.getLocalPresetIndex(),
      ])
      const indexByPath = new Map(index.map((e) => [e.path, e]))
      const behind =
        localPresets.find((f) => {
          const entry = indexByPath.get(f.path)
          return (
            f.kind === 'mkp_preset' &&
            /* 只动**下载建的主份**：副本各有各的更新，不被这一下波及 */
            isMainCopy(f) &&
            entry !== undefined &&
            entry.cloudSource === fileName &&
            f.basedOn !== 'current'
          )
        }) ?? null
      if (behind === null) {
        setNote({
          text: msg('presets.page.update.nothingToDo', { name: fileName }),
          bad: false,
        })
        return
      }
      const behindDecision = updateDecisionOf(behind)
      if (behindDecision === 'cannotLocate') {
        leave('update', row.rowKey)
        setNote({
          text: msg('presets.page.update.cannotLocate', { name: behind.fileName }),
          bad: true,
        })
        return
      }
      if (behindDecision === 'replaceLegacy') {
        leave('update', row.rowKey)
        askReplaceLegacy(behind, fileName)
        return
      }
      const op = startOp({
        action: 'preset.update',
        target: fileName,
        debugId: 'preset.list.update',
      })
      await applyCloudUpdate(behind, fileName, op)
    })()
      .catch(reportUpdateFailure)
      .finally(() => leave('update', row.rowKey))
  }

  /**
   * 撞名那一格点「导入」：再来一次，这次允许**自动改名** ——
   * 落一份新的（`A1-fast-2.toml`），原来那份一个字节不动，两份都留着。
   */
  const confirmTakenImport = () => {
    if (takenAsk === null || takenAsk.busy) return
    /* 连点两下会导入两份（自动改名的第二份），同步闸先占住 */
    if (!enter('import', takenAsk.fileName)) return
    const ask = takenAsk
    const op = startOp({ action: 'preset.download', target: ask.fileName })
    setTakenAsk({ ...ask, busy: true })
    data.fetchCloud(ask.fileName, true, undefined, op.id).then(
      (done) => {
        leave('import', ask.fileName)
        setTakenAsk(null)
        op.end('ok', 'renamed')
        setNote({
          text: msg('presets.page.import.takenDone', { name: done.fileName }),
          bad: false,
        })
      },
      (e: unknown) => {
        op.end('failed', 'import_failed')
        leave('import', ask.fileName)
        setTakenAsk((cur) => (cur === null ? cur : { ...cur, busy: false }))
        setNote({ text: msg('presets.page.import.failed', { detail: errorText(e) }), bad: true })
      },
    )
  }

  /**
   * 云端表那颗按钮。**两条路，都是"把云端的东西落到我机器上"**（2026-10-10 按「本地 / 云端」改口径）：
   *
   *   MKP 云端行「下载」（本地还没有）  → `fetchCloud`：取回云端当前版 + 落一份**本地文件**；
   *   MKP 云端行「更新」（本地已有、云端有新版的）→ `runUpdate`：取回新版 + 逐项比较，
   *       没冲突的按新版采用、冲突的让用户选，**确认后才一次性写回本地文件**；
   *   切片器 / 交付预设（`presetUid` 在） → `downloadPreset(fileName)`：落下载区 `mkp/`；
   *   云端仓库的文件                 → 契约里有签名，所以**照调**。
   *     假后端一定抛 `NotImplementedError`（自带人话 hint，A2），界面接住原样显示
   *     —— 不许整页白屏，也不许静默吞掉（吞掉就等于把「哪个口子没接」藏起来）
   */
  const download = (row: PresetTableRow, opts?: { place?: boolean }) => {
    /*
     * `place: false` = 只落文件、不放进切片器（右键「下载不放入」）。
     * 它只影响切片器配置那一条路（MKP 预设的"顺手那一手"是「设为使用中」，另一格开关）。
     */
    const place = opts?.place ?? true
    /*
     * 旧菜单 / 旧按钮带的 row 是打开那一刻的快照。下载完成后底账已经翻成"本地已有"，
     * 但那份旧 row 还写着"未下载" ⇒ 菜单又变亮、点了会重复取回。动作入口按 rowKey
     * 到当帧的表里重读这一行，判据与行 / 菜单 / 详情同源，不另写一套。
     */
    if (row.scope === 'cloud') {
      const fresh =
        pageRef.current.cloud.rows.find((r) => r.rowKey === row.rowKey) ??
        pageRef.current.local.rows.find((r) => r.rowKey === row.rowKey)
      if (fresh !== undefined && fresh.scope === 'cloud') {
        if (stateOf(fresh).action === 'none') {
          setNote({ text: msg('presets.page.download.alreadyLatest', { name: row.fileName }), bad: false })
          return
        }
      }
    }
    /*
     * 连点的第二下丢掉（见 `useActionGuard`）：第一下已经把本地那份落下来了，
     * 第二下就变成"撞名、再导入一份"。三个入口共用这把锁。
     */
    /* 云端较旧的行任何入口都不该走到这里（按钮与右键项都已撤）—— 兜底也别做反向更新 */
    if (row.scope === 'cloud' && row.basedOn === 'newer') return
    if (!enter('download', row.rowKey)) return
    if (row.scope === 'cloud' && row.localState !== undefined) {
      /* 「更新」≠ 只把云端取回来：要把差异处理到本地这份上（见 runUpdate）。
         判据与徽章/按钮同源：`updateStatusOf` 说更新才更新，`stale` 不再是唯一入口。 */
      if (stateOf(row).needsUpdate) {
        /* 交给更新那把锁（它自己也防连点），这一把先放掉 */
        leave('download', row.rowKey)
        runUpdate(row)
        return
      }
      /* 「下载」：本地还没有这一份 —— 取回云端当前版并落一份本地的 */
      setNote({ text: msg('presets.page.download.running', { name: row.fileName }), bad: false })
      const op = startOp({
        action: 'preset.download',
        target: row.fileName,
        debugId: 'preset.list.download',
      })
      data.fetchCloud(row.fileName, false, undefined, op.id).then(
        async (done) => {
          leave('download', row.rowKey)
          op.stage('cloud_fetched', { fileName: done.fileName })
          /*
           * ★ a04：**同名已经有一份了** —— 不覆盖、也不静默：问用户
           * （同意就自动改一个没被占的名字落一份新的，原来那份一个字节不动）。
           * 这条路上不自动「使用」：用户还没说要不要导入那一份新的。
           */
          if (done.takenBy !== undefined) {
            op.skip('auto_use', 'taken_ask')
            op.end('ok', 'taken_ask')
            setTakenAsk({
              fileName: row.fileName,
              existingPath: done.takenBy,
              suggestedName: done.suggestedName ?? row.fileName,
              busy: false,
            })
            return
          }
          /*
           * 「下载后自动使用」（2026-11-18，设置页那一格，出厂开）：
           * 取回本机就接着走「使用」—— 与首页「下载并使用」的第二步同一件事。
           * 下载已经成功；这一步失败要分开说，不能让整件事看起来像没下成。
           */
          if (!autoUseAfterDownload) {
            op.skip('auto_use', 'auto_use_disabled')
            op.end('ok')
            setNote({
              /* 一句大白话就够（2026-10-13 作者：**技术细节不必让用户知道**）——
                 "云端字节进了下载区、另落一份你自己那份"是我们内部的两件事，
                 用户要的是"这下我能用它了" */
              text: msg('presets.page.download.done', { name: done.fileName }),
              bad: false,
            })
            return
          }
          try {
            await data.apply(done.fileName, done.path, done.contentId ?? null, op.id)
            op.stage('auto_use')
            op.end('ok')
            setNote({
              text: msg('presets.page.download.doneUsed', { name: done.fileName }),
              bad: false,
            })
          } catch (e: unknown) {
            op.skip('auto_use', 'auto_use_failed')
            op.end('failed', 'auto_use_failed')
            setNote({
              text: msg('presets.page.download.doneUseFailed', { detail: errorText(e) }),
              bad: true,
            })
          }
        },
        (e: unknown) => {
          leave('download', row.rowKey)
          op.skip('cloud_fetched', 'fetch_failed')
          op.skip('auto_use', 'fetch_failed')
          op.end('failed', 'fetch_failed')
          /* 断网 / 取不回来照实说：不假装已经可以使用（它确实还不能用） */
          setNote({ text: msg('presets.page.download.failed', { detail: errorText(e) }), bad: true })
        },
      )
      return
    }
    if (row.presetUid !== undefined) {
      /*
       * 盘上那份不对劲的两档（旧版本 / 认不出）走的是**同一条下载管道**（再下一遍，
       * 旧份自动归档）—— 动词统一叫「更新」（与按钮一致：云端有更新就该说更新，
       * 「重新下载」那种吓唬人的说法不再出现在动作上）；认不出的实情在结果那句话里说。
       * 别在这里分支去找"另一个命令"：没有那个命令。
       */
      const updating = row.presetState === 'tampered' || row.presetState === 'old'
      const op = startOp({
        action: updating ? 'preset.update' : 'preset.download',
        target: row.fileName,
        debugId: updating ? 'preset.list.update' : 'preset.list.download',
      })
      setNote({
        text: updating
          ? msg('presets.page.update.running', { name: row.fileName })
          : msg('presets.page.download.running', { name: row.fileName }),
        bad: false,
      })
      /* 过程如实说：一次调用一路水位，后端推到哪说到哪 —— 不编一个分母，也不转空圈 */
      data
        .downloadPreset(
          row.fileName,
          (tick) => setNote({ text: tickText(tick), bad: tick.stage === 'failed' }),
          place,
          op.id,
        )
        .then(
          (receipt) => {
            leave('download', row.rowKey)
            op.stage('download_receipt', {
              indexed: receipt.integrity !== 'notRecorded',
            })
            op.end('ok')
            /*
             * 回执把两件事分开说：**取回来 / 校验过没有**、**放进切片器成没成**。
             *   · `placed` 缺席 = 这次没做放入（MKP 预设 / 「下载不放入」）；
             *   · `failed` 非空 = 哪几个账号没写进去 —— 不许用一句"下载成功"盖过去；
             *   · `integrity = notRecorded` = 目录没登记校验值，照实说，不称"已校验"。
             */
            const install = receipt.placed
            const failed = install?.failed?.length ?? 0
            const placedOk = install !== undefined && install.written > 0 && failed === 0
            const slicerText =
              place === false
                ? msg('presets.page.download.doneNoPlace', { name: row.fileName })
                : failed > 0
                  ? msg('presets.page.download.placePartial', {
                      name: row.fileName,
                      n: String(failed),
                    })
                  : placedOk
                    ? msg('presets.page.download.doneSlicer', { name: row.fileName })
                    : msg('presets.page.download.doneSlicerManual', { name: row.fileName })
            const text =
              !updating && receipt.integrity === 'notRecorded'
                ? msg('presets.page.download.doneUnverified', { name: row.fileName })
                : updating
                  ? row.presetState === 'tampered'
                    ? msg('presets.page.download.tamperedDone', { name: row.fileName })
                    : msg('presets.page.download.archivedDone', { name: row.fileName })
                  : slicerText
            setNote({
              text,
              /* 有账号没放进去是"部分失败"，语气按坏的说 */
              bad: failed > 0,
            })
          },
          (e: unknown) => {
            leave('download', row.rowKey)
            op.skip('download_receipt', 'download_failed')
            op.end('failed', 'download_failed')
            setNote({
              text: updating
                ? msg('presets.page.update.failed', { detail: errorText(e) })
                : msg('presets.page.download.failed', { detail: errorText(e) }),
              bad: true,
            })
          },
        )
      return
    }
    /*
     * 到这里只剩「云端仓库文件」那一类（没有 MKP 的 `localState`、也没有交付身份）。
     * 它的「下载」残支 2026-10-09 按用户裁断**连入口一起撤了**（`downloadFiles`
     * 从契约里删掉）—— 界面上这类行不再给下载按钮，走到这里说明按钮闸漏了。
     */
    leave('download', row.rowKey)
    setNote({
      text: msg('presets.page.download.notDeliverable', { name: row.fileName }),
      bad: true,
    })
  }

  /**
   * **重新从云端下载一份**（2026-10-29）：`unverified` / `elsewhere` 的出路。
   *
   * 它不是「更新」—— 更新要把差异逐项合进现有文件；这一条是"以云端当前版另落一份"，
   * 原有的那份一个字节不动（撞名时走同一套「导入一份新的」对话框）。
   * 只用于说不清版本关系 / 来源不同的本地行：不拿猜测去覆盖用户的东西。
   */
  /**
   * **下载兼容版本**：最新版不兼容当前客户端时，按后端解析结果里验证过的最后兼容版本
   * 取回对应发布（不猜版本、不降级覆盖别人的文件；走既有撞名询问流程）。
   */
  const downloadCompatible = (row: PresetTableRow, version: string) => {
    if (!enter('download', row.rowKey)) return
    const fileName = row.scope === 'cloud' ? row.fileName : (row.cloudFile ?? row.fileName)
    const op = startOp({
      action: 'preset.download',
      target: fileName,
      debugId: 'preset.detail.download.compatible',
    })
    op.stage('compatible_version', { version })
    setNote({
      text: msg('presets.page.downloadCompatible.running', { version }),
      bad: false,
    })
    data.fetchCloud(fileName, false, version, op.id).then(
      (done) => {
        leave('download', row.rowKey)
        op.stage('cloud_fetched', { fileName: done.fileName, version })
        if (done.takenBy !== undefined) {
          op.end('ok', 'taken_ask')
          setTakenAsk({
            fileName,
            existingPath: done.takenBy,
            suggestedName: done.suggestedName ?? fileName,
            busy: false,
          })
          return
        }
        op.end('ok')
        setNote({
          text: msg('presets.page.downloadCompatible.done', {
            name: done.fileName,
            version,
          }),
          bad: false,
        })
      },
      (e: unknown) => {
        leave('download', row.rowKey)
        op.skip('cloud_fetched', 'download_compatible_failed')
        op.end('failed', 'download_compatible_failed')
        setNote({
          text: msg('presets.page.downloadCompatible.failed', { detail: errorText(e) }),
          bad: true,
        })
      },
    )
  }

  const redownloadLocal = (row: PresetTableRow) => {
    if (row.origin !== 'local') return
    const fileName = row.cloudFile ?? row.fileName
    if (!enter('redownload', row.rowKey)) return
    const op = startOp({
      action: 'preset.download',
      target: fileName,
      debugId: 'preset.list.download',
    })
    setNote({ text: msg('presets.page.download.running', { name: fileName }), bad: false })
    data.fetchCloud(fileName, false, undefined, op.id).then(
      (done) => {
        leave('redownload', row.rowKey)
        if (done.takenBy !== undefined) {
          op.end('ok', 'taken_ask')
          setTakenAsk({
            fileName,
            existingPath: done.takenBy,
            suggestedName: done.suggestedName ?? fileName,
            busy: false,
          })
          return
        }
        op.end('ok')
        setNote({ text: msg('presets.page.download.done', { name: done.fileName }), bad: false })
      },
      (e: unknown) => {
        leave('redownload', row.rowKey)
        op.end('failed', 'fetch_failed')
        setNote({ text: msg('presets.page.download.failed', { detail: errorText(e) }), bad: true })
      },
    )
  }

  /**
   * 读一份正文（只读）。**三个抽屉共用这一个口子**，只是问的命令不同：
   * 归档区那份走 `readArchivedText`（入参是归档路径），用户自己那份走
   * `readLocalPresetText`（入参是文件路径），已经下载到本机的那份走
   * `readDownloadedText`（入参是**文件名**，落点由目录给）。
   * 失败照实说（与下载 / 应用同一条规矩：不吞、不装）。
   */
  const readBody = (path: string, which: 'archive' | 'user' | 'delivered') => {
    setBody({ path, text: null, error: null, loading: true })
    const ask =
      which === 'user'
        ? api.readLocalPresetText(path)
        : which === 'delivered'
          ? api.readDownloadedText(path)
          : api.readArchivedText(path)
    ask.then(
      (text) => setBody({ path, text, error: null, loading: false }),
      (e: unknown) =>
        setBody({
          path,
          text: null,
          error: errorText(e),
          loading: false,
        }),
    )
  }

  /**
   * 读**本机正在用的那一版**（旧版本抽屉里「正在用的」与「对比」两档要用）。
   *
   * 按需读、读一次就够：一次抽屉打开期间本机这一版不会变（要变也是经这里的那两颗
   * 按钮，它们会把它清掉重读）。读不出来照实说 —— 这一份可能压根没下载。
   */
  const refreshCurrentBody = (fileName: string) => {
    setCurrentBody({ text: null, error: null, loading: true })
    api.readDownloadedText(fileName).then(
      (text) => setCurrentBody({ text, error: null, loading: false }),
      (e: unknown) =>
        setCurrentBody({ text: null, error: errorText(e), loading: false }),
    )
  }

  const readCurrentBody = (fileName: string) => {
    if (currentBody !== null && !currentBody.error) return
    refreshCurrentBody(fileName)
  }

  /**
   * 打开「旧版本」抽屉：按**文件名**把归档里那一份的旧版本挑出来。
   *
   * 判据用文件名 —— 与下载 / 应用 / 读正文同一套口径（归档里那份与交付文件同名，
   * 换版本换的是字节不是名字）。
   */
  const openArchive = (row: PresetTableRow) => {
    menu.close()
    /* 两个抽屉互斥（草稿已经在盘上，"接着改"能回来，所以关掉编辑器不丢东西） */
    setEditing(null)
    setBody(null)
    setPreviewTab('old')
    setCurrentBody(null)
    setConfirmingRestore(null)
    setViewer({
      kind: 'archive',
      fileName: row.fileName,
      rows: data.archived.filter((a) => a.fileName === row.fileName),
    })
  }

  /**
   * 打开本地文件那一份的正文（「看正文」）。就一份文件，打开直接读 —— 没有列表这一层。
   *
   * **这一层只能看**：改它要先经过「改这份」那条链（那会另存出一份自己的）。
   */
  const openLocal = (row: PresetTableRow) => {
    menu.close()
    setEditing(null)
    setViewer({ kind: 'local', fileName: row.fileName, path: row.path })
    readBody(row.path, 'user')
  }

  /**
   * 看**已经下载到本机的那一份**正文（「更新信息」右侧那颗「查看」）。
   *
   * 走 `readDownloadedText`：落点由目录给（`content/<sha>` 或 `assets/bbs/…`），
   * 界面这侧只需要文件名 —— 与「是不是这一份」同一个判据，不必自己拼路径。
   * 这一档没有归档列表、也没有"用回"，就是一张只读正文。
   */
  const openDelivered = (row: PresetTableRow) => {
    menu.close()
    setEditing(null)
    setPreviewTab('old')
    setCurrentBody(null)
    setConfirmingRestore(null)
    setViewer({ kind: 'delivered', fileName: row.fileName })
    readBody(row.fileName, 'delivered')
  }

  /**
   * **开始改这一份**：让后端把**盘上那份文件的字节**读出来当初稿，然后把编辑器打开。
   *
   * **编辑的对象只有「本地预设」**（`presets-local/` 里那份）—— 云端那一份是模板、只读，
   * 要改它先在云端「下载」一份自己的。
   *
   * ★ 2026-10-10 起**参数页那份草稿不进来**（作者裁定）：这边看到的就是文件本身，
   * 参数页改了几处没保存也不影响它 —— 两条草稿分开存（契约 `PresetTextDraft`）。
   * 前置条件全在后端拦（读得出那份文件），这里不重复判断。同一份的**正文草稿**还在的
   * 话后端会返回它（`reused`），于是"改到一半关掉再回来"接着改。
   */
  const openEdit = (row: PresetTableRow) => {
    menu.close()
    setViewer(null)
    data.beginTextEdit(row.fileName, row.path).then(
      (draft) => {
        savedTextRef.current = draft.text
        /*
         * 打开先只读（2026-10-16）——**除非**上一次的改动还没保存、也没作废掉
         * 就被关掉了（后端答 `reused && dirty`：草稿还在、且与盘上字节不一样）。
         * 作者 2026-10-16：「下次打开这个模态框，它里面还是显示编辑模式……
         * 好的提示、或者通知，就是说刚才那些修改还没保存、没生效」。
         */
        const unsaved = draft.reused && draft.dirty
        setEditMode(unsaved)
        /* 关窗时的"有没有没保存的改动"以这一刻为基准（见两个 ref 的注释） */
        openTextRef.current = draft.text
        openDirtyRef.current = unsaved
        /*
         * ★ 撤销 / 重做历史**按 path 记着**（作者 2026-10-16：「我这次再次进来，有没有那种
         * 可以做到还保留撤销重做的呀」）——关掉模态框再进来，栈还接着用。
         * 有效性只认一条：缓存里记的"上次离开时的正文"（`head`）与这次读到的草稿正文
         * 一模一样才认这份历史（正文被别处动过 ⇒ 旧快照对不上手，干脆丢掉重来）。
         */
        const kept = textHistCache.get(draft.path)
        if (kept !== undefined && kept.head === draft.text) {
          setUndoStack(kept.undo)
          setRedoStack(kept.redo)
        } else {
          if (kept !== undefined) textHistCache.delete(draft.path)
          setUndoStack([])
          setRedoStack([])
        }
        histJumpRef.current = false
        /* 新开的那一份从顶上开始看（`readScrollRef` 是上一份 / 上一次的读数，别带过来） */
        readScrollRef.current = { top: 0, left: 0 }
        setEditing({
          fileName: draft.fileName,
          path: draft.path,
          text: draft.text,
          draftError: null,
          /* 打开时后端已经校过一遍（`PresetTextDraft.problem` / `.missing`）—— 当场就得说 */
          problem: draft.problem,
          missing: draft.missing,
          changed: draft.changed,
        })
        /* 「恢复默认值」的原文预读（读到什么算什么；读不到 = 按钮禁用） */
        data.readLocalOriginText(draft.path).then(
          (text) => setOriginText(text),
          () => setOriginText(null),
        )
        if (unsaved) {
          /*
           * 提醒归提醒，改动本身一个字不动 —— 就挂在草稿里等他回来保存。
           * 后半句是 2026-10-16 作者要的"那一个提示"：**底栏那颗 = 作废**
           * （用户不知道这件事，于是不敢关、也不敢点）。通知自己那颗「放弃修改」
           * 就是这件事的另一个入口。
           */
          notifyUnsaved(
            msg('presets.page.notify.unsavedLast'),
            () => discardNowRef.current(),
          )
        }
      },
      (e: unknown) => {
        setNote({
          text: msg('presets.page.edit.openFailed', { name: row.fileName, detail: errorText(e) }),
          bad: true,
        })
      },
    )
  }

  /*
   * 边改边存：停下 700ms 才落一次（在打字的中间态里反复写盘没有意义）。
   * 落盘的是**正文草稿** —— 盘上那份文件一动不动，这也是"改到一半关掉还在"的来源。
   * 失败写进抽屉里那一行（不弹提示条：用户还在打字，别拿一条会闪的条子打断他）。
   *
   * ★ 撤销栈的快照也挂在这一拍上（2026-10-16）：落盘时把**改动前的那份文本**
   * 推一格 —— 一次停顿 = 一格，撤销回退的是"一段字"而不是一个个字母。
   * 撤销 / 重做自己造的落盘（`histJumpRef`）**不推快照**，否则撤销本身会被记成一步。
   */
  useEffect(() => {
    if (editing === null || editing.text === savedTextRef.current) return
    const text = editing.text
    const before = savedTextRef.current
    const jump = histJumpRef.current
    const timer = window.setTimeout(() => {
      data.putTextDraft(text).then(
        () => {
          savedTextRef.current = text
          histJumpRef.current = false
          if (!jump) {
            setUndoStack((st) => [...st, before])
            setRedoStack([])
          }
        },
        (e: unknown) =>
          setEditing((cur) =>
            cur === null
              ? cur
              : { ...cur, draftError: msg('presets.page.edit.draftFailed', { detail: errorText(e) }) },
          ),
      )
    }, 700)
    return () => window.clearTimeout(timer)
  }, [data, editing, tr])

  /*
   * **实时自检**（2026-10-21 作者：「它那个红色也没有立马消失……我希望它那种是
   * 比较实时的检测」）。正文一变就（防抖 400ms）问后端一次：两条红条跟着字走 ——
   * 把粘在一起的行拆开，红条当场消失，不用保存、不用重开。
   *
   * 与落草稿那条（700ms）分开：红条不该等落盘。
   * 依赖只写 `editText` / `editPath`（不写 `editing` 整个对象）：否则自己
   * `setEditing` 出新的 problem 会再把这条 effect 叫一遍，查同一份文本、空转。
   */
  const editText = editing === null ? '' : editing.text
  const editPath = editing === null ? '' : editing.path
  const checkedSeq = useRef(0)
  useEffect(() => {
    if (!editMode || editText === '' || editPath === '') return
    const seq = (checkedSeq.current += 1)
    const timer = window.setTimeout(() => {
      void api.checkPresetText(editPath, editText).then(
        (res) => {
          /* 只认最后一次：打字快时前面的请求后到，不许把新结果盖掉 */
          if (checkedSeq.current !== seq) return
          setEditing((cur) => {
            if (cur === null || cur.text !== editText) return cur
            const same =
              cur.problem === res.problem &&
              cur.missing.length === res.missing.length &&
              cur.missing.every(
                (m, i) => m.key === res.missing[i].key && m.line === res.missing[i].line,
              ) &&
              cur.changed.length === res.changed.length &&
              cur.changed.every((c, i) => c.key === res.changed[i].key && c.to === res.changed[i].to)
            return same
              ? cur
              : {
                  ...cur,
                  problem: res.problem,
                  missing: res.missing,
                  changed: res.changed,
                }
          })
        },
        () => {
          /* 查不动就别动红条：保留上一次的结论，比"悄悄清空"诚实 */
        },
      )
    }, 400)
    return () => window.clearTimeout(timer)
  }, [editMode, editPath, editText])

  /*
   * 编辑中随时把两份栈镜像进模块级缓存（见 `textHistCache`）——关掉模态框那一下
   * 手上有"最后一眼"的完整状态；重开时按 `head` 认它。（这个 effect 只写模块级 Map，
   * 不 set state —— 没有回环。）
   */
  useEffect(() => {
    if (editing === null) return
    textHistCache.set(editing.path, { undo: undoStack, redo: redoStack, head: editing.text })
  }, [editing, undoStack, redoStack])

  /*
   * **这份刚在「修改参数」里保存过 —— 编辑区按盘上最新内容重开**（2026-10-10）。
   *
   * 参数页保存会把后端那份**正文草稿**作废（盘上字节换了，契约里写死的）。
   * 编辑器如果还开着，手上的草稿就成了孤儿：再改一个字撞「没有正在改的那一份正文」，
   * 点保存也存不上（作者实测到过）。收到这一声就把编辑区按**新的文件内容**重开 ——
   * 这边没保存的改动就此作罢（提示条说明；与参数页那边"被别人保存后自己收拾"
   * 是同一件事的两面）。
   */
  const textDropRev = useTextDraftDrop()
  const seenTextDropRef = useRef(0)
  useEffect(() => {
    if (textDropRev === seenTextDropRef.current) return
    seenTextDropRef.current = textDropRev
    const dropped = lastTextDraftDroppedPath()
    if (dropped === null) return
    if (editing === null || editing.path !== dropped) return
    void data.beginTextEdit(editing.fileName, dropped).then(
      (draft) => {
        savedTextRef.current = draft.text
        /* 重开 = 换了一版内容，旧的撤销栈对不上手（一步都不能撤了） */
        setUndoStack([])
        setRedoStack([])
        setEditing((cur) => (cur === null ? cur : { ...cur, text: draft.text, draftError: null }))
        setNote({ text: msg('presets.page.edit.savedReopened'), bad: false })
      },
      (e: unknown) => setNote({ text: msg('presets.page.edit.reopenFailed', { detail: errorText(e) }), bad: true }),
    )
  }, [data, editing, textDropRev, tr])

  /*
   * **撤销 / 重做**（编辑模式的底栏，2026-10-16）。栈里存的是**整份文本快照**：
   * 一份预设几十 KB，几十格快照不痛不痒。两条都置 `histJumpRef` ——
   * 这次文本变化是"我们自己造的"，下一拍落盘不许再推快照。
   */
  const undoEdit = () => {
    if (editing === null) return
    const prev = undoStack[undoStack.length - 1]
    if (prev === undefined) return
    setUndoStack(undoStack.slice(0, -1))
    setRedoStack([...redoStack, editing.text])
    histJumpRef.current = true
    setEditing({ ...editing, text: prev })
  }

  const redoEdit = () => {
    if (editing === null) return
    const next = redoStack[redoStack.length - 1]
    if (next === undefined) return
    setRedoStack(redoStack.slice(0, -1))
    setUndoStack([...undoStack, editing.text])
    histJumpRef.current = true
    setEditing({ ...editing, text: next })
  }

  /**
   * 保存：**写回它自己**（第八层：同一个文件，不会多出一份）。
   *
   * 写的是**整份替换**（后端先写临时文件再换上去 —— 原子写入），
   * 而且只有这一下才碰盘：没点保存时，改到哪都只在正文草稿里。
   */
  const commitEdit = () => {
    if (editing === null) return
    /*
     * ★ 2026-10-16：先把手上的正文**补落一次草稿**再 commit ——
     * 边改边存是 700ms 防抖，"改完立刻点保存"时最后一笔可能还在路上；
     * 直接 commit 存的就是**上一个版本**（探针里踩到过：fill 完 600ms 就按保存，
     * 保存下来的内容少一行）。putTextDraft 本身幂等，先补这一次没有副作用。
     */
    const text = editing.text
    data
      .putTextDraft(text)
      .then(() => data.commitTextDraft())
      .then(
        (done) => {
          savedTextRef.current = text
          /* 保存 = 落定，一段新的开始：撤销历史（连模块级那份缓存）跟着清 */
          textHistCache.delete(editing.path)
          setUndoStack([])
          setRedoStack([])
          setEditing(null)
          /* 那一条"还没保存"的通知跟着过期（它已经是保存过的了） */
          clearUnsavedNotice()
          setNote({
            text: msg(EDIT_TEXT.savedBack, { name: done.fileName, path: done.path }),
            bad: false,
          })
        },
        (e: unknown) => {
          /*
           * **留在框里说**（2026-10-21 作者：「你在关闭了模态框之后在外面提示是效果最差的」）：
           * 这句话归这一屏，底栏那行红字就在用户眼睛底下，关掉模态框才出现等于换个地方说。
           */
          setEditing((cur) =>
            cur === null
              ? cur
              : { ...cur, draftError: msg('presets.page.edit.saveFailed', { detail: errorText(e) }) },
          )
        },
      )
  }

  /**
   * **关窗**（Esc / ×；保存走 `commitEdit`，那条路不算"关"）——**只是关，一个字不丢**，
   * 但**没保存的改动要说一声**（作者 2026-10-16：「我如果没保存的时候关闭了模态框也需要
   * 有通知」）：改动留在草稿里、还没生效，下次打开会直接进编辑模式并再提醒一次
   * （两条通知：一条说"刚才"、一条说"上次"，同一件事的两个时刻）。
   */
  const closeEdit = () => {
    if (editing === null) return
    const unsaved = openDirtyRef.current || editing.text !== openTextRef.current
    setEditing(null)
    if (unsaved) {
      /* 这一条不用教底栏那颗（按钮已经不在屏幕上了）—— 那颗「放弃修改」就在卡上 */
      notifyUnsaved(msg('presets.page.notify.unsavedJust'), () =>
        discardNowRef.current(),
      )
    }
  }

  /**
   * **底栏那颗（「放弃并退出」）= 作废**（作者 2026-10-16：「没有保存的话，退出编辑模式
   * 就是作废，那些改的都作废，保存了才有」）。
   *
   * 丢正文草稿 → 重读盘上字节回填 → 回只读。撤销栈跟着清：内容换了一版，
   * 旧快照对不上手（与"这份刚在修改参数里保存过"那一手同一条口径）。
   * 要留住改动只有一条路 —— **保存**。
   *
   * ★ 2026-10-16：通知上那颗「放弃修改」在**模态框开着**时走的就是这里
   * （作者要的正是这个 —— 用户不知道"退出编辑模式"就是作废，于是把它写进了按钮词）。
   */
  const exitEdit = () => {
    if (editing === null) return
    const there = editing
    /*
     * 先把 `savedTextRef` 顶到当前文本：挡掉"还有一笔没落盘"的判定 ——
     * 否则退出这一下若正逢 700ms 防抖的窗口，pending 的 put 可能与 discard 乱序到，
     * 草稿被写回、作废就白做了（下面的 `setEditing` 也会让那个 effect 自己清掉 timer）。
     */
    savedTextRef.current = there.text
    data
      .discardTextDraft()
      .then(() => data.beginTextEdit(there.fileName, there.path))
      .then(
        (fresh) => {
          savedTextRef.current = fresh.text
          /* 改动都作废了 —— 关窗时不该再喊"还没保存"（基准换成刚读回来的这份） */
          openTextRef.current = fresh.text
          openDirtyRef.current = false
          setUndoStack([])
          setRedoStack([])
          histJumpRef.current = false
          setEditing((cur) => (cur === null ? cur : { ...cur, text: fresh.text, draftError: null }))
          setEditMode(false)
          /* 那一条"还没保存"的通知跟着过期（它说的那件事已经作废了） */
          clearUnsavedNotice()
        },
        (e: unknown) => setNote({ text: msg('presets.page.edit.exitFailed', { detail: errorText(e) }), bad: true }),
      )
  }

  /* 保存成功 / 退出编辑后 `editing` 变 null ⇒ 对比屏跟着关掉（它没有可比的正文了） */
  useEffect(() => {
    if (diffOpen && editing === null) setDiffOpen(false)
  }, [diffOpen, editing])

  /**
   * **确认恢复**（对比框里那颗）—— 换回最初那份，并把两条提示一起收掉。
   * 算一次改动：按「撤销」能整个退回来（与以前那颗按钮同一条口径）。
   */
  const doRestore = () => {
    if (originText === null) return
    setEditing((cur) =>
      cur === null
        ? cur
        : {
            ...cur,
            text: keepOwnIdentity(cur.text, originText),
            problem: null,
            missing: [],
            changed: [],
          },
    )
    setNote({ text: msg('presets.page.edit.restored'), bad: false })
  }

  /**
   * 通知上那颗**放弃修改**按下去走哪条路 —— 每次渲染后刷新。
   *
   * 为什么不能直接把它写进 `notifyUnsaved(...)` 的回调里：通知的动作闭包**定格在发出
   * 那一帧**（关窗那条是在 `editing` 已经变成 null 之后发的、重开那条是在 `setEditing`
   * 之后发的），抓状态会抓到旧值。所以只留一个"此刻该走的那条"在这里，动作只认它。
   *
   * 两条路：
   *   模态框还开着   ⇒ 就是底栏那颗「放弃并退出」（作废 + 回只读 + 按盘上字节重读）；
   *   已经关了       ⇒ 只把草稿丢掉 —— 盘上那份文件全程没被碰过，丢掉就是"回到保存过的样子"。
   */
  useEffect(() => {
    discardNowRef.current =
      editing === null
        ? () => {
            void data.discardTextDraft().then(
              () => {
                clearUnsavedNotice()
                setNote({ text: msg('presets.page.edit.discarded'), bad: false })
              },
              (e: unknown) =>
                setNote({ text: msg('presets.page.edit.discardFailed', { detail: errorText(e) }), bad: true }),
            )
          }
        : exitEdit
  })

  /**
   * **重命名我自己那一份**（第十层）：只改名字，**字节一个不动**。
   *
   * 菜单里点进来先开这一口抽屉（初值 = 现在的文件名），确定才交给后端 ——
   * 名字的门槛与"使用中指针、这一份的草稿跟着改名"都在那里（页面不重复判断）。
   */
  const openRename = (row: PresetTableRow) => {
    menu.close()
    setViewer(null)
    setEditing(null)
    /* 初值 = 现在的主名（后缀拆出去、贴在行尾 —— 它不可改，见 `renaming` 的注释） */
    const { stem, ext } = splitFileName(row.fileName)
    setRenaming({ row, name: stem, ext, busy: false, error: null })
  }

  /**
   * **恢复默认名**（2026-10-20 作者：「我希望他的这个名字可以恢复默认的名字」）。
   *
   * 默认名认的是**这一份当初从哪来**（[`defaultNameOf`]）：复制件 ⇒ 来源那一份现在的名字，
   * 从云端下来的 ⇒ 云端那份的名字。撞名时按 `A1-standard 2.toml` 依次让开，不报错
   * （用户要的是"改回正常名字"这件事本身）。
   *
   * 走的是**与重命名同一条路**（`data.rename`）：只换名字，内容与来源记录一个字节不动。
   */
  const runRestoreDefaultName = (row: PresetTableRow) => {
    menu.close()
    const want = defaultNameOf(row)
    if (want === null) {
      setNote({ text: msg('presets.page.rename.noDefault', { name: row.fileName }), bad: true })
      return
    }
    const name = defaultNameAvoiding(
      want,
      data.local.filter((f) => f.path !== row.path).map((f) => f.fileName),
    )
    if (name === row.fileName) {
      setNote({ text: msg('presets.page.rename.alreadyDefault', { name: row.fileName }), bad: false })
      return
    }
    setNote({
      text: msg('presets.page.rename.restoring', { from: row.fileName, to: name }),
      bad: false,
    })
    data.rename(row.path, name).then(
      (done) =>
        setNote({
          text: done.fileName === want
            ? msg('presets.page.rename.restored', { from: row.fileName, to: done.fileName })
            : msg('presets.page.rename.restoredShifted', { from: row.fileName, to: done.fileName }),
          bad: false,
        }),
      (e: unknown) => setNote({ text: msg('presets.page.rename.failed', { detail: errorText(e) }), bad: true }),
    )
  }

  /**
   * 重命名框里那颗「恢复默认名」：**不是直接改名** —— 它只把输入框填成默认名，
   * 用户还能看着改两笔再按「改名」。和菜单里那一项共用同一个默认名判据。
   */
  const fillDefaultName = () => {
    const row = renaming?.row
    if (row === undefined) return
    const want = defaultNameOf(row)
    if (want === null) {
      setRenaming((cur) =>
        cur === null ? cur : { ...cur, error: msg('presets.page.rename.noDefaultInline') },
      )
      return
    }
    /* 后缀跟着默认名走（复制件的来源后缀不一定是 `.toml`，但这一档都是） */
    const { stem, ext } = splitFileName(want)
    setRenaming((cur) => (cur === null ? cur : { ...cur, name: stem, ext, error: null }))
  }

  /**
   * **复制出一份新的**（第十一层，2026-10-10 改判）：我的文件 → 我的文件，按字节复制。
   *
   * 名字**由程序起**（`duplicateNameOf`：`<原名> copy.toml`，重名依次 `copy 2`…）——
   * 作者 2026-10-10：「主要是它的文案太长了……要不然就叫复制，就自动复制出一份」，
   * 所以这一层**不再弹框问名字**（原来那口"起名字抽屉"的 copy 分支整个退场）。
   * 别的规矩没变：来源记录原样带过去、不覆盖、不碰使用中指针与草稿。
   */
  const runDuplicate = (row: PresetTableRow) => {
    menu.close()
    /* 连点两下 = 复制出两份（`copy`、`copy 2`）—— 第二下丢掉（见 `useActionGuard`） */
    if (!enter('duplicate', row.rowKey)) return
    const name = duplicateNameOf(
      row.fileName,
      data.local.map((f) => f.fileName),
    )
    setNote({ text: msg('presets.page.copy.running', { name: row.fileName }), bad: false })
    data.copyAsNew(row.path, name).then(
      (done) => {
        leave('duplicate', row.rowKey)
        setNote({
          /*
           * 名字有上限（255 字节）：原名本来就长的时候 `<原名> copy.toml` 会超 ——
           ★ 也不让复制失败（作者 2026-10-20 那条裁定的另一半），截到上限并照实说一句。
           */
          text: done.adjusted
            ? msg('presets.page.copy.doneClipped', { name: done.fileName })
            : msg('presets.page.copy.done', { name: done.fileName }),
          bad: false,
        })
      },
      (e: unknown) => {
        leave('duplicate', row.rowKey)
        setNote({ text: msg('presets.page.copy.failed', { detail: errorText(e) }), bad: true })
      },
    )
  }

  /**
   * 重命名那一口框里那颗按钮。
   *
   * 提交的是**主名 + 拆出来那一枚后缀**（原样拼回去）—— 输入框里只有主名，
   * 后缀从头到尾没得改。防一手"粘贴进来的名字自带同一个后缀"
   * （`x.toml` 贴进输入框再拼一次会得到 `x.toml.toml`）：先剥掉再拼。
   */
  const submitRename = () => {
    /* 开发台预览：这一格也不是真的在改名字 —— 「确定」只把它关掉 */
    if (devRename.on) {
      devRename.close()
      setRenaming(null)
      return
    }
    if (renaming === null || renaming.busy) return
    let stem = renaming.name.trim()
    if (stem === '') {
      setRenaming({ ...renaming, error: msg('presets.page.rename.empty') })
      return
    }
    if (renaming.ext !== '' && stem.toLowerCase().endsWith(renaming.ext.toLowerCase())) {
      stem = stem.slice(0, stem.length - renaming.ext.length).trim()
      if (stem === '') {
        setRenaming({ ...renaming, error: msg('presets.page.rename.empty') })
        return
      }
    }
    const name = `${stem}${renaming.ext}`
    setRenaming({ ...renaming, busy: true, error: null })
    data.rename(renaming.row.path, name).then(
      (done) => {
        setRenaming(null)
        setNote({
          /*
           * ★ 名字不合规**不再失败**（作者 2026-10-20：「改名有限制就显示出来……
           * 不要失败，可以自动截断」）：超长截到上限、不合规的字符剔掉，
           * 落盘的就是回执里那一串 —— 这里照实说"被截短了"，不说就等于骗他。
           */
          text: done.adjusted
            ? msg('presets.page.rename.doneClipped', { from: renaming.row.fileName, to: done.fileName })
            : msg('presets.page.rename.done', { from: renaming.row.fileName, to: done.fileName }),
          bad: false,
        })
      },
      (e: unknown) =>
        setRenaming((cur) =>
          cur === null ? cur : { ...cur, busy: false, error: errorText(e) },
        ),
    )
  }

  /**
   * **删除**（2026-10-06 一切皆可删）：我的文件走本地文件（进回收站）；
   * 切片器交付行走交付线（删了回「未下载」，随时可从云端重下）。
   * 二次确认是**居中的模态框**（`removeAsk`，2026-10-20 从右键菜单里搬出来）；
   * 正在使用 / 有草稿不再拦 —— 后端把属于这一份的状态一并清掉（确认框讲清了）。
   */
  const runRemove = (row: PresetTableRow, alsoSlicer?: boolean) => {
    setNote({ text: msg('presets.page.remove.running', { name: row.fileName }), bad: false })
    const done =
      row.origin === 'preset'
        ? data.removePreset(row.fileName, alsoSlicer)
        : data.remove(row.path)
    done.then(
      () =>
        setNote({
          text:
            row.origin === 'preset'
              ? msg('presets.page.remove.donePreset', { name: row.fileName })
              : msg('presets.page.remove.doneLocal', { name: row.fileName, path: row.path }),
          bad: false,
        }),
      (e: unknown) => setNote({ text: msg('presets.page.remove.failed', { detail: errorText(e) }), bad: true }),
    )
  }

  /**
   * 右键「删除」：**先把菜单关掉**，再把居中的确认框摆出来。
   *
   * 作者 2026-10-20 的原话：「我不喜欢这种……这个点开了之后，我右键在哪里，
   * 它就跟随在哪里了，就点不出右键菜单了」—— 所以确认框不再跟着鼠标，
   * 走与「撞名导入」同一个模态框（遮罩铺满内容区、Esc / 取消能退）。
   */
  const askRemove = (row: PresetTableRow) => {
    menu.close()
    setAlsoSlicer(false)
    setRemoveAsk([row])
    setRemoveSlicerAny(null)
    removeAskFileRef.current = row.fileName
    if (!isSlicerDelivered(row)) return
    /* 每一处都有 = 一定有一处有 —— 状态列已经答了，不必再读盘 */
    if (slicerCopyOf(row)) {
      setRemoveSlicerAny({ fileName: row.fileName, any: true })
      return
    }
    /*
     * 只放进了一部分账号（`default` 空着那种）、或只落在另一个切片器里：状态列写
     * 「未放入」，可盘上那几份删完还会留在切片器里。现读一次盘，**有一处**就给勾。
     */
    const fileName = row.fileName
    const settle = (any: boolean) => {
      /* 读盘那一下回来时框可能已经关了 / 问的是另一行了 —— 晚到的那份不算数 */
      if (removeAskFileRef.current !== fileName) return
      setRemoveSlicerAny({ fileName, any })
    }
    api.getSlicerPlacements(fileName).then(
      (placements) => settle(placements.dirs.some((dir) => dir.placed)),
      /* 读不出来就当没有 —— 不给一个按不动的勾 */
      () => settle(false),
    )
  }

  /** 删除确认框里那颗「删除」：关框；一份走 [`runRemove`]，多份走 [`runRemoveMany`] */
  const confirmRemove = () => {
    const rows = removeAsk
    if (rows === null || rows.length === 0) return
    const alsoSlicer = alsoSlicerOn
    setRemoveAsk(null)
    setRemoveSlicerAny(null)
    removeAskFileRef.current = null
    if (rows.length === 1) runRemove(rows[0], alsoSlicer)
    else void runRemoveMany(rows)
  }

  /* ————————————————— 通用多选（备份 / 移入回收站） ————————————————— */

  /**
   * 进多选：**右键的那一行先勾上**（作者点的就是它），并收起展开卡 ——
   * 多选时点行不再展开，留一张开着的卡在那儿只会让人以为那行是"选中的那张"。
   */
  const startSelect = (row: PresetTableRow) => {
    menu.close()
    setExpandedKey(null)
    /* 多选时不弹卡：定位那一趟记下的"回来要开着"也一并作废 */
    setKeepOpenPath(null)
    setSelecting(true)
    setSelectPurpose('bulk')
    /*
     * ★ 这一行**自己能不能删**要先问 `removeWhyNotOf`：云端仓库文件的本地副本
     *   （`asset`）删不了，硬把它塞进选中会让「已选 N 项」与眼前的灰勾对不上
     *   —— 那种行只是"从这里进多选"的入口，它自己不进名单。
     */
    setSelectedKeys(removeWhyNotOf(tr, row) === undefined ? [row.rowKey] : [])
  }

  const toggleSelect = (rowKey: string) => {
    setSelectedKeys((keys) =>
      keys.includes(rowKey) ? keys.filter((k) => k !== rowKey) : [...keys, rowKey],
    )
  }

  /*
   * 拖选时的“涂选”：整段统一设成 shouldSelect（起点是勾就都勾，起点是取消就都取消）。
   * 状态相同就不改数组，避免 pointermove 经过每一行都重渲染；不可选项不进名单。
   */
  const paintSelect = (rowKey: string, shouldSelect: boolean) => {
    const row = table.rows.find((r) => r.rowKey === rowKey)
    if (row === undefined || removeWhyNotOf(tr, row) !== undefined) return
    setSelectedKeys((keys) => {
      const has = keys.includes(rowKey)
      if (has === shouldSelect) return keys
      return shouldSelect ? [...keys, rowKey] : keys.filter((k) => k !== rowKey)
    })
  }

  const exitSelect = () => {
    setSelecting(false)
    setSelectedKeys([])
    setSelectPurpose('bulk')
  }

  /**
   * 表头那颗「全选」：只勾**能删的**（判据唯一实现 `removeWhyNotOf`）。
   * 勾上不能删的那几份，只会让下面的「删除选中」按下去一半没反应。
   */
  const selectAll = (rows: PresetTableRow[]) => {
    setSelectedKeys(rows.filter((r) => removeWhyNotOf(tr, r) === undefined).map((r) => r.rowKey))
  }

  /**
   * **逐份删**（批量删除的执行体）。
   *
   * 一份一份地走**同一条删除管道**（`data.remove` / `data.removePreset`）——
   * 它们各自会重读本地文件 / 投递面，并发跑会同时写同一份底账、也说不清哪一份坏在哪。
   * 慢一点也不并发：用户眼前总共就几十份。
   *
   * 失败**不中断**：一份删不掉不该把后面几份一起拖住（用户要的是"能删的都删掉"）。
   * 逐份结局按文件名回报；没删掉的那几份**留在选中里**，下一步多半是重试或先去处理它们。
   */
  const runRemoveMany = async (rows: PresetTableRow[]) => {
    /* 失败按 `rowKey` 记（不用文件名：两个目录下同名文件是合法的两份东西） */
    const failedKeys: string[] = []
    const failedLines: Text[] = []
    for (let i = 0; i < rows.length; i += 1) {
      const row = rows[i]
      setBulkAt({ index: i + 1, total: rows.length })
      try {
        if (row.origin === 'preset') await data.removePreset(row.fileName)
        else await data.remove(row.path)
      } catch (e: unknown) {
        failedKeys.push(row.rowKey)
        failedLines.push(
          msg('presets.page.remove.failedLine', { name: row.fileName, detail: errorText(e) }),
        )
      }
    }
    setBulkAt(null)
    if (failedKeys.length === 0) {
      exitSelect()
      setNote({ text: msg('presets.page.remove.doneMany', { count: rows.length }), bad: false })
      return
    }
    /* 没删掉的那几份留在选中里 —— 用户多半原地下一次「删除选中」重试 */
    setSelectedKeys(failedKeys)
    setNote({
      text: msg('presets.page.remove.doneManyPartial', {
        done: rows.length - failedKeys.length,
        failed: failedKeys.length,
      }),
      bad: true,
      lines: failedLines,
    })
  }

  /**
   * **删除归档里的一份旧版本**（旧版本抽屉里那颗按钮）。
   *
   * 抽屉里不弹居中模态框，用**两段式**：第一下把按钮变成「确认删除」，
   * 再点一下才真删（点到别处 / 换一份 / 关抽屉都退回）。代价在确认那一下的按钮上
   * 说清 —— 云端只有最新版，删了就找不回。
   */
  const runRemoveArchived = (a: ArchivedFile) => {
    setConfirmingArchive(null)
    setNote({
      text: msg('presets.page.remove.archivedRunning', { name: a.fileName }),
      bad: false,
    })
    data.removeArchived(a.path).then(
      () =>
        setNote({
          text: msg('presets.page.remove.archivedDone', { name: a.fileName }),
          bad: false,
        }),
      (e: unknown) => setNote({ text: msg('presets.page.remove.failed', { detail: errorText(e) }), bad: true }),
    )
  }

  /**
   * **用回归档里的这一版**（旧版本抽屉里那颗按钮）。
   *
   * 只换**本机这一版**：目录登记、版本链、事件账一个都不碰 —— 于是换完这一份会被
   * 认成「旧版本」，下次点「下载」就能换回云端当前版。已经放入切片器的那份后端跟着换。
   *
   * 两段式确认（与删除同一形态）：这是"换掉本机正在用的这一版"，不是看一眼的事。
   */
  const runRestoreArchived = (a: ArchivedFile) => {
    setConfirmingRestore(null)
    setNote({
      text: msg('presets.page.restore.running', { name: a.fileName }),
      bad: false,
    })
    data.restoreArchived(a.path).then(
      () => {
        setNote({
          text: msg('presets.page.restore.done', { name: a.fileName }),
          bad: false,
        })
        /* 本机这一版换了 ⇒ 「正在用的」与「对比」两档当场重读（不重读就一直停在「正在读…」） */
        if (previewTab === 'old') setCurrentBody(null)
        else refreshCurrentBody(a.fileName)
      },
      (e: unknown) =>
        setNote({
          text: msg('presets.page.restore.failed', { detail: errorText(e) }),
          bad: true,
        }),
    )
  }

  /**
   * **在文件管理器里显示**（第十三层 · 文件外部管理）：打开 Finder / 资源管理器**并选中**
   * 这份用户文件 —— 之后复制 / 压缩 / 发人 / 备份都随用户，不经过 SupportEase 的业务逻辑。
   *
   * **成功没有提示条**：文件管理器窗口本身就是回执；失败照实说（浏览器里没有文件管理器、
   * 文件被外面删了）。
   */
  const runReveal = (row: PresetTableRow) => {
    data.reveal(row.path).then(
      () => undefined,
      (e: unknown) =>
        setNote({ text: msg('presets.page.reveal.failed', { detail: errorText(e) }), bad: true }),
    )
  }

  /*
   * 「打开所在文件夹」另两个落点（2026-10-13 作者）：切片器配置在磁盘上是**两个地方** ——
   *
   *   ① 我们自己的下载区（`assets/bbs/Process/…`）：**下载**落的那一份，行上写「已下载」；
   *   ② 切片器目录（`Bambu Studio/user/<账号>/process/…`）：**复制**过去的那一份，
   *      切片器的「生效」就是它，你在 BBS 里改的也是它。
   *
   * 两处只给**文件名**（路径由后端按目录登记拼）；两处都可能"还没到"——
   * 后端照实报一句人话（先下载 / 先复制），界面不自己编路径。
   */
  const runRevealOurs = (row: PresetTableRow) => {
    data.revealDelivered(row.fileName).then(
      () => undefined,
      (e: unknown) => setNote({ text: msg('presets.page.reveal.failed', { detail: errorText(e) }), bad: true }),
    )
  }

  const runRevealSlicer = (row: PresetTableRow) => {
    data.revealSlicer(row.fileName).then(
      () => undefined,
      (e: unknown) => setNote({ text: msg('presets.page.reveal.failed', { detail: errorText(e) }), bad: true }),
    )
  }

  /*
   * 「查看放入情况」那个框（2026-11-10）。**不打开系统文件夹**：把这份预设散落的每个
   * 账号目录都列出来，各带一枚「已放入 / 未放入」徽章 —— 用户在外部删掉其中一份也看得见，
   * 未放入的那一行当场就能补。
   */
  const openPlacements = (row: { fileName: string }) => {
    menu.close()
    setPlacements({ fileName: row.fileName })
  }

  /* 框自己会拿它现读（`load` 的身份要稳，否则那个 effect 每次渲染都重跑） */
  const loadPlacements = useCallback(
    (fileName: string) => api.getSlicerPlacements(fileName),
    [],
  )

  /**
   * 置顶是纯前端的排序，真的能用 —— 落 localStorage，刷新还在。
   *
   * ★ 置顶**可不是"排到最前"就算了**（2026-10-16 作者：「后面点的置顶的应该置顶，
   *   多个置顶的按照先后顺序，后点击的置顶」）：多个置顶之间按**点击先后**倒着排，
   *   最近一次点的那份在最上面。所以置顶第二份时它**顶到第一份前面**，
   *   那一句提示也得跟着说清（"排到最前"而不是"已置顶"）。
   */
  const togglePin = (row: PresetTableRow) => {
    page.togglePin(row.pinKey, row.legacyKeys)
    setNote({
      text: row.pinned
        ? msg('presets.page.pin.off', { name: row.fileName })
        : msg('presets.page.pin.on', { name: row.fileName }),
      bad: false,
    })
  }

  /*
   * **改备注**（2026-10-07 副标题覆盖账；只有本地表的行有这个入口 ——
   * 云端行只读工作台那句）：写完说一句。失败照实说 ——
   * 覆盖账是用户根下的一本小 JSON，写失败多半是盘的事，别吞。
   */
  const runSetRemark = (key: string, remark: string | null) =>
    data.setRemark(key, remark).then(
      () =>
        setNote({
          text:
            remark === null
              ? msg('presets.page.remark.restored')
              : remark === ''
                ? msg('presets.page.remark.savedEmpty')
                : msg('presets.page.remark.saved'),
          bad: false,
        }),
      (e: unknown) => setNote({ text: msg('presets.page.remark.failed', { detail: errorText(e) }), bad: true }),
    )

  /*
   * **改归属**（复制出来的那份标机型 / 版本）：写的是文件头那两行，
   * 回来本地文件已重读 —— 列表的机型 / 版本两列以文件为准。
   */
  const runSetAttribution = (row: PresetTableRow, machineId: string, versionId: string) => {
    const m = data.machines.find((x) => x.id === machineId)
    const v = m?.versions.find((x) => x.id === versionId)
    return data.setLocalMachineVersion(row.path, machineId, versionId).then(
      () =>
        setNote({
          text: msg('presets.page.attr.saved', {
            name: row.fileName,
            machine: m?.display ?? machineId,
            version: v?.name ?? versionId,
          }),
          bad: false,
        }),
      (e: unknown) => setNote({ text: msg('presets.page.attr.failed', { detail: errorText(e) }), bad: true }),
    )
  }

  /**
   * 操列上那颗**切片器**的动作（`onLive`）。
   *
   * # 它现在只做一件事：把框打开（2026-11-10 作者）
   *
   * 「放入按钮的话，它能出现模态框……让我选择 BBS 还是哪些，让我自己看着去放入」——
   * 落点可以有**好几个切片器 × 好几个账号目录**，一次点下去就直接全写不再是对的：
   * 用户要先看到"哪儿有、哪儿没有"，再决定放哪些。真正落盘的动作在框里那几行
   * （`PlacementsModal` → `data.copy`），这一侧不再自己写盘。
   *
   * 于是行上那颗按钮的三种状态照旧：已放入 = 灰字、未放入 = 可点、不可点 = 带原因的灰
   * （`PresetTable` 那一侧判的），只是"可点"现在开的是框。
   */
  const runLive = (row: PresetLocalRow) => {
    openPlacements(row)
  }

  /**
   * **本地表那一行的动作：使用**（2026-10-09）—— 把这一份设为当前生效。
   *
   * MKP 本地表里只有 `presets-local/` 那几行（本地的文件），所以这一条就是
   * 认路径那个写口，与别处同一个底账。
   * **不用发网络**：字节在你盘上（要拿云端新版是云端表「更新」那件事）。
   */
  const runUse = (row: PresetLocalRow) => {
    if (!enter('use', row.rowKey)) return
    const op = startOp({
      action: 'preset.use',
      target: row.fileName,
      debugId: 'preset.list.use',
    })
    data.apply(row.fileName, row.path, row.contentId ?? null, op.id).then(
      () => {
        leave('use', row.rowKey)
        op.end('ok')
        setNote({ text: msg('presets.page.use.done', { name: row.fileName }), bad: false })
      },
      (e: unknown) => {
        leave('use', row.rowKey)
        op.end('failed', 'apply_failed')
        setNote({ text: msg('presets.page.use.failed', { detail: errorText(e) }), bad: true })
      },
    )
  }

  /**
   * **取消使用**（2026-10-10 作者裁决恢复的入口：「它需要一个取消使用的按钮，
   * 而不是说这个灰色的在用」）。
   *
   * 撤下的只是"哪一份在生效"这个指向（`data.clearApply()` → 唯一底账
   * `run/active-preset.json`）—— **磁盘上一个字节都不动**；撤完 pill 左拍回到
   * 「还没有使用任何预设」。不做二次确认：点错了再点「使用」就回来了。
   */
  const runUnuse = (row: PresetLocalRow) => {
    if (!enter('unuse', row.rowKey)) return
    data.clearApply().then(
      () => {
        leave('unuse', row.rowKey)
        setNote({ text: msg('presets.page.use.cleared'), bad: false })
      },
      (e: unknown) => {
        leave('unuse', row.rowKey)
        setNote({ text: msg('presets.page.use.clearFailed', { detail: errorText(e) }), bad: true })
      },
    )
  }

  /**
   * 「在 BBS 预设查看器中打开」的判据。
   *
   * 只看两件事：**是 BBS 工艺 profile**（`kind === 'bbs_profile'`）、**文件名是 .json**。
   * MKP 配方是 toml、结构也完全不同；Orca 的 profile 虽然同源，但字段表是另一套，
   * 那一页的 registry 对不上它 —— 与其显示一堆「未登记」，不如明说不支持。
   * 判不出来时不弹错 —— 菜单项灰掉 + 带原因，让人知道这一行为什么不能点
   * （灰一个项不说为什么，用户只会以为坏了）。
   *
   * 注意这**不保证**那一页一定找得到它：预设页走 src/api（MKP 自己的预设仓库），
   * BBS 页走 public/bbs 与本机 BBS 目录，两边是两份清单。找不到由那一页在状态条说明。
   */
  const bbsWhyNot = (row: PresetTableRow): string | undefined => {
    if (onOpenBbs === undefined) return tr('presets.page.bbs.noOutlet')
    if (row.kind === 'mkp_preset') return tr('presets.page.bbs.mkpRecipe')
    if (row.kind !== 'bbs_profile') return tr('presets.page.bbs.notProfile')
    if (!row.fileName.toLowerCase().endsWith('.json')) return tr('presets.page.bbs.notJson')
    return undefined
  }

  /*
   * **「去工艺页面查看」**：跳去 BBS 预设查看器看这一份。
   *
   * # 灰着的就不出现
   *
   * 全站那条铁律是「禁用一定带原因」（见 `components/menu/types.ts`）—— 但那条针对的是
   * **用户本来就该能做、这会儿被挡住**的动作（改名 / 复制 / 删除），灰着并说清为什么
   * 是有用的。这一项不属于那一类：它只有 BBS 工艺预设（`.json`）走得了，
   * 而 MKP 档整档都是 MKP 配方（toml）—— `bbsWhyNot` **恒**有话说 ⇒ 那一档上它永远灰着。
   * 一个在任何行上都点不动、只为解释自己为什么点不动而存在的项，是纯噪声 ⇒ 干脆不列。
   *
   * # 图标由调用方给
   *
   * 会出现这一项的地方都挂 `presets`（书签 = 一份工艺预设）：切片器本地表，
   * 以及切片器档的云端表（云端那批 .json 正是 BBS 工艺预设）。MKP 档整表都是
   * toml，`bbsWhyNot` 恒有话说，这一项永远不出现，无需传。
   */
  const bbsEntries = (row: PresetTableRow, icon?: IconName): ContextMenuEntry[] => {
    if (bbsWhyNot(row) !== undefined) return []
    return [
      {
        id: 'bbs',
        icon,
        label: tr('presets.page.bbs.open'),
        onSelect: () => onOpenBbs?.(row.fileName),
      },
    ]
  }

  /**
   * 「重命名」为什么不能点（第十层）。只有**本地文件**能改 ——
   * 灰一个项不说为什么，用户只会以为坏了。
   */
  const renameWhyNot = (row: PresetTableRow): string | undefined =>
    row.origin === 'local'
      ? undefined
      : tr('presets.page.why.rename')

  /**
   * 「复制」为什么不能点（第十一层）：
   *
   * - **本地文件**：本来就开放（本地 → 本地，按字节复制、来源记录原样带过去）；
   * - 其余（切片器交付行 / 云端仓库文件）：不是"本地文件"，另行处置 ——
   *   切片器自有「复制到切片器目录」那条路。
   */
  const copyWhyNot = (row: PresetTableRow): string | undefined =>
    row.origin === 'local'
      ? undefined
      : tr('presets.page.why.copy')

  /**
   * 「在 Finder 中显示」为什么不能点（第十三层）：只有**本地文件**在本机有个"家"——
   * 云端那份住在程序自己管的区域，或者根本还没下载（仓库表）。
   */
  const revealWhyNot = (row: PresetTableRow): string | undefined =>
    row.origin === 'local'
      ? undefined
      : tr('presets.page.why.reveal')

  /**
   * 「删除」对哪几行给。**一切皆可删**（作者裁决 2026-10-06，此前拦得太死）：
   *
   * - 本地文件：真删；**正在使用的那份也给删** —— 后端把使用中指针一并撤下
   *   （悬空的「使用中」比「没在用」糟），有草稿的连草稿一起丢，确认框讲清；
   * - 切片器交付行：删了回到「未下载」，随时可从云端重新下载；
   * - 云端仓库文件（切片器仓库行）的本地副本不给删（它们走资源那一套命令）；
   * - 云端表没有删除 —— 那不是"不让"，是"不能"：客户端删不了仓库里的东西
   *   （云端表的菜单本来就不含这一项，不经过这里）。
   */
  /* 措辞在模块级 `removeWhyNotOf`（那里才谈得上"依赖稳定"）：effect 里也能老实声明依赖 */

  /**
   * 这一行是**切片器配置的交付行**吗 —— 只有它才可能有"切片器目录里那份"。
   *
   * MKP 预设根本不进切片器（走「使用」），别的来源也没有那一步。
   */
  const isSlicerDelivered = (row: PresetTableRow): boolean =>
    row.origin === 'preset' && row.kind !== 'mkp_preset'

  /**
   * 这一行**在切片器目录里每一处都有**吗 —— 状态列「已放入」的判据。
   *
   * 只是"不用再读盘"的快捷判断：每一处都有就一定有一处有。删除框那个勾看的是
   * **至少一处**（`removeSlicerAny`），见 `askRemove`。
   */
  const slicerCopyOf = (row: PresetTableRow): boolean =>
    isSlicerDelivered(row) && 'live' in row && row.live

  /** 删除确认框的第二行：**代价跟着行的来源走** —— 能重下的说能重下，真删的说真删 */
  const removeConfirmDetail = (row: PresetTableRow): string => {
    if (row.origin === 'preset') {
      return tr('presets.page.removeAsk.presetDetail')
    }
    const live = 'live' in row && row.live
    return live
      ? tr('presets.page.removeAsk.liveDetail')
      : tr('presets.page.removeAsk.localDetail')
  }

  /**
   * **批量**那一屏的代价：按来源**分开数**（与单份那三条同一个口径）。
   *
   * 一句一条、哪一档是 0 就不说那句 —— 不写「其中 0 份是…」那种凑数的句子。
   *
   * ★ 「正在使用」只对**用户自己的那几份**单说一句：`live` 对切片器是「已复制进切片器目录」，
   *   对云端交付行不能凭它断言"正在被使用"（云端那一条自带"正在被使用的话会一并撤下"
   *   的条件句）—— 与单份删除那一处的措辞保持一套口径。
   */
  const removeManyDetail = (rows: PresetTableRow[]): string[] => {
    const preset = rows.filter((r) => r.origin === 'preset').length
    const own = rows.length - preset
    const lines: string[] = []
    if (preset > 0) lines.push(tr('presets.page.removeAsk.manyPreset', { count: preset }))
    if (own > 0) lines.push(tr('presets.page.removeAsk.manyLocal', { count: own }))
    if (rows.some((r) => r.origin !== 'preset' && 'live' in r && r.live)) {
      lines.push(tr('presets.page.removeAsk.manyLive'))
    }
    return lines
  }

  /**
   * **「修改参数」为什么不给点**（2026-10-09）。
   *
   * 参数表画哪些项、怎么分组，全由**这一份自己的归属**（文件头 `# machine:` /
   * `# variant:` 那两行）决定 —— 标不出机型 / 版本时就没有字段表可画。
   * 读不出来的那份同理（先修好它）。灰一个项不说为什么，用户只会以为坏了。
   */
  const paramsWhyNot = (row: PresetTableRow): string | undefined =>
    row.origin !== 'local' ? tr('presets.page.why.params') : stateOf(row).paramsWhyNot

  /**
   * 打开某一份预设的参数（模态框）。里面就是**参数页本身** —— 一件组件不改、一个样式不换，
   * 只是钉死编辑对象：用户点的是哪一份，改的就是哪一份。
   *
   * 与「改这份」（改正文那个纯文本编辑器）是两件事，两份都在菜单上：
   * 那个改的是 TOML 正文，这个改的是参数表。
   */
  const openParams = (row: PresetTableRow, syncFirst: boolean, locateUnsaved = false) => {
    menu.close()
    if (paramsWhyNot(row) !== undefined) return
    if (row.scope !== 'local') return
    const machineId = row.ownMachineId
    const versionId = row.ownVersionId
    if (machineId === null || machineId === undefined) return
    if (versionId === null || versionId === undefined) return
    setViewer(null)
    setEditing(null)
    setRenaming(null)
    /*
     * 参数页判断「客户端认不认识这个字段」只读客户端自己的能力清单
     * （`capability::manifest().parsed` 的末段名），不再读发布方写的 clientFields。
     */
    setParamModal({
      target: {
        path: row.path,
        fileName: row.fileName,
        machineId,
        versionId,
        contentId: row.identityId ?? row.contentId ?? null,
        identityId: row.identityId ?? null,
        releaseVersion: row.releaseVersion ?? null,
        updateBinding: row.updateBinding ?? null,
        originDetached: row.originDetached ?? null,
        fieldManifestPaths: row.fieldManifestPaths ?? null,
        clientKnownFields: clientKnownFields ?? null,
        /* 与详情卡同一派生：统一状态机的动作，不另立判据 */
        updateDecision:
          row.derivedState !== undefined
            ? row.derivedState.primaryAction === 'rebuild'
              ? 'replaceLegacy'
              : row.derivedState.status === 'cannotLocate'
                ? 'cannotLocate'
                : 'normalUpdate'
            : (row.updateDecision ?? null),
      },
      syncFirst,
      locateUnsaved,
    })
  }

  /** 打开统一参数对比台：先带齐生效中的本地预设、回收站与删除记录候选。 */
  const openCompareWith = (preselect: string[]) => {
    void Promise.all([
      api.getLocalPresetFiles(),
      api.listRecovery(),
      api.listDeletedPresets(),
    ]).then(
      ([localFiles, recovery, deleted]) => {
        setCompareLiveFiles(
          localFiles.filter((f) => f.kind === 'mkp_preset' && f.state !== 'unreadable'),
        )
        setCompareRecovery(recovery)
        setCompareDeleted(deleted)
        setComparePreselect(preselect)
        setCompareOpen(true)
      },
      (e: unknown) => setNote({ text: errorText(e), bad: true }),
    )
  }

  /** 旧版替换：执行「移入回收站并更新」（原子步骤由后端完成）。 */
  const confirmReplaceLegacy = () => {
    const ask = replaceAsk
    if (ask === null || replaceBusy) return
    setReplaceBusy(true)
    setReplaceError(null)
    const op = startOp({
      action: 'preset.update',
      target: ask.fileName,
      debugId: 'preset.replace.confirm',
    })
    api.replaceLegacyPreset(ask.path, ask.cloudFile).then(
      (result) => {
        setReplaceBusy(false)
        setReplaceResult(result)
        op.stage('replace_result', {
          oldModified: result.oldModified,
          oldWasActive: result.oldWasActive,
        })
        op.end('ok')
        void data.refreshLocal()
        deliveryMutated()
      },
      (e: unknown) => {
        setReplaceBusy(false)
        /*
         * 后端重新判定后说「这份其实该走普通更新」时，不把用户推去找第二颗按钮 ——
         * 屏幕上只有这一颗「更新」，那就用同一趟操作把普通更新接过去。
         */
        if (isAppError(e) && e.messageCode === 'E_PRESET_REPLACE_005') {
          const local = data.local.find((f) => f.path === ask.path)
          setReplaceAsk(null)
          setReplaceError(null)
          if (local === undefined) {
            setNote({ text: errorText(e), bad: true })
            op.end('failed', 'replace_failed')
            return
          }
          op.stage('replace_fallback', { result: 'normal_update' })
          setNote({
            text: msg('presets.page.update.running', { name: local.fileName }),
            bad: false,
          })
          void applyCloudUpdate(local, local.cloudFile ?? local.fileName, op)
            .catch(reportUpdateFailure)
            .finally(() => void data.refreshLocal())
          return
        }
        setReplaceError(errorText(e))
        op.end('failed', 'replace_failed')
      },
    )
  }

  /** 替换结果页的「对比参数」：预选旧版回收条目与新版本地实例。 */
  const openCompareAfterReplace = () => {
    const result = replaceResult
    if (result === null) return
    setReplaceAsk(null)
    setReplaceResult(null)
    setReplaceError(null)
    openCompareWith([`recovery:${result.oldRecoveryId}`, result.newPath])
  }

  /**
   * 能不能进对比台：**本地文件、是 MKP 预设、读得出来** —— 与 `compareFiles`
   * 同一套判据（台子只比参数，别的类型 / 读不懂的没有参数表可画）。
   */
  const canCompare = (row: PresetTableRow): boolean => stateOf(row).canEdit

  /**
   * 这份行能不能拿来对比：本地、MKP、读得出来，且它那份本地文件在 `compareFiles` 里。
   * **不看机型** —— 不同机型的预设也可以放在一起比参数。
   */
  const comparePathOf = (row: PresetTableRow): string | undefined => {
    if (!canCompare(row)) return undefined
    const hit = compareFiles.find((f) => f.path === row.path)
    return hit?.path
  }

  /**
   * 右键「参数对比」：只先把这一份勾上并进多选（不再自动配一份打开框），
   * 用户再选第二份（最多三份），点底栏「对比」才进台。
   */
  const startCompareSelect = (row: PresetTableRow) => {
    menu.close()
    setExpandedKey(null)
    setKeepOpenPath(null)
    setSelecting(true)
    setSelectPurpose('compare')
    setSelectedKeys(
      removeWhyNotOf(tr, row) === undefined && comparePathOf(row) !== undefined ? [row.rowKey] : [],
    )
  }

  /** 「参数对比」布局：先勾一份，再勾一份，底栏「对比」进台（也支持直接右键「多选…」选好再对比）。 */
  const compareEntry = (row: PresetTableRow): ContextMenuEntry => ({
    id: 'compare',
    icon: 'compare',
    label: tr('presets.page.menu.compare'),
    onSelect: () => startCompareSelect(row),
  })

  /*
   * 菜单项与行内按钮读同一份忙碌态。动作在途时给一句禁用原因（不是空灰），
   * 让用户知道这项正在做、不用再点。
   */
  const busyWhy = (action: string, target: string, isUpdate = false): string | undefined =>
    isBusy(action, target) || (action === 'download' && isBusy('update', target))
      ? tr(
          isUpdate || isBusy('update', target)
            ? 'presets.tree.cloudLocalAction.updating'
            : 'presets.tree.cloudLocalAction.downloading',
        )
      : undefined

  const entriesOf = (row: PresetTableRow | null): ContextMenuEntry[] => {
    if (row === null) return []

    /*
     * 云端表：**只有"把云端的取到我机器上"** —— 这是"别人的东西"，这一侧能做的只有取一份下来。
     *
     * ★ 作者 2026-10-08 把它定死了：「云端的不管它删除下载……这云端就是云端的，
     * 就是一个列表啊，你就把它想象成一份那个下载的列表啊，就像你去浏览器下东西一样，
     * 别人只是让你下载，你都不能修改人家的东西好不好」。
     * （同一天上午这里短暂挂过一颗「删除本机这份」—— 那是把"我这一侧"的事混进了
     * 云端表，作者当天就否了。要删自己那份副本，去**本地表**；要删下载区那份云端副本，
     * 那是本地表里切片器那一档的事。**云端表一味只读**。）
     *
     * 2026-10-09 起 MKP 档那一项按**三态**给词（下载 / 更新 / 本地已有不给动作），
     * 判据与操作列那颗按钮同一条（`localState` / `CLOUD_LOCAL_ACTION`）——
     * "为什么"在状态列与这一项的 title 里说。
     */
    if (row.scope === 'cloud') {
      /*
       * 入口与操作列**同一个结论**（2026-10-29）：`updateStatusOf` 说下载才下载、
       * 说更新才更新；说不清 / 来源不同 / 目录异常一律**不给动作**，并把原因写进
       * title。右键菜单是第二个入口，不许自己再判一套。
       */
      /*
       * 切片器档**没有 `localState` 那本账**（只有 MKP 有）：它按 `presetState` 与
       * `basedOn === 'newer'` 判，与操作列同一个出口（`slicerCloudActionOf`）。
       * 直接问 `updateStatusOf` 会落到"状态未知"的兜底上 —— 菜单把这一行念成
       * 「云端较旧」并把下载一起禁掉，而同一行的操作列明明给着「下载」。
       */
      const derived = stateOf(row)
      const action = derived.action
      const updateModel = derived.updateModel
      if (updateModel.state.kind === 'blocked') {
        const blockedReason =
          derived.status.text !== null
            ? tr(derived.status.text, derived.status.params)
            : tr('presets.tree.cloudLocal.blocked')
        return [
          {
            id: 'updateBlocked',
            icon: 'download',
            label: tr(UPDATE_ACTION_TEXT.update),
            disabled: blockedReason,
            onSelect: () => {},
          },
          { id: 'goLocal', icon: 'swap', label: tr('presets.page.menu.goLocal'), onSelect: () => goLocal(row) },
          {
            id: 'link',
            icon: 'link',
            label: tr('presets.page.menu.copyLink'),
            onSelect: () => copyLink(row),
          },
          ...bbsEntries(row, 'presets'),
        ] satisfies ContextMenuEntry[]
      }
      const label =
        derived.updateState !== undefined
          ? derived.cloudIsOlder
            ? tr('presets.tree.cloudLocal.newer')
            : derived.gotIt
              ? tr(CLOUD_STATE_TEXT.downloaded)
              : tr(
                  action === 'update'
                    ? UPDATE_ACTION_TEXT.update
                    : UPDATE_ACTION_TEXT.missing,
                )
          : action === 'update'
            ? tr(UPDATE_ACTION_TEXT.update)
            : action === 'download'
              ? tr(UPDATE_ACTION_TEXT.missing)
              : derived.status.text !== null
                ? tr(derived.status.text, derived.status.params)
                : tr('presets.table.staleOlder')
      const whyNot =
        action === 'none'
          ? derived.cloudIsOlder
            ? tr('presets.table.staleOlder.title')
            : derived.gotIt
              ? tr(CLOUD_STATE_TEXT.downloaded)
              : derived.status.text !== null
                ? tr(derived.status.text, derived.status.params)
                : tr('presets.table.staleOlder.title')
          : undefined
      const disabled = whyNot ?? busyWhy('download', row.rowKey, action === 'update')
      return [
        /* BBS 工艺这一档的「下载」操作列那颗就够；右键只留「下载不放入」 */
        ...(row.kind === 'bbs_profile'
          ? []
          : ([
              {
                id: 'download',
                icon: 'download',
                label,
                disabled,
                onSelect: () => download(row),
              },
            ] satisfies ContextMenuEntry[])),
        /*
         * **只落文件、不放进切片器**（同一个行级动作的另一种结果）。
         * 两件事都成立才列：这一行真有下载 / 更新可点（判据与上面那项同一条
         * `updateStatusOf`），而且这一份**本来会被放入** —— 今天只有 BBS 工艺 profile
         * 走这一手（后端 `slicer_of_kind` 同一张表）。永远做不到的整项不列。
         * 词跟着上面那一项走（下载 / 更新），用户不用猜这一项对应哪个动作。
         */
        ...(action !== 'none' && row.kind === 'bbs_profile'
          ? ([
              {
                id: 'downloadOnly',
                icon: 'download',
                label: tr(
                  action === 'update'
                    ? 'presets.page.menu.updateNoPlace'
                    : 'presets.page.menu.downloadNoPlace',
                ),
                disabled: busyWhy('download', row.rowKey, action === 'update'),
                onSelect: () => download(row, { place: false }),
              },
            ] satisfies ContextMenuEntry[])
          : []),
        /* 见 `goLocal`。云端表一味只读 —— "我这一份怎么样"永远在**本地表**那一侧，
           所以这里给一条过去的路，省得先抬头去点顶上那个「本地/云端」分段。 */
        { id: 'goLocal', icon: 'swap', label: tr('presets.page.menu.goLocal'), onSelect: () => goLocal(row) },
        {
          id: 'link',
          icon: 'link',
          label: tr('presets.page.menu.copyLink'),
          onSelect: () => copyLink(row),
        },
        ...bbsEntries(row, 'presets'),
      ]
    }

    /*
     * **MKP 本地表那一行**（2026-10-09）：这一档只有你自己那份本地文件，菜单照旧围绕它 ——
     *
     *   使用 / 取消使用                   把它设为当前生效（与操作列那颗按钮是同一个动作）；
     *                                     正在用的那一格是「取消使用」（2026-10-10 恢复的入口）
     *   修改参数 / 编辑文件 / 复制 / 改名 / 显示 / 删除   原「本地文件」那一套
     *   （「查看详情」2026-10-10 删掉：**点行就是展开**，那一项重复）
     *   （「选择要更新的参数」（当时叫「选择要跟随的云端更新」）2026-10-10 从菜单里去掉
     *     —— 参数表里照旧能处理更新）
     *
     * （云端那一行**不在这张表里** —— 云端原件是内部数据，它的取用在云端表「下载 / 更新」。）
     */
    if (row.scope === 'local' && page.kind === 'mkp') {
      /*
       * 「使用」为什么不能点：与操作列**同一套判据**（认不出是 MKP 预设的 `.json`、
       * 第九层读不出来的）—— 菜单里给一个点了必报错的项，与按钮同罪。
       */
      const useWhyNot = stateOf(row).useWhyNot
      /*
       * **正在用的那一份，这一格是「取消使用」**（2026-10-10 作者：「它需要一个
       * 取消使用的按钮，而不是说这个灰色的在用」）—— 从"灰掉的空动作"变成真能撤下的那一下。
       * 其余行的原因照旧按 `useWhyNot` 给（不给必报错的项）。
       */
      const useEntry: ContextMenuEntry = row.live
        ? {
            id: 'unuse',
            icon: 'close',
            label: tr(ASSET_USE_TEXT.cancel),
            disabled: isBusy('unuse', row.rowKey) ? tr('presets.page.use.clearing') : undefined,
            onSelect: () => runUnuse(row),
          }
        : {
            id: 'use',
            icon: 'check',
            label: tr(ASSET_USE_TEXT.off),
            disabled: useWhyNot ?? (isBusy('use', row.rowKey) ? tr('presets.page.use.using') : undefined),
            onSelect: () => runUse(row),
          }
      /*
       * **「复制后处理脚本」**：抄的是**这一行**那一份，放在一级菜单。
       *
       * # 寻址：点名这一行的落点（`row.path`），不再按 (机型, 版本) 找
       *
       * 2026-10-19 作者实测：右键 `A1-fast.toml`，抄到的却是"正在使用"的
       * `A1-fastv3.3 copy.toml` —— 因为从前只把 `(ownMachineId, ownVersionId)` 交给后端，
       * 后端按这组值在 `presets-local/` 里挑"我那一份"（优先挑底账里**正在使用**的那份）。
       * 同一版本下有几份副本时，这就必然可能落到别人身上。
       * ⇒ 现在把 `row.path`（相对用户根）一起交过去：后端只认这一份，**不再猜**。
       *
       * # 不再需要"归属"
       *
       * 命令的 `--Toml` 就是这一份的绝对落点，所以"文件头有没有 # machine:"不再决定
       * 能不能抄（从前缺归属就灰着 —— 那是按组合寻址时的限制）。
       * 仍然灰着的是**用不了的那几种**：认不出是 MKP 预设的 `.json`、读不出来的。
       * ★ 行上那个 `machineId` 是**筛选档**（这一行挂在哪个机型分栏下），与归属是两回事。
       */
      const scriptWhyNot = stateOf(row).scriptWhyNot
      const scriptEntry: ContextMenuEntry = {
        id: 'script',
        /* 两份纸 = 抄脚本；下面「复制文件」用 `fileCopy`，两者字形分开 */
        icon: 'copy',
        label: tr('presets.page.menu.copyScript'),
        disabled: scriptWhyNot,
        onSelect: () =>
          void copyPostProcessScript({
            machineId: row.ownMachineId ?? '',
            versionId: row.ownVersionId ?? '',
            /* ★ 关键：点名这一行（相对用户根）—— 后端据此只指这一份 */
            path: row.path,
            fileName: row.fileName,
          }),
      }

      const derived = stateOf(row)
      const updateEntries: ContextMenuEntry[] =
        derived.updateModel.state.kind === 'blocked'
          ? [
              {
                id: 'updateBlocked',
                icon: 'download',
                label: tr(UPDATE_ACTION_TEXT.update),
                disabled:
                  derived.status.text !== null
                    ? tr(derived.status.text, derived.status.params)
                    : tr('presets.tree.cloudLocal.blocked'),
                onSelect: () => {},
              },
            ]
          : derived.needsUpdate
            ? [
                {
                  id: 'update',
                  icon: 'download',
                  label: tr(UPDATE_ACTION_TEXT.update),
                  disabled: busyWhy('update', row.rowKey, true),
                  onSelect: () => runUpdateLocal(row),
                },
              ]
            : []

      const restoreNameEntry = (() => {
        const want = defaultNameOf(row)
        if (want === null || want === row.fileName) return null
        const entry: ContextMenuEntry = {
          id: 'restoreName',
          icon: 'pencil',
          label: tr(RESTORE_DEFAULT_NAME),
          disabled: renameWhyNot(row),
          onSelect: () => runRestoreDefaultName(row),
        }
        return entry
      })()

      /* 文件操作子菜单：编辑正文、复制脚本 / 文件、重命名、在访达中显示 */
      const fileOps: ContextMenuEntry[] = [
        ...(derived.canEdit
          ? ([{ id: 'edit', icon: 'doc', label: tr(EDIT_TEXT.cell), onSelect: () => openEdit(row) }] satisfies ContextMenuEntry[])
          : []),
        {
          id: 'copy',
          icon: 'fileCopy',
          label: tr(LOCAL_COPY.cell),
          disabled:
            copyWhyNot(row) ??
            (isBusy('duplicate', row.rowKey)
              ? tr('presets.page.copy.running', { name: row.fileName })
              : undefined),
          onSelect: () => runDuplicate(row),
        },
        {
          id: 'rename',
          icon: 'pencil',
          label: tr('presets.page.menu.rename'),
          disabled: renameWhyNot(row),
          onSelect: () => openRename(row),
        },
        ...(restoreNameEntry !== null ? [restoreNameEntry] : []),
        {
          id: 'reveal',
          icon: 'folder',
          label: tr(REVEAL_LABEL_KEY),
          disabled: revealWhyNot(row),
          onSelect: () => runReveal(row),
        },
      ]

      /* 三态云端更新动作：跟随时可暂停或设为独立；暂停时可恢复或设为独立；独立时可关联云端预设 */
      const detachEntry: ContextMenuEntry = {
        id: 'detachFollow',
        icon: 'close',
        label: tr('presets.page.menu.detachFollow'),
        onSelect: () => makeIndependent(row),
      }
      const bindingEntry: ContextMenuEntry[] =
        row.origin === 'local' && row.updateBinding === 'following'
          ? [
              {
                id: 'pauseFollow',
                icon: 'download',
                label: tr('presets.page.menu.pauseFollow'),
                onSelect: () => toggleFollowUpstream(row),
              },
              detachEntry,
            ]
          : row.origin === 'local' && row.updateBinding === 'paused'
            ? [
                ...(row.sourceAssetKey != null &&
                (row.derivedState !== undefined
                  ? row.derivedState.status === 'outdated' ||
                    row.derivedState.status === 'unchanged'
                  : row.basedOn === 'outdated' || row.basedOn === 'unchanged')
                  ? ([
                      {
                        id: 'pausedNewVersion',
                        icon: 'download',
                        label: tr('presets.tree.cloudLocal.newVersionPaused'),
                        disabled: tr('presets.tree.cloudLocal.paused'),
                        onSelect: () => {},
                      },
                    ] satisfies ContextMenuEntry[])
                  : []),
                {
                  id: 'resumeFollow',
                  icon: 'download',
                  label: tr('presets.page.menu.resumeFollow'),
                  onSelect: () => toggleFollowUpstream(row),
                },
                detachEntry,
              ]
            : row.origin === 'local' && row.updateBinding === 'detached'
              ? [
                  {
                    id: 'rebindUpstream',
                    icon: 'link',
                    label: tr('presets.page.menu.rebindUpstream'),
                    onSelect: () => openRebind(row),
                  },
                ]
              : []

      /* 更多子菜单：查看记录、绑定动作、重新下载、置顶 */
      const moreOps: ContextMenuEntry[] = [
        {
          id: 'presetTransactions',
          icon: 'clock',
          label: tr('presets.table.detail.history.open'),
          onSelect: () => openHistory(row),
        },
        ...bindingEntry,
        ...(row.origin === 'local' &&
        (row.basedOn === 'unverified' || row.basedOn === 'elsewhere')
          ? ([
              {
                id: 'redownload',
                icon: 'download',
                label: tr('presets.page.menu.redownload'),
                disabled: busyWhy('redownload', row.rowKey),
                onSelect: () => redownloadLocal(row),
              },
            ] satisfies ContextMenuEntry[])
          : []),
        {
          id: 'pin',
          icon: row.pinned ? 'pinOff' : 'pin',
          label: row.pinned ? tr('presets.page.menu.unpin') : tr('presets.page.menu.pin'),
          onSelect: () => togglePin(row),
        },
        ...bbsEntries(row),
      ]

      /*
       * 一级菜单分组：使用 → 参数/更新/对比 → 文件操作（二级）→ 移入回收站 →
       * 多选 / 更多（二级）。每一项都挂图标，条件项来不来都不影响其余行的图标槽。
       */
      return [
        useEntry,
        { separator: true },
        {
          id: 'params',
          icon: 'params',
          label: tr(PARAMS_TEXT.open),
          disabled: paramsWhyNot(row),
          onSelect: () => openParams(row, false),
        },
        ...updateEntries,
        ...(canCompare(row) ? [compareEntry(row)] : []),
        { separator: true },
        scriptEntry,
        {
          id: 'file',
          icon: 'folder',
          label: tr('presets.page.menu.group.file'),
          submenu: fileOps,
          onSelect: () => {},
        },
        {
          id: 'remove',
          icon: 'trash',
          label: tr('presets.page.menu.moveToTrash'),
          danger: true,
          disabled: removeWhyNotOf(tr, row),
          onSelect: () => askRemove(row),
        },
        { separator: true },
        {
          /* 通用多选：备份 / 移入回收站共用。不是删除专用，故独立成一级项。 */
          id: 'multiSelect',
          icon: 'files',
          label: tr('presets.page.menu.multiSelect'),
          onSelect: () => startSelect(row),
        },
        {
          id: 'more',
          icon: 'menu',
          label: tr('presets.page.menu.group.more'),
          submenu: moreOps,
          onSelect: () => {},
        },
      ]
    }

    /*
     * 临时编辑的入口：**只有用户的本地文件**（本地表 MKP 档只列它；
     * 认不出是哪一类的（`.json`）不给 —— 这一层只改 TOML 预设；
     * **第九层读不出来的**也不给（改的入口同样过文件级检查，不给必被拒的项）。
     */
    const canEdit =
      row.origin === 'local' && row.kind === 'mkp_preset' && row.localState !== 'unreadable'

    /*
     * # 这一档不再列「复制」「重命名」
     *
     * 那两项是"复制出一份 / 改个名字"的本地文件动作，而这张表里 `row.origin !== 'local'`
     * 恒成立（列的是目录登记的交付文件）⇒ 两项**永远灰着**。灰一个用户本来就做不了的项
     * 只会把菜单撑长，所以整项不列（2026-11-10 作者：「没有的就不要显示出来了」）。
     * 它与「显示切片器里的那份」不同：那一项是**真的能做**、只是这一行还没放入。
     */
    return [
      /* 两态两枚图标（`pinOff` / `pin`）—— 与上面 MKP 档那一项同一条，理由见那里 */
      {
        id: 'pin',
        icon: row.pinned ? 'pinOff' : 'pin',
        label: row.pinned ? tr('presets.page.menu.unpin') : tr('presets.page.menu.pin'),
        onSelect: () => togglePin(row),
      },
      /*
       * **「查看放入情况…」**（2026-11-10 作者）：不打开系统文件夹，花一个框把这份预设
       * **每个账号目录**里有没有都列出来 —— 用户在外部删掉其中一份也看得见。
       * 图标 `files`（几个文件夹）：这一项问的正是"散在几处"。
       */
      {
        id: 'placements',
        icon: 'files',
        label: tr('presets.page.menu.placements'),
        onSelect: () => openPlacements(row),
      },
      /* 参数对比的右键入口（2026-10-10）：两下选两份，见 `compareEntry` ——
         切片器档这一侧只有「本地文件」里读得出来的 MKP 预设才有这一项 */
      ...(canCompare(row) ? [compareEntry(row)] : []),
      /* 同上：`satisfies` 是给条件表达式补上下文类型用的，不是装饰 */
      ...(canEdit
        ? ([{ id: 'edit', icon: 'doc', label: tr(EDIT_TEXT.cell), onSelect: () => openEdit(row) }] satisfies ContextMenuEntry[])
        : []),
      /*
       * 「打开所在文件夹」在这张表里是**两条**：切片器配置在磁盘上
       * 有两个落点，用户要能分别打开 —— 在我们这儿的原件（下载区）与切片器里那份
       * （放过去的，他在 BBS 里改的就是那一份）。
       *
       * 这张表里列的都是**盘上真有**的那些（未下载的不进本地表）⇒ 第一条恒可点；
       * 第二条看「已放入」那一格（`live`）。
       *
       * 两条都挂图标，但**不是同一枚**：`folder` 是我们那份，`external`（↗）是
       * 切片器那边 —— 并排两行同一枚字形读不出区别，而 `external` 本来就表"在别处"。
       */
      {
        id: 'revealOurs',
        icon: 'folder',
        label: tr('presets.page.menu.revealOurs'),
        onSelect: () => runRevealOurs(row),
      },
      {
        id: 'revealSlicer',
        icon: 'external',
        label: tr('presets.page.menu.revealSlicer'),
        disabled: row.live ? undefined : tr('presets.page.menu.revealSlicerDisabled'),
        onSelect: () => runRevealSlicer(row),
      },
      ...bbsEntries(row, 'presets'),
      { separator: true },
      /* 通用多选入口（备份 / 移入回收站共用），与 MKP 档同一段话。 */
      {
        id: 'multiSelect',
        icon: 'files',
        label: tr('presets.page.menu.multiSelect'),
        onSelect: () => startSelect(row),
      },
      {
        id: 'remove',
        icon: 'trash',
        label: tr('presets.page.menu.remove'),
        danger: true,
        /* 切片器交付行删了可重下 —— 代价在确认框里说清（框在页面层：`askRemove`） */
        disabled: removeWhyNotOf(tr, row),
        onSelect: () => askRemove(row),
      },
    ]
  }

  if (data.loading) {
    return (
      <div className={s.page} data-density={density}>
        <p className={s.loading}>{tr('presets.page.loading')}</p>
      </div>
    )
  }

  if (data.error !== null) {
    return (
      <div className={s.page} data-density={density}>
        <p className={s.loading}>{tr('presets.page.loadFailed', { detail: data.error })}</p>
      </div>
    )
  }

  const table = page.scope === 'local' ? page.local : page.cloud
  /* 这一份在归档里有几个旧版本。按文件名对（与下载 / 应用同一套口径） */
  const archiveCountOf = (fileName: string): number =>
    data.archived.filter((a) => a.fileName === fileName).length

  /*
   * 搜索框。两种类型共用这一个节点，**排位也一样**（两档第一排都是 类型 / 位置(右) / 搜索）。
   * 宽度**固定 180**（mini 收 130，见 CSS）——「弹性 180–320」
   * 那一版被作者否掉（2026-10-04：「不要搞这么宽」，小的感觉不在宽度）。
   * 真正的解在**高度**：36px，故意比 32px 的分段控件高 4px —— 分段是实心灰槽、
   * 边界对比强，搜索是白底细边框，标称同高视觉上仍矮一截（作者：「高度上看着
   * 比切换器小」）。
   */
  /*
   * ★★ **搜索框不参与"每键重渲染"**（第十八轮 2026-10-30，作者：任何输入框都卡、
   * Safari 里也一样 ⇒ 平台的事不再追，只把我们的开销砍到零）。
   *
   * 原来它是受控的：每敲一个字 → `page.setQuery` → **整页重渲染**（表头、两整张表、
   * 所有行）。现在改成两层：
   *
   *   · **输入框非受控**（`defaultValue` + `onInput`）：DOM 里就是真值，React 不往回写
   *     —— 键入路径上 React 一点活都不干（WebKit 的光标与合成也不用等我们）。
   *   · **筛表防抖 120ms**：手停下来才把词交给 `page`。打字过程中列表不动，
   *     不抖、不闪、也不抢帧；停手那一瞬再筛，眼睛看不出来。
   *
   * `page.query` 仍是唯一真值：外部把它改掉（点 × 清空、切范围时复位、ESC 清空）
   * 由下面那个 effect 写回 DOM，两边不会各说一套。
   */
  const commitQuery = (next: string) => {
    if (searchTimer.current !== 0) {
      window.clearTimeout(searchTimer.current)
      searchTimer.current = 0
    }
    page.setQuery(next)
  }
  /* 停手 120ms 才筛（见 `searchNode` 那段注）；合成期间不调用它 */
  const scheduleQuery = (next: string) => {
    if (searchTimer.current !== 0) window.clearTimeout(searchTimer.current)
    searchTimer.current = window.setTimeout(() => {
      searchTimer.current = 0
      page.setQuery(next)
    }, 120)
  }
  const searchNode = (
    /* 位置那一轴两种类型都有（2026-10-09 起），右簇（刷新区 + 分段）自带 auto 边距 —— 搜索紧挨在它右边 */
    <div className={s.search}>

      <input
        ref={searchRef}
        className={s.input}
        defaultValue={page.query}
        placeholder={tr(PLACEHOLDER_KEY)}
        aria-label={tr('presets.page.search.aria')}
        onInput={(e) => {
          /*
           * ★ **合成期间不筛**（2026-10-30 作者圈图：搜索词里出现一长串「hhhhh」
           * 其实是拼音还没提交）。输入的合成串（带下划线那一段）在 WebKit 里有个
           * 长度上限 —— 到顶之后按键进不去，要空格/回车提交一段才能继续；那不是
           * 我们的 bug（Safari 里一样），但我们**不该拿还没提交的合成串去筛表**。
           */
          if ((e.nativeEvent as InputEvent).isComposing === true) return
          scheduleQuery(e.currentTarget.value)
        }}
        onCompositionEnd={(e) => scheduleQuery(e.currentTarget.value)}
        onKeyDown={(e) => {
          /* ESC 清空但不失焦 —— 清完通常是想换个词继续打（清空要立刻生效，不走防抖） */
          if (e.key === 'Escape' && e.currentTarget.value !== '') {
            e.preventDefault()
            e.currentTarget.value = ''
            commitQuery('')
          }
          /* 回车 = 「现在就筛」，不用等那 120ms */
          if (e.key === 'Enter') commitQuery(e.currentTarget.value)
        }}
      />
      {page.query !== '' && (
        <button
          type="button"
          className={s.clear}
          aria-label={tr('presets.page.search.clearAria')}
          onClick={() => {
            const el = searchRef.current
            if (el !== null) el.value = ''
            commitQuery('')
          }}
        >
          <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true"><path d="M3 3l6 6M9 3l-6 6" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round"/></svg>
        </button>
      )}
    </div>
  )

  /*
   * 「导入文件…」按钮退役（作者 2026-10-04：几乎不需要导入，不给它常驻的位子）——
   * 通用导入入口（第十二层，住在 App 层）的**拖拽那一半照常生效**：把文件拖进窗口
   * 就行，重名照样进改名那一格。选择器那一半（`imp.pickFiles`）能力还在 App 层，
   * 只是这一页不再有触发它的界面。
   */

  /*
   * 「共 N 项」+ 台账（MKP 档恒住工具栏第二排；切片器档住页脚，与右键提示同行）。
   * **包成一个不拆分的整体** —— 窄窗折行时两样一起走，台账的竖线永远不会落单
   * （作者圈过那半截孤线）。
   *
   * 「共 N 项」= **当前这张表**（本地 / 云端）筛后的行数 —— 眼前只有一张表，
   * 报另一张表的数只会让人去对一个看不见的东西。
   *
   * 台账是可数的全局事实，**跟着当前类型档走**（作者 2026-10-02：「'仓库 9' 这种
   * 全 catalog 数字不应该混在当前类型的业务语境里」）：
   *
   *   MKP     「云端（目录里登记的 MKP 预设，全机型）· 本地（你有几份本地文件）」
   *           —— 云端的取用（下载 / 更新）在云端表、使用在本地表，这一格说的是
   *           "一共多少"，与当前看哪张表无关
   *   切片器   「仓库（这一档全机型的云端文件）· 本机（云端副本总数）· 本地」
   *
   * 图标 / 模型不归这一页，哪个数里都不含它们。
   */
  const localCount = localCountOfAxis(data.local, page.kind)
  /*
   * MKP 台账里的「云端」：目录（catalog）登记的 MKP 预设**全机型**个数 ——
   * 与切片器那档的「仓库」是同一个口径（台账说全集，表格说这一档机型）。
   */
  const assetCloudCount = data.delivery.presets.filter(
    (p) => p.kind === 'mkp_preset',
  ).length

  /** 撤掉"到期收回"那颗定时器（指针进胶囊、或要重新问一遍时调） */
  const stopRefreshHold = (): void => window.clearTimeout(refreshHoldRef.current)

  /*
   * 历史预设版本不占工具栏：只在右键菜单最末一项出现（页脚那句「右键看更多」是唯一线索）。
   * 它不属于某一行，三档行菜单共用这一项；但**本地表不露**（2026-12-21 作者：
   * 「本地不要显示历史预设版本」—— 历史版本是云端目录的归档，本地行点它没有对应）。
   */
  const menuEntriesOf = (row: PresetTableRow | null): ContextMenuEntry[] => {
    const items = entriesOf(row)
    if (row === null || row.scope === 'local') return items
    return [
      ...items,
      { separator: true },
      {
        id: 'history',
        icon: 'history',
        label: tr('presets.history.title'),
        onSelect: () => setHistoryOpen(true),
      },
    ]
  }

  /** 到期把胶囊收回图标；**只有指针不在胶囊上时**才该调它 */
  const holdRefresh = (ms: number = REFRESH_HOLD_MS): void => {
    stopRefreshHold()
    refreshHoldRef.current = window.setTimeout(() => setRefreshPhase('idle'), ms)
  }

  /*
   * 预设页那一颗**手动刷新**：本地盘与云端目录一起刷新，两个页签共用这一颗。
   *
   * 自动检查一整个运行期只走一次（进入预设页那一刻），用户在工作台发了新版之后
   * 不重启就看不到 —— 这一颗把本地扫盘与云端检查都再走一遍。
   * **只换目录，不下载任何预设文件**；本地那半只扫盘。
   *
   * ★ 回执**长在按钮自己身上**（作者 2026-11-11：页脚那条太不显眼，「按钮变宽显示最新」）：
   *   点下去圆钮变宽成胶囊、说「刷新中…」，回来换成「已刷新 / 已更新」，留一会儿再收回
   *   图标。失败**照旧进页脚**：那一格才是放原因的地方，胶囊上只写「刷新失败」四个字。
   *   「远端读不懂」不归这颗按钮 —— 它由页脚那条「需升级」说。
   */
  const refreshAll = (): void => {
    /*
     * ★ **检查中不许再点**（作者 2026-11-11：「刷新中的时候不应该我点击」）：
     * 点了没反应，也没有按压动画。
     *
     * 回执那一档（已刷新 / 已更新 / 刷新失败）**可以点** —— 再问一遍，
     * `refreshGenRef` 记代次，旧那趟回来对不上就作废，不会把新结果盖回去。
     */
    if (refreshPhase === 'busy') return
    stopRefreshHold()
    const now = performance.now()
    refreshStartRef.current = now
    /*
     * 结果**等展开动画走完再换字**（见 `REFRESH_MIN_BUSY_MS`）—— 本地那趟常常几十毫秒
     * 就回来了，抢在动画中间换字就是作者说的"卡一下"。
     */
    const afterExpand = (run: () => void): void => {
      const elapsed = performance.now() - refreshStartRef.current
      window.clearTimeout(refreshHoldRef.current)
      refreshHoldRef.current = window.setTimeout(run, Math.max(0, REFRESH_MIN_BUSY_MS - elapsed))
    }

    /* 云端那半在去重窗口内复用上次成功结局，不再发网络；本地那半每次都重新扫盘 */
    const cached = refreshLastRef.current
    const reuseCloud = cached !== null && now - cached.at < REFRESH_DEDUPE_MS
    const cloud = reuseCloud ? Promise.resolve(cached.outcome) : data.refreshCatalog()

    const gen = ++refreshGenRef.current
    setRefreshPhase('busy')
    void Promise.all([data.refreshLocal(), data.refreshSlicerCopied(), cloud]).then(
      ([, , outcome]) => {
        if (gen !== refreshGenRef.current) return
        if (outcome === 'unreadable') {
          refreshLastRef.current = null
          afterExpand(() => setRefreshPhase('idle'))
          return
        }
        /* 成功那一趟记下时刻：10 秒内再点直接复用云端结局，动画照演、网络不再发 */
        if (!reuseCloud) refreshLastRef.current = { at: performance.now(), outcome }
        afterExpand(() => {
          setRefreshPhase(outcome)
          /* 固定从回执出现算起 4 秒（点空白会提前收，见那条 document 监听） */
          holdRefresh()
        })
      },
      (e: unknown) => {
        if (gen !== refreshGenRef.current) return
        /* 失败不进去重窗口：再点就是要真重试 */
        refreshLastRef.current = null
        /* 原因（后端原话）只有页脚说得下 —— 胶囊只答"这一下成了没有" */
        setNote({ text: msg('presets.page.refresh.failed', { detail: errorText(e) }), bad: true })
        afterExpand(() => {
          setRefreshPhase('failed')
          holdRefresh(REFRESH_HOLD_MS + 800)
        })
      },
    )
  }

  const refreshNode = (
      /*
       * **悬浮**（作者 2026-11-11）：槽只有 26×26，按钮绝对定位贴槽右线往左长 ——
       * 展开成胶囊时**一个邻居都不动**（原来它撑宽了第一排，搜索框被挤到第二行）。
       *
       * 「按下沉」的缩放演在**槽**上，不演在按钮上：按钮那一层归宽度动画管，
       * 两段动画挤在同一个元素上会互相顶掉；槽和按钮是两层，各演各的（见 `shared/press.ts`）。
       */
      <span className={s.tbRefreshSlot} ref={refreshSlotRef}>
        <button
          ref={setRefreshBtn}
          type="button"
          className={s.tbRefresh}
          /* 打开那几档才变宽（CSS 那边 width:auto + 胶囊内衬） */
          data-open={refreshPhase === 'idle' ? undefined : true}
          onClick={refreshAll}
          /*
           * **不用 `disabled` 属性**（作者 2026-11-11）：一 disabled 连 hover / pointerleave
           * 都收不到，胶囊收回的时机就全乱了。检查中只挂 `aria-disabled` + 点击直接 return，
           * 指针事件照常走（但**没有**按压动画 —— 那一下点不动）。
           */
          aria-disabled={refreshPhase === 'busy'}
          onPointerDown={(e) => {
            if (e.button === 0 && refreshPhase !== 'busy') pressDown(refreshSlotRef.current)
          }}
          onPointerUp={(e) => {
            if (e.button === 0 && refreshPhase !== 'busy') pressUp(refreshSlotRef.current)
          }}
          onPointerLeave={() => pressUp(refreshSlotRef.current)}
          onPointerCancel={() => pressUp(refreshSlotRef.current)}
          /* 平时只有图标（作者 2026-11-11）：话留给悬停与读屏 —— `tip` 说清它做什么，
             `action` 给读屏一个短名字（那句长话当按钮名会被念一长串） */
          title={tr('presets.page.refresh.tip')}
          aria-label={tr('presets.page.refresh.action')}
          aria-busy={refreshPhase === 'busy'}
        >
          {/*
           * ★ **字在左、图标在右**（2026-11-11）：胶囊钉在右线上往左长，右线是不动的 ——
           *   只有让内容也钉在右线，展开那几百毫秒里字才**一个像素都不横移**
           *   （作者：「检查中的字好像会左右跳动」）。图标因此落在字的右边，
           *   它恰好停在 idle 时那个位置上（26 的圆里居中 = 右内衬 6px，与展开态同值）。
           */}
          {refreshPhase !== 'idle' && (
            /*
             * 四条候选全画、只有当前那条可见 —— 格子取最长那句，换文案时宽度不动
             * （见 `REFRESH_LABEL_KEYS` 与 CSS 的 `.tbRefreshLabel`）。
             */
            <span ref={refreshLabelRef} className={s.tbRefreshLabel} aria-live="polite">
              {REFRESH_LABEL_KEYS.map((key) => {
                const on = key === REFRESH_LABEL_KEY[refreshPhase]
                return (
                  <span key={key} data-on={on || undefined} aria-hidden={on ? undefined : true}>
                    {tr(key)}
                  </span>
                )
              })}
            </span>
          )}
          <RefreshSpin busy={refreshPhase === 'busy'} />
        </button>
      </span>
  )

  const metaNode = (
    <span className={s.meta}>
      <span
        className={s.counts}
       
      >
        {tr('presets.page.count.total', { count: table.rows.length })}
      </span>
      <span
        className={s.ledger}

      >
        {page.kind === 'mkp'
          ? tr('presets.page.count.mkp', { cloud: assetCloudCount, local: localCount })
          : tr('presets.page.count.slicer', {
              repo: treeCountOfAxis(data.tree, page.kind),
              localIds: data.localIds.length,
              local: localCount,
            })}
      </span>
    </span>
  )

  /*
   * **页脚那一格是唯一的横幅位**（作者 2026-10-10）：需升级 / 操作结果
   * 都显示在这里 —— 有横幅就**顶掉**页脚原本的内容（右键提示与切片器台账），
   * 页面总高度从头到尾不动。它们原先住在表格上方，来一条就把列表往下推一截。
   *
   * 两条同时只显示一条，优先级：刚做完的 note（操作结果）> 需升级。
   * **一律单行**：装不下就省略号（全文本在 title 里）—— 不换行、不出滚动条；
   * 窄窗丢掉的细节靠悬停看全（作者：「显示不完整就显示不完整，无所谓」）。
   */
  const noteText =
    note === null
      ? ''
      : [note.text, ...(note.lines ?? [])].map(say).join(tr('common.clauseSep'))
  const footBanner =
    note !== null ? (
      <div className={note.bad ? s.bannerBad : s.banner} role="status" data-tip={noteText}>
        {/* 逐份结局并在主句后面一句：单行，超出省略（明细也躺在 title 里） */}
        <span className={s.bannerText}>{noteText}</span>
        <button
          type="button"
          className={s.noteClose}
          aria-label={tr('presets.page.banner.closeAria')}
          onClick={() => setNote(null)}
        >
          {/* 叉是**图标**不是字（`×` 的墨迹不吃行盒中线，见 `.noteClose` 那段） */}
          <Icon name="close" size={13} strokeWidth={1.8} />
        </button>
      </div>
    ) : data.localPresetUnreadable ? (
      /*
       * 本机这份预设读不出来（文件坏 / 缺字段）：去云端重下，不是升级客户端。
       */
      <div className={s.bannerBad} role="status">
        <span className={s.bannerText}>{tr('presets.page.banner.localUnreadable')}</span>
      </div>
    ) : data.needsNewerClient ? (
      /*
       * 「远端这一代读不懂」那一句（第三刀下半，作者定的产品规则 B）。
       * ★ 与 `note` 分开：`note` 是"刚做的事怎么样了"，这一条是"你想给本地这份我读不了"。
       *   **列表照常**（没有整表标红、没有逐行"不兼容"标签），只在这一格多一句。
       *   按钮只有一个去处：设置页的软件更新块。
       */
      <div className={s.bannerBad} role="status">
        <span className={s.bannerText}>
          {tr('presets.page.banner.needsNewer')}
        </span>
        {onOpenSettings !== undefined && (
          /* ★ 必须包一层：`openSettings` 收的是「落点 id」，裸传会把鼠标事件当 id
             塞进 `settingsTarget`（2026-11-04 收口时顺手修的，见 check-locate.mjs） */
          <button type="button" className={s.noteAction} onClick={() => onOpenSettings()}>
            {tr('presets.page.banner.goUpdate')}
          </button>
        )}
      </div>
    ) : null

  /*
   * **多选操作条**（2026-10-29）。住的地方就是页脚那一格（本页唯一的横幅位）：
   * 摆在表格上方会把列表往下推，而这一页的列表高度不许动。
   *
   * 优先级在 `note` **上面**：正在选东西时，用户要读的是"选了几份、能干什么"，
   * 上一条操作结果可以先让位（它本来也是一闪而过的回执）。
   */
  const selectedRows = selecting
    ? table.rows.filter(
        (r) => selectedKeys.includes(r.rowKey) && removeWhyNotOf(tr, r) === undefined,
      )
    : []
  /* 跑到一半时整条只报进度：两颗按钮一起灰下去（不能一边删一边改名单） */
  const bulkBusy = bulkAt !== null
  /* 对比的列序跟勾选先后走（先勾的在左），不按表格行序重排 */
  const selectedCompareRows = selectedKeys
    .map((k) => selectedRows.find((r) => r.rowKey === k))
    .filter((r): r is PresetTableRow => r !== undefined)
  const selectedComparePaths = selectedCompareRows
    .map((r) => comparePathOf(r))
    .filter((p): p is string => p !== undefined)
  const compareSelectionOk =
    selectedComparePaths.length === selectedRows.length &&
    selectedComparePaths.length >= 2 &&
    selectedComparePaths.length <= 3
  const compareSelectionWhy =
    selectedRows.length < 2
      ? tr('presets.cmp.needTwo')
      : selectedRows.length > 3
        ? tr('presets.cmp.maxPicked')
        : selectedComparePaths.length !== selectedRows.length
          ? tr('presets.page.select.compareWhy')
          : undefined
  const selectHint =
    selectPurpose === 'compare'
      ? (compareSelectionWhy ?? tr('presets.page.select.compareHint'))
      : tr('presets.page.select.hint')
  /*
   * ★ 这一条**没有「全选 / 取消全选」按钮**（作者 2026-10-29：「没必要」）：
   *   表头那颗复选框本来就是这两件事（空 → 全选、满 → 全不选、半选 → 补满），
   *   同一格再摆两颗字就是同一件事说三遍。
   */
  const selectBar = selecting ? (
    <div className={s.selectBar} role="status">
      <span className={s.selectCount}>
        {bulkAt === null
          ? tr('presets.page.select.count', { count: selectedRows.length })
          : tr('presets.page.select.busy', { index: bulkAt.index, total: bulkAt.total })}
      </span>
      <span className={s.selectHint}>{selectHint}</span>
      <span className={s.selectActs}>
        {/* 选了 2~3 份本地可读 MKP 预设就能对比；跨机型也允许 */}
        {page.kind === 'mkp' && page.scope === 'local' && (
          <button
            type="button"
            className={s.noteAction}
            disabled={bulkBusy || !compareSelectionOk}
            data-tip={compareSelectionWhy}
            data-debug-id="presets.page.select.compare"
            onClick={() => {
              if (!compareSelectionOk) return
              exitSelect()
              openCompareWith(selectedComparePaths)
            }}
          >
            {tr('presets.page.select.compare')}
          </button>
        )}
        {/* 备份复用设置页那个框（整库+三开关）——从多选进来只是省得再去设置页找 */}
        <button
          type="button"
          className={s.noteAction}
          disabled={bulkBusy || selectedRows.length === 0}
          onClick={() => setBackupOpen(true)}
        >
          {tr('presets.page.select.backup')}
        </button>
        {/*
         * 移入回收站走**与单份同一条删除管道**（可恢复，不是永久删除）——
         * `removeAsk` 现在是一份名单，问句与代价在两处必须长得一样。
         */}
        <button
          type="button"
          className={s.noteAction}
          disabled={bulkBusy || selectedRows.length === 0}
          onClick={() => setRemoveAsk(selectedRows)}
        >
          {tr('presets.page.select.remove')}
        </button>
        <button type="button" className={s.noteAction} disabled={bulkBusy} onClick={exitSelect}>
          {tr('presets.page.select.exit')}
        </button>
      </span>
    </div>
  ) : null

  /* 关联云端预设的候选：本页两张表里出现过的目录资产键（去重）；下拉可选、也能手填 */
  const rebindAssetKeys = [
    ...new Set(
      [...page.cloud.rows, ...page.local.rows]
        .map((r) => r.sourceAssetKey)
        .filter((k): k is string => k !== null && k !== undefined && k !== ''),
    ),
  ].sort()
  const rebindOptions = rebindAssetKeys.map((key) => ({ value: key, title: key }))
  /*
   * 「自动」要填的那一格：取这份预设的**直接父级**（`originPath` 指向的母本行）
   * 现在对应的云端预设键。只认直接父级，不向上找祖父级；父级不在表里 / 没有资产键
   * 就没有可自动填的（按钮禁用，不猜）。
   */
  const rebindAutoKey = (() => {
    const row = rebindAsk?.row
    if (row === null || row === undefined) return null
    const origin = row.scope === 'local' ? (row.originPath ?? null) : null
    if (origin === null || origin === '') return null
    const parent = page.local.rows.find((r) => r.path === origin)
    const key = parent?.sourceAssetKey ?? null
    return key !== null && key !== '' ? key : null
  })()

  return (
    <div ref={mountPage} className={s.page} data-density={density}>
      <FieldLayer>
        {/*
         * 工具栏区（G07-1 收编）—— **两档同构**（2026-10-10）：
         *
         *   共用     第一排：类型分段 位置分段(右) 搜索
         *   MKP     第二排：pill + 计数台账（台账顶到右线）
         *   切片器   第二排：pill（喷嘴×层高 | 机型）+ 计数台账 —— 与 MKP 同一条骨架
         *
         * 两颗 pill 是同一个皮肤（`PresetStatusPill.module.css`），差别只在左拍：
         *   MKP     「● 已应用 文件名 · 机型」 信息，点击 = 定位（清筛选 + 闪行）
         *   切片器  「▽ 喷嘴 0.2 · 层高 0.12」  筛选，点击 = 展开两组（喷嘴 / 层高）的弹层
         * 两档的**右拍都是同一个机型筛选**（`PresetMachineFilter`）—— 机型从此只住这一处。
         *
         * 切片器原先那三颗常驻下拉（机型 / 喷嘴 / 层高）2026-10-10 退役（作者：
         * 「它 3 个筛选感觉很讨厌，特别讨厌」）—— 收进那颗 pill 的左拍里。
         *
         * **一个控件都不藏进「更多」**：藏起来等于让人猜。
         * 换行不靠窗宽碰运气：.tbBreak（flex-basis 100% 的零高断行）把每一排
         * 钉在自己的排上，窄窗只是让第一排自己折。
         */}
        <div className={s.toolbar}>
          <PresetScopeBar
            kind={page.kind}
            scope={page.scope}
            onKind={setKind}
            onScope={setScope}
          >
            {/* 两档共用一颗刷新：同时重扫本地盘并重新检查云端目录（见 `refreshAll`） */}
            {refreshNode}
            {/* 历史预设版本收进右键菜单，不占工具栏：它不是日常动作，只给知道入口的人用 */}

          </PresetScopeBar>

          {page.kind === 'mkp' ? (
            <>
              {searchNode}
              <span className={s.tbBreak} aria-hidden />
              {/*
               * 第二排（`.tbRow`：**不折行**的一行）—— 左 pill、右计数台账。
               *
               * 「参数对比」那颗常驻按钮 2026-10-10 退役（作者：「参数对比几个字，
               * 我们去掉了……答案是右键选择一个，然后再选择另外一个，就去对比」）：
               * 入口搬进右键菜单（`compareEntry`），这一排只剩 pill 与台账；
               * 空间不够时先收 pill 的左拍（文件名省略号），台账永远在这一行。
               */}
              <span className={s.tbRow}>
                <PresetStatusPill
                  applied={page.applied}
                  appliedFileName={page.appliedFileName}
                  appliedMachineText={page.appliedMachineText}
                  onLocate={locateApplied}
                  machines={data.machines}
                  machineId={data.machineId}
                  machineCounts={
                    page.scope === 'local'
                      ? page.filterCounts.machine
                      : Object.fromEntries(
                          data.tree.machines.map((node) => [node.machine.id, node.fileCount]),
                        )
                  }
                  onPick={pickMachine}
                  source={
                    page.scope === 'local'
                      ? {
                          current: page.currentSource,
                          sources: page.sources,
                          currentCount: page.filterCounts.source.current,
                          allCount: page.filterCounts.source.all,
                          unfiledCount: page.unfiledCount,
                          value: page.sourceFilter,
                          onPick: page.setSourceFilter,
                        }
                      : undefined
                  }
                />
                {metaNode}
              </span>
            </>
          ) : (
            <>
              {searchNode}
              <span className={s.tbBreak} aria-hidden />

              {/*
               * 切片器的筛选（2026-10-10 作者裁决：「我希望做成 MKP 那样的」）——
               * **一颗 pill**，与 MKP 那颗同一套皮肤：左拍「喷嘴 × 层高」、一条竖线、
               * 右拍机型筛选。
               *
               * 原先这一排是三颗常驻下拉（机型 / 喷嘴 / 层高；作者：「它 3 个筛选
               * 感觉很讨厌，特别讨厌」）：常驻控件从三颗降到一颗，第二排的构图也就
               * 跟 MKP 对齐了（左一颗胶囊、右边顶到右线的计数台账）。
               *
               * 左拍点开是**两组的弹层**（喷嘴一行、层高一行，值用胶囊平铺）——
               * 作者要的「点开了之后它同时就显示喷嘴和层高」。
               * ★ 层高那一行画的是**全集**（`allLayers`），当前喷嘴没有的档位
               *   **灰着、点不动、不消失**（作者 2026-10-10：「别的变成那种灰色不让
               *   点击的」）；谁能点由数据层的 `layerOptions` 说了算，这里只把
               *   两份集合传进去。
               */}
              <span className={s.tbRow}>
                <PresetSlicerPill
                  machines={data.machines}
                  machineId={data.machineId}
                  onPickMachine={pickMachine}
                  nozzles={page.slicerFilters.nozzles}
                  nozzle={page.slicerFilters.nozzle}
                  onPickNozzle={page.slicerFilters.setNozzle}
                  layers={page.slicerFilters.allLayers}
                  layerOptions={page.slicerFilters.layerOptions}
                  layer={page.slicerFilters.layer}
                  onPickLayer={page.slicerFilters.setLayer}
                />
                {metaNode}
              </span>
            </>
          )}

        </div>

        <div className={s.main}>
          {page.unsupported ? (
            /*
             * 机型级「暂不支持」：这台机型下**所有版本**后端都没配资源（实测只有 A2L）。
             * 两张表都不画、一个下载按钮都没有 —— 没配的东西无从下载。
             * 灰色中性，不是错误色：它和网络失败、和「0 个文件」都要长得不一样，
             * 所以这里写的是后端给的 missing[] 原文。
             */
            <div className={s.noneHold}>
              <div className={s.none}>
                <p className={s.noneHead}>
                  <span className={s.noneBadge}>
                    ● {tr(STATUS_TEXT.unavailable)}
                  </span>
                  {tr(UNSUPPORTED_TEXT)}
                </p>
                <ul className={s.noneList}>
                  {page.missing.map((m) => (
                    <li key={m} className={s.noneItem}>
                      {m}
                    </li>
                  ))}
                </ul>
                <p className={s.noneFoot}>
                  {tr('presets.page.unsupported.detail', {
                    machine: data.machine?.display ?? data.machineId,
                    count: data.machine?.versions.length ?? 0,
                  })}
                </p>
              </div>
            </div>
          ) : (
            <>
              {/*
               * 表格上方**什么都不放**（作者 2026-10-10）：批量行 / 需升级 / 操作结果
               * 三条横幅全搬去页脚那一格（见 `footBanner`）—— 出现在这里会把列表
               * 往下推，而列表的高度应当从头到尾不动。
               */}
              <PresetTable
                scope={page.scope}
                kind={page.kind}
                rows={table.rows}
                total={table.total}
                sourceElsewhere={
                  page.sourceFilter === 'current' ? page.hiddenSourceCount : 0
                }
                query={page.query}
                /* 整页三态在上面就拦住了，这里传的永远是 null —— 组件不假设调用方一定先拦 */
                failure={data.error}
                triggerProps={menu.triggerProps}
                activeKey={menu.target?.rowKey ?? null}
                expandedKey={expandedKey}
                /* 点同一行收起、点别行换行 —— 与参数页同一条规则 */
                onToggleExpand={(rowKey) => {
                  /* 他自己点了行 —— 定位之前记下的那张卡就不算数了 */
                  setKeepOpenPath(null)
                  setExpandedKey((k) => (k === rowKey ? null : rowKey))
                }}
                /* 行首图钉与右键「置顶」同一个出口 —— 提示条、落库都在 `togglePin` 里 */
                onPin={togglePin}
                /*
                 * 操作列常驻：本地表那一颗按钮的字随类型变（应用 / 复制），云端表是下载。
                 * 右键菜单**照旧全在**，操作列只是把最常用的那一个摆到明面上。
                 */
                isBusy={isBusy}
                /* 表头排序（2026-10-16）：状态在 `page` 里（落会话），表这边只把点击交出去 */
                sort={page.sort}
                onSort={page.toggleSort}
                archiveCountOf={archiveCountOf}
                onOpenArchive={openArchive}
                onOpenLocal={openLocal}
                onView={openDelivered}
                /* 「在文件夹中打开」= 右键菜单那颗（详情卡「文件位置」那一行右侧同一动作） */
                onReveal={runReveal}
                /*
                 * 展开详情「快捷操作」那颗「修改参数」（2026-10-20）——
                 * 与右键菜单里那一项同一个动作、同一个词（`PARAMS_TEXT`）。
                 */
                onParams={(tableRow, locateUnsaved) => openParams(tableRow, false, locateUnsaved)}
                usage={usage}
                onLive={runLive}
                /* MKP 本地行唯一的按钮（2026-10-09）：这一档只有你自己那份本地文件 */
                onUse={runUse}
                onDownload={download}
                onDownloadCompatible={downloadCompatible}
                onOpenHistory={openHistory}
                /*
                 * 本地行那颗「更新」（2026-10-20）：「有新版」时出现 —— 点了就地更新，
                 * 不用切到云端表（作者：「就不用跳转到云端那边去更新」）。
                 */
                onUpdateLocal={(localRow) => {
                  void runUpdateLocal(localRow)
                }}
                /* 来源格「云端 · 分支」/「本地 · 母本」的定位落点 */
                onLocate={locateRow}
                locateLink={locateLink}
                /* 备注（副标题覆盖账）与归属（复制出来的那份标机型 / 版本） */
                machines={data.machines}
                remarks={data.remarks}
                onSetRemark={runSetRemark}
                onSetAttribution={runSetAttribution}
                clientRangeText={data.delivery.clientRangeText}
                clientPreviewRangeText={data.delivery.clientPreviewRangeText}
                /*
                 * 设置页那一格「复制出来的也跟着云端更新」（2026-10-20，出厂关）：
                 * 关着时复制 / 导入出来的那几份**不挂「有新版」** —— 它们跟云端没关系。
                 * 这一格由 `usePresetPrefs` 读（后端唯一出口），表那边只照着画。
                 */
                copiesFollow={copiesFollowCloud}
                /*
                 * **通用多选**（备份 / 移入回收站共用）：给了这一格表就长出复选框那一列，
                 * 点行或按住拖行都变勾选。判据只有 `removeWhyNotOf` 一处。
                 */
                selection={
                  selecting
                    ? {
                        keys: new Set(selectedKeys),
                        whyNot: (r) => removeWhyNotOf(tr, r),
                        onToggle: toggleSelect,
                        onPaint: paintSelect,
                        onAll: () => selectAll(table.rows),
                        onNone: () => setSelectedKeys([]),
                      }
                    : undefined
                }
              />
            </>
          )}

          {/* 详情不是模态框 —— 点行展开下方的内容（右键菜单里那个重复项 2026-10-10 已删） */}

          {/*
           * **只读正文抽屉**：两边共用这一个外壳。
           *
           * 挂在 `.main` 里（与参数页同一条规矩）：遮罩只盖内容区，底栏与窗口右下的
           * resize 手柄还点得到。
           *
           *   云端那一侧（`archive`）列出旧版本、挑一份看；**删除 / 恢复 / 用这份旧版本都没有**
           *   本地文件（`local`）  就一份，打开直接读；**改它 / 另存 / 保存都没有**（下一层的事）
           *
           * 两边的共同点：**只读**，读不出来照实说。
           */}
          <Modal
            open={viewer !== null}
            size="lg"
            /* 遮罩铺满"标题栏以下整块"（见 `pageEl` 的注释）：挂到页面根那一层 */
            host={pageEl}
            title={tr(
              viewer?.kind === 'local'
                ? LOCAL_DRAWER.title
                : viewer?.kind === 'delivered'
                  ? ARCHIVE_DRAWER.bodyTitle
                  : ARCHIVE_DRAWER.title,
            )}
            subtitle={
              viewer === null
                ? undefined
                : viewer.kind === 'local'
                  ? tr('presets.page.viewer.localSubtitle', { name: viewer.fileName })
                  : viewer.kind === 'delivered'
                    ? viewer.fileName
                    : tr('presets.page.viewer.archiveSubtitle', { name: viewer.fileName, count: viewer.rows.length })
            }
            onClose={() => {
              setViewer(null)
              setBody(null)
              setConfirmingArchive(null)
              setConfirmingRestore(null)
            }}
          >
            {viewer !== null && (
              <div className={s.arch}>
                    {viewer.kind === 'archive' && (
                      <ul className={s.archList}>
                        {viewer.rows.map((a) => (
                          <li key={a.path} className={s.archItem}>
                            <div className={s.archLine}>
                              <span className={s.archName}>
                                {a.fileName}
                              </span>
                              <span className={s.archMeta}>{sizeTextOf(a.size)}</span>
                            </div>
                            {/*
                             * 两个时间**各是各，永不互相顶替**（2026-10-06 事件时间模型）：
                             * 云端发布 = 这一版发布时的时刻（跟着这一版字节走；早于版本记忆
                             * 的照实「未知」，不拿"现在"顶）；替换时间 = 它被换下来那一刻
                             * （替换事件）。以前只有一个 mtime 顶在唯一时间位上，用户看到的
                             * 就是"我动它的时刻" —— 那正是「旧版本的时间居然是现在」的根子。
                             */}
                            {/*
                             * 第二行：机型 · 云端发布 … · 替换时间 …（一条最多两行）。
                             *
                             * 两个时间**各是各，永不互相顶替**（2026-10-06 事件时间模型）：
                             * 云端发布 = 这一版发布时的时刻；替换时间 = 它被换下来那一刻。
                             * 以前只有一个 mtime 顶在唯一时间位上，用户看到的就是"我动它的时刻"。
                             */}
                            <p className={s.archWho}>
                              {a.machineId === null ? null : (
                                <>
                                  {a.versionId === null
                                    ? a.machineId
                                    : `${a.machineId} · ${a.versionId}`}
                                  <i className={s.archDot} aria-hidden>
                                    ·
                                  </i>
                                </>
                              )}
                              {`${tr(ARCHIVE_TIME.published)} ${
                                a.publishedAt === null
                                  ? tr(ARCHIVE_TIME.publishedUnknown)
                                  : (longStatText(a.publishedAt) ??
                                    tr(ARCHIVE_TIME.publishedUnknown))
                              }`}
                              <i className={s.archDot} aria-hidden>
                                ·
                              </i>
                              {`${tr(ARCHIVE_TIME.replaced)} ${
                                a.replacedUnix === null
                                  ? tr(ARCHIVE_TIME.replacedUnknown)
                                  : (longStatText(
                                      new Date(a.replacedUnix * 1000).toISOString(),
                                    ) ?? tr(ARCHIVE_TIME.replacedUnknown))
                              }`}
                            </p>
                            {/*
                             * 删除（2026-10-06 一切皆可删）：**两段式确认** —— 第一下变成
                             * 「确认删除」，再点一下才真删。代价写在提示条上：云端只有最新版，
                             * 这一版删了就找不回。版本链与事件账不受影响（历史事实）。
                             */}
                            <div className={s.archBtns}>
                              <button
                                type="button"
                                className={s.archBtn}
                                onClick={() => {
                                  setConfirmingArchive(null)
                                  setConfirmingRestore(null)
                                  setPreviewTab('old')
                                  readBody(a.path, 'archive')
                                }}
                              >
                                {tr(ARCHIVE_DRAWER.open)}
                              </button>
                              {/* 用回这一版：两段式（换掉的是本机正在用的那一版） */}
                              <button
                                type="button"
                                className={
                                  confirmingRestore === a.path
                                    ? `${s.archBtn} ${s.archBtnAsk}`
                                    : s.archBtn
                                }
                                onClick={() => {
                                  setConfirmingArchive(null)
                                  if (confirmingRestore === a.path) runRestoreArchived(a)
                                  else setConfirmingRestore(a.path)
                                }}
                              >
                                {confirmingRestore === a.path
                                  ? tr(ARCHIVE_DRAWER.restoreAsk)
                                  : tr(ARCHIVE_DRAWER.restore)}
                              </button>
                              <button
                                type="button"
                                className={
                                  confirmingArchive === a.path
                                    ? `${s.archBtn} ${s.archBtnDanger}`
                                    : s.archBtn
                                }
                               
                                onClick={() =>
                                  confirmingArchive === a.path
                                    ? runRemoveArchived(a)
                                    : setConfirmingArchive(a.path)
                                }
                              >
                                {confirmingArchive === a.path
                                  ? tr('presets.page.removeAsk.confirm')
                                  : tr('presets.page.menu.remove')}
                              </button>
                            </div>
                          </li>
                        ))}
                      </ul>
                    )}

                {body !== null && (
                  <div className={s.archBody}>
                    {/* 归档那一条有三档：这一版 / 正在用的 / 对比（都只读） */}
                    {viewer.kind === 'archive' && (
                      <div className={s.archTabs}>
                        {(['old', 'current', 'diff'] as const).map((tab) => (
                          <button
                            key={tab}
                            type="button"
                            className={
                              previewTab === tab ? `${s.archTab} ${s.archTabOn}` : s.archTab
                            }
                            onClick={() => {
                              setPreviewTab(tab)
                              if (tab !== 'old') readCurrentBody(viewer.fileName)
                            }}
                          >
                            {tr(
                              tab === 'old'
                                ? ARCHIVE_DRAWER.tabOld
                                : tab === 'current'
                                  ? ARCHIVE_DRAWER.tabCurrent
                                  : ARCHIVE_DRAWER.tabDiff,
                            )}
                          </button>
                        ))}
                      </div>
                    )}
                    <p className={s.archBodyHead}>
                      {viewer.kind === 'archive' && previewTab === 'diff'
                        ? `${tr(ARCHIVE_DRAWER.tabOld)} ⇄ ${tr(ARCHIVE_DRAWER.tabCurrent)}`
                        : viewer.kind === 'archive' && previewTab === 'current'
                          ? tr(ARCHIVE_DRAWER.tabCurrent)
                          : `${tr(ARCHIVE_DRAWER.bodyTitle)} · ${body.path}`}
                    </p>
                    {(() => {
                      /* 对比与「正在用的」两档只在归档那一条存在；本地副本就走原来的正文 */
                      const readOnlyOld = viewer.kind !== 'archive' || previewTab === 'old'
                      if (readOnlyOld) {
                        return body.loading ? (
                          <p className={s.archNote}>
                            {tr(
                              viewer.kind === 'local' ? LOCAL_DRAWER.reading : ARCHIVE_DRAWER.reading,
                            )}
                          </p>
                        ) : body.error !== null ? (
                          /* 读不出来就照实说：不许显示一段空正文假装它是空的 */
                          <p className={s.archErr}>
                            {tr('presets.page.viewer.readFailed', { detail: body.error })}
                          </p>
                        ) : (
                          <pre className={s.archPre}>{body.text}</pre>
                        )
                      }
                      const cur = currentBody
                      if (body.loading || cur === null || cur.loading) {
                        return <p className={s.archNote}>{tr(ARCHIVE_DRAWER.reading)}</p>
                      }
                      if (cur.error !== null) {
                        return (
                          <p className={s.archErr}>
                            {tr('presets.page.viewer.currentFailed', { detail: cur.error })}
                          </p>
                        )
                      }
                      if (previewTab === 'current') {
                        return <pre className={s.archPre}>{cur.text}</pre>
                      }
                      /* 对比：左 = 归档这一版，右 = 正在用的那一版 */
                      if (body.text === null || cur.text === null) return null
                      const rows = lineDiff(body.text, cur.text)
                      const sum = diffSummary(rows)
                      if (sum.changed + sum.added + sum.removed === 0) {
                        return <p className={s.archNote}>{tr('presets.page.viewer.diffSame')}</p>
                      }
                      return (
                        <div className={s.archDiff}>
                          {rows.map((r, i) => (
                            <div key={i} className={s.archDiffRow} data-kind={r.kind}>
                              <span className={s.archDiffNo}>{r.rightNo ?? r.leftNo ?? ''}</span>
                              <span className={s.archDiffSign}>
                                {r.kind === 'add'
                                  ? '+'
                                  : r.kind === 'del'
                                    ? '−'
                                    : r.kind === 'change'
                                      ? '~'
                                      : ' '}
                              </span>
                              <span>{r.right ?? r.left}</span>
                            </div>
                          ))}
                        </div>
                      )
                    })()}
                  </div>
                )}

                {/* 「看正文」那一档只是正文本身，没有生命周期要交代 */}
                {viewer.kind !== 'delivered' && (
                  <p className={s.archNote}>
                    {tr(viewer.kind === 'local' ? LOCAL_DRAWER.note : ARCHIVE_WHY)}
                  </p>
                )}
              </div>
            )}
          </Modal>

          {/*
           * **参数对比台**（2026-10-08）：一个独立常驻工具，只在**用户自己的本地预设**
           * 之间比。挂在 `.main` 里（与抽屉同一条规矩）：遮罩只盖内容区。
           * **云端那份（隐藏 baseline）不进这张台子** —— 它是系统内部的东西，不是给用户比的。
           *
           * 入口是右键两下（见 `compareEntry`）：`preselect` 把选中的那两份带进来。
           */}
          <HistorySnapshotsModal
            open={historyOpen}
            host={pageEl}
            releases={data.delivery.assetReleases}
            presets={data.delivery.presets}
            onClose={() => setHistoryOpen(false)}
            onFetch={(fileName, releaseVersion) => data.fetchCloud(fileName, false, releaseVersion)}
            onSnapshotChange={() => void data.refreshCatalog().catch(() => {})}
            downloadedByFile={downloadedByFile}
            assetResolutions={data.delivery.assetResolutions}
            clientVersion={appVersion}
          />

          <PresetTransactionsModal
            open={historyTarget !== null}
            host={pageEl}
            fileName={historyTarget?.fileName ?? ''}
            identityId={historyTarget?.identityId ?? null}
            path={historyTarget?.path ?? null}
            generatedText={historyTarget?.generatedText ?? null}
            onLocate={locateHistorySource}
            onClose={() => setHistoryTarget(null)}
          />

          <BackupModal open={backupOpen} host={pageEl} onClose={() => setBackupOpen(false)} />

          <ReplaceLegacyModal
            open={replaceAsk !== null}
            fileName={replaceAsk?.fileName ?? ''}
            oldModified={replaceAsk?.oldModified ?? false}
            reasons={replaceAsk?.reasons ?? []}
            busy={replaceBusy}
            result={replaceResult}
            error={replaceError}
            host={pageEl}
            onCancel={() => {
              if (replaceBusy) return
              setReplaceAsk(null)
              setReplaceError(null)
            }}
            onConfirm={confirmReplaceLegacy}
            onCompare={openCompareAfterReplace}
            onDone={() => {
              setReplaceAsk(null)
              setReplaceResult(null)
              setReplaceError(null)
            }}
          />

          <Modal
            open={rebindAsk !== null}
            size="md"
            autoHeightBody
            host={pageEl}
            title={tr('presets.rebind.title')}
            subtitle={rebindAsk?.row.fileName}
            footer={
              <>
                <button
                  type="button"
                  className={s.editGhost}
                  disabled={rebindAsk?.busy === true}
                  onClick={() => setRebindAsk(null)}
                >
                  {tr('presets.rebind.cancel')}
                </button>
                <button
                  type="button"
                  className={s.editPrimary}
                  disabled={rebindAsk?.busy === true}
                  onClick={confirmRebind}
                >
                  {tr('presets.rebind.confirm')}
                </button>
              </>
            }
            onClose={() => {
              if (rebindAsk?.busy === true) return
              setRebindAsk(null)
            }}
          >
            {rebindAsk !== null && (
              <div className={s.rebindForm}>
                  <p className={s.editNote}>{tr('presets.rebind.desc')}</p>

                <div className={s.rebindVersions}>
                  <span className={s.rebindVersionLabel}>
                    {tr('presets.rebind.versionCurrent')}
                  </span>
                  <span className={s.rebindVersionValue}>
                    {rebindAsk.row.releaseVersion ?? '—'}
                  </span>
                  <span className={s.rebindVersionLabel}>
                    {tr('presets.rebind.versionCloud')}
                  </span>
                  <span className={s.rebindVersionValue} data-cloud="true">
                    {rebindAsk.row.currentReleaseVersion ?? '—'}
                  </span>
                </div>

                <p className={s.rebindFieldLabel}>{tr('presets.rebind.label')}</p>
                <div className={s.rebindField}>
                  <ComboField
                    value={rebindAsk.value}
                    onValue={(v) =>
                      setRebindAsk((cur) => (cur === null ? cur : { ...cur, value: v, error: null }))
                    }
                    options={rebindOptions}
                    placeholder={tr('presets.rebind.placeholder')}
                    ariaLabel={tr('presets.rebind.label')}
                    onEnter={confirmRebind}
                  />
                  <button
                    type="button"
                    className={s.rebindAuto}
                    disabled={rebindAutoKey === null || rebindAsk.busy}
                    onClick={() => {
                      if (rebindAutoKey === null) return
                      setRebindAsk((cur) =>
                        cur === null ? cur : { ...cur, value: rebindAutoKey, error: null },
                      )
                    }}
                  >
                    {tr('presets.rebind.auto')}
                  </button>
                </div>

                <p className={s.rebindHint}>{tr('presets.rebind.keepIndependent')}</p>

                {rebindAsk.error !== null && (
                  <div className={s.rebindError}>
                    <p className={s.rebindErrorTitle}>{tr('presets.rebind.failedTitle')}</p>
                    <p className={s.rebindErrorDetail}>{rebindAsk.error}</p>
                  </div>
                )}
              </div>
            )}
          </Modal>

          <CompareModal
            open={compareOpen}
            density={density}
            files={compareLiveFiles ?? compareFiles}
            recovery={compareRecovery}
            deleted={compareDeleted}
            preselect={comparePreselect}
            host={pageEl}
            onClose={() => {
              if (devCompare.on) devCompare.close()
              setCompareOpen(false)
            }}
            onSaved={(text) => setNote({ text, bad: false })}
          />

          {/*
           * **放入情况**（2026-11-10）：这份预设散在哪几个账号目录里、哪几处还没有。
           * 框自己现读（读的是盘），放入 / 打开文件夹都走本页那两个已经存在的动作。
           */}
          <PlacementsModal
            open={placements !== null}
            fileName={placements?.fileName ?? ''}
            host={pageEl}
            onClose={() => setPlacements(null)}
            onPlaced={() => void data.refreshSlicerCopied()}
            load={loadPlacements}
            put={data.copy}
            reveal={data.revealSlicer}
          />

          {/*
           * **编辑器**（「编辑文件」那条链）。初稿 = **盘上那份文件的字节**，
           * 编辑期间只动正文草稿 —— 所以这里没有"保存到云端"这种动作：
           * 只有「放弃并退出」与「保存（写回我这份）」。参数页那份未保存的改动**不进来**
           * （2026-10-10 作者：「没有点保存的时候千万不要保存进来」，两条草稿分开存）。
           *
           * ★ 2026-10-16 两态（作者：「点进去之后，它一开始只是显示……」）：
           *   打开 = **只读**（着色正文 + 右下「进入编辑模式」），点进编辑模式才有
           *   撤销 / 重做 / 放弃并退出 / 保存。原来那颗「放弃」退休 ——
           *   那一颗**什么都不丢**：草稿在盘上，下次进来接着改。
           *
           * 2026-10-08 资源库改判起，编辑的对象只有**「我的预设」**（交付预设那一份是模板），
           * 所以这里只有一套说法：保存 = 写回它自己。
           * 关掉（Esc / ×）= **只关，不丢**（同上：草稿在盘上）。
           */}
          {/*
           * **撞名那一格**（a04）：云端那份要落下来、而本机已经有一份同名的了 ——
           * 问用户"要不要导入"。同意就自动改名（`A1-fast-2.toml`），两份都留着；
           * 原来那份一个字节不动。不覆盖、也不静默丢掉（与资源管理器"保留两者"同一条路子）。
           */}
          <Modal
            open={takenAsk !== null}
            size="sm"
            host={pageEl}
            title={tr(IMPORT_TAKEN_TEXT.title)}
            subtitle={takenAsk?.fileName}
            footer={
              <>
                <button type="button" className={s.editGhost} onClick={() => setTakenAsk(null)}>
                  {tr('presets.page.taken.cancel')}
                </button>
                <button
                  type="button"
                  className={s.editPrimary}
                  disabled={takenAsk?.busy === true}
                  onClick={confirmTakenImport}
                >
                  {tr(IMPORT_TAKEN_TEXT.commit)}
                </button>
              </>
            }
            onClose={() => setTakenAsk(null)}
          >
            {takenAsk !== null && (
              <div className={s.edit}>
                <p className={s.editNote}>
                  {tr(IMPORT_TAKEN_TEXT.note, { name: takenAsk.fileName, suggested: takenAsk.suggestedName })}
                </p>
              </div>
            )}
          </Modal>

          {/*
           * **删除确认**（2026-10-20 从右键菜单里搬出来）：居中、遮罩铺满内容区，
           * 与「撞名导入」同一个框。原来那一层贴在鼠标落点上、还"点外面不关"，
           * 于是它压着右键菜单的位置 —— 作者：「点不出右键菜单了」。
           * 代价（真删 / 可重下）原样从 `removeConfirmDetail` 来，话术没改。
           */}
          <Modal
            open={removeAsk !== null}
            size="sm"
            host={pageEl}
            title={
              removeAsk === null
                ? tr('presets.page.removeAsk.title')
                : removeAsk.length === 1
                  ? tr('presets.page.removeAsk.titleNamed', { name: removeAsk[0].fileName })
                  : tr('presets.page.removeAsk.titleMany', { count: removeAsk.length })
            }
            footer={
              <>
                <button
                  type="button"
                  className={s.editGhost}
                  onClick={() => {
                    setRemoveAsk(null)
                    setAlsoSlicer(false)
                    setRemoveSlicerAny(null)
                    removeAskFileRef.current = null
                  }}
                >
                  {tr('presets.page.removeAsk.cancel')}
                </button>
                <button type="button" className={s.editDanger} onClick={confirmRemove}>
                  {removeAsk !== null && removeAsk.length > 1
                    ? tr('presets.page.removeAsk.confirmMany', { count: removeAsk.length })
                    : tr('presets.page.removeAsk.confirm')}
                </button>
              </>
            }
            onClose={() => {
              setRemoveAsk(null)
              setAlsoSlicer(false)
              setRemoveSlicerAny(null)
              removeAskFileRef.current = null
            }}
          >
            {/* 一份 = 原来那一条代价；多份 = 按来源分开数（见 `removeManyDetail`） */}
            {removeAsk !== null &&
              (removeAsk.length === 1 ? (
                <>
                  <p className={s.editNote}>{removeConfirmDetail(removeAsk[0])}</p>
                  {/*
                   * **「同时删掉切片器目录里那份」**（2026-11-10 作者要的那个勾）。
                   * 云端删不了（发布目录只读、BBS 账号里的云端也不归本程序删），
                   * 所以这里能勾的就是本机盘上那一份 —— 那句话在下面的小字里写明。
                   * 判据是**盘上任一处有**（见 `askRemove`），不是状态列那个"每一处都有"。
                   */}
                  {removeSlicerAny !== null &&
                    removeSlicerAny.fileName === removeAsk[0].fileName &&
                    removeSlicerAny.any && (
                    <div className={s.removeOpt}>
                      <Switch
                        checked={alsoSlicerOn}
                        onChange={setAlsoSlicer}
                        ariaLabel={tr('presets.page.removeAsk.alsoSlicer')}
                      />
                      <span className={s.removeOptText}>
                        <span>{tr('presets.page.removeAsk.alsoSlicer')}</span>
                        <span className={s.removeOptNote}>
                          {tr('presets.page.removeAsk.alsoSlicerNote')}
                        </span>
                      </span>
                    </div>
                  )}
                </>
              ) : (
                <div className={s.editNoteLines}>
                  {removeManyDetail(removeAsk).map((line) => (
                    <p key={line} className={s.editNote}>
                      {line}
                    </p>
                  ))}
                </div>
              ))}
          </Modal>

          <Modal
            open={editing !== null}
            /* 整块工作区那一档：正文要撑满，正文区自己管滚（`bodyFill` 不套外层滚动容器） */
            size="xl"
            bodyFill
            host={pageEl}
            title={tr(EDIT_TEXT.title)}
            /* 副标题只写**文件名**（2026-10-10 作者：「不要显示那个路径」）—— 与「修改参数」同一条 */
            subtitle={editing === null ? undefined : editing.fileName}
            /*
             * 底栏（2026-10-16 两态，与参数对比 / 修改参数弹窗同一套框架）：
             *
             *   只读态   右下「进入编辑模式」（打开先只是显示 —— 图二那颗的位置）
             *   编辑态   撤销 / 重做 / 放弃并退出 / 保存
             *
             * 左边仍只在**出错**时说话 —— 那两句过程说明（"改动自动存草稿"等）
             * 2026-10-10 第三轮就撤了（"草稿""盘上"是内部的词，用户不需要被通知）；
             * 留下的只有**异常**：临时文件没写进去时必须看得见。
             */
            footer={
              editing !== null && (
                <div className={s.editorFoot}>
                  {/*
                   * 与默认值的对比：**常态显示的一颗小按钮**（作者 2026-10-21：
                   * 「他这个对比的话，我不希望是在这下面这样子对比啊，我希望像那个 IDE
                   * 那些软件一样，就这种红的绿的这种对比」）——点开是左右并排的红绿 diff。
                   */}
                  <button
                    type="button"
                    className={s.editDiffBtn}
                    disabled={originText === null}
                    data-tip={
                      originText === null
                        ? tr('presets.page.editor.diffNoOrigin')
                        : tr('presets.page.editor.diffHint')
                    }
                    onClick={() => setDiffOpen(true)}
                  >
                    {tr('presets.page.editor.diffTitle')}
                  </button>
                  <p className={s.editHint}>
                    {tr('presets.page.editor.hint', { wrapKey: WRAP_KEY })}
                  </p>

                  {editing.draftError !== null && (
                    <span className={s.editorStateBad}>{say(editing.draftError)}</span>
                  )}
                  <span className={s.editorActs}>
                    {editMode ? (
                      <>
                        <button
                          type="button"
                          className={s.iconBtn}
                          disabled={undoStack.length === 0}
                          data-tip={tr('presets.page.editor.undoTitle')}
                          aria-label={tr('presets.page.editor.undoAria')}
                          onClick={undoEdit}
                        >
                          <Icon name="undo" size={15} />
                        </button>
                        <button
                          type="button"
                          className={s.iconBtn}
                          disabled={redoStack.length === 0}
                          data-tip={tr('presets.page.editor.redoTitle')}
                          aria-label={tr('presets.page.editor.redoAria')}
                          onClick={redoEdit}
                        >
                          <Icon name="redo" size={15} />
                        </button>
                        <button
                          type="button"
                          className={s.textBtn}
                          /* 词与说明都取自 `EDIT_TEXT`（三个模态框同一句话，见那一份的长注释） */
                          data-tip={tr(EDIT_TEXT.exitTitle)}
                          onClick={exitEdit}
                        >
                          {tr(EDIT_TEXT.exitMode)}
                        </button>
                        {/* 红条没清掉就不给存（2026-10-21 作者：「甚至都不应该让用户可以保存」） */}
                        <button
                          type="button"
                          className={s.primary}
                          onClick={commitEdit}
                          disabled={
                            editing.problem !== null ||
                            editing.missing.length > 0 ||
                            /* 一个字没改就不用存（作者 2026-10-21：「不希望这样子」）——
                               打开时就带着未保存草稿的那一份除外 */
                            (!openDirtyRef.current && editing.text === openTextRef.current)
                          }
                          title={
                            editing.problem !== null || editing.missing.length > 0
                              ? tr('presets.page.editor.saveBlocked')
                              : undefined
                          }
                        >
                          {tr(EDIT_TEXT.commit)}
                        </button>
                      </>
                    ) : (
                      <button
                        type="button"
                        className={s.primary}
                        data-tip={tr('presets.page.editor.enterTitle')}
                        /*
                         * 进编辑模式**接着看**：把只读态读到哪抄下来（编辑态是另一个滚动
                         * 元素，CSS 接不过来），见 `editAreaOpen` 那个 effect。
                         */
                        onClick={() => {
                          const paint = paintRef.current
                          if (paint !== null) {
                            readScrollRef.current = { top: paint.scrollTop, left: paint.scrollLeft }
                          }
                          setEditMode(true)
                        }}
                      >
                        {tr(EDIT_TEXT.enterMode)}
                      </button>
                    )}
                  </span>
                </div>
              )
            }
            /* 关窗 = 只关不丢；没保存的改动会喊一声（见 `closeEdit`） */
            onClose={closeEdit}
          >
            {editing !== null && (
              /*
               * 正文区。**编辑态** = 着色的 <pre>（下）+ "文字透明"的 textarea（上）——
               * 自己写的语法高亮（词法在 `tomlPaint.ts`）。两层同字体 / 同内衬 / 同行高，
               * 逐像素对齐；滚动由 textarea 管，`onScroll` 搬给下面那层**与左边的行号槽**。
               * **只读态** = 就那层 <pre>（`data-ro`：自己滚、能选字，没有 textarea）。
               * **行号槽**（`.editNums`，2026-10-16 加）两态都在，只是编辑态它才真有用
               * （预设行"用不了"的原因按行报：「TOML 语法不对（第 3 行第 1 列）」）。
               * 这一块**占满整屏**（`bodyFill`：框身不滚，四周留白交给 `.editWrap`）。
               */
              <div className={s.editWrap}>
                {/*
                 * **这份文件现在是坏的**（2026-10-21）：打开那一刻后端就校过 TOML。
                 * 以前它只在切片器拉起钩子时才炸（"预设解析失败"），用户既不知道是我
                 * 随手敲坏的、也不知道错在哪一行 —— 这里当场说清并指路。
                 */}
                {/* 提示一律进标题右边那一格（`HeadNote`，2026-10-17 定死的那一处） */}
                {editNote !== null && <HeadNote text={editNote.text} tone={editNote.tone} />}

                {/*
                 * 正文那块 = **一个面板**（`.editBody`）：里面是绝对定位铺满的着色层 + textarea，
                 * 以及**左边那一列行号**（`.editNumsGutter`，也是绝对定位的一条刻度）。
                 *
                 * ★★★ 行号**不是**单独一块板子（2026-10-16 第三版，作者看过上一版之后：
                 *   「它又有这个圆角，然后又有这一个什么的」「左边的那个跟右侧的是分开的，
                 *   很割裂」）—— 它就在面板自己的左内衬里画着，面板那圈描边 / 圆角只有一套，
                 *   滚动也是同一个容器一起滚。上一版那"两块拼起来"的结构已拆掉。
                 */}
                <div
                  className={s.editBody}
                  /* 占位式滚动条的平台才非零（macOS 上是 0），见 `scrollbarPad` */
                  style={{ '--scrollbar-pad': `${scrollbarPad}px` } as CSSProperties}
                  /*
                   * 触控板两指左右划 / ⇧滚轮 —— 浏览器自己滚不到该动的那一层，
                   * 这里自己接管（见 `onWheel`）。
                   */
                  onWheel={onWheel}
                >
                  <div className={s.editNumsGutter} aria-hidden="true">
                    <div className={s.editNums} ref={numsRef} data-testid="edit-nums">
                      <pre className={s.editNumsInner}>{numsText}</pre>
                    </div>
                  </div>
                  <pre
                    className={s.editPaint}
                    ref={paintRef}
                    /* 编辑态时它是 textarea 的视觉副本（字透明），只读态时它就是内容本体 */
                    aria-hidden={editMode || undefined}
                    data-ro={editMode ? undefined : '1'}
                    /* 软折行（⌥Z 切）：折了就横着不再滚（`white-space` 也跟着），行号那一列随之收回 */
                    data-wrap={softWrap ? '1' : undefined}
                    /* 只读态它是那个滚动容器（`data-ro` 那条 CSS）—— 行号那一列跟着它走 */
                    onScroll={(e) => syncScroll(e.currentTarget)}
                  >
                    {paintedLines.map((line, i) => (
                      <span
                        key={i}
                        className={badLines.has(i + 1) ? s.editLineBad : undefined}
                      >
                        {line.map((t, j) =>
                          t.kind === 'plain' ? (
                            t.text
                          ) : (
                            <span key={j} className={TOKEN_CLASS[t.kind]}>
                              {t.text}
                            </span>
                          ),
                        )}
                        {'\n'}
                      </span>
                    ))}
                  </pre>
                  {editMode && (
                  <textarea
                    className={s.editArea}
                    ref={areaRef}
                    value={editing.text}
                    spellCheck={false}
                    aria-label={tr('presets.page.editor.bodyAria')}
                    /*
                     * **不写 `autoFocus`**（2026-10-21）：它把 caret 钉在索引 0，也就是
                     * 锁住的文件头里 —— 进编辑模式后第一下打字全被挡掉。聚焦与落点
                     * 统一由上面那个 effect 管（放正文第一行）。
                     */
                    /*
                     * ★ `wrap="off"` = **不软折行**（与那两层 CSS 的 `white-space: pre` 是一件事）。
                     * 只写 CSS 也能让 Chrome/Safari 不折，但 `wrap` 属性才是这条规矩的本源
                     * （HTML 规范说 textarea 的换行由它管），两处都写死。
                     */
                    wrap={softWrap ? 'soft' : 'off'}
                    /* 软折行（⌥Z 切）：折了就横着不再滚（`white-space` 跟着换；行号那一列照旧在） */
                    data-wrap={softWrap ? '1' : undefined}
                    onScroll={(e) => syncScroll(e.currentTarget)}
                    /*
                     * **文件头那几行不给改**（`HEAD_LOCKED`）。
                     * 先把"不改内容"的键放过去：只有 `Backspace` / `Delete` / `Enter` /
                     * 不带 ⌘·Ctrl 的单字符才算要动正文（带修饰键的那些是 ⌘A / ⌘C / ⌘V
                     * 一类，粘贴与剪切各有 `onPaste` / `onCut`）。
                     */
                    onKeyDown={(e) => {
                      /* ⌥Z 不在这里管：它在模态框那一层统一接（见 `useEffect` 那段），
                         这里只管"文件头那几行不给改"这道闸 */
                      const el = e.currentTarget
                      const a = Math.min(el.selectionStart, el.selectionEnd)
                      const isDel = e.key === 'Backspace' || e.key === 'Delete'
                      const isType =
                        e.key === 'Enter' || (e.key.length === 1 && !e.metaKey && !e.ctrlKey)
                      if (!isDel && !isType) return
                      const from =
                        e.key === 'Backspace' && el.selectionStart === el.selectionEnd ? a - 1 : a
                      headLockedAt(e, from)
                    }}
                    onPaste={(e) => {
                      const el = e.currentTarget
                      headLockedAt(e, Math.min(el.selectionStart, el.selectionEnd))
                    }}
                    onCut={(e) => {
                      const el = e.currentTarget
                      headLockedAt(e, Math.min(el.selectionStart, el.selectionEnd))
                    }}
                    /*
                     * **输入法合成那条路也要挡**。`keydown` 挡不住它：中文合成时
                     * `e.key` 是 `'Process'`（长度不是 1），压根进不了上面那三个分支；
                     * 不挡就是"字先进去、再被 `keepHead` 原样塞回去"—— 用户看到闪一下又没了。
                     * `beforeinput` 是合成落到 DOM 之前的最后一次机会（keydown 已
                     * `preventDefault` 的那些走不到这里，不会重复说一句）。
                     */
                    onBeforeInput={(e) => {
                      const el = e.currentTarget
                      const a = Math.min(el.selectionStart, el.selectionEnd)
                      const type = (e.nativeEvent as InputEvent).inputType ?? ''
                      const from =
                        type.startsWith('delete') && el.selectionStart === el.selectionEnd ? a - 1 : a
                      headLockedAt(e, from)
                    }}
                    onChange={(e) => {
                      /* 用户敲的（不是撤销/重做造的）—— 下一拍落盘要进撤销栈 */
                      histJumpRef.current = false
                      const next = e.target.value
                      setEditing((cur) =>
                        cur === null ? cur : { ...cur, text: keepHead(cur.text, next) },
                      )
                    }}
                  />
                  )}
                </div>
                {/*
                 * **怎么看全 + 怎么能改** —— 一句常驻说明（作者 2026-10-16 那天连问了三件事：
                 * 横向怎么滚、有没有 ⌥Z、上面那几行为什么灰着）。这三件都**没有可见的入口**，
                 * 不写在这儿用户只能猜：横向滚动条平时看不见（只在滚的时候浮出来）、
                 * ⌥Z 是快捷键（更没有形）、文件头那几行锁着（看着像能改）。
                 *
                 * 常驻而不是 tooltip：⌥Z 这件事没说出口就等于不存在（作者原话就是问句）。
                 * ★ 词跟着做法走：横向**用「⇧滚轮 / 两指划」**（不是"⇧ 滚轮左右看"那种
                 *   把两件事混成一句），自动换行**用「⌥Z 切换自动换行」**（不写"软折行"——
                 *   那是我们内部的说法，作者问的就是"怎么换行"）。
                 * ★ 键名按平台写（`WRAP_KEY`）：Windows 上是 `Alt+Z` —— `⌥` 那个字在这边
                 *   的字体里没有，会掉成 `~`（作者截图里那句 "~z 切换自动换行"）。
                 * ⚠️ 它在 `.editBody` **外面**（面板那块的下一条）—— 进面板就是压在代码上。
                 */}

              </div>
            )}
          </Modal>


          {/* **与默认值对比**（2026-10-21）：左右并排，改过的行左红右绿 —— 实时跟着正文走 */}
          <TextDiffModal
            open={diffOpen}
            host={pageEl}
            fileName={editing?.fileName}
            left={originText ?? ''}
            right={editing?.text ?? ''}
            /*
             * **同一套编辑外壳**（2026-10-21 作者：「把这个编辑模式做成一个那种后壳……
             * 撤销重做之类的都一样，甚至包括那些警告、出错」）：只读态只有「进入编辑模式」，
             * 编辑态是撤销 / 重做 / 放弃并退出 / 保存 —— handler 就是上面那四个函数，
             * 不做第二套语义。
             */
            shell={{
              active: editMode,
              canUndo: undoStack.length > 0,
              canRedo: redoStack.length > 0,
              saveDisabled:
                editing === null ||
                editing.problem !== null ||
                editing.missing.length > 0 ||
                (!openDirtyRef.current && editing.text === openTextRef.current),
              error: editing === null ? null : editing.draftError,
              onEnter: () => setEditMode(true),
              onUndo: undoEdit,
              onRedo: redoEdit,
              onExit: () => {
                exitEdit()
                setDiffOpen(false)
              },
              onSave: () => {
                commitEdit()
              },
            }}
            /* 「恢复默认值」留在这一屏（作者 2026-10-21）：恢复后左右两栏当场一致，
               想接着改、或按撤销退回来，都还在原地 */
            onRestore={() => doRestore()}
            onEditLine={(lineNo, next) => {
              /* 就地改一行 = 换整份正文的那一行（草稿 / 撤销 / 实时校验都照常走） */
              setEditing((cur) => {
                if (cur === null) return cur
                const lines = cur.text.split('\n')
                if (lineNo < 1 || lineNo > lines.length) return cur
                lines[lineNo - 1] = next
                return { ...cur, text: lines.join('\n') }
              })
            }}
            onClose={() => setDiffOpen(false)}
          />

          {/*
           * **重命名那一口框**（第十层）。2026-10-10 起这里只剩它一件事 ——
           * 「另存为一份新的」变成了行菜单里的「复制」（名字由程序起，不再弹框问名字）。
           *
           * ★ 2026-10-10 又一轮（作者：框在小窗口里太挤 / 「只改名字，这些文案不需要」
           *   「他正在使用，也不需要」）：框里只剩**一行名字**（前缀说明与「在用」
           *   提示都撤了）；后缀拆出去做成行尾一枚灰字（`.renameExt`，不可改）——
           *   输入框里从头到尾看不到、也碰不到 `.toml`。
           *
           * 名字的门槛全在后端（不许空 / 不许带路径 / 后缀保持原样 / 不覆盖 / 不自动改名），
           * 这里只把用户输入的主名带上拆出来那枚后缀；失败原话**留在这口框里**
           * （别把他刚打的字盖掉）。预填现在这个名字的主名。
           */}
          <Modal
            open={renaming !== null}
            size="sm"
            host={pageEl}
            title={tr(LOCAL_RENAME.title)}
            /* 副标题只写文件名（原来是完整路径，2026-10-10 统一） */
            subtitle={renaming?.row.fileName}
            footer={
              <>
                {/*
                  **恢复默认名住底栏左侧**（2026-10-20 作者：「恢复默认名应该加到这个左下角呀，
                  做成那种幽灵按钮吧」）—— 原来它贴在输入框下面，把框撑高一格；
                  现在与「取消 / 改名」同一行、靠左，样式是幽灵按钮。
                  它只把输入框填成默认名，按「改名」才落盘。
                */}
                <button
                  type="button"
                  className={s.renameReset}
                  data-tip={tr('presets.page.rename.fillDefaultTitle', {
                    name:
                      renaming?.row === undefined
                        ? ''
                        : (defaultNameOf(renaming.row) ?? tr('presets.page.rename.noDefaultShort')),
                  })}
                  disabled={
                    renaming === null ||
                    renaming.busy ||
                    defaultNameOf(renaming.row) === null
                  }
                  onClick={fillDefaultName}
                >
                  {tr(RESTORE_DEFAULT_NAME)}
                </button>
                <button
                  type="button"
                  className={s.editGhost}
                  onClick={() => {
                    if (devRename.on)                     devRename.close()
                    setRenaming(null)
                  }}
                >
                  {tr('presets.page.removeAsk.cancel')}
                </button>
                <button
                  type="button"
                  className={s.editPrimary}
                  disabled={renaming?.busy === true}
                  onClick={submitRename}
                >
                  {tr(LOCAL_RENAME.commit)}
                </button>
              </>
            }
            onClose={() => {
              if (devRename.on) devRename.close()
              setRenaming(null)
            }}
          >
            {renaming !== null && (
              <div className={s.renameForm}>
                {/* 一个壳 + 主名输入 + 行尾灰色后缀（聚焦态由壳的 focus-within 画） */}
                <div className={s.renameField}>
                  <input
                    className={s.renameInput}
                    value={renaming.name}
                    spellCheck={false}
                    aria-label={tr('presets.page.rename.aria')}
                    autoFocus
                    onChange={(e) =>
                      setRenaming((cur) =>
                        cur === null ? cur : { ...cur, name: e.target.value, error: null },
                      )
                    }
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') submitRename()
                    }}
                  />
                  {renaming.ext !== '' && (
                    <span className={s.renameExt} data-tip={tr('presets.page.rename.extTitle')}>
                      {renaming.ext}
                    </span>
                  )}
                </div>
                {renaming.error !== null && (
                  <p className={s.editErr}>
                    {tr('presets.page.rename.failed', { detail: say(renaming.error) })}
                  </p>
                )}
              </div>
            )}
          </Modal>
        </div>

        {/*
         * 页脚（G07-1 的 4 号收编）——这一条只剩**右键提示**：
         * MKP 档的计数与台账从 2026-10-04 起住工具栏第二排；切片器档 2026-10-10
         * 有了自己的 pill 之后也搬上去了（两档第二排从此同构：左 pill、右台账）。
         * 「暂不支持」时没有表可右键，提示不画（计数与台账照旧 —— 那是全局事实）。
         *
         * **2026-10-10：这一格同时是横幅位** —— 有 `footBanner`（批量行 / 需升级 /
         * 操作结果）时**整格换成它**，原来的右键提示被顶掉。横幅高 28 + 内衬
         * 10×2 = 48，页脚一像素都不长：列表高度从头到尾不动（作者要求的）。
         */}
        <div className={s.foot}>
          {selectBar ?? footBanner ?? (
            <>
              {!page.unsupported && (
                <span className={s.footHint}>
                  {/* 菜单里有什么，按档 + 按表说 —— 云端表一味只读，没有"重命名 / 删除"那种只属于本地文件的话。
                      「参数对比」是右键两下那一条（选第一份 → 再选第二份）—— 入口只住菜单里，
                      所以这句提示就是它的发现路径，不能省 */}
                  {/*
                    {menu} = 「没有鼠标就…」那半句，**按平台给**（Windows 有 Shift+F10
                    与菜单键，mac 两样都没有 ⇒ 写 Ctrl+点按，见 `FOOT_MENU_HINT_KEY`）。
                  */}
                  {tr(
                    page.kind === 'mkp'
                      ? page.scope === 'cloud'
                        ? 'presets.page.foot.mkpCloud'
                        : 'presets.page.foot.mkpLocal'
                      : 'presets.page.foot.slicer',
                    { menu: tr(FOOT_MENU_HINT_KEY) },
                  )}
                </span>
              )}
            </>
          )}
        </div>

        <ContextMenu
          at={menu.at}
          entries={menuEntriesOf(menu.target)}
          onClose={() => {
            if (devDelete.on) devDelete.close()
            menu.close()
          }}
        />

        {/*
         * **那一份预设的参数**（2026-10-09）。里面就是参数页本身。
         *
         * ★ 挂在**这一页的 `.page` 那一层**（不是 `.main` 里）：`.page` 是定位祖先，
         *   Modal 的遮罩是 `absolute inset: 0` —— 于是它正好铺满"顶栏页签以下整块"
         *   （从工具条一直到底部页脚）。里面那套参数编辑器有自己的头 / 可滚的中间 /
         *   钉住的底栏，一个字节不改（见 `PresetParamsModal`）。
         *   宿主层只负责定位与层高（`s.paramsLayer`），遮罩本体仍是 Modal 的 `.scrim`。
         */}
        <div className={s.paramsLayer}>
          <PresetParamsModal
            open={paramModal !== null}
            density={density}
            target={
              paramModal?.target ?? {
                path: '',
                fileName: '',
                machineId: '',
                versionId: '',
                contentId: null,
                releaseVersion: null,
                fieldManifestPaths: null,
                clientKnownFields: null,
                updateDecision: null,
              }
            }
            onRebuild={() => {
              const path = paramModal?.target.path
              setParamModal(null)
              const local = data.local.find((f) => f.path === path)
              if (local !== undefined) askReplaceLegacy(local, local.cloudFile ?? null)
            }}
            openSyncOnStart={paramModal?.syncFirst ?? false}
            locateUnsaved={paramModal?.locateUnsaved ?? false}
            onClose={() => setParamModal(null)}
          />
        </div>
      </FieldLayer>
    </div>
  )
}

