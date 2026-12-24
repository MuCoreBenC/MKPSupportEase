import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from 'react'

import { api, listen } from '../api'
import { FieldLayer } from '../components/field'
import { Modal } from '../components/modal'
import { Btn } from './ui/Controls'
import { msg, useT } from '../i18n'
import NotifyHost from './notify/NotifyHost'
import { dismiss, notify } from './notify/notify'
/* 「忽略某一版」只压这条自动通知；设置页的检查结果照旧 */
import { onNewPending } from './shared/softwareUpdate'
import { SETTINGS_TARGET_UPDATE } from './settings/targets'
import { useDensity } from '../hooks/useDensity'
import { detectPlatform } from '../hooks/usePlatform'
import ResizeEdges from './components/ResizeEdges'
import AboutModal, { ABOUT_EVENT } from './about/AboutModal'
import BreezeBackdrop from './components/BreezeBackdrop'
import { installUiTracking, setUiPage, track } from './log/track'
/* 提示气泡（2026-10-30）：全站唯一一份，挂在根上认 `data-tip` */
import { TipLayer } from '../components/tooltip'
/* 应用内操作引导（2026-11-30）：贴着目标按钮的悬浮提示，自己 portal 到 body */
import TourLayer from './onboard/TourLayer'
/* 「重看引导」要清掉的进度与入口位置：入口在设置页，落地在首页第三步 */
import { resetOnboard } from './onboard/onboardPref'
/* 切页要先把还开着的放大预览收掉（登记表在那边） */
import { closeAllZoomPreviews } from '../components/zoom/zoomPreview'
import TopTabs from './components/TopTabs'
import { tabs } from './constants/tabs'
import PageHome from './home/PageHome'
import Skeleton from './shared/Skeleton'

/*
 * ★★ **首屏只装首页，其余五页在第一次点开时才取**（2026-10-19，Windows 白屏那一刀）。
 *
 * 这六个页面原来是**静态 import** —— dev 模式下意味着浏览器要先把这五页的整棵依赖树
 * 都请求并 transform 完，`App` 才挂得上第一帧。哪怕用户只看首页，PagePresets /
 * PageCalib / PageBbs 那几棵子树也得先编一遍（Windows 上单模块 transform 比 Mac
 * 慢一截，几百个模块叠起来就是用户看到的白屏）。
 *
 * 改成 `lazy` 之后：首屏 = 外壳 + 首页那一棵；点开别的页签时再取那一页的模块，
 * 取的过程中由 `PageSlot` 里那具 `PageLoading` 顶着（与工作台"先给骨架、数据后到"
 * 是同一条口径：**点了立刻有反馈**）。生产构建也跟着受益 —— 五页各自成 chunk，
 * 首包不必背它们。
 *
 * ★ 首页**保持静态**：它是落地页，拆出去只会多一次串行请求。
 * ★ 动态 import 的路径必须是字面量（Vite 要在构建期静态分析出 chunk）。
 */
const PagePresets = lazy(() => import('./presets/PagePresets'))
const PageCalib = lazy(() => import('./calib/PageCalib'))
const PageBbs = lazy(() => import('./bbs/PageBbs'))
const PageReport = lazy(() => import('./report/PageReport'))
const PageSettings = lazy(() => import('./settings/PageSettings'))
/* 通用文件导入入口（第十二层）：住在 App 层，不属于任何一页 ——
   拖拽进窗口 / 文件选择器都从这里走；预设页只是第一个消费者（见那一页的按钮） */
import { FileImportProvider, ImportBanner } from './import/FileImport'
import { DevPreviewProvider } from './dev/preview'
import { DevPreviewTabs } from './dev/DevPreviewTabs'
/* 落点常量 / 类型（唯一出处）：报告页与后处理弹窗那两颗「去设置」都认它 */
import type { SettingsTarget, SettingsTargetId } from './settings/targets'
/* 钩子那一趟的那一屏（切片器导出 G-code 时，本程序被带参数拉起来的那一次）：
   普通模式里它读到 `null`，自己渲染空 —— 所以这里无条件挂一个就够。
   ★ 那一趟的状态**在 App 这一层读一次**（`usePostProcessRun`），同时喂给两处：
     那一屏模态框 + 标题栏那枚小胶囊（「后台运行」收起来之后总得有个入口回得去）。 */
import PostProcessModal from './postprocess/PostProcessModal'
import type { PostProcessCollapse } from './postprocess/PostProcessModal'
import { asksForAnswer, canCollapsePostProcess } from './postprocess/facts'
import { ModalOwnerContext } from '../components/modal/modalSession'
import { usePostProcessRun } from './postprocess/usePostProcessRun'
import { usePinPref } from './state/appState'
import { usePostprocPrefs } from './state/usePostprocPrefs'
import { inTauri } from './window'
import s from './App.module.css'

/* 平台只影响标题栏把窗口按钮画在左边还是右边，一次探测就够，不必进 state */
const PLATFORM = detectPlatform()

/* 页签指示条过渡 170ms；收起从切页中段起步，先让新页接手再让结果框退场 */
const TAB_SWITCH_COLLAPSE_MS = 90

/**
 * 应用根组件。
 *
 * 试验场那份（AppV023 / AppA40）多两样东西，都是预览器的：`VersionProps`（稿号外壳注入的
 * platform 与 reportMode）与「报告」的全屏子视图开关。产品里窗口就是窗口、只有一个界面，所以：
 * 平台自己探测，报告页按普通页签处理。
 *
 * # 页签的变动
 *
 * P1 起是 8 个（加了「同步」「BBS 预设」）；2026-10-02 作者裁决「同步」**整页退役** ——
 * 普通用户不需要"同步"这个概念（catalog 随包走、更新是内部机制），数据源配置降级成
 * 设置页里的开发后门（见 `settings/PageSettings.tsx`）。2026-10-09「参数」也整页退场
 * （参数从预设那一行右键「打开参数」进去，是同一份 `PageParams`，见 `constants/tabs.ts`）。
 * 现在 6 个。
 *
 * 外壳套上 `FieldLayer` —— 预设页 / 参数页的下拉、浮层、右键菜单全挂在它上面
 * （`src/components/field/` 那一套）。它不产生包裹元素，只在最后多一个绝对定位的层，
 * 所以 `.shell` 的 flex 列布局一个字不用改。
 *
 * 一开始六个页签全是空态（"这一页本版未接入"，不是白屏 —— 少一个页签会让"这一版缺什么"
 * 变得看不见）；P2–P5 把预设 / 参数 / BBS 预设接成真页面，2026-10-02 设置接上最小版
 * （高级设置 → 预设数据源）；报告仍是空态。
 */
/**
 * 懒加载页那一瞬的占位（见文件头 `PagePresets` 那几条 `lazy`）。
 *
 * 与 `shared/Skeleton` 同一条规矩：**灰条就是灰条，不预先填字**。它只在"第一次点开
 * 某一页、那一页的模块还在下载/编译"时出现；模块到了整棵换成真页面。
 */
type PageLayout = 'list' | 'calib' | 'bbs' | 'report' | 'wizard' | 'split' | 'form'

/**
 * 每种页型一具轮廓 —— 点开「预设」看到的是一张表的形状，点开「校准」看到的是
 * 向导的形状，而不是统一的五根条子。
 *
 * 只在**模块还没下载/编译完**的那一瞬出现（见文件头那几条 `lazy`）；数据加载
 * 各页有自己的加载态，与这一层无关。仍然是灰条就是灰条，不预填任何字。
 */
function PageLoading({ layout }: { layout: PageLayout }) {
  const tr = useT()
  return (
    <div className={s.pageLoading} data-layout={layout} role="status" aria-label={tr('app.loading')}>
      {layout === 'list' && (
        <>
          <div className={s.skRow}>
            <Skeleton width="5.4em" />
            <Skeleton width="5.4em" />
            <span className={s.skGrow} />
            <Skeleton width="3.6em" />
            <Skeleton width="3.6em" />
            <Skeleton width="13em" />
          </div>
          <div className={s.skRow}>
            <Skeleton width="12em" />
            <span className={s.skGrow} />
            <Skeleton width="9em" />
          </div>
          <div className={s.skTable}>
            <div className={s.skTableRow}>
              <Skeleton width="70%" />
              <Skeleton width="55%" />
              <Skeleton width="60%" />
              <Skeleton width="50%" />
              <Skeleton width="58%" />
            </div>
            {[0, 1, 2].map((i) => (
              <div key={i} className={s.skTableRow}>
                <Skeleton width={i === 1 ? '84%' : '66%'} />
                <Skeleton width="52%" />
                <Skeleton width="70%" />
                <Skeleton width="48%" />
                <Skeleton width="56%" />
              </div>
            ))}
          </div>
          <div className={s.skFoot}>
            <Skeleton width="55%" />
          </div>
        </>
      )}
      {layout === 'calib' && (
        <>
          <div className={s.skRow}>
            <Skeleton width="4.2em" />
            <Skeleton width="4.2em" />
            <Skeleton width="4.2em" />
            <span className={s.skGrow} />
            <Skeleton width="7em" />
          </div>
          <div className={s.skCalibBoard} />
          <div className={s.skCalibBottom}>
            <div className={s.skCalibAxes}>
              {[0, 1, 2].map((i) => (
                <div key={i} className={s.skAxis}>
                  <Skeleton width="2.4em" />
                  <Skeleton width="4.2em" />
                  <Skeleton width="1.6em" />
                </div>
              ))}
            </div>
            <Skeleton width="8em" />
          </div>
        </>
      )}
      {layout === 'bbs' && (
        <>
          <div className={s.skRow}>
            <Skeleton width="4em" />
            <Skeleton width="14em" />
            <span className={s.skGrow} />
            <Skeleton width="12em" />
          </div>
          <div className={s.skRow}>
            {[0, 1, 2, 3].map((i) => (
              <Skeleton key={i} width={i === 1 ? '6.4em' : '4.2em'} />
            ))}
            <span className={s.skGrow} />
            <Skeleton width="3.4em" />
          </div>
          <div className={s.skBbsBody}>
            <div className={s.skBbsDrawer}>
              {[0, 1, 2, 3, 4].map((i) => (
                <Skeleton key={i} width={i === 2 ? '84%' : '66%'} />
              ))}
            </div>
            <div className={s.skBbsMain}>
              {[0, 1, 2].map((g) => (
                <div key={g} className={s.skBbsGroup}>
                  <Skeleton width="7em" />
                  {[0, 1, 2, 3].map((r) => (
                    <div key={r} className={s.skBbsRow}>
                      <Skeleton width="10em" />
                      <Skeleton width="14em" />
                    </div>
                  ))}
                </div>
              ))}
            </div>
          </div>
        </>
      )}
      {layout === 'report' && (
        <>
          <div className={s.skRow}>
            <Skeleton width="20em" />
            <span className={s.skGrow} />
            <Skeleton width="4em" />
            <Skeleton width="5.4em" />
            <Skeleton width="4em" />
          </div>
          <div className={s.skReportBody}>
            <div className={s.skReportSide}>
              <Skeleton width="72%" />
              <div className={s.skReportSearch} />
              {[0, 1, 2, 3, 4, 5].map((i) => (
                <div key={i} className={s.skReportItem}>
                  <Skeleton width={i === 1 ? '86%' : '70%'} />
                  <Skeleton width="42%" />
                </div>
              ))}
            </div>
            <div className={s.skReportMain}>
              <div className={s.skRow}>
                <Skeleton width="14em" />
                <Skeleton width="4em" />
                <span className={s.skGrow} />
                <Skeleton width="12em" />
              </div>
              <div className={s.skRow}>
                {[0, 1, 2, 3].map((i) => (
                  <Skeleton key={i} width="5em" />
                ))}
              </div>
              {[0, 1, 2].map((g) => (
                <div key={g} className={s.skReportGroup}>
                  <Skeleton width="8em" />
                  {[0, 1, 2].map((r) => (
                    <div key={r} className={s.skBbsRow}>
                      <Skeleton width="9em" />
                      <Skeleton width="60%" />
                    </div>
                  ))}
                </div>
              ))}
            </div>
          </div>
        </>
      )}
      {layout === 'wizard' && (
        <>
          <div className={s.skRow}>
            <Skeleton width="4.2em" />
            <Skeleton width="4.2em" />
            <Skeleton width="4.2em" />
            <span className={s.skGrow} />
            <Skeleton width="7em" />
          </div>
          <div className={s.skWizard}>
            <div className={s.skFigure} />
            <div className={s.skWizardSide}>
              <Skeleton width="80%" />
              <Skeleton width="55%" />
              <Skeleton width="70%" />
              <Skeleton width="64%" />
            </div>
          </div>
          <div className={s.skRow}>
            <span className={s.skGrow} />
            <Skeleton width="5.4em" />
            <Skeleton width="5.4em" />
          </div>
        </>
      )}
      {layout === 'split' && (
        <>
          <div className={s.skRow}>
            <Skeleton width="8em" />
            <span className={s.skGrow} />
            <Skeleton width="10em" />
          </div>
          <div className={s.skSplit}>
            <div className={s.skList}>
              {[0, 1, 2, 3, 4].map((i) => (
                <div key={i} className={s.skRow}>
                  <Skeleton width={i === 1 ? '86%' : '68%'} />
                  <span className={s.skGrow} />
                  <Skeleton width="2.4em" />
                </div>
              ))}
            </div>
            <div className={s.skDetail}>
              <Skeleton width="45%" />
              <Skeleton width="72%" />
              <div className={s.skFigure} />
              <Skeleton width="90%" />
              <Skeleton width="58%" />
            </div>
          </div>
        </>
      )}
      {layout === 'form' && (
        <>
          <div className={s.skRow}>
            <Skeleton width="6em" />
          </div>
          {[0, 1, 2].map((i) => (
            <div key={i} className={s.skGroup}>
              <Skeleton width="5em" />
              <div className={s.skRow}>
                <Skeleton width={i === 1 ? '32%' : '48%'} />
                <span className={s.skGrow} />
                <Skeleton width="5em" />
              </div>
            </div>
          ))}
        </>
      )}
    </div>
  )
}

/*
 * 页签槽（2026-10-05）：页签从卸载重挂改成**常驻 + 切显示**（作者：「所有页面我都
 * 希望保持我之前点击的状态」）。每页常驻挂一次，槽只切 data-hidden —— 滚动位置、
 * 页内步骤（校准的 Z/XY/测试模型）、输入草稿、抽屉开合全部留住，切回也不重新拉数据。
 * 走 visibility 不走 display：display:none 会把滚动位置一起毁掉。
 * （"回到本页对一次底账"那套 2026-10-06 随 AppState 退役 —— 页面订阅
 * `src/app/state/appState.ts`，底账一变所有页同帧换账，不再需要 active prop。）
 */
function PageSlot({
  hidden,
  page,
  owner,
  layout = 'list',
  children,
}: {
  hidden: boolean
  /** owner 是页签 id（与 tab 同值）；这一页里开的 Modal 都归它 */
  owner: string
  /**
   * a02：非首页槽带 `data-page` —— 共享 UI 原语（ui.module.css）的圆润化
   * 只作用在带标记的槽里，首页槽（含它的弹窗）保持原样。
   */
  page?: string
  /** 懒加载占位用哪种轮廓（见 `PageLoading`）；不传按列表页画 */
  layout?: PageLayout
  children: ReactNode
}) {
  return (
    <ModalOwnerContext.Provider value={{ owner, active: !hidden }}>
      <div className={s.pageSlot} data-hidden={hidden || undefined} data-page={page}>
        {/* 懒加载页第一次挂载时会 suspend —— 这一层兜住那一瞬（见 `PageLoading`） */}
        <Suspense fallback={<PageLoading layout={layout} />}>{children}</Suspense>
      </div>
    </ModalOwnerContext.Provider>
  )
}

export default function App() {
  const rootRef = useRef<HTMLDivElement>(null)
  const density = useDensity(rootRef)
  const [tab, setTab] = useState('machine')

  /* 原生菜单「关于 SupportEase」：事件到了就在这扇窗里弹模态框，不开新窗 */
  const [aboutOpen, setAboutOpen] = useState(false)
  useEffect(() => {
    let alive = true
    let off: (() => void) | undefined
    void listen(ABOUT_EVENT, () => {
      if (alive) setAboutOpen(true)
    }).then((un) => {
      off = un
      if (!alive) un()
    })
    return () => {
      alive = false
      off?.()
    }
  }, [])

  /*
   * **切页的唯一出口**：先收掉所有还开着的放大预览，再换页。
   *
   * 放大层 portal 到 `body`，页面切走只是 `PageSlot` 给一层 `hidden`（组件还挂着）——
   * 不先收的话，报告页点开的板子图会跟着停在新页上。登记表在
   * `components/zoom/zoomPreview.ts`；顶栏、跨页跳转、开发台都走这里。
   */
  const switchTab = useCallback((next: string) => {
    closeAllZoomPreviews()
    /* 页面框按 owner 隐藏 / 回归，不在这里 close；全局框自然不受影响 */
    setTab(next)
  }, [])

  /* 置顶档位（工艺页那枚胶囊点出来的）；落到窗口上的是下面 `postProcess` 之后那条 effect */
  const pin = usePinPref()

  /*
   * 界面动作记录（2026-11-12）：全局点击捕获装一次；页签变化也记一笔 ——
   * 切页的入口有五六处（顶栏、跨页跳转、开发台），都改同一个 `tab`，
   * 所以一条 effect 就够，不必逐处埋点（与上面置顶那条同一个理由）。
   */
  useEffect(() => installUiTracking(), [])
  useEffect(() => {
    setUiPage(tab)
    track('tab', { to: tab })
  }, [tab])

  /*
   * **把拖窗口当成一件单独的事管**（2026-12-06 作者：「做成一个窗口拖动缩放的事物去
   * 管理，尽最少可能地让它避免重渲染」）：
   *
   * 拖动期间只给 `.shell` 挂一个 `data-resizing`，CSS 里把过渡 / 动画全停 ——
   * 此时唯一该发生的是布局本身。松手 160ms 后才摘掉，恢复动效。
   *
   * 只写 DOM 属性，不走 state：拖一次窗口不应该让 App 重渲染。
   */
  useEffect(() => {
    const el = rootRef.current
    if (el === null) return
    let timer = 0
    const mark = () => {
      if (el.dataset.resizing !== 'true') el.dataset.resizing = 'true'
      window.clearTimeout(timer)
      timer = window.setTimeout(() => {
        delete el.dataset.resizing
      }, 160)
    }
    window.addEventListener('resize', mark, { passive: true })
    return () => {
      window.removeEventListener('resize', mark)
      window.clearTimeout(timer)
      delete el.dataset.resizing
    }
  }, [])

  /*
   * **关窗前拦一下**（原生守卫，不再用浏览器 `beforeunload` —— 那会弹网页式的
   * 「重新加载站点？」原生对话框）。改名 / 删除 / 复制 / 备注 / 归属是立即执行的，
   * 不留未保存状态；拦的判据在后端 `client_close::guard_close`（草稿状态 `changed` /
   * `unverifiable`），拦下时发这一条事件，前端弹自绘确认框。
   */
  const CLOSE_EVENT = 'mkp://close-requested'
  const [closeAsk, setCloseAsk] = useState(false)
  useEffect(() => {
    let alive = true
    let off: (() => void) | undefined
    void listen(CLOSE_EVENT, () => {
      if (alive) setCloseAsk(true)
    }).then((fn) => {
      if (alive) off = fn
      else fn()
    })
    return () => {
      alive = false
      off?.()
    }
  }, [])

  /*
   * 预设页右键「在 BBS 预设查看器中打开」要跨页带一个目标过去。
   *
   * 存文件名而不是存整行：BBS 页自己有一份清单，按名字查得到就选中，查不到就说一句 ——
   * 两页的数据源不是同一份（预设页走 `src/api`，BBS 页走本机 BBS 目录），不能互相塞对象。
   * `nonce` 是「同一个文件再点一次也要重新触发」用的，不然第二次点没反应。
   *
   * BBS 页（P5）接上来之后这一格有了读者 —— 它整份传下去，由那一页按文件名在
   * 自己的清单里找（见 `src/app/bbs/PageBbs.tsx` 里那个 effect）。
   */
  const [pendingBbs, setPendingBbs] = useState<{ name: string; nonce: number } | null>(null)

  const openBbs = useCallback((name: string) => {
    setPendingBbs((prev) => ({ name, nonce: (prev?.nonce ?? 0) + 1 }))
    switchTab('bbs')
  }, [switchTab])

  /*
   * 反方向那一条（2026-10-13，工艺页 → 预设页）：工艺页「MKP 工艺」档里那几份
   * **还没下载**的，点一下就跳过来把那一份取回去 —— 去的是预设页的
   * 「切片器配置 → 云端」那一栏（下载在那儿）。
   *
   * 与 `openBbs` 同一个形状：**跨页跳转的出口由外壳给**，页面只把"我要去"交出去；
   * `nonce` 同样是"再点一次也要重新触发"。带的那点意图（切到切片器那一栏 /
   * 定位到某一文件）由预设页自己认（见 `PagePresets` 的 `pending`）。
   */
  const [pendingPresets, setPendingPresets] = useState<{
    nonce: number
    /** 要定位的那一份本地文件名（首页版本胶囊跳转）；不填 = 旧的「切片器 → 云端」意图 */
    locate?: string
  } | null>(null)

  const openPresetsForSlicer = useCallback(() => {
    setPendingPresets((prev) => ({ nonce: (prev?.nonce ?? 0) + 1 }))
    switchTab('preset')
  }, [switchTab])

  /** 首页版本胶囊 → 预设页并定位到当前这份预设（清筛选后滚动 + 闪行，见 `PagePresets`） */
  const openPresetAt = useCallback(
    (fileName: string) => {
      setPendingPresets((prev) => ({ nonce: (prev?.nonce ?? 0) + 1, locate: fileName }))
      switchTab('preset')
    },
    [switchTab],
  )

  /*
   * 「重看引导」（设置页那一颗）：清掉走完的进度 → 换到首页 → 落到校准那一步。
   *
   * 与 `openBbs` / `openPresetsForSlicer` 同一条规矩：**跨页跳转的出口由外壳给**，
   * 页面只把"我要重看"交出去。到首页那一步由 `PageHome` 的 `pending` 接（nonce 让
   * 连点两下也能再跳一次）。不这么做的话，人在设置页点完什么都看不见 —— 用户
   * 2026-11-30 原话：「点了要有一些效果才对」。
   */
  const [pendingGuide, setPendingGuide] = useState<{ nonce: number } | null>(null)
  const replayGuide = useCallback(() => {
    resetOnboard()
    switchTab('machine')
    setPendingGuide((prev) => ({ nonce: (prev?.nonce ?? 0) + 1 }))
  }, [switchTab])

  /*
   * 预设页那句「此预设需要更新版 SupportEase」的「去更新」出口：切到设置页。
   *
   * ★ 它与 `openBbs` 同类 —— **跨页跳转的出口由外壳给**，页面只负责把"我要去"交出去。
   *   为什么不在预设页自己跳：页签状态住在外壳（`tab` 在这儿），页面不该伸手改它。
   */
  /*
   * `target` = 设置页里的落点 id（2026-11-04 作者：「点了之后是跳过去，然后滚动定位到
   * 那个开关位置」）。报告页碰撞那格与后处理弹窗那颗「去设置」都给
   * `SETTINGS_TARGET_TOWER`；`nonce` 让"同一个落点连点两下"也能再滚一次
   * （值没变时 effect 不会重跑）。
   *
   * ★ 只收 `SettingsTargetId`（唯一出处 `settings/targets.ts`），不收裸 string：
   *   以前弹窗那颗裸传 `onOpenSettings()` 只把页签切过去、没滚到开关，就是"漏带
   *   落点"这一类坏法。现在类型 + `check-locate.mjs` 一起钉住。
   */
  const [settingsTarget, setSettingsTarget] = useState<SettingsTarget | null>(null)
  const openSettings = useCallback((target?: SettingsTargetId) => {
    switchTab('settings')
    setSettingsTarget(target === undefined ? null : { id: target, nonce: Date.now() })
  }, [switchTab])

  /*
   * 右上角「有新版本」通知（2026-11-05，作者：「点击了就跳转过去定位」）。
   *
   * 触发源是**同一份更新快照**：候选第一次出现、且不是本次启动时就在盘上的旧账
   * （`onNewPending` 里判），才弹这一条。忽略过的版本不会走到这里 —— 快照的
   * `pendingVersion` 已经把它排除了，所以这里不再读 localStorage。
   *
   * ★ 同一个版本号一次会话只弹一条；8 秒自己走（纯提示 + 一颗按钮，不做 sticky）。
   */
  const lastNotifiedVersion = useRef<string | null>(null)
  useEffect(() => {
    return onNewPending((version) => {
      if (!version || lastNotifiedVersion.current === version) return
      lastNotifiedVersion.current = version
      let id = ''
      id = notify({
        kind: 'info',
        title: msg('notify.update.title'),
        text: msg('notify.update.text', { version }),
        ttl: 8,
        actions: [
          {
            label: msg('notify.update.view'),
            primary: true,
            onClick: () => {
              if (id !== '') dismiss(id)
              openSettings(SETTINGS_TARGET_UPDATE)
            },
          },
        ],
      })
    })
  }, [openSettings])

  /*
   * 后处理那一屏的「看报告」出口（跨页跳转的出口由外壳给，与 `openBbs` / `openSettings` 同类）。
   * 失败也照样进报告页 —— 那一条执行记录里写着原因与错误码（见 `app/postprocess/`）。
   *
   * 报告页常驻挂载，导出框开着切走再跳回来会一直盖着内容；这个 nonce 让报告页收起它。
   */
  const [dismissExportNonce, setDismissExportNonce] = useState<number | null>(null)
  const openReport = useCallback(() => {
    switchTab('report')
    setDismissExportNonce((prev) => (prev ?? 0) + 1)
  }, [switchTab])

  /* 后处理那一趟：读一次，两处用（见 import 处那条注释） */
  /*
   * 后处理那一趟的状态：`silent` 决定它会不会自己弹出来。
   *
   * 设置页「后处理模式」选了静默 ⇒ 这一屏**永远不自己弹**（跑着不弹、跑完也不弹），
   * 只在标题栏右上角留一枚状态（作者 2026-10-17：「选择了静默，就不用出现弹窗，
   * 就是不用这个后处理的前端出现，缩在右上角就可以，结束也不出现」）。
   *
   * ★ 读不到偏好（还没读回来 / 读失败）按 **GUI** 处理：静默是用户主动选的
   *   "这次别打扰我"，读不到时退回"看得见"那一侧 —— 免得用户以为程序没动静。
   *   与后端 `hook_ipc::wants_display` 的兜底同一个取向。
   *
   * ★★ 这一格是**活的**：设置页改档后 `usePostprocPrefs` 会广播给每一份读者，
   *   `silentPostproc` 跟着变、`usePostProcessRun` 立刻按新档摆（2026-10-27 修：
   *   原来是各读各的模块缓存，设置页改成 GUI 之后外壳还按静默走，模态框再也不出来）。
   */
  const { prefs: postprocPrefs } = usePostprocPrefs()
  const silentPostproc = postprocPrefs?.resolved.uiMode === 'silent'
  const postProcess = usePostProcessRun(silentPostproc)

  /*
   * **窗口置顶：落地只看这一处**（2026-10-17）。
   *
   * 两条理由算出一个层级：
   *   · 档位（AppState 里那一格，工艺页那枚胶囊点出来的）：`always` 恒置顶、
   *     `page` 只在工艺页（`tab === 'bbs'`）置顶、`off` 不置顶；
   *   · 这一屏**正在等一个回答**（下面 `askTop`）—— 2026-11-17 作者：
   *     「在这个页面的时候，他可以自动置顶窗口，可以在设置页面关闭自动置顶」。
   *     那一屏是切片器拉起来问一句的：用户切回切片器看图 / 摆模型时它会被盖住，
   *     两分钟没人答就按"不跑"收场 —— 人根本没看见。设置页可以关（出厂开），
   *     读不到偏好按开处理（与静默档那条同一条取向：读不到时给人看得见的那一侧）。
   *
   * ★ 切页的每一个入口（顶栏页签、`openBbs`、`openPresetsForSlicer`、开发台）
   *   最终都改的是 `tab`，所以一条 effect 就够，不必逐处埋点。
   * ★ 不写盘、不发广播：档位没变，只是把它落到窗口上（见 `api.applyPin`）。
   * ★★ 问句那一格是**唯一**判据（`run.question`，钩子收掉它时归零）；不许另起
   *   一条只算页签的 effect —— 两个源各设一次 `always_on_top`，会在问句屏与
   *   切片器之间来回抢层级。
   */
  const askTop =
    asksForAnswer(postProcess.run, postProcess.dismissed) &&
    (postprocPrefs?.resolved.autoTopOnAsk ?? true)
  useEffect(() => {
    void api.applyPin(tab === 'bbs', askTop).catch(() => {
      /* 置顶失败不该打断用户 —— 真实原因是窗口没了之类，日志在 Rust 侧 */
    })
  }, [pin, tab, askTop])

  /*
   * 收起口径只有三条，不再给设置页单开一套：
   *   · 点空白 / Esc；
   *   · 点任意顶栏页签（包括设置页）；
   *   · 用户自己点「后台运行」/「关闭」。
   * 结果到了就一直摆在屏上，直到用户做上面这些动作。
   */
  const parkPostProcess = postProcess.park ?? postProcess.dismiss
  /*
   * 后处理那一屏把统一收起入口挂到这里。
   * 页签 / 设置页折叠不再直接改业务状态 —— 那样会跳过 morph，看起来就是"直接消失"。
   */
  const postProcessCollapseRef = useRef<PostProcessCollapse | null>(null)
  const tabSwitchCollapseTimerRef = useRef<number | null>(null)
  const cancelTabSwitchCollapse = useCallback(() => {
    if (tabSwitchCollapseTimerRef.current === null) return
    window.clearTimeout(tabSwitchCollapseTimerRef.current)
    tabSwitchCollapseTimerRef.current = null
  }, [])
  const registerPostProcessCollapse = useCallback((collapse: PostProcessCollapse | null) => {
    postProcessCollapseRef.current = collapse
  }, [])
  /* 切页错峰：页签切换排在切页中段 */
  const scheduleTabSwitchCollapse = useCallback(() => {
    cancelTabSwitchCollapse()
    tabSwitchCollapseTimerRef.current = window.setTimeout(() => {
      tabSwitchCollapseTimerRef.current = null
      const collapse = postProcessCollapseRef.current
      if (collapse !== null) collapse()
      else parkPostProcess()
    }, TAB_SWITCH_COLLAPSE_MS)
  }, [cancelTabSwitchCollapse, parkPostProcess])
  /*
   * **顶栏页签那一下 = 收起后处理那一屏**（2026-12-06 作者：「点击任意的都收起，
   * 比如就在报告页面，我还点击报告，也收起」）。
   *
   * 落点与「去设置」同一条：停驻进右上角胶囊（`park`），不是 `close` —— 收起之后
   * 还得点得回来。正在等回答的那一问不收（`screenDismissed` 本来也会把它顶回来，
   * 见 `facts.ts`）。只挂顶栏这一处：`openBbs` / `openPresetsForSlicer` 是程序
   * 自己换页，不该顺手关掉人正看着的框。
   *
   * ★ **只在那一屏真在屏上时才收**（`!dismissed`）：已经点过「关闭」/「后台运行」的，
   *   `park` 会把那枚停驻胶囊重新叫出来 —— 用户明明关掉了，切个页签又冒出一枚
   *   「已完成」，像没关干净。
   */
  const onTopTab = useCallback(
    (next: string) => {
      if (
        postProcess.run !== null &&
        !postProcess.dismissed &&
        canCollapsePostProcess(postProcess.run)
      ) {
        /*
         * 先切页：点下去立刻换页，让新页先接管这一帧。
         * 收起放在页签过渡中段（约 90ms），不再等整个 morph 结束才响应页签。
         */
        switchTab(next)
        scheduleTabSwitchCollapse()
        return
      }
      cancelTabSwitchCollapse()
      switchTab(next)
    },
    [cancelTabSwitchCollapse, postProcess.dismissed, postProcess.run, scheduleTabSwitchCollapse, switchTab],
  )
  return (
    <div ref={rootRef} className={s.shell} data-density={density} data-tab={tab}>
      {/* 浅色窗底那层微风：**只有设置页要它**（作者 2026-11-18：切页时它跟到别的页面上，
          像是那一页的背景漏了过来）。其它页的底色由 `.shell::before` 那三层渐变负责。 */}
      {tab === 'settings' && <BreezeBackdrop />}
      {/* 开发台（`dev-preview` 事件的接收口）：只在开发构建里收得到事件，真机上是恒"没有"
          （见 `app/dev/preview.tsx`）—— 放最外层，各页的模态框都能认领自己的那一格 */}
      <DevPreviewProvider>
      {/* 开发台：把那一格所在的页签切到前台（认领方在别的页签上时，光开框看不见） */}
      <DevPreviewTabs onTab={switchTab} />
      {/* 通用导入入口（第十二层）包在最外层：拖拽事件要落在外壳上、重名那一格要盖全窗 */}
      <FileImportProvider>
        <TopTabs
            tabs={tabs}
            active={tab}
            onChange={onTopTab}
            density={density}
            platform={PLATFORM}
            /* 后台跑着的那一趟：喂给标题栏那枚小胶囊（**不再是页签下面一条横条**，
               那条一出现就把整页往下推 —— 作者 2026-10-17 否了它的位置）。
               ★ 设置页也给（作者 2026-11-13：「也留胶囊」「还可以在设置页点开胶囊」）：
               跑着 / 问句收起后照样点得回来；「完成」在那一页由上面那条 effect 折成胶囊，
               点开后一直开着，切走再切回来才立刻折。 */
            postProcess={postProcess}
            /* 标题栏那枚"有更新"小胶囊：点一下翻到设置页的软件更新那一块 */
            onOpenUpdate={() => openSettings(SETTINGS_TARGET_UPDATE)}
          />

          {/*
           * **内容区**（标题栏以下那一整块）—— 浮层的坐标系。
           *
           * 之前这些浮层直接挂在 `.shell` 上（整扇窗、含标题栏），绝对定位的
           * `inset: 0` 量到的是**整窗**：通用模态框于是居中在"窗口高度"上，
           * Windows 的标题栏是一条实心白条，框一眼看过去就是偏下（作者 2026-11-18 截图）。
           *
           * 内容区单独成一层之后，`inset: 0` 天然等于"标题栏以下" —— 居中不用减任何
           * 高度、也不用问平台（两平台的外壳结构本来就一样，见 `App.module.css` 的 `.stage`）。
           */}
          <div className={s.stage}>
            {/*
             * 浮层层住在内容区里（不是整扇窗）：它的 `.layer` 是 `inset: 0`，于是自动等于
             * **标题栏以下** —— 右键菜单 / 下拉的碰撞边距也据此算，菜单不会压到标题栏。
             */}
            <FieldLayer>
            {/* 导入结果 / 重名那一格（2026-10-13 起是模态框，不再是标签栏下面那条横幅）：
                有结果才出现；遮罩跟着 `.stage` 走 —— 与其它模态框同一条中线 */}
            <ImportBanner />
            <AboutModal open={aboutOpen} onClose={() => setAboutOpen(false)} />
            {/*
              关窗 / Cmd+Q 被后端 `client_close::guard_close` 拦下时问这一句
              （自绘确认框，不弹浏览器原生的「重新加载站点？」）。
              留着 = 取消关闭；仍要关闭 = 立牌放行退出。
            */}
            <Modal
              open={closeAsk}
              size="sm"
              title="还有未保存的改动"
              onClose={() => setCloseAsk(false)}
              footer={
                <>
                  <Btn onClick={() => setCloseAsk(false)}>留着</Btn>
                  <Btn
                    variant="danger"
                    onClick={() => {
                      setCloseAsk(false)
                      void api.closeNow()
                    }}
                  >
                    仍要关闭
                  </Btn>
                </>
              }
            >
              <p style={{ margin: 0 }}>关掉软件，这些改动就没了。</p>
            </Modal>

            <main className={s.body}>
              <PageSlot hidden={tab !== 'machine'} owner="machine">
                <PageHome density={density} pendingGuide={pendingGuide} onOpenPreset={openPresetAt} />
              </PageSlot>
              <PageSlot hidden={tab !== 'preset'} page="presets" owner="preset" layout="list">
                <PagePresets
                  density={density}
                  onOpenBbs={openBbs}
                  onOpenSettings={openSettings}
                  pending={pendingPresets}
                />
              </PageSlot>
              <PageSlot hidden={tab !== 'calib'} page="calib" owner="calib" layout="calib">
                <PageCalib />
              </PageSlot>
              <PageSlot hidden={tab !== 'bbs'} page="bbs" owner="bbs" layout="bbs">
                <PageBbs
                  density={density}
                  pending={pendingBbs}
                  onNeedDownload={openPresetsForSlicer}
                />
              </PageSlot>
              <PageSlot hidden={tab !== 'report'} page="report" owner="report" layout="report">
                {/* 碰撞那一趟会多一句"去设置里打开智能塔位置"—— 出口由外壳给，与预设页同一条规矩 */}
                <PageReport
                  onOpenSettings={openSettings}
                  dismissExportNonce={dismissExportNonce}
                />
              </PageSlot>
              <PageSlot hidden={tab !== 'settings'} page="settings" owner="settings" layout="form">
                {/* 落点：从报告页的「去设置」跳进来时滚到「智能塔位置」那一行并闪一下 */}
                <PageSettings target={settingsTarget} onReplayGuide={replayGuide} />
              </PageSlot>
            </main>
            {/* 设置页上「完成」那一幕由上面那条 effect 折成胶囊；跑着 / 问句照常弹。
                ★ 这里不再按页签拦渲染：「完成」先摆 10 秒再折，那就得让它真的渲出来 */}
            <PostProcessModal
              view={postProcess}
              onOpenReport={openReport}
              onOpenSettings={openSettings}
              onRegisterCollapse={registerPostProcessCollapse}
              onCollapseStart={cancelTabSwitchCollapse}
            />
          </FieldLayer>
        </div>
      </FileImportProvider>
      </DevPreviewProvider>

      {/* Windows 的 decorations: false 之后系统 resize 边框在可见窗口之外，
          补一圈内侧命中区让抓取带跨在边界上。macOS 不需要——系统管 resize */}
      {inTauri && PLATFORM === 'windows' && <ResizeEdges />}

      {/* 通知停泊区（右上角）。**挂在根部一次**就够 —— 它自己 portal 到 body，
          与这里的 DOM 层级无关（见 `notify/NotifyHost.tsx` 头注释） */}
      <NotifyHost />

      {/* 操作引导的提示层：同样自己 portal 到 body（它要量视口坐标，
          不能落在带 transform 的外壳里）。没有引导可走时它什么都不画 */}
      <TourLayer />

      {/* 提示气泡：全站唯一的那个（2026-10-30）。
          认 `data-tip` 元素（`Btn` 已把 `title` 转成它），位置与避让都在它里面算。
          ★ 挂在根部：它用 `position: fixed`，祖先里不能有 `container-type` / `transform`，
            否则会退化成相对那个容器定位（设置页 `.page` 就是 container，所以不能挂进去）。 */}
      <TipLayer />
    </div>
  )
}
