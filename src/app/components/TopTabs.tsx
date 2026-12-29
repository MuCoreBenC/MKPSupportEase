import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'
import type { CSSProperties, KeyboardEvent } from 'react'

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
import { useCloseBlocked } from './useCloseBlocked'
import type { Density } from '../../hooks/useDensity'
import type { Platform } from '../../hooks/usePlatform'
import { changedEnough, contentEdges, indicatorBox } from './indicatorGeometry'
import { nextIconMode, TAB_MORPH_MS } from './tabMotion'
import s from './TopTabs.module.css'

interface TopTabsProps {
  tabs: Tab[]
  active: string
  onChange: (id: string) => void
  density: Density
  platform: Platform
  /** 开启后页签间距/字号按容器宽度连续缩放，不再随密度档位跳变 */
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
  title,
  postProcess,
  onOpenUpdate,
}: TopTabsProps) {

  /* 页签 / 按钮的无障碍名都走字典（2026-10-25）：语言一换，这里同帧换字 */
  const tr = useT()
  const isMac = platform === 'macos'
  const maximized = useWindowMaximized()
  const drag = useTitlebarDrag()
  /* 有模态框 / 放大图时拦住窗口关闭键，避免与弹窗自己的 × 混淆误关整窗 */
  const closeBlocked = useCloseBlocked()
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
   * 几何全部量 DOM：左右内衬直接读页签自己的 padding（compact / wide
   * 两档差异就在那儿，量出来自动跟随），页签条任何尺寸变化（拉窗、换密度、
   * 字体就绪、active 加粗引起的 1px 重排）都由 ResizeObserver 重测。
   * `latest` 让 RO 与换页签两条路都调到最新一次渲染的测量函数，不用重订 RO。
   */
  const barRef = useRef<HTMLElement | null>(null)
  const navRef = useRef<HTMLElement | null>(null)
  const tabEls = useRef(new Map<string, HTMLButtonElement>())
  const indicatorRef = useRef<HTMLSpanElement | null>(null)
  const lastBox = useRef<{ x: number; w: number } | null>(null)
  const latest = useRef<() => void>(() => {})

  /*
   * 图标档（文字放不下时的退路）：判据是"尺子"量出来的宽度，见 `TAB_ICONS` 上面那段。
   *
   * `iconModeRef` 是同一档的即时值（RO 回调里读，不等下一次渲染）；`morph` 只在切档那
   * 一小段为真 —— 叫停下划线的 CSS 过渡，让它逐帧跟住正在变宽的页签。
   */
  const [iconOnly, setIconOnly] = useState(false)
  const iconModeRef = useRef(false)
  const rulerRef = useRef<HTMLSpanElement | null>(null)
  const [morph, setMorph] = useState(false)
  const morphTimer = useRef<number | null>(null)
  /* 切档那一刻每个标签的宽度（WAAPI 的起点）；`labelAnims` 是同一批动画的句柄 */
  const labelMorphFrom = useRef<Map<string, number> | null>(null)
  const labelAnims = useRef(new Map<string, Animation>())
  /*
   * 首帧不播：挂载时的量测发生在 paint 之前，这时把过渡关掉（`data-motion='off'`），
   * 免得启动那一帧页签自己演一遍。`ref` 给 RO 回调读（回调只装一次，不能闭包旧 state）。
   */
  const [motionReady, setMotionReady] = useState(false)
  const motionReadyRef = useRef(false)
  motionReadyRef.current = motionReady
  useEffect(() => {
    setMotionReady(true)
    return () => {
      if (morphTimer.current !== null) window.clearTimeout(morphTimer.current)
    }
  }, [])

  /*
   * **命令式写下划线**（拖窗口/切档时每帧都会走到这里）：
   * 不再 setState —— 一次 React 提交换不来任何信息，只会多一遍样式失效与布局。
   * 半像素以内不写（`changedEnough`），拖窗口时那些零点几像素的抖动就落不了地。
   */
  const syncIndicator = () => {
    const bar = barRef.current
    const el = tabEls.current.get(active)
    const ind = indicatorRef.current
    if (!bar || !el || !ind) return
    const first = el.firstElementChild
    const last = el.lastElementChild
    if (!(first instanceof HTMLElement) || !(last instanceof HTMLElement)) return

    /* 内容左右缘（图标 + 标签里真正有宽度的那一个）：不再读 `getComputedStyle` 反推内衬。
       基准取标题栏（`bar`）而不是页签条：左边那枚胶囊出现 / 收起会改页签条的左缘，
       但页签按钮钉在右边没动 —— 用页签条当基准就会让下划线的 transform 白改一次，
       170ms 过渡把它演成一段横向滑动。 */
    const barLeft = bar.getBoundingClientRect().left
    const edges = contentEdges(first.getBoundingClientRect(), last.getBoundingClientRect())
    const box = indicatorBox(barLeft, edges.left, edges.right)
    const prev = lastBox.current
    if (
      prev !== null &&
      !changedEnough(prev.x, box.x) &&
      !changedEnough(prev.w, box.w)
    ) {
      return
    }
    lastBox.current = box
    /* 写实宽 + 位移，不用 `width: 1px` + `scaleX(w)`：Windows WebView2 上
       1px 源条被 scaleX 放大时绘制宽度会缩水（26px 的字宽只画出 ~21px），
       绿线左缘虽对齐、右缘却短一截，看起来就偏左、没居中在「首页」下面。
       实宽与骨架那条（index.html 的 .boot-tab.is-on::after）逐像素一致。 */
    ind.style.width = `${box.w}px`
    ind.style.transform = `translateX(${box.x}px)`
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
    /* 字体就绪后再量一次：首帧回退字体的字宽与最终字宽不同，未必会触发 RO，
       不补这一下下划线就可能停在旧字宽上、没居中在字下面 */
    if (document.fonts) void document.fonts.ready.then(() => latest.current())
    return () => ro.disconnect()
  }, [])

  /*
   * **拖窗口时下划线立刻跟住**：`resize` 期间给标题栏挂 `data-resizing`，
   * 关掉下划线自己的 170ms 过渡（见 CSS）。不关的话，每帧写进去的新位置都会
   * 被过渡重新追一遍 —— 拖的时候它总比上面的字慢半拍。
   * 160ms 防抖：松手后才恢复，接着换页签仍是原来那一下滑动。
   */
  useEffect(() => {
    const bar = barRef.current
    if (bar === null) return
    let timer = 0
    let on = false
    const mark = () => {
      if (!on) {
        on = true
        bar.dataset.resizing = 'true'
      }
      window.clearTimeout(timer)
      timer = window.setTimeout(() => {
        on = false
        delete bar.dataset.resizing
      }, 160)
    }
    window.addEventListener('resize', mark, { passive: true })
    return () => {
      window.removeEventListener('resize', mark)
      window.clearTimeout(timer)
      delete bar.dataset.resizing
    }
  }, [title])

  /*
   * 文字放不下 ⇒ 图标档。尺子是 `position:absolute` 的一排文字，与页签同字号同内衬；
   * 页签条本身 `flex: 1`，两种档的可用宽度一样 ⇒ 切档不会把判据自己改掉（不来回跳）。
   * 语言、密度、窗口宽度任何一个变了都会走到这里（尺子 / 页签条各一个 RO）。
   *
   * ★ 这里**不写任何样式**：只判档位。拖窗口时 RO 每帧都会走到，写 `--label-w` 那种
   *   每帧失效一次样式/布局的活已经挪到切档那一刻（见下面的 WAAPI 那段）。
   */
  useLayoutEffect(() => {
    const nav = navRef.current
    const ruler = rulerRef.current
    if (!nav || !ruler) return
    const measure = () => {
      const next = nextIconMode(
        ruler.getBoundingClientRect().width,
        nav.clientWidth,
        iconModeRef.current,
      )
      if (next === iconModeRef.current) return

      /* 切档前量下每个标签此刻的宽（文字档是自然宽，图标档是 0）—— WAAPI 的起点 */
      const from = new Map<string, number>()
      tabs.forEach((t) => {
        const btn = tabEls.current.get(t.id)
        const label = btn?.lastElementChild
        if (label instanceof HTMLElement) from.set(t.id, label.getBoundingClientRect().width)
      })
      labelMorphFrom.current = from

      iconModeRef.current = next
      setIconOnly(next)
      /* 首帧只落档位、不演动画；之后的切档才叫停下划线过渡，让它逐帧跟随 */
      if (!motionReadyRef.current) return
      setMorph(true)
      if (morphTimer.current !== null) window.clearTimeout(morphTimer.current)
      morphTimer.current = window.setTimeout(() => setMorph(false), TAB_MORPH_MS + 60)
    }
    measure()
    const ro = new ResizeObserver(measure)
    ro.observe(nav)
    ro.observe(ruler)
    return () => ro.disconnect()
  }, [tabs, tr, title])

  /*
   * **标签宽度的切档动画**（WAAPI）：从切档前量到的宽过渡到目标宽（图标档 0 /
   * 文字档自然宽）。用 WAAPI 而不是 CSS `max-width` 过渡，是为了不再维护一个每帧
   * 都要重写的 `--label-w` —— 拖窗口时那串写入正是标题栏样式反复失效的来源。
   *
   * 结束就 `cancel()` 掉：文字档回到 `width: auto`（自然宽），图标档由 class 收到 0，
   * 两者与动画终值重合，不会跳。首帧 / 减弱动效直接跳过（class 一步到位）。
   */
  useLayoutEffect(() => {
    const from = labelMorphFrom.current
    if (from === null) return
    labelMorphFrom.current = null
    if (!motionReadyRef.current) return
    if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) return

    tabs.forEach((t) => {
      const btn = tabEls.current.get(t.id)
      const label = btn?.lastElementChild
      if (!(label instanceof HTMLElement) || label.hasAttribute('data-text')) return
      const start = from.get(t.id)
      if (start === undefined) return

      const prev = labelAnims.current.get(t.id)
      prev?.cancel()
      const anim = label.animate(
        [{ width: `${start}px` }, { width: `${iconOnly ? 0 : label.scrollWidth}px` }],
        {
          duration: TAB_MORPH_MS,
          easing: 'cubic-bezier(0.32, 0.72, 0.24, 1)',
          fill: 'both',
        },
      )
      labelAnims.current.set(t.id, anim)
      anim.finished
        .then(() => {
          if (labelAnims.current.get(t.id) === anim) {
            anim.cancel()
            labelAnims.current.delete(t.id)
          }
        })
        .catch(() => {})
    })
  }, [iconOnly, tabs])

  /* 顶栏页签的方向键切换（WAI-ARIA tablist）：左右键在页签间移动并聚焦；
     Tab 仍逐个经过每个页签（不做 roving tabindex，键盘用户按 Tab 就能走到上面的 tab）。 */
  const onTabKeyDown = (e: KeyboardEvent<HTMLButtonElement>, id: string) => {
    if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return
    const at = tabs.findIndex((t) => t.id === id)
    if (at < 0) return
    const step = e.key === 'ArrowRight' ? 1 : -1
    const next = tabs[(at + step + tabs.length) % tabs.length]
    if (next === undefined) return
    e.preventDefault()
    e.stopPropagation()
    onChange(next.id)
    tabEls.current.get(next.id)?.focus()
  }

  const wideStrip = (
    <nav
      ref={navRef}
      className={s.tabs}
      data-icon={iconOnly ? 'true' : undefined}
      data-motion={motionReady ? undefined : 'off'}
      /* 过渡时长与 TS 那边同一个数（`tabMotion.ts` 的 `TAB_MORPH_MS`），只此一处 */
      style={{ '--tab-morph-ms': `${TAB_MORPH_MS}ms` } as CSSProperties}
      role="tablist"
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
            role="tab"
            aria-selected={on}
            /* 图标档屏幕上没有字：名字只能靠气泡（`data-tip-always` 才弹），兼读屏名 */
            data-tip={iconOnly ? label : undefined}
            data-tip-always={iconOnly ? '' : undefined}
            aria-label={iconOnly ? label : undefined}
            onClick={() => onChange(t.id)}
            onKeyDown={(e) => onTabKeyDown(e, t.id)}
            ref={(el) => {
              if (el) tabEls.current.set(t.id, el)
              else tabEls.current.delete(t.id)
            }}
          >
            {/*
              图标与标签**都常驻**：切档时标签收起、图标展开（CSS 过渡），不是换一棵树。
              没有图标映射的页签挂 `data-text`，图标档里仍显示文字（不会变成空白按钮）。
            */}
            {icon !== undefined && (
              <span className={s.tabIcon} aria-hidden="true">
                <Icon name={icon} size={15} strokeWidth={1.7} />
              </span>
            )}
            <span className={s.tabLabel} data-text={icon === undefined ? '' : undefined}>
              {label}
            </span>
          </button>
        )
      })}
    </nav>
  )

  /* 有 title 时页签条整个不渲染：报告态标题栏只剩品牌 + 页名 + 窗口键，中段全是拖动区 */
  const tabStrip = title ? <span className={s.title}>{title}</span> : wideStrip

  return (
    <header
      ref={barRef}
      className={s.bar}
      onMouseDown={drag.onMouseDown}
      onDoubleClick={drag.onDoubleClick}
      data-density={density}
      data-platform={platform}
      data-a11y-chrome=""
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
      {/*
        胶囊的**常驻测量锚**：自动弹出的那一趟标题栏本来没有胶囊，但收起动画仍要知道
        「缩回哪儿」。锚点绝对定位在胶囊原位，不占布局、不可见、不吃点击。
      */}
      <span className={s.chipSlot}>
        <span data-testid="postprocess-anchor" className={s.chipAnchor} aria-hidden="true" />
        {postProcess && <PostProcessChip view={postProcess} />}
      </span>

      {tabStrip}

      {/*
        下划线常驻，位置 / 宽度由 `syncIndicator` **直接写 DOM**（见那段注释）：
        不挂在 React 状态上，拖窗口时不会因为它把整条标题栏重渲染一遍。
        切档那一段加 `data-morph` 去掉自身过渡，让 RO 每帧量到的真值直接生效。
        ★ 挂在标题栏而不是页签条上：左边胶囊出现 / 收起只改页签条左缘，页签按钮
          钉在右边没动；挂在页签条里会让 transform 白改一次，被自己的过渡演成横滑。
      */}
      {!title && (
        <span
          ref={indicatorRef}
          aria-hidden="true"
          className={s.indicator}
          /* 首帧不播（见 CSS）：它锚在标题栏 left: 0，量测写进 transform 之前是左端 1px 那一点，
             带过渡写下去就是一条绿线从左边飞过来 */
          data-motion={motionReady ? undefined : 'off'}
          data-morph={morph ? 'true' : undefined}
        />
      )}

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
            disabled={closeBlocked}
            data-blocked={closeBlocked ? 'true' : undefined}
            onClick={winClose}
          >
            <Icon name="close" size={15} strokeWidth={1.5} />
          </button>
        </div>
      )}

    </header>
  )
}
