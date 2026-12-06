import { useCallback, useLayoutEffect, useRef, useState } from 'react'

import Icon, { type IconName } from '../../components/Icon'
import { useT } from '../../i18n'
import type { Tab } from '../constants/tabs'
import UpdateIndicator from './UpdateIndicator'
import PostProcessChip from '../postprocess/PostProcessChip'
import { useActivePreset } from '../state/appState'
/* 「复制后处理脚本」走全站那一份（不再自己调 api / 自己写通知）—— 见那个文件的文件头 */
import { copyPostProcessScript } from '../postprocess/copyScript'
import type { PostProcessRunView } from '../postprocess/usePostProcessRun'
import { useDevPreview } from '../dev/useDevPreview'
import { useWindowMaximized } from '../../hooks/useWindowMaximized'
import { useTitlebarDrag } from '../useTitlebarDrag'
import { winClose, winMinimize, winToggleMaximize } from '../window'
import type { Density } from '../../hooks/useDensity'
import type { Platform } from '../../hooks/usePlatform'
import s from './TopTabs.module.css'

interface TopTabsProps {
  tabs: Tab[]
  active: string
  onChange: (id: string) => void
  density: Density
  platform: Platform
  /** 开启后页签间距/字号按容器宽度连续缩放，不再随密度档位跳变 */
  fluid?: boolean
  /** 传了就只显示这一行标题，页签条整个不渲染 —— 报告这类全屏子视图用 */
  title?: string
  /**
   * 后处理那一趟（后台跑着的时候标题栏要露一枚小胶囊）。
   *
   * ★ 2026-10-17：这条身份原来住在**页签下面一条 in-flow 的横条**里，一出现就把整页
   *   往下推（作者：「出现这个会把页面往下我不喜欢」）。现在与更新指示器并排，
   *   不占内容流 —— 这一格由外壳（`App.tsx`）喂进来，标题栏自己不去读那一趟。
   */
  postProcess?: PostProcessRunView
  /** 「有更新」那枚小胶囊被点：外壳负责翻到设置页的软件更新那一块 */
  onOpenUpdate: () => void
}


/*
 * macOS 上交通灯由**系统/我们自己摆在窗口图层上**（不在 DOM 里，见 `chrome.rs` 的
 * `reposition_traffic_lights`），这里只留出它占的那块地，别让 MKP 字样压在下面。
 *
 * ★★★ 2026-10-15 第七版：**78**（标题栏 52 → 38 之后重量的）。
 *
 * 这句话现在的语义是「**从灯组右缘到 MKP 字样左缘**要留多宽」—— 直接量出来的：
 * ```text
 *   绿灯右缘 70.5  ·  MKP 文字左缘 108   ⇒  差 37.5
 * ```
 * 但 `.lightsInset` 是个**参与 flex 的占位块**，它的宽度要先被 `.bar` 的左内衬
 * （macOS 档 14）与 `gap`（16）吃掉一部分，所以：
 * ```text
 *   14（padding-left） + INSET + 16（gap） = 108（MKP 左缘）  ⇒  INSET = 78
 * ```
 * ★ 写成"差 37.5"而不是 78 是不行的 —— 那 37.5 是**视觉缝隙**，而这里要的是
 * **占位块宽**；两者差一个左内衬 + 一个 gap。作者说过"左右不一致时先量清在比哪两个数"，
 * 这里同理：**先分清"视觉缝隙"与"参与布局的宽度"**。
 *
 * ★ 老的 77 是 52 档下按另一组几何凑的（当时绿灯右缘 79、MKP 左缘按 toolbar 的
 * 第一个 item 算到 97）。那组数随标题栏高度一起变了，所以必须重新量。
 *
 * ★★★ 2026-10-16：**78 → 66**。作者：「这个字再往左靠一点，靠近那个红绿灯」。
 * ⇒ 视觉缝隙从 37.5 收到 **25.5**（绿灯右缘 70.5 + 25.5 = 96 = 新 MKP 左缘）。
 * 别收到 20 以下 —— 红绿灯与字之间要有"看得出来的呼吸"，挨太近会被读成
 * "字压在灯上"（尤其绿灯和小写字母混在一起时）。
 */
const MAC_LIGHTS_INSET = 66

/*
 * **文字放不下时的图标档**（2026-12-06）。
 *
 * 不是按密度档切：同一条窗口宽度，中文放得下、日文放不下（「キャリブレーション」
 * 一条就 126px），而标题栏左侧还有一枚状态胶囊。所以判据是**量的** ——
 * 用一条不可见的"尺子"按页签同样的字号与内衬排一遍文字，宽过页签条就收成图标。
 * 图标仍带悬停名（`data-tip-always`），不装无声图标。正常宽度下永远是文字页签。
 */
const TAB_ICONS: Record<string, IconName> = {
  machine: 'home',
  preset: 'presets',
  calib: 'crosshair',
  bbs: 'box',
  report: 'doc',
  settings: 'gear',
}

export default function TopTabs({
  tabs,
  active,
  onChange,
  density,
  platform,
  fluid,
  title,
  postProcess,
  onOpenUpdate,
}: TopTabsProps) {

  /* 页签 / 按钮的无障碍名都走字典（2026-10-25）：语言一换，这里同帧换字 */
  const tr = useT()
  const isMac = platform === 'macos'
  const maximized = useWindowMaximized()
  const drag = useTitlebarDrag()
  /* 开发台：点「软件更新提示」时把下载指示器摆成"正在下载"那一态（正式构建里恒 false） */
  const { on: devUpdate } = useDevPreview('update-prompt')

  /*
   * `MKP` 字标 = 「复制后处理脚本」的**快捷入口**（2026-10-16 作者）。
   *
   * 作者：「到时候我知道这个图标啊，到时候可以点击点击了就是复制那个脚本」+「让用户自己
   * 摸索到就算了」⇒ 不做引导层、不加常驻说明，只给**可按压的观感**（悬停微亮、按下微沉，
   * 见 CSS）+ 点完在右上角发一条通知。
   *
   * 复制的对象是**当前已应用的那一份**（`useActivePreset`）—— 与首页页脚那颗
   * 「复制脚本」判据一致（那份才"真在盘上"）。没应用任何一份时**不装死**：
   * 发一条说明原因的通知（不是灰掉 —— 作者否过灰态：「用户根本不知道是禁用」）。
   *
   * ★ 2026-10-16：从"自己管一颗 toast"改成调**全站通知系统**（`notify`）。
   *   原来那套（`TitlebarToast` + 本地 state）**已删** —— 它和更新面板各写了一套材质，
   *   深色适配就漏了一处（作者报的"深色下发白"）。现在**只有一套**，改主题只改一处。
   */
  const activePreset = useActivePreset()

  const copyScript = useCallback(() => {
    const ap = activePreset
    if (ap === null) {
      /* 这一段话归 `copyPostProcessScript` 里那句（传空串就走那一支），这里只负责"没有" */
      void copyPostProcessScript({ machineId: '', versionId: '' })
      return
    }
    /*
     * ★ 走**全站那一份**（`copyPostProcessScript`）—— 与预设页右键那一项、与首页那颗
     *   同一个出口、同一句话（作者 2026-10-16：「左上角的 mkp 点击也是，显示一样的」）。
     *   原来这里自己调 `api.getPostProcessCommand` + `clipboard` + 自己写通知，
     *   与右键那一项就是两套话术 —— 那种"同一件事写两遍"正是深色下漏改的源头。
     */
    void copyPostProcessScript({
      machineId: ap.machineId,
      versionId: ap.versionId,
      fileName: ap.fileName,
    })
  }, [activePreset])

  /*
   * 滑动下划线（2026-10-05）：原来 active 页签的 ::after 直接出现/消失，快速换
   * 页签时下划线在两处「眨」。现在是一条常驻指示条，换页签时从旧位滑到新位。
   * 几何全部量 DOM：左右内衬直接读页签自己的 padding（compact / mini / fluid
   * 三档差异就在那儿，量出来自动跟随），页签条任何尺寸变化（拉窗、换密度、
   * 字体就绪、active 加粗引起的 1px 重排）都由 ResizeObserver 重测。
   * `latest` 让 RO 与换页签两条路都调到最新一次渲染的测量函数，不用重订 RO。
   */
  const navRef = useRef<HTMLElement | null>(null)
  const tabEls = useRef(new Map<string, HTMLButtonElement>())
  const [ind, setInd] = useState<{ x: number; w: number } | null>(null)
  const latest = useRef<() => void>(() => {})

  /* 图标档（文字放不下时的退路）：判据是"尺子"量出来的宽度，见 `TAB_ICONS` 上面那段 */
  const [iconOnly, setIconOnly] = useState(false)
  const rulerRef = useRef<HTMLSpanElement | null>(null)

  const syncIndicator = () => {
    const nav = navRef.current
    const el = tabEls.current.get(active)
    if (!nav || !el) return
    const navLeft = nav.getBoundingClientRect().left
    const rect = el.getBoundingClientRect()
    const padX = parseFloat(getComputedStyle(el).paddingLeft) || 0
    setInd({ x: rect.left - navLeft + padX, w: rect.width - padX * 2 })
  }

  useLayoutEffect(() => {
    latest.current = syncIndicator
  })

  useLayoutEffect(() => {
    latest.current()
  }, [active])

  useLayoutEffect(() => {
    const nav = navRef.current
    if (!nav) return
    const ro = new ResizeObserver(() => latest.current())
    ro.observe(nav)
    for (const el of tabEls.current.values()) ro.observe(el)
    return () => ro.disconnect()
  }, [])

  /*
   * 文字放不下 ⇒ 图标档。尺子是 `position:absolute` 的一排文字，与页签同字号同内衬；
   * 页签条本身 `flex: 1`，两种档的可用宽度一样 ⇒ 切档不会把判据自己改掉（不来回跳）。
   * 语言、密度、窗口宽度任何一个变了都会走到这里（尺子 / 页签条各一个 RO）。
   */
  useLayoutEffect(() => {
    const nav = navRef.current
    const ruler = rulerRef.current
    if (!nav || !ruler) return
    const measure = () => {
      setIconOnly(ruler.getBoundingClientRect().width > nav.clientWidth + 1)
    }
    measure()
    const ro = new ResizeObserver(measure)
    ro.observe(nav)
    ro.observe(ruler)
    return () => ro.disconnect()
  }, [tabs, tr, title])

  const wideStrip = (
    <nav
      ref={navRef}
      className={s.tabs}
      data-icon={iconOnly ? 'true' : undefined}
      aria-label={tr('tabs.aria')}
    >
      {tabs.map((t) => {
        const on = t.id === active
        const label = tr(t.label)
        const icon = TAB_ICONS[t.id]
        return (
          <button
            key={t.id}
            type="button"
            className={s.tab}
            data-on={on}
            aria-current={on ? 'page' : undefined}
            /* 图标档屏幕上没有字：名字只能靠气泡（`data-tip-always` 才弹），兼读屏名 */
            data-tip={iconOnly ? label : undefined}
            data-tip-always={iconOnly ? '' : undefined}
            aria-label={iconOnly ? label : undefined}
            onClick={() => onChange(t.id)}
            ref={(el) => {
              if (el) tabEls.current.set(t.id, el)
              else tabEls.current.delete(t.id)
            }}
          >
            {iconOnly && icon !== undefined && <Icon name={icon} size={15} strokeWidth={1.7} />}
            <span className={s.tabLabel}>{label}</span>
          </button>
        )
      })}
      {ind && (
        <span
          aria-hidden="true"
          className={s.indicator}
          style={{ width: ind.w, transform: `translateX(${ind.x}px)` }}
        />
      )}
    </nav>
  )

  /* 有 title 时页签条整个不渲染：报告态标题栏只剩品牌 + 页名 + 窗口键，中段全是拖动区 */
  const tabStrip = title ? <span className={s.title}>{title}</span> : wideStrip

  return (
    <header
      className={s.bar}
      onMouseDown={drag.onMouseDown}
      onDoubleClick={drag.onDoubleClick}
      data-density={density}
      data-platform={platform}
      data-fluid={fluid ? 'true' : undefined}
    >

      {/* 系统交通灯的地盘：只占位，不画东西 —— 画的那三颗在系统那一层 */}
      {isMac && <span
          className={s.lightsInset}
          style={{ width: MAC_LIGHTS_INSET }}
          aria-hidden="true"
        />}

      {/*
        `MKP` 字标：既是品牌标记，也是「复制后处理脚本」的快捷入口（见 `copyScript`）。
        ★ 用 `<button>` 而不是给它挂 onClick 的 `<span>`：键盘可达、语义正确，
        且 `user-select: none`（全站那层）本来就不让选它，不冲突。
        ★ 悬停/按压的观感全在 CSS（`data-clickable`），这里不管。
      */}
      <button
        type="button"
        className={s.logo}
        data-clickable="true"
        data-tip={tr('tabs.copyScript')}
        onClick={copyScript}
      >
        MKP
      </button>

      {/*
        **文字页签的宽度尺子**（不可见）：按页签同样的字号 / 内衬排一遍文字，
        宽过页签条就切图标档（见 `TAB_ICONS` 上面那段）。绝对定位，不参与布局。
      */}
      {!title && (
        <span ref={rulerRef} className={s.ruler} aria-hidden="true">
          {tabs.map((t) => (
            <span key={t.id} className={s.tab}>
              {tr(t.label)}
            </span>
          ))}
        </span>
      )}

      {/*
        后处理在后台跑的那枚小胶囊（2026-10-17）：与更新指示器**同一种身子、不同图标**。
        它只在「用户把那一屏收起来了、而那一趟还在跑」时出现；
        `run = null` / 已经出结论时什么都不渲染（结论会把那一屏自己叫回来）。

        ★ 住在**页签左边**（紧挨 MKP），不是右边：页签条靠右钉着，胶囊从左边的空档
          出现 / 消失，**页签一个像素都不动**（作者 2026-12-06：「我不想这些按钮会
          左右移动变化」）。右边只剩更新指示器与窗口键。
      */}
      {postProcess && <PostProcessChip view={postProcess} />}

      {tabStrip}

      {/*
        下载指示器（2026-10-05 第五刀）：**在页签与窗口键之间**，任何页面都看得见。
        它**自己取数据**（不靠 props 层层传）：`idle` 时**什么都不渲染**，
        所以首屏不因为它多等一毫秒（铁律 2：云端不参与首屏）。
      */}
      <UpdateIndicator
        onInstalled={() => window.location.reload()}
        onOpenUpdate={onOpenUpdate}
        /* 开发台：点「软件更新提示」时摆出"正在下载"那一态（正式构建里恒 undefined） */
        devPreview={devUpdate ? { state: 'downloading', received: 41_943_040, total: 67_108_864 } : undefined}
      />

      {/* Windows 侧的窗口键：撑满标题栏全高、贴到右上角、彼此无缝。
          `data-no-drag` 是给 useTitlebarDrag 看的（2026-10-31）：可点击控件默认
          「不动 = 点击、动了 = 拖窗」，但这三颗键要**一点都不能拖** —— 按住关闭键
          手一抖就变成移窗口、关不掉，是最难受的那种"点不灵"。 */}
      {!isMac && (
        <div className={s.controls} data-no-drag="true">
          <button type="button" className={s.ctrl} aria-label={tr('tabs.min')} onClick={winMinimize}>
            <Icon name="min" size={15} strokeWidth={1.5} />
          </button>
          <button
            type="button"
            className={s.ctrl}
            aria-label={maximized ? tr('tabs.restore') : tr('tabs.max')}
            onClick={winToggleMaximize}
          >
            <Icon name={maximized ? 'restore' : 'max'} size={15} strokeWidth={1.5} />
          </button>
          <button
            type="button"
            className={`${s.ctrl} ${s.close}`}
            aria-label={tr('tabs.close')}
            onClick={winClose}
          >
            <Icon name="close" size={15} strokeWidth={1.5} />
          </button>
        </div>
      )}

    </header>
  )
}
