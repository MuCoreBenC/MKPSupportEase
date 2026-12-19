/*
 * 设置页 —— 2026-10-13 重做（源 = 试验场 `frontend-lab` 的 a07 稿，2026-10-14 整份搬回本仓）。
 *
 * # 这一稿改了什么
 *
 * 作者看着旧稿问的原话：「这个设置页面，什么选中的呀？还有什么开关？都很丑，
 * 你有没有感觉？为什么是绿色的底…很奇葩呀」+「还有这个检查更新的按钮有没有可能居中呢？」
 * +「有没有必要放在最上面」。这一稿只动这一页：
 *
 * 1. **选中态 / 开关**：从"浏览器默认外观 + 全局品牌绿"换成**自绘墨色**。
 *    绿的根在 `src/styles/tokens.css` 的全站 `accent-color: var(--accent)` 上，
 *    改那一行会连带动到预设页 / 参数页（这一稿明说了只做设置页），所以这里走
 *    `appearance: none` 局部绕开 —— 见 `PageSettings.module.css` 的头注释。
 * 2. **「软件更新」提到第一块**：它原来是最后一块，作者问"有没有必要放在最上面"。
 * 3. **更新卡内：状态在左、动作在右上**。中间试过"按钮吊在卡片底下居中 / 靠右"，
 *    作者都不买账（「他应该放到上面呀…我就觉得他这个位置放在这不舒服」）——
 *    回到 a06 那个"同一行、右上、顶对齐"的老摆法。
 * 4. **按钮的语言**：「重新检查」不再用深墨那档（作者：「我不喜欢这个颜色太深了吧」）；
 *    有新版时绿色给「更新」那一颗（作者：「如果有新版的话，应该用新版的那个颜色」），
 *    文案也从「在应用内下载」收成两个字（作者：「不叫更新呀。文案改成更新」）。
 *    「查看更新」保留（作者：「算了，查看更新保留着吧」），跳转跟着下面选的数据源走。
 * 5. **动作条排序**（2026-10-13 当天第二轮，作者看截图后）：「更新」原来排在中间，
 *    作者：「这个更新按钮应该它有颜色不应该放到中间，应该放到右边啊」——
 *    定成 **重新检查 → 查看更新 → 更新**：能反复点的在左，有颜色的主操作压最右。
 * 6. **「切片」那格改下拉**（2026-10-13，作者看截图后）：「这个后续可能有更多的呢，
 *    改成那种下拉菜单…看项目之前用的是什么样的，可以去复用」+「也可以打开软件去
 *    指定呀…就像比如说 macOS 打开那个文件管理器的时候，就在 application」——
 *    三档单选换成下拉，并多一条「其他应用…」：从磁盘指定（挑中存 `clientSlicerApp`、
 *    值记 `'custom'`；真机上的成熟做法见 `MkpApi.pickSlicerApp` 的注释，口径都记在
 *    `shared/slicer.ts` 头注释里）。当天稍晚第三句：「这个下拉菜单也太简易了，整得
 *    太原生了，你得按照我们之前用过的下拉菜单去做复用」—— 落的**自绘共用件
 *    `SelectField`**（`components/field`；BBS 抽屉那两颗是同一天同一个改法）。
 *
 * # 执行记录（2026-10-13 作者口径）
 *
 * 后处理每跑一次都在盘上留三件套（原件备份 / 输出 / 执行记录），攒久了很占地方
 * （作者当时已经 400MB）。这一块只有一个开关：**自动清理旧记录**。
 *
 * 它**不是"存几天就删"**：纯按日历天数清会犯一个具体的错 —— 用户停用一个月再回来，
 * 最后一次的那条记录也被带走了。所以清理按「条数 + 空间」双限、**最新那条永远留着**，
 * 且全程**静默**（不提示、不打扰，记录页里直接少几条）。动手的是 Rust 侧
 * （`retention`，触发点是启动与每次后处理跑完），这一页只管把这一档写下来。
 *
 * # 软件更新这一块（保留下来的老口径）
 *
 * ★ **它是"有没有新版本 SupportEase"的唯一用户入口**（作者定死）。这一块与预设页的
 * 「读不懂」提示是**两条链**：这里答"软件有没有新版"，那里答"这批预设数据我读不读得懂"。
 * 两个事实**不许混成一句话**（禁区）。
 *
 * 信息源 = 仓库根的 `release.json`（`presets/` 之外，不是预设数据）：这是下半新开的一口，
 * 与 catalog 无关。检查**只在打开这一页时**发生（铁律 2：云端不参与首屏）。
 *
 * # 高级设置（最后一块）
 *
 * 为什么数据源住这里（作者裁决，「同步」页退役那一刀）：
 *  - 普通用户**完全不需要**知道"数据源"这个概念 —— 云端地址由工作台配置、
 *    构建时注入客户端（Bootstrap 那一刀）；catalog 随安装包走、更新是内部机制。
 *  - 这里留下的是**开发 / 排查的后门**：临时把下载指向本地 `python3 -m http.server`
 *    或别的源。默认状态就是"没被碰过"（内置默认 / 没配），普通用户什么都不用动。
 *
 * 交互：**三个源收在一只下拉里**（共用件 `SelectField`：Gitee / GitHub / 自定义地址，
 * 为什么不是一排按钮见 `sourceOptions` 那段），选上**立即生效**并回写
 * （作者 2026-10-05 推翻旧的"选了不写、另摆按钮"那套 —— 「点了怎么没有立即帮我
 * 切换成 Gitee」）。自定义那一档仍是两步：选上只展开输入框、光标直接落进去，
 * 按「应用」或**在框里回车**才写；写之前先探一次，取不到就整次拒绝。
 *
 * **下拉里打勾的那一条 = 盘上真在用的那一个**：打勾只在写成功之后才移动。选自定义
 * 只展开输入区，空着 / 没点应用 / 探不通都不会让它离开原来那一档；
 * 失败时输入区与那条错误留着 —— 地址收回去，人就只能照着报错重敲一遍。
 *
 * # 试验场专用
 *
 * 更新那四态 × 长/短文案的**开关只在试验场**：2026-10-14 作者要它从页面里消失、
 * 搬到预览外壳的工具条上 —— 这一页（产品里这一份）只认真账
 * `updateBusy / update / updateErr`，四态一律由真检查给。
 */

import {
  useCallback,
  useContext,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type MouseEvent,
} from 'react'
import { api, errorText, isAppError } from '../../api'
import { STORAGE } from '../../api/storageKeys'
import type { LocalePref, PresetSource, ThemePref } from '../../api/contract'
/* 前端偏好落 localStorage 的那一件（自定义地址的历史就是它） */
import { useStickyState } from '../../hooks/useStickyState'
import { msg, useLocale, useText, useT, type StringKey, type Text } from '../../i18n'
/* 换源广播（2026-10-08）：保存即生效、不许要求重启 —— 两个代次都只回答"要不要重读" */
import {
  deliveryMutated,
  sourceMutated,
  useClientPrefsResetRevision,
  useSourceRevision,
} from '../state/deliveryState'
/* AppState 客户端：主题 / 语言这两格从它读；写完再兜底刷一次（浏览器 mock 没有事件通道） */
import { appStateMutated, useLocalePref, useThemePref } from '../state/appState'
/* 界面动作记录：开关 / 主题 / 语言 / 更新渠道与那枚翻转插画（2026-11-12） */
import { track } from '../log/track'
import { startOp } from '../log/op'
import { SLICER_CHOOSE, selectSlicer, useSlicerView } from '../shared/slicer'
/* 更新会话那一份事实（与标题栏指示器共用同一个快照；2026-11-06 合并两处入口） */
import { checkSoftwareUpdateNow, useSoftwareUpdate } from '../shared/softwareUpdate'
import { currentClientVersion, useClientIdentity, useClientVersion } from '../shared/clientVersion'
import { clientBuildLabelOf } from '../shared/clientBuildLabel'
/* 自绘下拉共用件（#33）：项目里的下拉一律用它，原生 `<select>` 一个不留 */
import { ModalOwnerContext } from '../../components/modal/modalSession'
import { SelectField } from '../../components/field'
import type { FieldOption } from '../../components/field'
/* 圆钮开关共用件：设置页的布尔项**一律**用它。
   ★ 2026-10-30：引导 / 执行记录原来用勾选框（`Check`），与后处理那几块不一致 ——
   全部换成这一颗；多选一则统一用分段控件（`.seg`）。于是这一页不再 import `Check`。 */
import { Switch } from '../../components/switch'
/* 自绘提示气泡（2026-10-30）：替代原生 `title` —— 形状与避让都是自己的，
   Windows / WebView2 上看不会变成另一副样子。设置页的说明一律用它。 */
import { Tip } from '../../components/tooltip'
/* 「去系统里改…」那一处的**图片引导**（2026-10-16）：图 + 框 + 两步，见它们的头注。
   ★ 与 `guide/GuideCard` 那扇"屏幕引导"是两件事（那个贴到切片器窗口上指）。 */
import GuideImageModal from '../guide/GuideImage'
/* 后处理偏好那几块（2026-10-17）：各自一个文件，迁页时整块搬走即可 */
import PostprocModeSection from './PostprocModeSection'
import CalibSection from './CalibSection'
import UnderSupportSection from './UnderSupportSection'
import BedGlueSection from './BedGlueSection'
import ResetPostprocDefaults from './ResetPostprocDefaults'
import DataSection from './DataSection'
/* 预设那一块（2026-10-20）：与上面同一条规矩（自己一个文件、只管自己那一行） */
import PresetsSection from './PresetsSection'
/* 「最近删除」那一行（2026-11-09 并进「备份与恢复」） */
import RecoverySection from './RecoverySection'
/* 卡片头（2026-11-10）：图标 + 名称 + 一句说明，全页同一处定义 */
import { SectionHead } from './SectionHead'
/* 深色星河（2026-11-10）：算法生成的两层画布，替掉原来那张 1200×470 的静态 SVG */
import GalaxyBackdrop from './GalaxyBackdrop'
/* 备份 / 恢复那一框（2026-11-09）：挑位置、看进度、看结果都在框里 */
import BackupModal from './BackupModal'
import { openWithGuideFigure } from '../guide/openWithGuide'
/* 「保存后的重切引导」那个共用开关（与提示里的「不再显示」写同一个键）：
   这一页是它**唯一能重新打开**的地方，见 `guide/guidesPref` */
import { useGuidesPref } from '../guide/guidesPref'
/* 「操作引导」总开关（贴目标按钮的悬浮提示 + 首页左上角教程入口）与"这一趟走完没有" */
import { useOnboardPref, useTourMap } from '../onboard/onboardPref'
import { progressIn } from '../onboard/engine'
import { TOURS } from '../onboard/tours'
/* 引导图那两张**住资产台账**（`presets/assets.toml` 的 `type = 'guide'`）——
   按 id 取 URL 要靠当前这份 catalog（与首页机型图同一条路） */
import { useCatalog } from '../home/useCatalog'
import { Btn } from '../ui/Controls'
/* 左目录那 12 枚图标走全站同一张 path 表（`theme` 是 2026-10-30 为「外观」加的） */
import Icon, { type IconName } from '../../components/Icon'
/*
 * 「滚到某处 + 铺绿底」的唯一出口（2026-11-04）：全仓滚动定位都走这一件，
 * 见 `components/scroll/locate` 的头注。底层 `glide.ts` 只由它调用，业务层不碰。
 */
import { locateAnchor, locateIntoView } from '../../components/scroll/locate'
import type { SettingsTarget } from './targets'
import s from './PageSettings.module.css'

/*
 * 左目录：**8 个大类**，一项 = 这一页的一个 section，**顺序必须与 DOM 一致** ——
 * 滚到哪亮到哪（scrollspy）与点击跳转都按这个顺序对 id。
 *
 * ★ 2026-11-09 收成 8 项（作者：「分 8 大类就够了」）：原来 13 项里有 5 项各自只有
 *   一两行（引导 / 执行记录 / 校准与补偿 / 热床预涂胶 / 最近删除），目录比正文还长。
 *   现在它们降成大类里的小标题（`.subTitle`）或直接并进相邻的那一行，目录只剩
 *   "一眼扫得完"的八格。合并口径：
 *     外观与语言 ← 主题 + 界面语言
 *     切片与引导 ← 默认切片软件 + 保存后的重切提示
 *     后处理     ← 通知/显示/涂胶/塔 + 校准与补偿 + 热床预涂胶 + 重置
 *     备份与恢复 ← 备份/恢复 + 最近删除
 *     数据与维护 ← 预设位置 + 自动清理执行记录 + 清理与卸载
 *
 * ★ 这是设置页第一次有"目录"：原来一屏十几个灰卡片一路滚下来，找「备份」只能从头滚。
 *   窄窗（≤900）时它整块不显示（作者：「窄的时候直接不显示就算了」），
 *   定位改由章节标题接管。
 */
const NAV: { id: string; key: StringKey; icon: IconName }[] = [
  { id: 'upd', key: 'settings.update.title', icon: 'refresh' },
  { id: 'appearance', key: 'settings.appearance.title', icon: 'theme' },
  { id: 'slicer', key: 'settings.slicer.title', icon: 'box' },
  { id: 'postproc', key: 'settings.postproc.title', icon: 'bolt' },
  { id: 'presets', key: 'settings.presets.title', icon: 'presets' },
  { id: 'backup', key: 'settings.backup.title', icon: 'download' },
  { id: 'data', key: 'settings.data.title', icon: 'folder' },
  { id: 'advanced', key: 'settings.advanced.title', icon: 'params' },
]

/* ---------------------------------------------------------------------------
 * 左目录（2026-11-01 第二次改：**单独一个组件**）
 *
 * ★ 为什么必须拆出去：`active` 原来住在 `PageSettings` 里，每越过一章的边界就要把
 *   这一整页（十几章、几十个控件、几颗自绘下拉）重新 render 一遍 —— 滚动路径上
 *   每隔三四百像素顿一下，就是作者说的「右侧卡卡的」。拆出来之后滚到哪儿只重画
 *   这 8 行，正文一个字节都不参与。
 *
 * ★ 滚动路径上**一个 DOM 都不读**：章节顶点只在布局真变了时量一次
 *   （挂载 / `ResizeObserver` / 窗口 resize），滚动时纯算术 + 一帧最多一次 rAF。
 *
 * ★ 到底 ⇒ 直接算最后一章。末几章（最近删除 / 高级设置）比一屏矮，怎么滚都越不过
 *   那条"顶线" ⇒ 不给这条规则它们永远不亮（作者：「有一些已经滚到底了，根本就
 *   滚不到了，那它那个背景就不可能亮了」）。
 *
 * ★ 高亮是**目录里唯一一块底**（`.navGlow`）滑过去，不是每行各换各的底色。
 * ------------------------------------------------------------------------- */
/*
 * 高亮块滑动时长（ms）—— 两档，别合成一个数：
 *   `GLOW_SLIDE_MS` 滚动驱动：**短**。长了就是"高亮慢半拍才追上来"（作者的原话）；
 *     跨多行时每多一行 +45ms（最多 `GLOW_SLIDE_MAX_MS`），中间那几行要看得到滑过。
 *   `GLOW_CLICK_MS` 点目录：**长**，他要看得见"滑过去"这件事（否则点了就换块底色）。
 */
const GLOW_SLIDE_MS = 130
const GLOW_SLIDE_MAX_MS = 300
const GLOW_CLICK_MS = 260

function SideNav({
  boxRef,
  contentRef,
  hidden,
  version,
}: {
  /* 右栏那个滚动容器（页面 `<main>` 上那个 ref） */
  boxRef: { current: HTMLElement | null }
  /* 右栏里包着全部章节的那一层（点目录的位移动画挂在它身上） */
  contentRef: { current: HTMLElement | null }
  /* 被搜索筛掉的章节 id：不进目录，也不参与"滚到哪" */
  hidden: string[]
  /* 页脚那行版本号 */
  version: string
}) {
  const tr = useT()
  const sideRef = useRef<HTMLElement | null>(null)
  const glowRef = useRef<HTMLSpanElement | null>(null)
  /* 高亮块现在停在哪一行（px）：下一次动画要从"眼睛看到的那个位置"出发，不从 state 猜 */
  const glowYRef = useRef<number | null>(null)
  /* 这一次 `active` 变了高亮块用多久滑过去（**0 = 直接落位**）。两档：
     滚动驱动给短的（要跟手），点目录给长的（要看得见起承转合）。 */
  const glowMsRef = useRef(0)
  /* 当前亮着的是哪一项（给 spy 判"跨了几章"用；`active` 在 effect 里是旧闭包） */
  const activeRef = useRef<string>('upd')
  /* 自己跑的那段滚动（点目录）期间屏蔽 spy —— 高亮已经按点击定案，路上不许被抢回去 */
  const lockRef = useRef(0)
  /* 点完目录之后停住的那个位置：位置没动就一直按点击那一项亮（到底的章节按线算不出来） */
  const holdTopRef = useRef<number | null>(null)
  /* 正在跑的那段滚动（卸载 / 连点第二下时先叫停） */
  const glideRef = useRef<(() => void) | null>(null)

  const [active, setActive] = useState<string>('upd')

  /*
   * 目录每一行的几何（相对 `.side` 的 y / 行高）。**只在布局变时量一次**。
   *
   * ★ 为什么不每次现读 `offsetTop`：那是一次**强制同步排版**，而高亮换行恰好发生在
   *   用户滚动的帧里 —— 每跨一章就在滚动帧里插一次排版 + 一次样式重算，作者看到的
   *   就是「我上下滚的时候，左边那个不跟手、不连贯」（2026-11-01）。
   */
  const rowsRef = useRef<Map<string, { y: number; h: number }>>(new Map())

  const measureRows = useCallback(() => {
    const side = sideRef.current
    const next = new Map<string, { y: number; h: number }>()
    if (side !== null) {
      side.querySelectorAll<HTMLElement>('[data-nav]').forEach((el) => {
        const id = el.dataset.nav
        if (id !== undefined) next.set(id, { y: el.offsetTop, h: el.offsetHeight })
      })
    }
    rowsRef.current = next
  }, [])

  /* 把高亮块挪到某一项下面（`instant` = 落位不许动，挂载 / 搜索筛完 / 窗口变宽用） */
  const moveGlow = useCallback((id: string, instant: boolean) => {
    const side = sideRef.current
    const glow = glowRef.current
    if (side === null || glow === null) return
    let row = rowsRef.current.get(id)
    if (row === undefined) {
      /* 第一次 / 搜索刚筛完（尺还是旧的）才走到这儿 —— 平时滚动一次 DOM 都不读 */
      measureRows()
      row = rowsRef.current.get(id)
    }
    /* 搜索把这一项也筛掉了 ⇒ 不挂一块底在空处（目录里已经没有它能停的行） */
    glow.style.display = row === undefined ? 'none' : ''
    if (row === undefined) return

    const { y, h } = row
    /* 先读后写：这两读放在任何写之前，才不会把这一帧逼出第二次排版 */
    const sideTop = side.scrollTop
    const sideH = side.clientHeight
    const from = glowYRef.current
    glowYRef.current = y
    const to = `translate3d(0, ${y}px, 0)`
    /* 窗口矮、目录自己会滚的时候，把选中项推进视野（否则高亮滑到看不见的地方去了） */
    if (y < sideTop) side.scrollTop = y
    else if (y + h > sideTop + sideH) side.scrollTop = y + h - sideH
    /* 终点写进样式 ⇒ 动画跑完自然就停在它上面，不用 `fill: forwards`（那个会把层永久按住） */
    glow.style.height = `${h}px`
    glow.style.transform = to

    const ms = glowMsRef.current
    glowMsRef.current = 0
    if (instant || ms <= 0 || from === null || typeof glow.animate !== 'function') return
    /* 连点两下：起点取"正在半路上的那个位置"，不然会先弹回旧终点再滑走 */
    let start = from
    const running = glow.getAnimations()
    if (running.length > 0) {
      const now = getComputedStyle(glow).transform
      running.forEach((a) => a.cancel())
      if (now !== 'none') {
        try {
          start = new DOMMatrixReadOnly(now).m42
        } catch {
          /* 量不出来就用旧的终点（顶多滑得不那么顺，不许因此不滑） */
        }
      }
    }
    if (Math.abs(y - start) < 0.5) return
    /* 动效一律 WAAPI（WKWebView 上 CSS transition 不播，见 `postprocess/HANDOVER.md` §4）；
       曲线"起步快、尾巴长"——滚动里那几次要**短**，不然就是"高亮慢半拍追上你" */
    glow.animate([{ transform: `translate3d(0, ${start}px, 0)` }, { transform: to }], {
      duration: ms,
      easing: 'cubic-bezier(0.32, 0.72, 0.12, 1)',
    })
  }, [measureRows])

  /* 高亮块落位；搜索筛掉几章之后行位会整体上移 ⇒ `hidden` 变了要重量、也要重新落位 */
  useLayoutEffect(() => {
    activeRef.current = active
  }, [active])

  useLayoutEffect(() => {
    measureRows()
    moveGlow(activeRef.current, true)
  }, [hidden, measureRows, moveGlow])

  useLayoutEffect(() => {
    moveGlow(active, glowYRef.current === null)
  }, [active, moveGlow])

  /* 窄窗（≤900）左目录整块 `display:none` ⇒ 那时量到的行高是 0；拉宽回来要重量 + 重新落位 */
  useEffect(() => {
    const onResize = () => {
      measureRows()
      moveGlow(activeRef.current, true)
    }
    window.addEventListener('resize', onResize)
    return () => window.removeEventListener('resize', onResize)
  }, [measureRows, moveGlow])

  useEffect(() => {
    const box = boxRef.current
    if (box === null) return

    /* 各章在**内容坐标**里的顶点。布局变一次量一次，滚动时一个 DOM 都不读 */
    let marks: { id: string; top: number }[] = []

    const measure = () => {
      /* 演的那一段里正文整块被 `transform` 推着走 —— 量顶点要把这份位移扣回来，
         否则刻度会整体偏掉一截（"布局真变了" 且 "正好在演" 两个条件撞一起的概率不高，
         撞上就是"高亮从此错一格"，不值得省这一行） */
      let shift = 0
      const body = contentRef.current
      if (body !== null) {
        const m = getComputedStyle(body).transform
        if (m !== 'none') {
          try {
            shift = new DOMMatrixReadOnly(m).m42
          } catch {
            shift = 0
          }
        }
      }
      const base = box.getBoundingClientRect().top - box.scrollTop - shift
      marks = []
      box.querySelectorAll<HTMLElement>('[data-sec]').forEach((sec) => {
        /* 被搜索筛掉的章是 `display:none` ⇒ 不参与定位（量它只会得到 0） */
        if (sec.offsetParent === null) return
        marks.push({ id: sec.id, top: sec.getBoundingClientRect().top - base })
      })
    }

    const pick = (): string | null => {
      if (marks.length === 0) return null
      /* 到底 ⇒ 最后一章（末几章比一屏矮，按线走永远亮不到，见上面那段注释） */
      const room = box.scrollHeight - box.clientHeight
      if (room > 4 && box.scrollTop >= room - 2) return marks[marks.length - 1].id
      /* 「顶线往下 60px」以内最靠下的那一章 = 正在读的那一章 */
      const line = box.scrollTop + 60
      let cur = marks[0].id
      for (const m of marks) if (m.top <= line) cur = m.id
      return cur
    }

    let raf = 0
    const tick = () => {
      raf = 0
      /* 点目录那一趟还在自己跑（见 `glide`）：高亮按点击定案，路上不许改 */
      if (performance.now() < lockRef.current) return
      const held = holdTopRef.current
      if (held !== null) {
        if (Math.abs(box.scrollTop - held) <= 2) return
        holdTopRef.current = null
      }
      const id = pick()
      if (id === null || id === activeRef.current) return
      /*
       * 高亮块滑多久：**跨得越多给得越长**（一路滑过去，中间那几行都看得见）。
       *
       * ★ 2026-11-01 第四次改：原来"一次跨好几章就直接落位"，作者马上指出来 ——
       *   「滚快的时候它直接就略过、跳过了一些背景」。越过中间项的那段位移本身就是
       *   "连贯"的来源，所以这里**不许跳**，只是把它压短：跨 1 行 130ms，跨 3 行
       *   220ms，最多 300ms（再长就变成追不上手了）。
       */
      const a = marks.findIndex((m) => m.id === activeRef.current)
      const b = marks.findIndex((m) => m.id === id)
      const rows = a < 0 || b < 0 ? 1 : Math.abs(a - b)
      glowMsRef.current = Math.min(GLOW_SLIDE_MAX_MS, GLOW_SLIDE_MS + (rows - 1) * 45)
      setActive(id)
    }
    const ask = () => {
      if (raf === 0) raf = requestAnimationFrame(tick)
    }
    /* 量完再算：尺寸一变刻度就是旧的了 */
    const refresh = () => {
      measure()
      ask()
    }

    refresh()
    tick()
    box.addEventListener('scroll', ask, { passive: true })
    /* 内容长高 / 折叠 / 搜索筛掉几章 —— 不重量的话后面全错一格 */
    const ro = new ResizeObserver(refresh)
    Array.from(box.children).forEach((c) => ro.observe(c))
    window.addEventListener('resize', refresh)
    return () => {
      ro.disconnect()
      box.removeEventListener('scroll', ask)
      window.removeEventListener('resize', refresh)
      if (raf !== 0) cancelAnimationFrame(raf)
      glideRef.current?.()
    }
  }, [boxRef, contentRef])

  /*
   * 点目录 = 共用定位件（2026-11-04 起）；底层仍是 `glide.ts` 那条"演 transform"
   * 的做法，滚过去 / 落位补测由共用件统一负责。
   *
   * 这一趟**不铺绿底**（`flash: false`）：左目录的高亮本来就是 `.navGlow` 那一块滑块，
   * 再给正文铺一层绿就成了两条高亮抢眼睛。滚动定位的"同一套"指的是同一件实现，
   * 不是每一处都必须闪光。
   *
   * ★ `onDone` 必须透传：演完要放开 spy 的锁、记下"停在点击那一项"的位置。
   */
  const jump = (id: string) => (e: MouseEvent<HTMLAnchorElement>) => {
    e.preventDefault()
    const box = boxRef.current
    if (box === null) return
    const el = box.querySelector<HTMLElement>(`#${id}`)
    if (el === null) return

    /* 点击即选中（不等滚到位）—— 成熟软件都是这么给的；高亮这一趟给长的时间，看得见过程 */
    glowMsRef.current = GLOW_CLICK_MS
    setActive(id)

    /* 演的那一段来源不明地"占着"spy：高亮按点击定案，路上不许被"到底算最后一章"抢走 */
    lockRef.current = Number.POSITIVE_INFINITY
    holdTopRef.current = null
    glideRef.current = locateIntoView(el, {
      align: 'start',
      offset: -8,
      flash: false,
      onDone: () => {
        lockRef.current = 0
        /* 停在点击那一项上（到底的章节按"顶线"算不出来，位置没动之前不许改） */
        holdTopRef.current = box.scrollTop
        glideRef.current = null
      },
    })
  }

  return (
    <nav className={s.side} aria-label={tr('settings.title')} ref={sideRef}>
      {/* 高亮块：整条目录只有这一块，位置由 `moveGlow` 写（见上面那段注释） */}
      <span className={s.navGlow} ref={glowRef} aria-hidden="true" />
      {NAV.filter((n) => !hidden.includes(n.id)).map((n) => (
        <a
          key={n.id}
          className={`${s.navLink} ${active === n.id ? s.navOn : ''}`}
          href={`#${n.id}`}
          data-nav={n.id}
          aria-current={active === n.id ? 'true' : undefined}
          onClick={jump(n.id)}
        >
          <Icon name={n.icon} size={15} />
          {tr(n.key)}
        </a>
      ))}
      <div className={s.sideFoot}>{version}</div>
    </nav>
  )
}

/**
 * 选的是**哪一个源**（`github` / `gitee` / `custom`）—— 与后端 `SourceMode` 一一对应，
 * **id 是契约**。作者 2026-05 拍：两个云端源 + 收起的自定义。
 */
type Mode = 'github' | 'gitee' | 'custom'

/** 数据源还没读到（加载中 / 读失败）时下拉里唯一那一项：只显示状态，不是可选的档 */
const SOURCE_UNREAD = '__unread'

/**
 * 主题三档（`light` / `dark` / `system`）—— 与后端 `ThemePref` 一一对应，**id 是契约**。
 * 顺序就是摆出来的顺序：「跟随系统」在最前（没选过时生效的就是它）。
 */
const THEME_CHOICES: { id: ThemePref; label: StringKey; hint: StringKey }[] = [
  { id: 'system', label: 'settings.theme.system', hint: 'settings.theme.systemHint' },
  { id: 'light', label: 'settings.theme.light', hint: 'settings.theme.lightHint' },
  { id: 'dark', label: 'settings.theme.dark', hint: 'settings.theme.darkHint' },
]

/**
 * 界面语言三档（2026-10-25）—— 与后端 `LocalePref` 一一对应，**id 是契约**。
 *
 * ★ 这里的 label / hint 存的是**字典键**而不是句子：三种语言名本身各用各的写法
 *   （「简体中文」/ English），换界面语言时这一行也要跟着换（见 `zh-CN.ts`）。
 */
const LOCALE_CHOICES: { id: LocalePref; label: StringKey; hint: StringKey }[] = [
  { id: 'system', label: 'settings.locale.system', hint: 'settings.locale.systemHint' },
  { id: 'zh-CN', label: 'settings.locale.zh', hint: 'settings.locale.zhHint' },
  { id: 'zh-TW', label: 'settings.locale.zhTW', hint: 'settings.locale.zhTWHint' },
  { id: 'ja', label: 'settings.locale.ja', hint: 'settings.locale.jaHint' },
  { id: 'en', label: 'settings.locale.en', hint: 'settings.locale.enHint' },
]

/**
 * 「更新渠道」那两档（2026-11-10）—— 与后端候选里的 `channel` 一一对应，**id 是契约**。
 *
 * ★ 候选不再摆两张卡：只画选中的那一路（作者：「只显示一个，用切片的去切换
 *   正式版测试版」）。分段控件与主题 / 语言那一套是同一种控件、同一种排法。
 */
const CHANNEL_CHOICES: { id: 'stable' | 'preview'; label: StringKey }[] = [
  { id: 'stable', label: 'settings.update.channelStable' },
  { id: 'preview', label: 'settings.update.channelPreview' },
]

/**
 * 「自定义地址」记几条：应用成功一次的记一条，新的在前、同一个地址不重复。
 * 再多就把那一行撑成一堵墙 —— 这一格是"找回上次那条开发地址"，不是书签管理器。
 */
const ADDR_HISTORY_MAX = 6

/*
 * 深链落点的类型与常量都住在 `settings/targets.ts`（唯一出处）。这一页只消费：
 * `id` 写错字过不了类型检查，也过不了 `check-locate.mjs`。
 */
export default function PageSettings({
  target,
  onReplayGuide,
}: {
  /** 外壳给的落点：切到这一页来时滚到它、并铺绿底。`null` = 正常进页面 */
  target?: SettingsTarget | null
  /**
   * 「重看引导」的出口（2026-11-30）：清进度 + 换到首页 + 落到校准那一步，
   * 三件事都由外壳做（页面不改页签）。设置页只负责那一颗按钮。
   */
  onReplayGuide?: () => void
} = {}) {
  /*
   * 页签外壳是常驻挂载（`PageSlot` 只切 `data-hidden`）：这一页「打开时才读 / 才联网」
   * 的时机不能挂在首次挂载上，得看自己现在是不是在前台。
   */
  const pageActive = useContext(ModalOwnerContext).active
  const [source, setSource] = useState<PresetSource | null>(null)
  const [loadErr, setLoadErr] = useState<string | null>(null)
  /*
   * 下拉里打勾的那一条不是第二份 state —— 直接由盘上生效的 `source.mode` 派生
   * （读不到 / 还没读到时不猜一档，下拉只显示「读不出来 / 还没配置」并禁用）。
   */
  /*
   * 自定义输入区**展不展开**（纯界面状态，与打勾分开）。
   *
   * 分开是因为这两件事同时成立：打勾留在生效的那一档，而输入框与那条错误**得留着**
   * —— 空着 / 没点应用 / 探不通都不是"切过去了"，把打勾挪过去就是在说假话。
   */
  const [customOpen, setCustomOpen] = useState(false)
  const [draft, setDraft] = useState('')
  /* 更新分支（与下载镜像分开）：留空 = 用镜像地址自带的分支 */
  const [branchDraft, setBranchDraft] = useState('')
  /* 更新分支下拉的候选（当前数据源远端仓库的分支）；null = 读不到，退回手填输入框 */
  const [branches, setBranches] = useState<string[] | null>(null)
  /*
   * 选「自定义地址」⇒ **光标直接落进输入框**：那一档选上只是展开、还没写盘，
   * 光标在那儿人才知道下一步是打字，而不是"点了一下什么都没发生"。
   * 用计数不用布尔：接着再点一次「自定义地址」也要再收一次焦点。
   */
  const draftRef = useRef<HTMLInputElement | null>(null)
  const [draftFocus, setDraftFocus] = useState(0)
  useEffect(() => {
    if (draftFocus === 0) return
    draftRef.current?.focus()
  }, [draftFocus])
  /*
   * 用过的自定义地址（新的在前）。落 localStorage —— 它只是"以前写过的那条别丢"，
   * 不是底账：真正生效的地址由后端 `run/app-state.json` 记。
   */
  const [addrHistory, setAddrHistory] = useStickyState<string[]>(STORAGE.clientPresetSourceHistory, [])
  const [busy, setBusy] = useState(false)
  const [note, setNote] = useState<{ text: Text; bad?: boolean; detail?: string } | null>(null)
  /*
   * 软件更新这一块的事实**只有一份**：`shared/softwareUpdate` 里的整份快照
   * （后端 `run/update-state.json`）。这一页不再自己存一份 `SoftwareUpdate` ——
   * 从前那两份各自刷新，于是同一屏能出现「设置页已是最新、标题栏发现 0.0.13」。
   *
   * 三态改由快照自己的 `checked` 说：
   *   没问过 / 问不到 ⇒ `checked.at == null` 或快照为 `null` ⇒ "没查到更新"
   *   这次失败        ⇒ `checked.ok === false` ⇒ 摆原因（不冒充"已是最新"）
   *   成功            ⇒ 按候选分「有新版本 / 已是最新」
   */
  const {
    state: updateState,
    snapshot: update,
    refresh: refreshUpdate,
  } = useSoftwareUpdate()
  /* 手动检查失败的原因（断网 / 没配源 / 远端没发 release.json）—— 与「没有新版」严格分开 */
  const [updateErr, setUpdateErr] = useState<string | null>(null)
  const [updateBusy, setUpdateBusy] = useState(true)
  /* 当前版本来自全站共享快照，不再由这一页单独问一次 */
  const appVersion = useClientVersion()
  /* 构建类型与版本号是两件事：DEV 开发版 / 安装版 / 绿色版，都由构建期声明 */
  const clientIdentity = useClientIdentity()

  /*
   * **下载任务的状态**（2026-11-06 作者：下载完按钮还是「尝试测试版」，再点又重下一遍）。
   *
   * 事实来自**全站那一份**（`shared/softwareUpdate`）—— 标题栏那枚指示器读的是同一个快照，
   * 于是"设置页说有新版、标题栏没图标"这种事不会再出现。`state` 里带着
   * `version`/`channel`，卡片才知道"已就绪的是不是这一版"。
   *
   * `pendingChannel` 只记"我点的是哪一路"：`downloading` 那一态里没有通道信息，
   * 而两张卡都可能摆进度条，不记就分不清该把进度画在哪张卡上。
   */
  const [pendingChannel, setPendingChannel] = useState<'stable' | 'preview' | null>(null)
  /* 「更新渠道」那一格选的是哪一路：null = 还没从盘上读到 / 读失败（不猜第一档） */
  const [channelPick, setChannelPick] = useState<'stable' | 'preview' | null>(null)
  const [channelBusy, setChannelBusy] = useState(false)
  const [installing, setInstalling] = useState(false)



  /*
   * 主题（「外观」那一块）：当前档从 AppState 客户端读（`<html data-theme>` 也由它落地，
   * 这一页只管发一次写命令）；`themeBusy` 防连点，失败**不乐观改单选**——
   * 界面上显示的水远是盘上那一档（与换数据源同一条守则）。
   */
  const theme = useThemePref()
  const [themeBusy, setThemeBusy] = useState(false)
  const [themeErr, setThemeErr] = useState<string | null>(null)

  /*
   * 界面语言（2026-10-25）：与主题同一条口径 —— 当前档从 AppState 读、
   * 选上立即写、失败不乐观改单选。`tr` 是这一页取字典文案的入口
   * （不叫 `t`：下面 `THEME_CHOICES.map((t) => …)` 已经在用那个名字）。
   */
  const localePref = useLocalePref()
  const [localeBusy, setLocaleBusy] = useState(false)
  const [localeErr, setLocaleErr] = useState<string | null>(null)
  const tr = useT()
  /* 存在 state 里的那句回执（备份 / 换源）：渲染时再翻 */
  const say = useText()
  /* 「恢复默认」清完客户端偏好后靠这条代次重读本页只读一次的几格（不再整窗重载） */
  const clientPrefsRevision = useClientPrefsResetRevision()

  /*
   * 切片（「切片与引导」那一块）：默认用哪个切片软件打开模型。
   * 统一由 `shared/slicer` 的状态机与派生给出 —— 设置页与两个「打开模型」框读同一份，
   * 选上立即生效（写回 localStorage）。「其他应用…」走系统对话框，挑中才写、取消不写。
   */
  const slicerView = useSlicerView()
  const [slicerBusy, setSlicerBusy] = useState(false)
  const [slicerErr, setSlicerErr] = useState<Text | null>(null)
  /* 「去系统里改…」那一颗：点了会弹一个系统窗口/框，防连点 */
  const [slicerToSystem, setSlicerToSystem] = useState(false)
  /*
   * 「去系统里改…」之后那张图片引导开着没有 —— 非 null 就是开着，内容是**壳给的那句话**
   * （成功 = 已打开那份文件的「显示简介」；失败 = 那条错的原话）。见 `openSystemDefaults`。
   */
  const [guide, setGuide] = useState<string | null>(null)
  /* 引导图按**资产 id** 取（见 `guide/openWithGuide.ts`）：URL 只能从这份登记里算 */
  const catalog = useCatalog()

  /*
   * 「保存后的重切引导」共用开关（2026-10-17）：与参数已保存那一屏里的「不再显示」
   * **写同一个键**（`guide/guidesPref`）。这一格是把它**重新打开**的唯一入口 ——
   * 用户在提示里勾过「不再显示」之后，到这里就能解开。写盘**立即生效**（与主题 /
   * 自动清理那几格同一条口径），`useGuidesPref` 会广播一声，已开着的那几处一起变。
   */
  const [showGuides, setShowGuides] = useGuidesPref()

  /*
   * 「操作引导」（2026-11-30）：另一件事 —— 页面上贴目标按钮的悬浮提示与首页左上角
   * 那枚教程入口。关掉后两样都不出现；关掉再打开会从头再走一遍（见 `onboard/onboardPref`）。
   * 出厂值是 `presets/client-defaults.toml` 的 `[Client] OnboardShow`。
   */
  const [showOnboard, setShowOnboard] = useOnboardPref()
  /*
   * 「重看引导」只在**这一趟已经走完（或跳过）**时摆出来。
   *
   * 作者 2026-11-30：「它出现的情况，就比如说我把那个引导跳过了，或者点了之后它才出现」
   * —— 还没走完的时候引导本来就会自己出现，再摆一颗"重看"只会让人以为它坏了。
   * 点完之后 done 变回 false，这颗链接自己消失、人已经被带回首页第三步。
   */
  const tourMap = useTourMap()
  const guideDone = TOURS.some((t) => progressIn(tourMap, t.id, t.steps.length).done)

  /*
   * 执行记录（「执行记录」那一块）：`null` = 还没读到（控件先禁用，
   * **不拿一个猜出来的默认值顶上去**）。点一下立即落盘，失败**不改开关**、只把原因摆出来。
   */
  const [autoClean, setAutoClean] = useState<boolean | null>(null)
  const [autoCleanBusy, setAutoCleanBusy] = useState(false)
  const [autoCleanErr, setAutoCleanErr] = useState<Text | null>(null)

  /*
   * 「自动检查更新」那一格（2026-11-05）：与自动清理同一条口径 ——
   * `null` = 还没读到（控件先禁用，**不拿猜出来的默认值顶上去**），
   * 点一下立即落盘，失败不改开关、只把原因摆出来。
   */
  const [autoCheckUpdate, setAutoCheckUpdate] = useState<boolean | null>(null)
  const [autoCheckBusy, setAutoCheckBusy] = useState(false)
  const [autoCheckErr, setAutoCheckErr] = useState<Text | null>(null)
  /* 「更新渠道」落盘失败时的那一句（成功不提示，选中态本身就是回执） */
  const [channelErr, setChannelErr] = useState<Text | null>(null)
  /*
   * 「联网功能」那一格：`null` = 还没读到（控件先禁用，不拿猜出来的默认值顶上去）。
   * 点一下立即落盘 —— 开关本身就是回执，成功不另说话。
   */
  const [online, setOnline] = useState<boolean | null>(null)
  const [onlineBusy, setOnlineBusy] = useState(false)
  const [onlineErr, setOnlineErr] = useState<Text | null>(null)

  /*
   * **备份与恢复**（2026-10-17 / 2026-11-09）。
   *
   * 这一页只剩**一个入口**：两件事并进同一扇框（框里自己分页），挑位置、看进度、
   * 看结果也都在框里 —— 作者的口径：「备份好了不要在这个界面显示」+
   * 「备份和还原合并成同一个按钮」。
   */
  const [backupOpen, setBackupOpen] = useState(false)

  const read = useCallback(async () => {
    setLoadErr(null)
    try {
      const got = await api.getPresetSource()
      setSource(got)
      setBranchDraft(got?.branch ?? '')
      /* 生效的就是自定义 ⇒ 输入区跟着展开（地址一并填进去，见下一行） */
      setCustomOpen(got?.mode === 'custom')
      setDraft(got?.mode === 'custom' ? (got?.address ?? '') : '')
      /*
       * 现在生效的就是自定义 ⇒ 它也该出现在「用过的地址」里：
       * 升级上来的人（这一行还没记过任何东西）不必把手上那条再敲一遍。
       */
      const live = got?.mode === 'custom' ? (got.address ?? '').trim() : ''
      if (live !== '') {
        setAddrHistory((prev) =>
          prev[0] === live ? prev : [live, ...prev.filter((x) => x !== live)].slice(0, ADDR_HISTORY_MAX),
        )
      }
    } catch (e) {
      setSource(null)
      setLoadErr(errorText(e))
    }
  }, [setAddrHistory])

  /** 切回这一页时的轻刷新：只更新源的真值，不动正在输入的地址草稿与展开状态 */
  const refreshSource = useCallback(async () => {
    try {
      const got = await api.getPresetSource()
      setSource(got)
      setLoadErr(null)
    } catch (e) {
      setSource(null)
      setLoadErr(errorText(e))
    }
  }, [])

  const sourceLoadedRef = useRef(false)
  const sourceResetSeenRef = useRef(clientPrefsRevision)
  useEffect(() => {
    if (!pageActive) return
    const full = !sourceLoadedRef.current || sourceResetSeenRef.current !== clientPrefsRevision
    sourceResetSeenRef.current = clientPrefsRevision
    sourceLoadedRef.current = true
    if (full) void read()
    else void refreshSource()
  }, [pageActive, clientPrefsRevision, read, refreshSource])

  /*
   * **换界面语言 ⇒ 数据源那几句重新要一次**（2026-11-09）。
   *
   * `PresetSource.label` / `builtin[].label` 是**内核**翻的（`runtime::source::label`
   * → `ui.runtime.source.gitee`），切语言只换了后端那一格，前端手里这份 `source`
   * 还是旧语言那一串 ⇒ 界面全中文、只有那个按钮写着「Gitee（中国国内から直結）」。
   *
   * 只更新 `source`（名字与地址），**不动** `mode` / `customOpen` / `draft`：
   * 换语言不该顺手把人正在填的地址清掉。
   */
  const locale = useLocale()
  const localeSeen = useRef(locale)
  useEffect(() => {
    if (!pageActive) return
    if (localeSeen.current === locale) return
    localeSeen.current = locale
    void api.getPresetSource().then(
      (got) => {
        setSource(got)
        setLoadErr(null)
      },
      /* 读不到就留着旧的那一份 —— 名字语言不对，好过整块变成"读不出来" */
      () => {},
    )
  }, [locale, pageActive])

  /*
   * 软件更新：**只在打开这一页时问一次**（铁律 2：更新检查不在启动 / 首屏路径）。
   * 两件事各问各的：版本号（本地、一定拿得到）与远端发布信息（可能问不到）。
   * 远端问不到 = `update` 留在 `null`，界面说"这次没查到" —— **不冒充"已是最新"**。
   */
  const checkUpdate = useCallback(async () => {
    setUpdateBusy(true)
    setUpdateErr(null)
    try {
      await Promise.all([
        currentClientVersion(),
        /* 检查事务：成功与失败都写进快照；失败这里照旧抛，原因摆在下面那行 */
        checkSoftwareUpdateNow(),
      ])
    } catch (e) {
      /* 没配源 / 离线 / 远端还没发 release.json：都不该让设置页出问题 ——
         快照里留着上次的候选，`checked.ok=false`；这里把原因摆出来 */
      setUpdateErr(errorText(e))
      await refreshUpdate()
    } finally {
      setUpdateBusy(false)
    }
  }, [refreshUpdate])

  /*
   * ★ 换源之后**必须重查一次**（2026-11-06 作者实测："我改了地址啊，为什么这上面还是写着…"）。
   *
   * 以前这个 effect 只依赖 `checkUpdate`（而它依赖的是模块级稳定函数）⇒ **一辈子只在挂载时跑一次**。
   * 保存地址那一刻 `sourceChanged()` 确实广播了 `sourceMutated()`，但那是发给「读目录的那几页」的；
   * **这一张卡没听**。于是换完源，界面上还挂着旧源（Gitee）问出来的「已是最新版本」。
   *
   * 这一格就是"保存即生效、不许要求重启"覆盖到更新检查的那一半：
   * 代次一变 → 按新地址重问一次；`updateBusy` 会先把标题切成「正在检查…」，
   * 旧结论不会赖在屏幕上装成新答案。
   */
  const sourceRevision = useSourceRevision()
  useEffect(() => {
    if (!pageActive) return
    void checkUpdate()
  }, [checkUpdate, sourceRevision, pageActive])

  /*
   * 自动清理那一格：**只在打开这一页时读一次**（它不参与首屏，也不联网）。
   * 读不出来就留在 `null`（控件禁用 + 把原因摆出来）—— 这一格**不许猜**：
   * 猜出来的默认值迟早与真正在跑清理的那一侧漂开。
   */
  const readAutoClean = useCallback(async () => {
    try {
      setAutoClean(await api.getAutoCleanHistory())
      setAutoCleanErr(null)
    } catch (e) {
      setAutoClean(null)
      setAutoCleanErr(msg('settings.history.readFailed', { detail: errorText(e) }))
    }
  }, [])

  useEffect(() => {
    if (!pageActive) return
    void readAutoClean()
  }, [readAutoClean, clientPrefsRevision, pageActive])

  /** 自动检查那一格：打开这一页时读一次（不联网）。 */
  const readAutoCheckUpdate = useCallback(async () => {
    try {
      setAutoCheckUpdate(await api.getAutoCheckUpdate())
      setAutoCheckErr(null)
    } catch (e) {
      setAutoCheckUpdate(null)
      setAutoCheckErr(msg('settings.history.readFailed', { detail: errorText(e) }))
    }
  }, [])

  useEffect(() => {
    if (!pageActive) return
    void readAutoCheckUpdate()
  }, [readAutoCheckUpdate, clientPrefsRevision, pageActive])

  /** 联网功能那一格：打开这一页时读一次（不联网）。 */
  const readOnline = useCallback(async () => {
    try {
      setOnline(await api.getOnline())
      setOnlineErr(null)
    } catch (e) {
      setOnline(null)
      setOnlineErr(msg('settings.history.readFailed', { detail: errorText(e) }))
    }
  }, [])

  useEffect(() => {
    if (!pageActive) return
    void readOnline()
  }, [readOnline, clientPrefsRevision, pageActive])

  /*
   * 更新分支的下拉候选：当前数据源是内置 Gitee / GitHub 时问后端要仓库分支；
   * 自建 / 自定义源没有统一分支列表（后端回空数组），退回手填输入框。
   * 失败不打断设置页：保持 null，控制权落回输入框。
   */
  useEffect(() => {
    if (!pageActive) return
    if (source?.mode === undefined || online === false) return
    let alive = true
    void api.listPresetBranches().then(
      (list) => {
        if (alive) setBranches(list)
      },
      () => {
        if (alive) setBranches(null)
      },
    )
    return () => {
      alive = false
    }
  }, [source?.mode, online, pageActive])

  /** 开关联网功能：立即落盘，写完拿回传值校准这一格。 */
  const pickOnline = async (next: boolean) => {
    if (onlineBusy) return
    setOnlineBusy(true)
    setOnlineErr(null)
    track('settings.online', { on: next })
    try {
      setOnline(await api.setOnline(next))
      /* 关的时候后端作废了待更新账 —— 重问快照，标题栏那枚胶囊当场消失 */
      await refreshUpdate()
    } catch (e) {
      setOnlineErr(msg('settings.history.writeFailed', { detail: errorText(e) }))
    } finally {
      setOnlineBusy(false)
    }
  }

  /** 更新渠道：打开这一页时读一次盘上那一格（不联网）；读失败保持未读到，不猜正式版。 */
  const readUpdateChannel = useCallback(async () => {
    try {
      const got = await api.getUpdateChannel()
      setChannelPick(got === 'preview' ? 'preview' : 'stable')
      setChannelErr(null)
    } catch {
      setChannelPick(null)
      setChannelErr(msg('settings.advanced.readFailed'))
    }
  }, [])

  useEffect(() => {
    if (!pageActive) return
    void readUpdateChannel()
  }, [readUpdateChannel, pageActive])

  /** 换渠道：落盘成功才移动选中；失败保持盘上那一档并说明原因。 */
  const pickChannel = async (next: 'stable' | 'preview') => {
    if (channelPick === null || channelPick === next || channelBusy) return
    setChannelBusy(true)
    setChannelErr(null)
    try {
      const got = await api.setUpdateChannel(next)
      setChannelPick(got === 'preview' ? 'preview' : 'stable')
      /* 换路时后端把上一路的 pendingUpdate 作废了 —— 重问一次快照，胶囊不挂着旧结论 */
      await refreshUpdate()
      /* 渠道切换 = 软件更新链与预设源链都重问一次；两个动作互不挡。 */
      void checkUpdate()
      sourceMutated()
      deliveryMutated()
      void syncCatalog().catch(() => {})
    } catch (e) {
      setChannelErr(msg('settings.history.writeFailed', { detail: errorText(e) }))
    } finally {
      setChannelBusy(false)
    }
  }

  /** 在系统浏览器里打开 Release 页（**走命令**，不走 `<a>`） */
  const openReleasePage = async (url: string) => {
    try {
      await api.openUrl(url)
    } catch (e) {
      setNote({ text: errorText(e), bad: true })
    }
  }

  /**
   * 开始在应用内下载（标题栏那枚环会接手；这一页只负责发起）。
   *
   * ★ 2026-11-05 双通道：`channel` 是**用户点中的那一路**，必须一路传到底，
   *   否则「尝试测试版」会去下正式版。正式版卡片仍传 `'stable'`。
   */
  const startDownload = async (channel?: 'stable' | 'preview') => {
    try {
      if (channel !== undefined) setPendingChannel(channel)
      await api.startUpdate(channel)
    } catch (e) {
      setNote({ text: errorText(e), bad: true })
    }
  }

  /** 「重启并安装」：本进程随后会退出（装完由脚本重新拉起） */
  const installDownloaded = async () => {
    if (installing) return
    setInstalling(true)
    try {
      await api.installUpdate()
      /*
       * 正常情况下这一行之后进程就没了，界面不复存在。**8 秒后自己回来了** =
       * 进程没退出（或脚本没走到 `open`）—— 把按钮放开，并重新问一次账：
       * 那本账（`run/update-result.json`）会带着失败原因与日志路径回来。
       * 不这么做的话，一次没退出的安装会让按钮永远卡在「正在安装…」。
       *
       * ★ 8s = 安装脚本那一头的上限（等 3s + TERM 0.5s + KILL 0.3s）再留一倍余量。
       *   脚本一结束应用就该退，所以正常情况根本轮不到这颗定时器。
       */
      window.setTimeout(() => {
        setInstalling(false)
        void checkUpdate()
      }, 8_000)
    } catch (e) {
      setInstalling(false)
      setNote({ text: errorText(e), bad: true })
    }
  }

  /*
   * 选云端源 = **立即生效**（作者 2026-10-05：选了没反应让人怀疑没点上）。
   * 乐观把打勾切过去，后端落盘成功就用回传值校准；失败**回到生效的那一档**，
   * 结论讲成人话、技术细节进折叠。
   *
   * **自定义那档不移动打勾**：它选上只是展开输入区（光标落进去），写盘要等
   * 「应用」/ 回车 —— 打勾跟着"我点了什么"走的话，空着 / 没应用 / 探不通
   * 都会让它停在一个没在用的档上。
   *
   * 换到内置源成功 ⇒ 自定义输入区收起（那一档已经不是"正在改的东西"了）。
   */
  const pick = async (next: Mode) => {
    if (next !== 'github' && next !== 'gitee' && next !== 'custom') return
    setNote(null)
    if (next === 'custom') {
      setCustomOpen(true)
      setDraftFocus((n) => n + 1)
      return
    }
    if (busy || source === null) return
    const op = startOp({
      action: 'preset.source.switch',
      target: next,
      debugId: 'preset.source.selector',
    })
    setBusy(true)
    try {
      const got = await api.setPresetSource(next, null, op.id)
      if (got === null) {
        /* 演示后端没有内置源（真机必有）：选内置 = 回到"没配"，如实照做 */
        setSource(null)
        setCustomOpen(false)
        sourceChanged()
        op.end('ok', 'unconfigured')
        return
      }
      setSource(got)
      setCustomOpen(false)
      setNote({ text: msg('settings.advanced.switched', { label: got.label }) })
      await afterSourceChanged()
      op.end('ok', undefined, { modeAfter: got.mode })
    } catch (e) {
      op.end('failed', 'source_switch_failed')
      /* 写失败不动打勾：它永远跟着盘上生效的 source 走 */
      setNote({
        text: msg('settings.advanced.switchFailed', { label: effectiveLabel }),
        bad: true,
        detail: errorText(e),
      })
    } finally {
      setBusy(false)
    }
  }

  /** 切换更新分支（与下载镜像分开，只改读取来源的 ref，不动本地预设文件）。 */
  const applyBranch = (value: string) => {
    if (busy) return
    setBusy(true)
    setNote(null)
    const next = value.trim() === '' ? null : value.trim()
    void api.setPresetBranch(next).then(
      (got) => {
        setSource(got)
        setBranchDraft(got?.branch ?? '')
        setBusy(false)
      },
      (e: unknown) => {
        setNote({ text: errorText(e), bad: true })
        setBusy(false)
      },
    )
  }

  /*
   * 换主题：**立即生效**（与换数据源同一条口径 —— 单选本身就是明确意图，不再要一颗确认键）。
   * 写完 `appStateMutated()` 兜底刷一次快照：桌面端后端也会广播一次，两边都只触发一次重读。
   * 失败**不改单选**：界面显示的必须是盘上真账，把原因说出来就够。
   */
  const pickTheme = async (next: ThemePref) => {
    if (themeBusy) return
    setThemeBusy(true)
    setThemeErr(null)
    track('theme', { to: next })
    try {
      await api.setTheme(next)
      appStateMutated()
    } catch (e) {
      setThemeErr(errorText(e))
    } finally {
      setThemeBusy(false)
    }
  }

  /*
   * 换界面语言：与换主题同一条口径 —— **单选本身就是明确意图**，选了就写、立即生效。
   * 写成功后 `appStateMutated()` 读回新档，`appState.ts` 落地时通知 `i18n` 换语言，
   * 所有用 `useT()` 的地方同帧换字（不用重启）。
   *
   * ★ 失败**不改单选**：界面显示的必须是与盘上一致的那一档，原因讲成人话。
   */
  const pickLocale = async (next: LocalePref) => {
    if (localeBusy) return
    setLocaleBusy(true)
    setLocaleErr(null)
    track('locale', { to: next })
    try {
      await api.setLocale(next)
      appStateMutated()
    } catch (e) {
      setLocaleErr(errorText(e))
    } finally {
      setLocaleBusy(false)
    }
  }

  /*
   * 开关自动清理：**立即生效**（与主题同一条口径 —— 开关本身就是明确的意图）。
   * 写完拿回传值校准这一格；失败**不动开关**，只把原因讲成人话。
   */
  const pickAutoClean = async (next: boolean) => {
    if (autoCleanBusy) return
    setAutoCleanBusy(true)
    setAutoCleanErr(null)
    track('autoCleanHistory', { on: next })
    try {
      setAutoClean(await api.setAutoCleanHistory(next))
    } catch (e) {
      setAutoCleanErr(msg('settings.history.writeFailed', { detail: errorText(e) }))
    } finally {
      setAutoCleanBusy(false)
    }
  }

  /** 开关自动检查：立即生效并落盘，写完拿回传值校准这一格。 */
  const pickAutoCheckUpdate = async (next: boolean) => {
    if (autoCheckBusy) return
    setAutoCheckBusy(true)
    setAutoCheckErr(null)
    track('update.autoCheck', { on: next })
    try {
      setAutoCheckUpdate(await api.setAutoCheckUpdate(next))
      /* 后端关开关时清了 pendingUpdate —— 立刻重问快照，标题栏那枚胶囊当场消失 */
      await refreshUpdate()
    } catch (e) {
      setAutoCheckErr(msg('settings.history.writeFailed', { detail: errorText(e) }))
    } finally {
      setAutoCheckBusy(false)
    }
  }

  /*
   * 「切片」那格的下拉：内置档选上立即生效；「其他应用…」是动作项，走系统对话框挑一个，
   * 挑中 = 存下并切到自定义，取消（`null`）什么都不写。动作本身在 `shared/slicer`，
   * 与「打开模型」框共用一个出口；这里只管禁用与报错。
   */
  const pickSlicer = (raw: string) => {
    if (slicerBusy) return
    setSlicerErr(null)
    if (raw !== SLICER_CHOOSE) {
      void selectSlicer(raw)
      return
    }
    setSlicerBusy(true)
    void (async () => {
      try {
        await selectSlicer(raw)
      } catch (e) {
        setSlicerErr(msg('settings.slicer.pickFailed', { detail: errorText(e) }))
      } finally {
        setSlicerBusy(false)
      }
    })()
  }

  /*
   * 「去系统里改…」（2026-10-16，作者：「还是不要帮我改了……打开系统那个页面给用户
   * 自己去改」）：**我们不替他改**系统默认应用 —— 系统默认是他自己的账，改不改、改成
   * 什么由他在系统那一侧按。这一颗只把他送过去：
   *   macOS  → 打开那份空的示例 `.3mf` 的**「显示简介」窗口**（要过一次「自动化 → 控制访达」
   *            的授权；只把文件夹定位出来不算 —— 作者 2026-10-16 纠过这一条）；
   *   Windows→ 打开「打开方式」那个框。
   * 两边都在壳那一侧，见 `ipc::slicer`。
   *
   * 回来后**开那张图片引导**（`GuideModal`，不是通知）：壳给的那句是"此刻在哪"
   * （成功 = 已打开那份文件的「显示简介」；失败 = 那条错的原话，里面写着手工怎么做），
   * 引导里那两步是"接着怎么点"。前端不复述、不翻译壳给的那句。
   *
   * ★ 失败**照样开这张引导**：他手里的活没变（还是去访达里改那两下）——
   *   权限被拒（他点了「不允许」）是预期内的一条走法，壳那边已经退回去在访达里定位好了。
   *
   * ★★ **拒绝态要给"反悔"的入口**（2026-10-17 作者：「如果用户后悔了，有再次触发的开关吗」）：
   *   macOS 拒过一次就**永远不会再弹**那个授权框（TCC 没有"再问一次"的 API）——
   *   用户反悔的唯一正路是系统设置 → 自动化里把「访达」勾回来。⇒ 错的码是
   *   `PERMISSION_DENIED` 时，在引导里摆一颗「去重新允许」，点了把**那一页**直达打开
   *   （`openAutomationSettings`），他自己勾完回来再点一次「去系统里改…」就走通了。
   */
  const openSystemDefaults = () => {
    if (slicerToSystem) return
    setSlicerToSystem(true)
    api.openDefaultAppSettings().then(
      (hint) => {
        setSlicerToSystem(false)
        setGuideAskGrant(false)
        setGuide(hint)
      },
      (e: unknown) => {
        setSlicerToSystem(false)
        setGuideAskGrant(isAppError(e) && e.code === 'PERMISSION_DENIED')
        setGuide(errorText(e))
      },
    )
  }

  /** 引导里那颗「去重新允许」摆不摆 —— 只有"自动化授权被拒"这一种错才摆 */
  const [guideAskGrant, setGuideAskGrant] = useState(false)

  /** 把用户送到系统设置 → 自动化那一页（勾「访达」那一下还是他自己来） */
  const openAutomationSettings = async () => {
    try {
      await api.openAutomationSettings()
    } catch (e) {
      setNote({ text: errorText(e), bad: true })
    }
  }

  /*
   * 当前生效的那一句账：读不出来 / 没配 / 没有地址 / 地址本身 —— 四种都要说得出。
   *
   * ★ 只说**地址**，不再重复源的名字：名字已经在下拉触发器上（两者显示的永远是同一
   *   条账），再拼一遍就是「Gitee（国内直连）：https://…」那种两截冒号。
   *   读不出来的技术原因挂在这一行的悬停气泡上（`data-tip`），可见的只留一句话。
   */
  const currentText =
    loadErr !== null
      ? tr('settings.advanced.readFailed')
      : source === null
        ? tr('settings.advanced.unconfigured')
        : source.address === ''
          ? tr('settings.advanced.emptyAddress')
          : source.address

  const canSet = draft.trim() !== ''

  /**
   * 失败回执里"现在用的还是 ___"那一格：**照生效的那一条说**。
   *
   * 内置源报名字；自定义报**地址本身**（报"自定义地址"等于没说 —— 人家要修的正是那一串）。
   */
  const effectiveLabel =
    source === null
      ? tr('settings.advanced.defaultSource')
      : source.mode === 'custom'
        ? source.address === ''
          ? tr('settings.advanced.emptyAddress')
          : source.address
        : source.label

  /* 单选只认**盘上真账**：`null` = 这一趟还没读到，不冒充「跟随系统」（不勾任何一档） */
  const currentTheme: ThemePref | null = theme
  const currentLocale: LocalePref | null = localePref

  /*
   * 数据源下拉的选项：两个云端源（名字由内核给）+ 最后一档自定义。
   *
   * ★ 为什么是下拉、不是一排按钮：三段名字都长（「Gitee（国内直连）」/
   *   「GitHub（直连）」/「自定义地址（开发 / 排查）」），一排并排在行右缘装不下 ——
   *   越出行边界的同时，还把左边的「当前：…」压成一条窄缝。下拉的触发器定宽，
   *   长名字在框里省略号解决；哪一条是出厂默认挂在 `note` 上（原来在 `data-tip` 尾巴）。
   */
  const sourceOptions: FieldOption[] =
    source === null
      ? [
          {
            value: SOURCE_UNREAD,
            label:
              loadErr !== null
                ? tr('settings.advanced.readFailed')
                : tr('settings.advanced.unconfigured'),
          },
        ]
      : [
          ...(source.builtin ?? []).map((b) => ({
            value: b.id,
            label: b.label,
            note: b.id === source.defaultMode ? tr('settings.advanced.defaultTag').trim() : undefined,
          })),
          { value: 'custom', label: tr('settings.advanced.customLabel') },
        ]
  /* 打勾的那一档只由盘上的 `source.mode` 给出；源没读到时不猜档 */
  const sourceShow =
    source === null
      ? SOURCE_UNREAD
      : sourceOptions.some((o) => o.value === source.mode)
        ? source.mode
        : (sourceOptions[0]?.value ?? SOURCE_UNREAD)

  /* 「更新分支」下拉：第一项是默认分支（空值 = 用镜像自带分支），后面是远端读到的分支；
     当前分支不在列表里也补上，否则触发器会拿原文显示一个选项里没有的值 */
  const branchOptions: FieldOption[] = [
    { value: '', label: tr('settings.advanced.branchDefault') },
    ...(branches ?? []).map((b) => ({ value: b, label: b })),
    ...(branchDraft !== '' && !(branches ?? []).includes(branchDraft)
      ? [{ value: branchDraft, label: branchDraft }]
      : []),
  ]

  /**
   * **换源之后广播一声**（2026-10-08 作者要求：地址保存即生效，**不许要求重启**）。
   *
   * 做两件事：`sourceMutated()` 让预设页**按新地址重来一遍**（包括允许后台再检查一次
   * 目录 —— 那道"本次运行只检查一次"的刹由收方复位）；`deliveryMutated()` 让所有读
   * 投递面的页面按新目录重读。两个都只是代次，不携带数据。
   */
  const sourceChanged = () => {
    sourceMutated()
    deliveryMutated()
  }

  /**
   * 换源之后**立刻把目录同步一次**（2026-10-30 作者实测：应用完新地址，首页还停在旧目录
   * —— X1C 没图、参数全是「—」，要重启客户端才正常）。
   *
   * 为什么不能只靠 `usePresetData` 里那条换源 effect：它挂在**首页 / 预设页**上，还要过
   * 「本次运行只检查一次」那道闸 —— 换源发生在设置页时，轮不轮得到它得看那两页挂没挂、
   * 谁先跑。这里显式走一遍；**失败不挡保存**（地址已经落盘了），只把原因说出来。
   *
   * 返回 `'same'`（本来同一代）/ `'synced'`（换掉了）/ 其余 = 失败原因那句。
   */
  const syncCatalog = async (): Promise<'same' | 'synced' | string> => {
    try {
      const check = await api.checkRemoteUpdate()
      if (check.upToDate) return 'same'
      /* 读不懂就不换（与预设页同一条规矩）：不落盘，只如实说 */
      if (!check.readable) return 'unreadable'
      await api.applyRemoteUpdate()
      deliveryMutated()
      return 'synced'
    } catch (e: unknown) {
      return isAppError(e) ? e.message : String(e)
    }
  }

  /** 换源成功之后那一步：先报"在了"，同步完再报结果 */
  const afterSourceChanged = async () => {
    sourceChanged()
    setNote({ text: msg('settings.advanced.syncing') })
    const r = await syncCatalog()
    if (r === 'synced' || r === 'same') {
      setNote({ text: msg(r === 'synced' ? 'settings.advanced.synced' : 'settings.advanced.applied') })
      return
    }
    setNote({
      text: msg('settings.advanced.syncFailed', { detail: r }),
      bad: true,
    })
  }

  /*
   * 自定义地址的落盘（先探后写，后端做）。
   *
   * 勾**只有写成功才落到自定义上**，失败原地不动 —— 于是失败之后勾仍在原来那一档，
   * 输入区与错误句留着（地址收回去，人就只能照着报错重敲一遍）。
   */
  const apply = async () => {
    if (busy) return
    const op = startOp({
      action: 'preset.source.switch',
      target: 'custom',
      debugId: 'preset.source.selector',
    })
    setBusy(true)
    setNote(null)
    const address = draft.trim()
    /*
     * **点了「应用」就记**，成不成探通都记：这一行是"我刚才打的那串地址别丢"，
     * 不是"验证通过的地址清单" —— 探不通的那条最需要回来改个字符再试，
     * 丢了就等于要重敲一遍。生效与否看下面那句话，不靠这一行。
     */
    setAddrHistory((prev) => [address, ...prev.filter((x) => x !== address)].slice(0, ADDR_HISTORY_MAX))
    try {
      const got = await api.setPresetSource('custom', address, op.id)
      setSource(got)
      /* 写进去了 `source.mode` 才是 custom，勾自然跟着落过去（不从点击提前改） */
      setCustomOpen(true)
      /* 地址生效了还要**当场把目录同步过来** —— 不然界面停在旧目录直到重启 */
      await afterSourceChanged()
      op.end('ok')
    } catch (e) {
      op.end('failed', 'custom_source_failed')
      setNote({
        text: msg('settings.advanced.applyFailed', { label: effectiveLabel }),
        bad: true,
        detail: errorText(e),
      })
    } finally {
      setBusy(false)
    }
  }

  /* 这一屏真正要画的那几格：**只有真账**（四态由整份快照给，不点播） */
  const upd = update
  const hasUpdate = upd?.hasUpdate === true
  /* 快照里的 `url` 可能显式是 `null`（后端 `Option` 序列化）—— 统一收成 `undefined` */
  const releaseUrl = hasUpdate ? (upd?.url ?? undefined) : undefined
  /* 「这次没查成」的原因：本次命令抛的在前，快照里记的在后；成功时是 `null` */
  const updateFailure =
    updateErr ?? (upd !== null && !upd.checked.ok ? (upd.checked.reason ?? null) : null)
  /**
   * 双通道候选（2026-11-05）：**只有用户主动点「重新检查」才拿得到**。
   * 后端已把正式版排第一，前端再排一次 —— 「正式版优先」是界面契约，
   * 不依赖网络返回顺序。空数组 = 老后端 / 没查到，界面退回原来那一颗按钮。
   */
  const channels = (upd?.candidates ?? [])
    .slice()
    .sort((a, b) => (a.channel === 'stable' ? 0 : 1) - (b.channel === 'stable' ? 0 : 1))

  /* 正在搬字节的那一态（有它就把所有下载入口禁掉：后端会如实拒第二遍） */
  const transferring =
    updateState?.state === 'downloading' || updateState?.state === 'paused' ? updateState : null
  const transferredPct =
    transferring !== null && transferring.total > 0
      ? `${Math.round((transferring.received / transferring.total) * 100)}%`
      : '…'

  /*
   * ★ 2026-11-10：原来这里有一条 `compactUpdate`（只有两行时动作条竖向居中）。
   *   那一块现在是不带卡的英雄带（`.updBand`），左列与右列都按 `align-items: center`
   *   走，不再分"两行 / 多一段"两档 —— 判据少一个，版面也不会跳。
   */

  /*
   * 「查看更新」跳哪儿：**跟着这页下面选的数据源走**（作者 2026-10-13：
   * 「我那个不是有个自定义的数据源吗？我选哪一个它就可以点击跳转到我哪一个」）。
   * 自定义源就用自定义地址，云端源用 release.json 给的那条。
   *
   * ★ 产品里这条规则应由 `check_software_update` 一起给（release.json 本来就是按源取的），
   *   这里把它在演示里摆出来；搬回产品时随那两条命令一起定稿。
   */
  const jumpUrl =
    source?.mode === 'custom' && source.address !== '' ? source.address : releaseUrl

  /*
   * 「发现新版本」那一行画什么（2026-11-10）。
   *
   * 候选只在主动检查时才带得回来；带了就按「更新渠道」选中的那一路画**一条**，
   * 没带就退回普通那次检查的那一条（`upd`）。两种情形共用同一段版面，
   * 所以先把它们归成同一个形状 —— 下面的 JSX 里不再分叉。
   */
  /*
   * 选哪一路就只画哪一路 —— **不拿另一路顶上**。
   * 旧写法 `?? channels[0]` 会在"选了正式版、但只有测试版候选"时把测试版那张卡摆出来，
   * 于是正式版页签下写着测试版的号。选中的那一路没有候选，就是"这一路没有新版本"。
   */
  const picked = channels.find((c) => c.channel === channelPick)
  const found =
    picked !== undefined
      ? {
          channel: picked.channel,
          version: picked.version,
          notes: picked.notes,
          canInstall: picked.asset !== undefined,
          url: picked.url,
        }
      : channelPick === 'stable' && hasUpdate
        ? {
            /* 老后端 / 这次没带回候选：顶层那六个字段只按**正式版**判定，挂在正式版下 */
            channel: 'stable' as const,
            version: upd?.latestVersion ?? '—',
            notes: upd?.notes,
            canInstall: upd?.asset !== undefined,
            url: jumpUrl,
          }
        : null
  /** 当前选中那一路到底有没有新版（标题与版本行都按它，不按另一路） */
  const channelHasUpdate = found !== null
  /* 这一版**已经下好了**：后端 `Ready` 里带着版本与通道，两格都对上才算 */
  const foundReady =
    found !== null &&
    updateState?.state === 'ready' &&
    updateState.version === found.version &&
    (picked === undefined || updateState.channel === picked.channel)
  /* 正在下**这一版**（通道未知时也认：离开页面又回来时宁可显示进度，也不假装没在下） */
  const foundMoving =
    found !== null &&
    transferring !== null &&
    (pendingChannel === null || pendingChannel === found.channel)
  /** 有候选但没有任何可点的动作 ⇒ 不说「发现新版本」，避免骗用户去点不存在的按钮 */
  const foundCanAct =
    found !== null &&
    (installing ||
      foundReady ||
      foundMoving ||
      found.canInstall ||
      found.url !== undefined ||
      (hasUpdate && jumpUrl !== undefined))

  /*
   * 这一页的根（`.page`）= 「顶栏页签以下那一整块」。交给模态框当 `host`，
   * 遮罩 `absolute inset:0` 才会铺满这一块（与 `PagePresets` 的 `pageEl` 同一个做法）。
   * 只在「最近删除」那个框上用得到 —— 列表搬进框里之后（2026-10-29）。
   */
  const [pageEl, setPageEl] = useState<HTMLDivElement | null>(null)

  /*
   * 离开这一页再回来 ⇒ 把"敞着、但什么都没写进去"的自定义编辑区收回去。
   *
   * 页签是**常驻挂**的（`PageSlot` 只切 `data-hidden`，见 `App.tsx` 那段注释）：
   * 不主动收的话，切去别的页再回来，输入框仍空着、编辑区仍敞着 —— 而盘上一格没变，
   * 界面看着像"自定义那一档还没生效"。
   *
   * 只收**空着**的那一种：真打了字还没点应用的不动（那是人家正在填的东西，收掉等于删稿）。
   */
  useEffect(() => {
    const slot = pageEl?.closest('[data-hidden]')
    if (!(slot instanceof HTMLElement)) return
    let hidden = slot.hasAttribute('data-hidden')
    const mo = new MutationObserver(() => {
      const now = slot.hasAttribute('data-hidden')
      if (hidden && !now && draft.trim() === '') {
        setCustomOpen(false)
        setDraft(source?.mode === 'custom' ? source.address : '')
      }
      hidden = now
    })
    mo.observe(slot, { attributes: true, attributeFilter: ['data-hidden'] })
    return () => mo.disconnect()
  }, [pageEl, draft, source])

  /* 右栏滚动容器：搜索效果与左目录都认它（左目录里那颗 ref 由 SideNav 收） */
  const mainRef = useRef<HTMLElement | null>(null)
  /* 右栏里那层**整块正文**：点目录的动画在这层上做 `transform`（见 `SideNav` 的 `glide`） */
  const mainBodyRef = useRef<HTMLDivElement | null>(null)

  /*
   * **从别处跳进来的落点**（2026-11-04 作者：「点了之后是跳过去，然后滚动定位到那个
   * 开关位置」）。
   *
   * 全部交给 `locateAnchor`：按帧等这一页真的在屏上（`PageSlot` 常驻挂着 `hidden`，
   * 切页签那一刻量到的 rect 全是 0）→ 滚到那一行 → 铺绿底 → 停 10 秒淡出。
   * 等不到（搜索把它筛掉了 / id 写错）它自己会放弃，不猜、不滚错位置。
   *
   * ★ 返回的叫停函数交给 effect 的清理：连点两下、或直接切走页签都不会留着旧的
   *   高亮动画和 rAF。
   */
  useEffect(() => {
    if (target == null) return
    return locateAnchor(target.id, { align: 'start', offset: -28 })
  }, [target])

  /* 分段控件下面那句小字：只说**当前选中的那一档**是什么意思（三档的说明不再同时铺开） */
  const themeRow = THEME_CHOICES.find((c) => c.id === currentTheme)
  const localeRow = LOCALE_CHOICES.find((c) => c.id === currentLocale)

  /* ---------- 页头搜索（2026-10-30，a11 的搜索框补进产品） ----------
   * 只做**视图过滤**：按行文字命中决定显不显示，一个命令都不发、不写 AppState。
   * 行用 inline style 藏（React 没声明过 style.display，重渲染不会把它抹掉）；
   * 章节整块没命中就藏，左目录跟着藏（否则目录里会留一堆点进去是空的项）。 */
  const [q, setQ] = useState('')
  const [hiddenSecs, setHiddenSecs] = useState<string[]>([])
  const [noHit, setNoHit] = useState(false)

  useEffect(() => {
    const el = mainRef.current
    if (el === null) return

    const term = q.trim().toLowerCase()
    const hidden: string[] = []

    el.querySelectorAll<HTMLElement>('[data-sec]').forEach((sec) => {
      let hit = 0
      Array.from(sec.children).forEach((child) => {
        const node = child as HTMLElement
        /* 卡片头（`data-head`，含 h2/h3）不参与命中判断，也不藏 —— 卡还在，只是行被筛掉 */
        if (node.tagName === 'H2' || node.hasAttribute('data-head')) return
        const on = term === '' || (node.textContent ?? '').toLowerCase().includes(term)
        node.style.display = on ? '' : 'none'
        if (on) hit += 1
      })
      const show = term === '' || hit > 0
      sec.style.display = show ? '' : 'none'
      if (!show) hidden.push(sec.id)
    })

    setHiddenSecs(hidden)
    setNoHit(term !== '' && hidden.length === el.querySelectorAll('[data-sec]').length)
  }, [q])

  return (
    <div className={s.page} ref={setPageEl}>
      {/* 深色星河（浅色档自己不渲染）：铺在整页底下，见 `GalaxyBackdrop` 头注 */}
      <GalaxyBackdrop />
      <header className={s.head}>
        <h1 className={s.title}>{tr('settings.title')}</h1>
        <label className={s.search}>
          <Icon name="search" size={14} />
          <input
            type="search"
            value={q}
            onChange={(e) => setQ(e.target.value)}
            placeholder={tr('settings.search')}
            aria-label={tr('settings.search')}
          />
        </label>
      </header>

      <div className={s.body}>
        {/* 左目录自己一个组件：滚动路径上只重画这 13 行，正文不参与（见 `SideNav` 头注） */}
        <SideNav
          boxRef={mainRef}
          contentRef={mainBodyRef}
          hidden={hiddenSecs}
          version={appVersion}
        />

        <main className={s.main} ref={mainRef}>
          {noHit && <p className={s.note}>{tr('settings.searchEmpty')}</p>}
          {/*
           * 正文整块套一层（2026-11-01）：点目录那一下的动画**不靠改 scrollTop**，
           * 而是把这层做 `transform` 位移（合成器上跑，见 `SideNav` 的 `glide`）。
           * 别把这一层去掉 —— 去掉了那个动画就只剩"改滚动位置"那条慢路。
           */}
          <div className={s.mainBody} ref={mainBodyRef}>
      {/*
       * 软件更新 —— **a07 提到第一块**（作者 2026-10-13：「有没有必要放在最上面」）。
       * 这一块与预设页的「读不懂」提示是两条链，两个事实不许混成一句话（见文件头）。
       *
       * 卡内一层：**状态在左、动作在右上**（作者看了两版后的裁决：
       * 「他应该放到上面呀…我就觉得他这个位置放在这不舒服」—— 按钮吊在卡片底下
       * 显得空、也够不着）。说明块仍封顶可滚，长文案不会把按钮挤下去。
       */}
      {/*
       * ★ 2026-11-10：这一块**不在卡里**（作者：「把更新的放在外面放在最上面，右侧也加一个
       *   相关的图片或者 svg」）。它是整页最上面的一条英雄带：左边标题 + 状态 + 版本，
       *   右边是按钮组和一枚更新插画；下面那些卡才是"设置项"。
       *   仍然挂在 `#upd` / `[data-sec]` 上 —— 左目录第一项、搜索、深链都还认它。
       */}
      {/*
       * 软件更新（2026-11-10 第三版，照参考稿）：
       *
       *   ① 抬头（英雄带）：**不套卡**，直接坐在页面背景上 —— 标题 / 状态 / 当前版本，
       *      右上角一枚插画 + 化开的光晕（作者：「不要套卡片，就直接放在背景」）。
       *   ② 紧跟一张卡：发现新版本（只摆选中的那一路）→ 更新检查 → 自动检查更新
       *      → 更新渠道（分段控件切正式版 / 测试版）。
       *
       * ★ 候选从"两张卡"收成"一行"（作者：「只显示一个，用切片的去切换正式版测试版，
       *   文案也是用立即更新这种按钮、发现新版本这种文案」）。
       */}
      <section className={s.updBand} id="upd" data-sec aria-label={tr('settings.update.title')}>
        <div className={s.updHero}>
          <div className={s.updateRow}>
            {/*
             * 标题那一行（2026-11-10 第五版，作者：「标题大一点、上一点，检查更新跟着标题
             * 右侧」）：大标题与那颗按钮同一条横线，下面才是状态 / 版本 / 说明。
             */}
            <div className={s.updTitleRow}>
              <h2 className={s.updTitle}>{tr('settings.update.title')}</h2>
              <Btn disabled={updateBusy} onClick={() => void checkUpdate()}>
                {updateBusy ? tr('settings.update.checking') : tr('settings.update.recheck')}
              </Btn>
            </div>
            <div className={s.updateHeadline}>
              {updateBusy ? (
                <span className={s.updateIdle}>{tr('settings.update.checking')}</span>
              ) : channelHasUpdate ? (
                <span className={s.updateFresh}>{tr('settings.update.hasNew')}</span>
              ) : channelPick !== null && upd !== null && upd.checked.ok ? (
                /* 「已是最新」是**好消息**（作者 2026-10-05：字体要绿的）；
                   「没查到」才是灰的（不是坏消息，是不知道）。
                   ★ 只有 `checked.ok` 才配说"已是最新"：失败 / 从没查过都算"不知道"。
                   ★ 按**选中那一路**判：选了正式版、只有测试版候选时，这里仍是"已是最新"。 */
                <span className={s.updateLatest}>{tr('settings.update.latest')}</span>
              ) : (
                <span className={s.updateIdle}>{tr('settings.update.unknown')}</span>
              )}
            </div>

            {/* 版本对照：当前 → 最新。当前版本一定拿得到（来自构建期） */}
            <p className={s.current}>
              {channelHasUpdate && found !== null
                ? tr('settings.update.versionTo', {
                    version: appVersion || '—',
                    latest: found.version,
                  })
                : tr('settings.update.version', { version: appVersion || '—' })}
              {clientIdentity.buildKind !== null && (
                <span
                  className={s.badge}
                  data-on={clientIdentity.buildKind === 'dev' ? 'true' : undefined}
                >
                  {clientBuildLabelOf(clientIdentity.buildKind, appVersion, tr) ??
                    tr('settings.update.buildInstalled')}
                </span>
              )}
            </p>

            {/* 更新说明只画在下面的「发现新版本」卡里（紧挨「立即更新」），这里不再重复 */}

            {!updateBusy && updateFailure !== null && (
              <p className={s.fieldNote}>
                {tr('settings.update.failed', { detail: updateFailure })}
              </p>
            )}
            {!updateBusy && updateFailure === null && upd === null && (
              <p className={s.fieldNote}>{tr('settings.update.hint')}</p>
            )}
          </div>

          {/* 右侧只剩插画（按钮已经跟到标题右边去了，见 `updTitleRow`） */}
          <div className={s.updAside}>
            <UpdateArt />
          </div>
        </div>

        <div className={s.section}>
          {/* 发现新版本：**只摆选中的那一路** */}
          {found !== null && (
            <div className={s.foundRow}>
              {foundCanAct && (
                <span className={s.foundIcon} aria-hidden="true">
                  <Icon name="download" size={17} />
                </span>
              )}
              <div className={s.foundText}>
                <div className={s.foundTitle}>
                  {foundCanAct
                    ? tr('settings.update.found', { version: found.version })
                    : tr('settings.update.foundNoAction', { version: found.version })}
                </div>
                {found.notes !== undefined && found.notes !== '' && (
                  /* 一行封顶：说明再长也不动卡片高度；被省略号截断时悬停看全文 */
                  <p className={s.foundNote} data-tip={found.notes}>
                    {found.notes}
                  </p>
                )}
                {found.channel === 'preview' && (
                  <p className={s.foundNote}>{tr('settings.update.previewNote')}</p>
                )}
              </div>
              <div className={s.foundAction}>
                {/*
                 * 「查看更新」用 `api.openUrl`，**不用 `<a target="_blank">`**：
                 * Tauri 的 webview 没开 opener 权限，`<a>` 点了什么都不发生。
                 * 没有新版就不摆这一颗（作者 2026-11-06）。
                 */}
                {hasUpdate && jumpUrl !== undefined && (
                  <Btn onClick={() => void openReleasePage(jumpUrl)}>
                    {tr('settings.update.view')}
                  </Btn>
                )}
                {installing ? (
                  <Btn disabled>{tr('settings.update.installing')}</Btn>
                ) : foundReady ? (
                  /* 这一版已经下好 ⇒ 只可能是「重启并安装」，再点不会重下 */
                  <Btn variant="accent" onClick={() => void installDownloaded()}>
                    {tr('update.install')}
                  </Btn>
                ) : foundMoving ? (
                  <Btn disabled>
                    {tr('settings.update.downloading', { pct: transferredPct })}
                  </Btn>
                ) : found.canInstall ? (
                  <Btn
                    variant="accent"
                    disabled={updateBusy || transferring !== null}
                    onClick={() => void startDownload(picked?.channel)}
                  >
                    {tr('settings.update.install')}
                  </Btn>
                ) : found.url !== undefined ? (
                  <Btn onClick={() => void openReleasePage(found.url ?? '')}>
                    {tr('settings.update.view')}
                  </Btn>
                ) : null}
              </div>
            </div>
          )}

          {/* 自动检查更新：偏好（不是动作），所以单独一行、不挤进上面那条动作条 */}
          <div className={`${s.field} ${s.fieldRow}`}>
            <div className={s.fieldText}>
              <div className={s.fieldTitle}>
                {tr('settings.update.autoCheck')}
                <Tip text={tr('settings.update.autoCheckHint')} />
              </div>
              <p className={s.current}>
                {channelPick === 'preview'
                  ? tr('settings.update.autoCheckNotePreview')
                  : tr('settings.update.autoCheckNote')}
              </p>
            </div>
            <Switch
              checked={autoCheckUpdate ?? false}
              ariaLabel={tr('settings.update.autoCheck')}
              onChange={(v) => void pickAutoCheckUpdate(v)}
              disabled={autoCheckUpdate === null || autoCheckBusy}
            />
          </div>
          {autoCheckErr !== null && (
            <p className={`${s.note} ${s.noteBad}`}>{say(autoCheckErr)}</p>
          )}

          {/*
           * 更新渠道：选中态只认用户点过哪一颗。候选行仍可回退到另一路展示，
           * 但那不能反过来改写这一格的选中状态 —— 否则只有测试版候选时，点正式版会被顶回去。
           */}
          <div className={`${s.field} ${s.fieldRow}`}>
            <div className={s.fieldText}>
              <div className={s.fieldTitle}>
                {tr('settings.update.channelLabel')}
                <Tip text={tr('settings.update.channelNote')} />
              </div>
            </div>
            <div
              className={s.seg}
              role="radiogroup"
              aria-label={tr('settings.update.channelLabel')}
            >
              {CHANNEL_CHOICES.map((c) => (
                <button
                  key={c.id}
                  type="button"
                  role="radio"
                  aria-checked={channelPick === c.id}
                  disabled={channelPick === null || channelBusy}
                  onClick={() => {
                    track('update.channel', { to: c.id })
                    void pickChannel(c.id)
                  }}
                >
                  {tr(c.label)}
                </button>
              ))}
            </div>
          </div>
          {channelErr !== null && (
            <p className={`${s.note} ${s.noteBad}`}>{say(channelErr)}</p>
          )}

          {/*
           * 「上次更新没成」+ **安装日志在哪儿**：安装脚本在应用退出之后才跑，那时界面上
           * 没有任何东西能报错；下一次启动由 `update_check::startup` 把那本账迁进快照。
           *
           * ★★ 判空是 `!= null`，**不是 `!== undefined`**（2026-11-18 白屏那一刀）。
           * 后端 `last_result` 是 `Option`，没那本账时**序列化成 `null`**（不是缺键）——
           * 只判 `undefined` 时 `null` 会一路走到 `!null.ok`，抛
           * `Cannot read properties of null`。这一页是**常驻挂载**的，一抛就整窗白。
           */}
          {update?.lastResult != null && !update.lastResult.ok && (
            <p className={s.fieldNote}>
              {tr('settings.update.lastFailed', {
                detail: update.lastResult.reason,
                log: update.installLog,
              })}
            </p>
          )}
        </div>
      </section>

      {/*
       * 外观（2026-10-12 深色模式那一刀）：三档单选 —— 跟随系统 / 浅色 / 深色。
       * 选上**立即生效**（与下面的数据源同一条口径）；真正落地的是 `<html data-theme>`
       * （`state/appState.ts` 的 applyTheme），这一页只把"用户选了哪一档"写进 AppState。
       *
       * ★ a07：整行都是 `<label>`（说明文字也能点），标记换成自绘墨点（见 CSS 头注释）。
       */}
      <section className={s.section} id="appearance" data-sec aria-label={tr('settings.appearance.title')}>
        <SectionHead
          icon="theme"
          title={tr('settings.appearance.title')}
          desc={tr('settings.appearance.desc')}
        />

        {/* 2026-10-30：三行竖排单选 → 一行分段控件（作者：「一条一条的参数、选项太多了」）。
            分段下面那一句只讲**当前这一档**什么意思，不再把三档的说明同时铺开。 */}
        <div className={`${s.field} ${s.fieldRow}`}>
          <div className={s.fieldText}>
            <div className={s.fieldTitle}>
              {tr('settings.theme.label')}
              {themeRow !== undefined && <Tip text={tr(themeRow.hint)} />}
            </div>
          </div>
          <div className={s.seg} role="radiogroup" aria-label={tr('settings.theme.label')}>
            {THEME_CHOICES.map((row) => (
              <button
                key={row.id}
                type="button"
                role="radio"
                aria-checked={currentTheme === row.id}
                disabled={themeBusy}
                onClick={() => void pickTheme(row.id)}
              >
                {tr(row.label)}
              </button>
            ))}
          </div>
        </div>

        {themeErr !== null && (
          <p className={`${s.note} ${s.noteBad}`}>
            {tr('settings.theme.failed', { detail: themeErr })}
          </p>
        )}

        {/*
         * 界面语言（2026-10-25）：三档单选，与主题并排在同一块「外观」下。
         * ★ 这一行的文案走字典（`tr`）—— 切到 English 之后它自己先变英文，
         *   这一页其余句子还在阶段 1 的迁移清单里（还没搬）。
         */}
        <div className={`${s.field} ${s.fieldRow}`}>
          <div className={s.fieldText}>
            <div className={s.fieldTitle}>
              {tr('settings.locale.label')}
              {localeRow !== undefined && <Tip text={tr(localeRow.hint)} />}
            </div>
          </div>
          <div className={s.seg} role="radiogroup" aria-label={tr('settings.locale.label')}>
            {LOCALE_CHOICES.map((row) => (
              <button
                key={row.id}
                type="button"
                role="radio"
                aria-checked={currentLocale === row.id}
                disabled={localeBusy}
                onClick={() => void pickLocale(row.id)}
              >
                {tr(row.label)}
              </button>
            ))}
          </div>
        </div>

        {localeErr !== null && (
          <p className={`${s.note} ${s.noteBad}`}>
            {tr('settings.locale.failed', { detail: localeErr })}
          </p>
        )}
      </section>

      {/*
       * 切片（2026-10-13 作者口径）：「打开模型」默认交给哪个切片软件。
       *
       * ★ 2026-10-13 第二刀：三档单选改成**下拉**（作者：「这个后续可能有更多的呢，
       *   改成那种下拉菜单…看项目之前用的是什么样的，可以去复用」），并多一条
       *   「其他应用…」：走系统对话框从磁盘挑一个（作者：「也可以打开软件去指定呀…
       *   就像比如说 macOS 打开那个文件管理器的时候，就在 application」）。
       *   「打开模型」的框里还能「仅这一次」临时换（不写回这里）。
       *
       * ★ 2026-10-13 第三刀：第一版用的原生 `<select>`（作者看截图：「这个下拉菜单
       *   也太简易了，整得太原生了，你得按照我们之前用过的下拉菜单去做复用」）——
       *   换成**自绘下拉共用件 `SelectField`**（`shared-ui/field`，"打开模型"框里那只
       *   一并换；BBS 抽屉那两颗是同一天同一个改法）。
       */}
      <section className={s.section} id="slicer" data-sec aria-label={tr('settings.slicer.title')}>
        <SectionHead
          icon="box"
          title={tr('settings.slicer.title')}
          desc={tr('settings.slicer.desc')}
        />

        {/* 2026-10-30：一行 —— 左边标题与"现在指向谁"，右边下拉 + 「去系统里改…」。
            完整路径太长不进弹层，仍摆在标题下面一行。 */}
        <div className={`${s.field} ${s.fieldRow}`}>
          <div className={s.fieldText}>
            <div className={s.fieldTitle}>
              {tr('settings.slicer.label')}
              <Tip text={tr('settings.slicer.note')} />
            </div>
            {/*
             * 「跟随系统默认」那一档（2026-10-16）：名字里没有应用名，把它在这台机器上
             * **指谁**摆在标题下面（与弹层里那条 note 是同一句话，`systemSlicerLine`）。
             */}
            {/*
             * 「去系统里改…」2026-10-30 从右侧搬到这里（作者：「这个去系统里改这个按钮，
             * 我不喜欢放在这里吧，反正就是不舒服」）—— 原来它和下拉并排挤在右缘，
             * 两个"框"抢同一块地方、没有主次。现在它退成**说明尾巴上的一条文字链接**：
             * 句子还在这行里，动作缩到最小。
             */}
            {slicerView.shown === 'system' && (
              <p className={s.slicerHint}>
                {slicerView.systemLine}
                <button
                  type="button"
                  className={s.inlineLink}
                  disabled={slicerToSystem}
                  onClick={openSystemDefaults}
                >
                  {tr('settings.slicer.toSystem')}
                </button>
              </p>
            )}
            {slicerView.customApp !== null && (
              <p className={s.slicerHint}>
                {tr('settings.slicer.customHandoff', {
                  name: slicerView.customApp.name,
                  path: slicerView.customApp.path,
                })}
              </p>
            )}
          </div>

          <div className={s.ctl}>
            {/* 外面这层只为定宽：共用件的 `.wrap` 是 inline-flex，自己不会伸 */}
            <span className={s.slicerPick}>
              <SelectField
                label={tr('settings.slicer.label')}
                options={slicerView.options}
                value={slicerView.shown}
                disabled={slicerBusy}
                onChange={pickSlicer}
              />
            </span>
          </div>
        </div>

        {/*
         * 引导（2026-10-17 作者：「能不能做一个不再显示的选项……然后设置里面能解开，显示引导的」）。
         *
         * 管的就是"参数保存成功 → 该回切片器重切一次"那一屏（`guide/ResliceNotice`）。
         * ★ 它与那一屏里的「不再显示」**是同一个开关**（`guide/guidesPref` 里那个键），
         *   不是第二份偏好 —— 一处关、处处关；这一格是把它**重新打开**的地方。
         *   **参数页与校准页共用**（同一个组件，同一个键）。
         *
         * ★ 2026-11-09 并进「切片与引导」：它本来就只讲"保存完回切片器重切"这一趟，
         *   之前自己占一章（一整行 + 一个目录项），比它管的事还重。
         *
         * 写盘**立即生效**（与主题 / 自动清理那几格同一条口径 —— 开关本身就是明确的意图）；
         * 默认（没设过）是**显示**：只有用户明确关掉才不弹。
         */}
        <div className={`${s.field} ${s.fieldRow}`}>
          <div className={s.fieldText}>
            <div className={s.fieldTitle}>
              {tr('settings.guides.label')}
              <Tip text={tr('settings.guides.note')} />
            </div>
          </div>
          <Switch
            checked={showGuides}
            ariaLabel={tr('settings.guides.label')}
            onChange={setShowGuides}
          />
        </div>

        {/*
         * 操作引导（2026-11-30）：与上面那格**两件事** —— 那一格管"保存后回切片器重切"
         * 那一屏，这一格管页面上贴目标按钮的悬浮提示与首页左上角那枚教程入口。
         *
         * ★ 关掉再打开 = 从头再走一遍（`useOnboardPref` 里那条），所以「重看引导」
         *   只在开着的时候摆 —— 关着的时候开关本身就能重来，不必两处入口。
         */}
        <div className={`${s.field} ${s.fieldRow}`}>
          <div className={s.fieldText}>
            <div className={s.fieldTitle}>
              {tr('settings.onboard.label')}
              <Tip text={tr('settings.onboard.note')} />
              {showOnboard && guideDone && onReplayGuide !== undefined && (
                <button type="button" className={s.inlineLink} onClick={onReplayGuide}>
                  {tr('settings.onboard.replay')}
                </button>
              )}
            </div>
          </div>
          <Switch
            checked={showOnboard}
            ariaLabel={tr('settings.onboard.label')}
            onChange={setShowOnboard}
          />
        </div>

        {slicerErr !== null && (
          <p className={`${s.note} ${s.noteBad}`}>{say(slicerErr as Text)}</p>
        )}
      </section>

      {/*
       * 后处理（2026-11-09 合并大类；2026-11-10 改成一叠卡）：
       *
       *   `.group`（透明壳，左目录里的一项）
       *     ├ 卡 1：后处理模式那四行 + 末尾那颗「重置后处理状态」
       *     ├ 卡 2：校准与补偿
       *     └ 卡 3：热床预涂胶（橙卡）
       *
       * ★ 三张卡而不是一张大卡：这一段里既有常规偏好又有会改 G-code 的参数，
       *   还有危险动作 —— 分成三张卡，扫一眼就知道"哪一块是哪种事"。
       * ★ `.group` 只是给 scrollspy / 搜索一个"这一类从哪到哪"的范围。
       */}
      <div id="postproc" data-sec className={s.group}>
        <PostprocModeSection />
        <CalibSection nested />
        <UnderSupportSection nested />
        <BedGlueSection nested />
      </div>

      {/* 预设：自己一张卡（`PresetsSection` 自带卡片头） */}
      <div id="presets" data-sec className={s.group}>
        <PresetsSection />
      </div>

      {/*
       * **备份与恢复**（2026-10-17；2026-11-09 把「最近删除」并进来）。
       *
       * 一个 zip = 这台机器的全部家当：设置（app-state）、目录（catalog）、
       * **全部用户预设 toml（含导入的）**、**修改历史**、云端基准与原文镜像、执行归档。
       * 云端下载区原件 / 日志 / 导出产物不进（那些能重新拿到）。
       *
       * 恢复 = **全量覆盖**（备份里有的一律覆盖、被管的几棵树里备份没有的删掉）——
       * 想回到"某个时间点"就**多留几份备份、挑哪一份恢复**，而不是在一份里挑文件
       * （同名文件"选哪一份"没有天然答案，那是另一整套冲突解决界面）。
       *
       * ★ 2026-11-09：一行一颗按钮。原来那两行（备份 / 从备份恢复）+ 两段说明
       *   全收进 `BackupModal` —— 作者要的是"合并成同一个按钮"与文字极简；
       *   但**行标题与 `?` 留着**（那是"这一项是什么"，不是说明文字，省不得）。
       * ★ 「最近删除」原来自己一章（一行 + 一个目录项），现在就是这一类的第二行：
       *   一个备份、一个回收站，都是"把东西找回来"。
       */}
      <div id="backup" data-sec className={s.group}>
        <section className={s.section} aria-label={tr('settings.backup.title')}>
          <SectionHead
            icon="download"
            title={tr('settings.backup.title')}
            desc={tr('settings.backup.desc')}
          />

          {/*
           * 标准一行：左标题 + `?`，右按钮。
           * ★ 2026-11-09 作者圈着左边那块空白：「这个肯定是需要的」—— 说明可以短，
           *   标题与那颗 `?` 不能省（见 eslint 的 `SETTINGS_TITLE_NEEDS_TIP`）。
           */}
          <div className={`${s.field} ${s.fieldRow}`}>
            <div className={s.fieldText}>
              <div className={s.fieldTitle}>
                {tr('settings.backup.doLabel')}
                <Tip text={tr('settings.backup.tip')} />
              </div>
            </div>
            <div className={s.ctl}>
              <Btn onClick={() => setBackupOpen(true)}>{tr('settings.backup.do')}</Btn>
            </div>
          </div>

          <RecoverySection host={pageEl} nested />
        </section>
      </div>

      {/*
       * 数据与维护（2026-11-09 合并大类）：预设位置 + 自动清理执行记录 + 清理与卸载。
       *
       * ★ 「执行记录」原来自己一章，现在并进这里 —— 它管的是"盘上那三件套攒久了
       *   要不要自动清"，与「预设位置」「清理数据」是同一件事（这块盘怎么维护）。
       *   措辞刻意**只说"最近 20 条"**，不写"存几天"：清理不按日历天数走
       *   （那会让"停用一个月再回来"的用户连最后一次的记录一起丢），这个口径说不出来。
       *   也不写"清了多少"——清理是静默的，界面不报账。
       *
       * ★ 行由这一页画（这一格的状态住这里），`DataSection` 只提供外壳与
       *   「清理与卸载」那一块 —— 所以走 children。
       */}
      <div id="data" data-sec className={s.group}>
        <DataSection host={pageEl}>
          <div className={`${s.field} ${s.fieldRow}`}>
            <div className={s.fieldText}>
              <div className={s.fieldTitle}>
                {tr('settings.history.label')}
                <Tip text={tr('settings.history.note')} />
              </div>
            </div>
            <Switch
              checked={autoClean ?? false}
              ariaLabel={tr('settings.history.label')}
              onChange={(v) => void pickAutoClean(v)}
              disabled={autoClean === null || autoCleanBusy}
            />
          </div>

          {autoCleanErr !== null && (
            <p className={`${s.note} ${s.noteBad}`}>{say(autoCleanErr)}</p>
          )}
        </DataSection>
      </div>

      <section className={s.section} id="advanced" data-sec aria-label={tr('settings.advanced.title')}>
        <SectionHead
          icon="params"
          title={tr('settings.advanced.title')}
          desc={tr('settings.advanced.desc')}
        />

        {/* 联网功能：管的是"这个程序出不出网"，所以摆在高级设置最上面 */}
        <div className={`${s.field} ${s.fieldRow}`}>
          <div className={s.fieldText}>
            <div className={s.fieldTitle}>
              {tr('settings.online.label')}
              <Tip text={tr('settings.online.hint')} />
            </div>
            <p className={s.current}>{tr('settings.online.note')}</p>
          </div>
          <Switch
            checked={online ?? false}
            ariaLabel={tr('settings.online.label')}
            onChange={(v) => void pickOnline(v)}
            disabled={online === null || onlineBusy}
          />
        </div>
        {onlineErr !== null && <p className={`${s.note} ${s.noteBad}`}>{say(onlineErr)}</p>}

        {/* 一行：左标题 + 「当前：…」，右侧一只下拉。下面那句就是"现在用的是哪一个"（原在章末） */}
        {/* 联网功能关着 ⇒ 整行灰掉：数据源是联网的从属设置，闸关了就不给改 */}
        <div className={`${s.field} ${s.fieldRow} ${online === false ? s.sourceOff : ''}`}>
          <div className={s.fieldText}>
            <div className={s.fieldTitle}>
              {tr('settings.advanced.sourceLabel')}
              {/*
                2026-11-04：补上那颗 `?`（闸 `SETTINGS_TITLE_NEEDS_TIP` 抓出来的）。
                上一版这里一个说明都没有 —— 因为"现在用的是哪一个"已经常显在下面，
                就没有再加一句。但那行常显说的是**状态**，不是**这一项怎么用**
                （内置地址 / 自定义地址各是什么、换源会不会重下），两件事，不是一回事。
              */}
              <Tip text={tr('settings.advanced.sourceNote')} />
            </div>
            {/* 「现在用的是哪一个」要**常显**（不是说明），所以不走气泡；
                读不出来的技术原因只挂在悬停气泡上（这一格没读到时才不为空） */}
            <p className={s.current} data-tip={loadErr ?? undefined}>
              {tr('settings.advanced.current', { text: currentText })}
            </p>
          </div>
          <div className={s.ctl}>
            {/* ★ 两个固定档 = 防错第一道：用户没有输错地址的机会，选上**立即生效**；
                自定义那一档选上只展开下面的输入区（见 `pick`） */}
            <span className={s.sourcePick} data-debug-id="preset.source.selector">
              <SelectField
                label={tr('settings.advanced.sourceLabel')}
                options={sourceOptions}
                value={sourceShow}
                disabled={busy || online === false || source === null}
                onChange={(v) => void pick(v as Mode)}
              />
            </span>
          </div>
        </div>

        {/* 更新分支：与下载镜像分开；切换只改读取来源的 ref，不动本地预设文件 */}
        <div className={`${s.field} ${s.fieldRow}`}>
          <div className={s.fieldText}>
            <div className={s.fieldTitle}>
              {tr('settings.advanced.branchLabel')}
              <Tip text={tr('settings.advanced.branchNote')} />
            </div>
          </div>
          <div className={s.ctl}>
            <span className={s.sourcePick} data-debug-id="preset.source.branch">
              {branches !== null && branches.length > 0 ? (
                <SelectField
                  label={tr('settings.advanced.branchLabel')}
                  options={branchOptions}
                  value={branchDraft}
                  disabled={busy || online === false}
                  onChange={applyBranch}
                />
              ) : (
                <input
                  className={s.input}
                  value={branchDraft}
                  disabled={busy || online === false}
                  onChange={(e) => setBranchDraft(e.target.value)}
                  placeholder={tr('settings.advanced.branchPlaceholder')}
                  aria-label={tr('settings.advanced.branchLabel')}
                />
              )}
            </span>
            {branches !== null && branches.length > 0 ? null : (
              <Btn onClick={() => applyBranch(branchDraft)} disabled={busy || online === false}>
                {tr('settings.advanced.branchApply')}
              </Btn>
            )}
          </div>
        </div>

        {/* 自定义：选上只展开（不写）；按「应用」或在框里回车才先探后写。
            展开与否看 `customOpen` 而不是看打勾 —— 写失败了打勾要退回生效那一档，
            输入框得留着。
            ★ 这两块（自定义 + 用过的地址）套在 `.sourceKids` 里：缩进 + 一道左竖线，
            读起来是上面「预设数据源」那一行的子项，不是并列的另外两条（见 CSS 头注）。 */}
        {customOpen && (
          <div className={`${s.sourceKids} ${online === false ? s.sourceOff : ''}`}>
            <div className={`${s.field} ${s.fieldRow}`}>
              <div className={s.fieldText}>
                <div className={s.fieldTitle}>
                  {tr('settings.advanced.customLabel')}
                  <Tip text={tr('settings.advanced.hint')} />
                </div>
              </div>
              <div className={s.ctl}>
                <input
                  ref={draftRef}
                  className={s.input}
                  value={draft}
                  disabled={online === false}
                  onChange={(e) => setDraft(e.target.value)}
                  onKeyDown={(e) => {
                    /* 输入法还在组字：这一下回车是"上屏"，不是"应用"。
                       `nativeEvent` 本来就是 `KeyboardEvent`（`isComposing` 在这个接口上），
                       原来转成 `InputEvent` 是转错了 —— TS 5 起这种"不重叠的断言"直接报错。 */
                    if ((e.nativeEvent as KeyboardEvent).isComposing) return
                    if (e.key !== 'Enter') return
                    e.preventDefault()
                    if (busy || !canSet) return
                    void apply()
                  }}
                  placeholder={tr('settings.advanced.addressPlaceholder')}
                  aria-label={tr('settings.advanced.addressAria')}
                />
                <Btn onClick={() => void apply()} disabled={busy || !canSet || online === false}>
                  {busy ? tr('settings.advanced.checking') : tr('settings.advanced.apply')}
                </Btn>
              </div>
            </div>

            {/* 用过的地址：点一下**填回输入框**（不直接应用 —— 与上面同一条约：
                先探后写，要点「应用」才算数） */}
            {addrHistory.length > 0 && (
              <div className={s.addrHistory}>
                <div className={s.addrHistoryHead}>
                  <span className={s.addrHistoryLabel}>{tr('settings.advanced.historyLabel')}</span>
                  <span className={s.noteHint}>{tr('settings.advanced.historyNote')}</span>
                  {/* 清空：纯动作，用图标替掉那两个字（名字留在 `aria-label` / 气泡里） */}
                  <button
                    type="button"
                    className={s.addrHistoryClear}
                    aria-label={tr('settings.advanced.historyClear')}
                    data-tip={tr('settings.advanced.historyClear')}
                    onClick={() => setAddrHistory([])}
                  >
                    <Icon name="trash" size={13} />
                  </button>
                </div>
                <div className={s.addrHistoryList}>
                  {addrHistory.map((addr) => (
                    <button
                      key={addr}
                      type="button"
                      className={s.addrChip}
                      data-tip={addr}
                      aria-label={tr('settings.advanced.historyPick', { address: addr })}
                      disabled={busy || online === false}
                      onClick={() => setDraft(addr)}
                    >
                      {addr}
                    </button>
                  ))}
                </div>
              </div>
            )}
          </div>
        )}
        {note !== null && (
          /* 可见的只有一句结论；技术原因挂在悬停气泡上（`data-tip`），不占版面 */
          <p className={`${s.note} ${note.bad ? s.noteBad : ''}`} data-tip={note.detail}>
            {say(note.text)}
          </p>
        )}
      </section>

      {/* 恢复默认：正文最后一块 —— 一次改 11 项，不属于任何一组 */}
      <ResetPostprocDefaults host={pageEl} />
          </div>
        </main>
      </div>

      {/*
       * 图片引导（2026-10-16）：**模态框**，不是通知。
       * 作者看过那条通知之后说的：「这个通知时间有点短呀，你看是做成模态框的还是说延长一下
       * 这个通知时间」—— 加了图之后答案就定了：通知装不下图（通知只是角落里一小条），
       * 而这一步要的正是"照着这张图点"。所以这一处的两条通知都撤掉，换成这张引导。
       *
       * ★ 图与标注住在 `guide/openWithGuide.ts`（浅 / 深两张 + 百分比框），
       *   通用件是 `guide/GuideImage.tsx`（模态框 + 画框那个图），见它们各自的头注。
       *
       * ★ 那两张图**住资产台账**（`presets/assets/guides/` + `presets/assets.toml` 里
       *   `type = 'guide'` 那两条，`delivery = 'bundled'` 先随包）—— 作者 2026-10-16 拍的：
       *   「难道我不应该就直接放在 preset 里面吗？这样方便管理呀，到时候工作台也方便管理」。
       *   所以这一页只做一件事：把**当前 catalog** 交给取图那一步（id → path → URL）。
       *
       * ★ 作者的系统截图（浅 / 深各一张，754×904）**2026-10-16 已经放进来了**，
       *   那两个方框的坐标就是按它量的（量法写在 `openWithGuide.ts` 头注里）。
       *   以后**换图或重裁要重量一次** —— 百分比坐标是相对整张图算的。
       */}
      <GuideImageModal
        open={guide !== null}
        title={tr('settings.guide.title')}
        status={guide ?? ''}
        figure={openWithGuideFigure(
          catalog.assets,
          catalog.catalogFiles,
          catalog.assetLqip,
          catalog.groups,
        )}
        statusExtra={
          guideAskGrant ? (
            <p className={s.guideGrant}>
              <Btn
                onClick={() => {
                  void openAutomationSettings()
                }}
              >
                {tr('settings.guide.grant')}
              </Btn>
              <span className={s.guideGrantNote}>{tr('settings.guide.grantNote')}</span>
            </p>
          ) : undefined
        }
        steps={[
          {
            text: tr('settings.guide.step1'),
            note: tr('settings.guide.step1Note'),
          },
          {
            text: tr('settings.guide.step2'),
            note: tr('settings.guide.step2Note'),
          },
        ]}
        onClose={() => setGuide(null)}
      />

      {/*
       * 备份与恢复那一框（2026-11-09）：一扇框两页 —— 备份 / 恢复在框里自己切，
       * 这一页只管"开没开"。框里的内务由它自己按"开 / 关"清。
       */}
      <BackupModal
        open={backupOpen}
        host={pageEl}
        onClose={() => setBackupOpen(false)}
      />
    </div>
  )
}

/**
 * 软件更新英雄带右侧那枚插画：一颗**能翻的牌**。
 *
 * 正面是更新那枚循环箭头，点一下翻 180° 露出背面（软件图标，绿色），再点翻回来。
 * 角度走 WAAPI 写 inline `transform`，不用 CSS transition —— WKWebView 上 transition
 * 不播（与 `SideNav` 那块高亮块同一个理由）。
 */
function UpdateArt() {
  const tr = useT()
  const spinRef = useRef<HTMLSpanElement | null>(null)
  const angle = useRef(0)

  const flip = () => {
    const el = spinRef.current
    if (el === null) return
    const from = angle.current
    const to = from + 180
    angle.current = to
    /* 作者点名要看的那一件事：这枚插画的翻转也要在日志里（2026-11-12） */
    track('update.flip', { face: to % 360 === 0 ? 'front' : 'back' })
    const anim = el.animate(
      [{ transform: `rotateY(${from}deg)` }, { transform: `rotateY(${to}deg)` }],
      { duration: 640, easing: 'cubic-bezier(.22,.68,.2,1)' },
    )
    /* 动画本身不留终态：结束后把终点写进 inline style，下一趟才能从当前角度接着转 */
    anim.onfinish = () => {
      el.style.transform = `rotateY(${to}deg)`
    }
  }

  return (
    <button
      type="button"
      className={s.updArt}
      onClick={flip}
      aria-label={tr('settings.update.flipArt')}
    >
      <span className={s.updArtSpin} ref={spinRef}>
        <span className={`${s.updArtFace} ${s.updArtFront}`} aria-hidden="true" />
        <span className={`${s.updArtFace} ${s.updArtBack}`} aria-hidden="true" />
      </span>
    </button>
  )
}
