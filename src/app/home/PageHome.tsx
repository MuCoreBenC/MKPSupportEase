/*
 * 首页 —— 从 v029/pages/PageMachineV029 整份搬来的那一页（A31 上看到的就是它）。
 *
 * 这一轮的目的是**找回原样**，所以只做了三件事：
 *   1. 改名：文件名 / 组件名 / 引用的每一个件与 CSS Module 加 A44 后缀。
 *   2. 改 import：全部指向 A44 内部（`../calib/*`、`../ui/*`、`./*`），
 *      `src/calib/*.generated` 那份板子坐标是共享资产，照旧直接 import。
 *   3. 删掉 `src/dev/devStore` 那处调试钩子：`useDevState().fadeMs` 换成常量 FADE_MS。
 *
 * 数据（T10 起）：三级选择与「文件」那一级都消费**文件体系**（`useCatalog` 的
 * getMachines + getPresetFiles；取件与三轴走 `usePreset`）—— 手编表退场。
 * 作者点名的效果：「A1 就是 A1（A1.toml），P1S 的版本就是 LITE」。
 * 版面、动画、注释一行没动。
 */

import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
} from 'react'
import SlideDeck, { type DeckHandle, type Sheet } from './SlideDeck'
/* 教程入口：固定在底部「复制脚本」右边，只在"校准那几页"出现 */
import { useGuideEntry } from './GuideEntry'
import MachinePicker, { type Option, type Selection } from './MachinePicker'
import { api, errorBrief, errorText, uiErrorOf } from '../../api'
import type { CalibModel, PostProcessCommand, UiError } from '../../api'
import { msg, useLocale, useText, useT, type StringKey, type Text } from '../../i18n'
import { bi } from '../shared/dataLabel'
import ModelVersionRow from '../shared/ModelVersionRow'
import {
  DEFAULT_VERSION_ID,
  MODEL_VERSIONS,
  TEST_MODEL_ID,
  modelVersionTitle,
} from '../shared/calibVersions'
import {
  activeForSelection,
  activeIdentityOf,
  localActiveForSelection,
  useActiveSelection,
  withCurrentOption,
} from './activeSelection'
import { notify } from '../notify/notify'
import {
  activateFile,
  appStateMutated,
  useActivePreset,
  useActivePresetReady,
} from '../state/appState'
import { deliveryMutated, useCatalogRevision, useDeliveryRevision } from '../state/deliveryState'
import { usePresetUsage } from '../state/usePresetUsage'
import { useCatalog } from './useCatalog'
import BootFailure from './BootFailure'
import { hideBootSkeleton, showBootSkeleton } from '../bootSkeleton'
import { useBundleFiles } from './useBundleFiles'
import { deriveHomeView } from './homeState'
import PresetStack from './PresetStack'
import type { BundleCompanion, BundleCompanionState } from './PresetStack'
import CalibPlate from '../calib/CalibPlate'
import PresetPickerDrawer from '../params/PresetPickerDrawer'
import type { PresetPickerRow } from '../params/PresetPickerDrawer'
import { useLocalPickerRows, useLocalPresetFiles } from '../presets/localPickerRows'
import { useLongPress } from './useLongPress'
import { useDrawerWidth } from '../shared/useDrawerWidth'
import { StaleCatalogHelp } from '../shared/StaleCatalogHelp'
import { isStaleCatalogError } from '../shared/staleCatalog'
import { STORAGE } from '../../api/storageKeys'
import HeroFade from './HeroFade'
import CardFrame from './CardFrame'
import CalibHead from '../calib/CalibHead'
import PlateZoom from '../calib/PlateZoom'
import { HomeCardStack, StepRail } from './HomeGuide'
import CopyAction from './CopyAction'
/* 取后处理命令走全站那一个出口（见 `loadCommand` 那段注释：只是反馈方式仍用页面底部气泡） */
import { postProcessCommand } from '../postprocess/copyScript'
import { Btn } from '../ui/Controls'
/* 模态框**只有一套**（2026-10-10 作者：两套"不行……强制去统一只能用一种"）——
   稿内那套 `ui/Modal` 退场，一律用通用居中框 */
import { HeadNote, Modal } from '../../components/modal'
import type { Density } from '../../hooks/useDensity'
import { useDevDefaults } from './devDefaults'
import { pickArt } from './heroArt'
import { useArtLayers } from './useArtLayers'
import {
  AXIS_ROWS,
  Z_LEGEND_KEY,
  Z_TIP_KEY,
  axisText,
  xyHitLabel,
  zHitLabel,
} from '../calib/calibAxes'
import { presetForCalibration, useCalibration } from '../calib/useCalibration'
import { usePreset } from '../calib/usePreset'
/* 第五步那张合影：**界面自带素材**（不进 Catalog / Delivery）——
   取图那一步（浅 / 深两张位图）收在 `heroPileSource` 里，见它的文件头 */
import { heroPileSource } from '../assets/hero/heroPile'

import { useIsDark } from '../state/appState'
import { currentSlicerArgs } from '../shared/slicer'
import { SlicerPickView } from '../shared/SlicerPickView'
import ModelCacheRow from '../shared/ModelCacheRow'
import p from './PageHome.module.css'

/*
 * 板子的配色**跟着应用主题走**（2026-10-12 深色模式那一刀落地）——
 * 同校准页：那块 SVG 的配色是生成器里写死的两套，读不到 CSS 变量，要真值。
 */
// eslint-disable-next-line no-restricted-syntax -- 生成器主题键（THEMES['浅色'|'深色'] 系），必须与数据逐字一致
const PLATE_THEME_OF = { dark: '深色', light: '浅色' } as { dark: string; light: string }

/** 两张校准卡在 sheets 里的位置：按页拦截换页要认它们 */
const CALIB_Z_INDEX = 2
const CALIB_XY_INDEX = 3
const CALIB_MODEL_INDEX = 4

/** 点击不让它拿焦点：拿了焦点浏览器会把它滚进可视区，整页就跟着挪。键盘 Tab 不受影响 */
const noFocus = (e: { preventDefault: () => void }) => e.preventDefault()

/** 版本角标：契约给的是中文 tag，组件只收三档色调 —— 没配过的 tag 不给 tone（走 muted） */
const TAG_TONE: Record<string, Option['badgeTone']> = {
  推荐: 'rec',
  热门: 'hot',
  最新: 'new',
}

/**
 * 参数行：标签 | 数字 | 单位。
 *
 * ★ 2026-10-30（作者：「这些单位啊，都是靠右的……我感觉它总是没对齐」）：
 * 值原来是**一整串左对齐**（`-25.90 mm`），于是数字左缘齐、右缘参差（`-25.90` 六位、
 * `14.00` 五位），单位跟着数字宽度跑。现在把「最后一个空格」当分界拆成两段：
 * 数字右对齐、单位右对齐到同一条竖线（单位列固定宽，`mm` 与 `mm/s` 才都能对齐）。
 *
 * 为什么用 `lastIndexOf(' ')` 而不是固定正则：值只有两种形状 —— `数字 单位`
 * 与 `—`（没值），后者没有空格，两段都留在数字那一格，右对齐照样成立。
 */
function Rows({ items }: { items: [string, string][] }) {
  return (
    <dl className={p.rows}>
      {items.map(([label, value]) => {
        const cut = value.lastIndexOf(' ')
        const num = cut > 0 ? value.slice(0, cut) : value
        const unit = cut > 0 ? value.slice(cut + 1) : ''
        return (
          <div className={p.row} key={label}>
            <dt className={p.label}>{label}</dt>
            <dd className={p.value}>
              <span className={p.num}>{num}</span>
              <span className={p.unit}>{unit}</span>
            </dd>
          </div>
        )
      })}
    </dl>
  )
}

interface PageHomeProps {
  density: Density
  /**
   * 「重看引导」要落地的落点（2026-11-30）：设置页点了那颗，外壳换到这里并带一个
   * `nonce`；本页收到就跳到校准那一步 —— 引导第一站正好在那儿。
   * `nonce` 让"连点两下"也能再跳一次（值没变时 effect 不会重跑）。
   */
  pendingGuide?: { nonce: number } | null
  /**
   * 版本胶囊「快拆版261111 ›」→ 预设页并定位到正在用的这一份（作者 2026-12-21）。
   * 跳转出口由外壳给（页签状态住在那儿），本页只把目标（文件名 + 落点）交出去。
   */
  onOpenPreset?: (target: { fileName: string; path: string | null }) => void
  /**
   * 文件名**长按** → 预设页打开这一份的「修改参数」（与后处理四格长按同一条出口）。
   * 不给就不接长按（也不挂进度线动效）。
   */
  onOpenPresetParams?: (req: { path: string | null; fileName: string }) => void
}

export default function PageHome({
  density,
  pendingGuide,
  onOpenPreset,
  onOpenPresetParams,
}: PageHomeProps) {
  /* 这一页所有用户能读到的字都走字典（2026-10-26） */
  const tr = useT()
  const say = useText()
  const locale = useLocale()
  /* 板子配色跟随应用主题（见文件头那条注释）：真值在 useIsDark() 里解析好了 */
  const isDark = useIsDark()
  const plateTheme = PLATE_THEME_OF[isDark ? 'dark' : 'light']
  /* 第五步那张合影（深浅各一张位图，见 heroPile.ts）：记忆化是为了 `sheets` 那个
     useMemo 的依赖稳定 —— 直接调的话每渲染一个新对象，卡片面就会跟着重算 */
  const pile = useMemo(() => heroPileSource(isDark), [isDark])
  const deckRef = useRef<DeckHandle>(null)
  /* 现在停在第几页：悬浮教程入口只在校准那几页露头（机型页 / 配置页不出现） */
  const [sheetIndex, setSheetIndex] = useState(0)

  /* 「重看引导」跳过来：落到校准第一步（打开模型那颗就在那张卡上） */
  useEffect(() => {
    if (pendingGuide === undefined || pendingGuide === null) return
    deckRef.current?.jumpTo(CALIB_Z_INDEX)
  }, [pendingGuide])

  /* 分级揭示的淡入时长：面板里调（产品仓里是常量 FADE_MS） */
  const { fadeMs } = useDevDefaults()

  /** `name` 存键（`msg`）：这个弹窗会一直开着，换语言时框里那几句话得跟着翻 */
  /* 模型清单统一走 `MODEL_VERSIONS`（校准模型 + 测试模型分组，两页同一份） */
  const [openModel, setOpenModel] = useState<{
    id: string
    name: Text
  } | null>(null)
  /* 「打开测试模型」弹窗的**真实状态**（2026-10-09）：本机有没有缓存由盘说了算 */
  const [modelInfo, setModelInfo] = useState<CalibModel | null>(null)
  const [modelBusy, setModelBusy] = useState(false)
  /* 打开模型那一步的错：留**整条**（人话 + 稳定码）—— 内容区那块说明按码出现
     （见 StaleCatalogHelp 抬头：目录版本不同才给说明，文件真坏不给，只有码分得清） */
  const [modelErr, setModelErr] = useState<UiError | null>(null)
  const [pending, setPending] = useState<{ from: number; to: number } | null>(null)
  /* 预设抽屉要换一份、但本页有未保存草稿时，先把要换的那**一行**记下来等确认。
     ★ 记整行（含文件名 + 路径），不是只记 `机型/版本` —— 确认后要与「使用」走同一条
     按文件的路（2026-10-30，见 `applyRow`）。
     （入口是抽屉的 `onUse` 里那个 `if (dirty)` —— 2026-10-14 之前还有"校准卡里的
     预设下拉"那一条，那条随 `PresetLine` 一起删了。） */
  const [presetAsk, setPresetAsk] = useState<PresetPickerRow | null>(null)
  /* 预设抽屉（与「校准」tab 同一颗）：pill 点开，从左缘出 */
  const [pickerOpen, setPickerOpen] = useState(false)
  // 保存 / 放弃之后自己发起的那一次跳转不该再被拦
  const bypass = useRef(false)

  /* ---------- 文件体系：三级清单与「文件」那一级都从这里来（T10） ---------- */
  const catalog = useCatalog()
  /* 品牌的显示名（机型的 `brand` 存的是品牌显示名）—— 英文界面走 `nameEn` */
  const brandLabel = useCallback(
    (id: string): string => {
      const b = catalog.brands.find((x) => x.name === id)
      return b === undefined ? id : bi(b.name, b.nameEn ?? undefined, locale)
    },
    [catalog.brands, locale],
  )

  /*
   * T9/T10 联动（预设页 → 首页）：对准「正在使用的那一条」（AppState 的 activePreset 格）——
   * 预设页应用了哪一份，这里三级选择就反填成哪一台。active 的 machineId / versionId
   * 与选择器是**同一套 id**（不再有映射表）。
   * 底账从唯一客户端订阅（`useActivePreset`）：应用 / 撤销 / 删除一发生，
   * 这里同帧换基准 —— 不需要回页签对账（第一轮的补丁已拆，见 docs/APP-STATE.md）。
   */
  const activeEntry = useActivePreset()
  const activeReady = useActivePresetReady()
  /*
   * 「正在用哪一台 / 哪一版」只在这一处派生：目录里查得到就用目录的显示名，
   * 用户自己改的归属（如 `test`）就照文件头写下来的显示。三级选择、标题、选项都读它。
   */
  const activeIdentity = useMemo(
    () => activeIdentityOf(catalog.machines, activeEntry),
    [catalog.machines, activeEntry],
  )
  /*
   * ★★ **首屏闸门** + 三级选择同步（首页 / 校准页共用 `useActiveSelection`）：
   *   - `activeReady`（AppState 落地了，null 才真的表示"没有"）与 `catalog.attempted`
   *     （目录那一趟读完了）都到齐才放行骨架，避免先闪一帧欢迎页再换成正式版面；
   *   - 底账有值 → 反填三级；底账被撤（删除 / 撤销使用中那份）→ 清空选择，回到欢迎页；
   *   - `catalog.failed` 不放行：目录没读到不等于没有机型，交给 BootFailure。
   */
  const selectionGate = activeReady && catalog.attempted && !catalog.failed
  const {
    selection: sel,
    setSelection: setSel,
    synced: hydrated,
  } = useActiveSelection(catalog.machines, activeEntry, selectionGate)
  /*
   * 只对**当前正在看的那一条**自己改过归属的预设特殊处理：它是本机文件，
   * 不对应目录套餐。底账还指着它、但用户切到别的目录版本时，这里必须回到普通套餐界面。
   */
  const selectedCustom =
    activeIdentity.phase === 'custom' &&
    sel.model === activeIdentity.machineId &&
    sel.variant === activeIdentity.versionId

  // ---------- 预设：选哪一份由 sel 定；取件、等待、失败三态都在 usePreset 里 ----------
  const preset = usePreset(sel)

  /*
   * ★ 把「使用中的机型」记到 localStorage —— **只给骨架用**（2026-10-31）。
   *
   *   `index.html` 末尾那段内联脚本在首帧**同步**读它，决定骨架中间摆哪一台的剪影。
   *   没有这一步，骨架只能等 IPC 回来才敢摆 —— 那就必然先摆错一家再跳
   *   （作者：「先是 A1 的，然后再变成 P1 的……我需要它一次性就到位」）。
   *
   *   写在这里是因为这一页常驻挂：`activeEntry` 一变（换机型 / 换预设）它就跟上，
   *   下次冷启动第一帧就是对的。**不参与任何业务判断**，读不到也不影响任何东西。
   *   使用中被撤（删除 / 撤销）时一并清掉，下次冷启动不再摆旧机型剪影。
   */
  useEffect(() => {
    if (!activeReady) return
    try {
      if (activeEntry === null) localStorage.removeItem('mkpse.boot.machine')
      else localStorage.setItem('mkpse.boot.machine', activeEntry.machineId)
    } catch {
      /* 存储被禁（隐私模式）：那就让骨架空着，绝不猜一台给用户看 */
    }
  }, [activeEntry, activeReady])



  /*
   * A3：显示层与底账对齐。sel 已经按底账反填（上面那个 effect），activeForSel 拿底账
   * —— 显示层用它判断"正在使用的这份是否就是当前选中 combo"。具体取值在下面的
   * displayName / displayPath（要等 presetInfo / presetName 算完）。
   */
  const activeForSel = activeForSelection(activeEntry, sel.model, sel.variant)

  /*
   * **校准卡的基准**（2026-10-30）：底账正指着这一版、且那一份是本机文件。
   *
   * 向导允许从步骤条直接跳到第三 / 四步，而这时 `sel` 可能只是**浏览**到的一版
   * （没有「使用」过、本机也没有它）：`usePreset` 会拿注册表的云端默认值顶上，
   * 于是第三步凭空冒出 X -0.70 / Y 26.30 / Z 4.00，右上角还写着目录里的文件名 ——
   * 抽屉（只列本机文件）里根本查不到。没有基准就一个数都不给（见 `presetForCalibration`）。
   */
  const calibActive = localActiveForSelection(activeEntry, sel.model, sel.variant)

  /*
   * 校准卡右上角那颗 pill 念的名字 —— **与读数同源**（底账里正在使用的那份本机文件）。
   * 不能回落到 `presetName`：它没有本机副本时给的是**目录里的云端原名**，
   * 而抽屉只列本机文件 —— 于是卡上写着 `A1-standard.toml`、列表里却查不到
   * （作者 2026-10-30 截图）。没有基准就只说「选择预设」。
   */
  const calibFileName = calibActive?.fileName ?? null

  // ---------- 偏移：已保存的一份 + 板上点出来 / 手输出来的草稿 ----------
  /* 整块状态机搬进了 useCalibration —— 向导这几页与「校准」tab 用同一份实现。
     这里只解构成原来那些名字，JSX 与换页拦截一行没动 */
  const calib = useCalibration(presetForCalibration(preset, calibActive))
  const {
    saved,
    draft,
    limits,
    dirty,
    dirtyAxes,
    savedNote,
    canPick,
    canSave,
    view: axisView,
    zSelected,
    xySelected,
    pickZ,
    pickXY,
    typeAxis,
    revertAxis,
    resetAxis,
    clearAll,
    commitAll,
  } = calib

  /* 预设目录换代 → 打开模型框里的缓存对照重读（不关框也实时变） */
  const catalogRevision = useCatalogRevision()

  /* 「打开测试模型」弹窗：盘上有没有缓存查一次（下载区 + 旧缓存），失败照实说 */
  useEffect(() => {
    if (openModel === null) {
      setModelInfo(null)
      setModelErr(null)
      setModelBusy(false)
      return
    }
    /* 换模型：先把上一份的缓存现状清掉，避免新模型还挂着旧模型的「已有缓存」 */
    setModelInfo(null)
    setModelErr(null)
    let alive = true
    api.getCalibModels().then(
      (list) => {
        if (alive) setModelInfo(list.find((m) => m.id === openModel.id) ?? null)
      },
      (e: unknown) => {
        if (alive) setModelErr(uiErrorOf(e))
      },
    )
    return () => {
      alive = false
    }
  }, [openModel, catalogRevision])

  /** 重查一次"本机有没有这份"（取回 / 清理之后那行状态要跟着变） */
  const reloadModelInfo = async (id: string) => {
    const list = await api.getCalibModels()
    setModelInfo(list.find((m) => m.id === id) ?? null)
  }

  /** 打开盘上那份（下载区或旧缓存）。没有缓存时按钮是灰的 —— 不给点了必报错的按钮 */
  const openCachedModel = () => {
    if (openModel === null) return
    setModelBusy(true)
    api.openModel(openModel.id, currentSlicerArgs()).then(
      () => {
        setModelBusy(false)
        setOpenModel(null)
      },
      (e: unknown) => {
        setModelBusy(false)
        setModelErr(uiErrorOf(e))
      },
    )
  }

  /** 取回（走交付下载管道）再打开。两步都可能失败，失败就在弹窗里照实说，不吞 */
  const fetchAndOpenModel = () => {
    if (openModel === null || modelInfo === null) return
    setModelBusy(true)
    setModelErr(null)
    const id = openModel.id
    void (async () => {
      try {
        await api.downloadCatalogFile(modelInfo.fileName)
        await api.openModel(id, currentSlicerArgs())
        setModelBusy(false)
        setOpenModel(null)
      } catch (e) {
        setModelBusy(false)
        setModelErr(uiErrorOf(e))
      }
    })()
  }

  /**
   * 打开这份模型**所在的文件夹**并在里面选中它。
   *
   * 落点由壳自己算（与 `openModel` 同一个判据：下载区优先、退旧缓存），前端只给模型 id
   * —— 界面上是"已有缓存"，这里就一定开得出东西。开不出来照实进标题右边那格。
   */
  const revealModel = () => {
    if (openModel === null) return
    api.revealModelFile(openModel.id).catch((e: unknown) => setModelErr(uiErrorOf(e)))
  }

  /**
   * 还没有缓存时的同一颗按钮：先取回，再在文件夹里显示它。
   *
   * 顺序是死的 —— 盘上没有那份文件的时候打开文件夹只会点开一个空目录
   * （所以文案也变成「下载并在访达中显示」）。
   */
  const downloadAndRevealModel = () => {
    if (openModel === null || modelInfo === null) return
    setModelBusy(true)
    setModelErr(null)
    const id = openModel.id
    void (async () => {
      try {
        await api.downloadCatalogFile(modelInfo.fileName)
        await api.revealModelFile(id)
        await reloadModelInfo(id)
      } catch (e) {
        setModelErr(uiErrorOf(e))
      } finally {
        setModelBusy(false)
      }
    })()
  }

  /** 清掉本机这一份（下载区 / 旧缓存都清），回到「没有缓存」，随时能重新取回 */
  const clearModelCache = () => {
    if (openModel === null) return
    setModelBusy(true)
    setModelErr(null)
    const id = openModel.id
    void (async () => {
      try {
        await api.clearModelCache(id)
        await reloadModelInfo(id)
      } catch (e) {
        setModelErr(uiErrorOf(e))
      } finally {
        setModelBusy(false)
      }
    })()
  }

  /*
   * 本机缓存的现状（一行）：正在查 / 已有缓存（大小） / 没有缓存。
   * 与「从缓存打开」「在访达中显示」同一个判据（`modelInfo.ready` 来自盘），
   * 三者说的是同一件事，所以只有这一句。
   */
  const cacheText = modelBusy
    ? tr('openModel.cache.busy')
    : modelInfo === null
      ? tr('openModel.cache.checking')
      : modelInfo.ready
        ? tr('openModel.cache.ready', {
          size: modelInfo.size ?? tr('openModel.cache.sizeUnknown'),
        })
        : tr('openModel.cache.none')

  /** 有未保存的改动就把换页拦下（不分页 —— 三轴在哪一页都能改），等弹窗里给答案 */
  const canLeave = useCallback(
    (from: number, to: number) => {
      if (bypass.current) {
        bypass.current = false
        return true
      }
      if (!dirty) return true
      setPending({ from, to })
      return false
    },
    [dirty],
  )

  const leaveTo = useCallback((target: number) => {
    bypass.current = true
    setPending(null)
    deckRef.current?.jumpTo(target)
  }, [])

  /**
   * 再点一次已选项 = 取消该级；取消或改选都清空下游。
   *
   * ★ 2026-10-26（作者：「我希望能真的取消在用的状态，现在还是在用的」）：
   *   取消**不只是**把这一级的选择清掉 —— 三级不齐就没有「正在使用」这回事，
   *   底账里那条也得真的撤掉（`clear_active_preset`，与预设页那颗「撤销应用」同一条）。
   *   只撤「底账正指着当前这台」的那一条：底账指着别处时（还在浏览），不动人家的账。
   */
  const pick = useCallback(
    (level: keyof Selection, id: string) => {
      const clearing = sel[level] === id
      setSel((prev) => {
        const next = prev[level] === id ? null : id
        if (level === 'brand') return { brand: next, model: null, variant: null }
        if (level === 'model') return { ...prev, model: next, variant: null }
        return { ...prev, variant: next }
      })
      if (clearing && activeForSel !== null) {
        void api
          .clearActivePreset()
          .then(() => appStateMutated())
          .catch((e: unknown) => {
            /* 撤不掉就如实说，不留一个「以为撤了」的界面 */
            notify({
              kind: 'bad',
              title: msg('home.unapply.failed'),
              text: errorText(e),
              ttl: 6000,
            })
          })
      }
    },
    [sel, activeForSel, setSel],
  )

  /* ---------- 三级的清单：数据源是契约（getMachines），不再是手编表 ---------- */
  const brandOptions = useMemo<Option[]>(() => {
    const out: Option[] = []
    for (const m of catalog.machines) {
      if (!out.some((o) => o.id === m.brand)) out.push({ id: m.brand, label: brandLabel(m.brand) })
    }
    return withCurrentOption(out, activeIdentity.brandId, activeIdentity.brandId)
  }, [catalog.machines, brandLabel, activeIdentity.brandId])

  const modelOptions = useMemo<Option[]>(
    () =>
      withCurrentOption(
        catalog.machines.map((m) => ({ id: m.id, label: m.display })),
        activeIdentity.machineId,
        activeIdentity.machineName,
      ),
    [catalog.machines, activeIdentity.machineId, activeIdentity.machineName],
  )

  const variantOptions = useMemo<Option[]>(() => {
    const machine = catalog.machines.find((m) => m.id === sel.model)
    const listed = (machine?.versions ?? []).map((v) => ({
      id: v.id,
      label: v.name,
      /* `catalog.machines` 已按语言摊开（useCatalog），角标直接用；
         色调查表只认中文那一册，非中文界面回落默认色调 */
      badge: v.tag ?? undefined,
      badgeTone: TAG_TONE[v.tag ?? ''],
      note: v.description,
    }))
    return sel.model === activeIdentity.machineId
      ? withCurrentOption(listed, activeIdentity.versionId, activeIdentity.versionName)
      : listed
  }, [catalog.machines, sel.model, activeIdentity.machineId, activeIdentity.versionId, activeIdentity.versionName])


  /*
   * 抽屉的行 = **本机真有**的预设（`presets-local/` 那一份扫描结果摊出来）。
   * ★ 与页面上的 `catalog`（目录）**不是同一份数据**，别互相替换。
   */
  /* 本机那份扫描结果留一份：抽屉的行由它摊出来，下面「默认」那份在不在也查它 */
  const localFiles = useLocalPresetFiles()
  const pickerRows = useLocalPickerRows(localFiles, catalog.machines)

  /* 预设抽屉的宽度：拖内缘改宽 + 三态吸附（与参数页历史抽屉同一套，见 `shared/useDrawerWidth`） */
  const pickerDrag = useDrawerWidth({
    storageKey: STORAGE.clientPresetPickerW,
    side: 'left',
    snap: 320,
    min: 240,
    max: 560,
    label: tr('home.picker.list'),
  })

  /* 抽屉每一项自己的文件名（T11）—— 与「校准」tab 同一颗查询 */
  const fileOf = useCallback(
    (machineId: string, versionId: string) => {
      const hit = catalog.presets.find((f) =>
        f.usedByVersions.some((r) => r.machine === machineId && r.version === versionId),
      )
      return hit?.fileName ?? null
    },
    [catalog.presets],
  )

  /*
   * 抽屉里点一份 = 明确要用**这一份文件**：落到 sel 之外，真写底账（与「校准」tab
   * 的 `applyRow` 同一条路，见 `activateFile` 的注释）。首页三级的**浏览选择不算应用**
   * （作者 2026-10-06：「不是说点了它就是应用」，应用走下面那颗明确的按钮）。
   *
   * ★ 2026-10-30：这里原来是 `applyPreset(combo)` —— 抽屉在**有未保存改动**时只把
   *   `机型/版本` 记进确认框，确认后走 combo 级的 `activateCombo`。那条路会把底账指向
   *   **目录里的原名**并丢掉用户点的具体那份，而抽屉只列本机文件 ⇒ 界面出现"正在使用
   *   `A1-standard.toml`、列表里却没有它"（作者截图），校准卡也读不到它的本机副本，
   *   只剩云端默认值。现在两条分支共用**按文件**这一条。
   */
  const applyRow = useCallback(
    (row: PresetPickerRow) => {
      if (row.machineId !== sel.model || row.versionId !== sel.variant) {
        const machine = catalog.machines.find((m) => m.id === row.machineId)
        const version = machine?.versions.find((v) => v.id === row.versionId)
        if (machine !== undefined && version !== undefined) {
          setSel({ brand: machine.brand, model: machine.id, variant: version.id })
        }
      }
      activateFile(row.fileName, row.ref)
    },
    [catalog.machines, sel.model, sel.variant, setSel],
  )

  /*
   * ★ 这里原来有一个 `pickPreset` ——"在校准卡里换预设、先把草稿问一次"，2026-10-14
   * 与 `PresetLine`（那个已删的预设下拉）一起删了：它的**唯一调用点**是 `CalibHead`
   * 的 `onPickPreset`，下拉撤掉之后再没人调它。
   *
   * ⚠️ 那个 `presetAsk` 确认框**留着** —— 它不是同一条链上的：抽屉换预设
   * （`onUse` 里 `if (dirty)` 那一支）还在用它，确认之后与「使用」走同一个 `applyRow`。
   */

  const brandName = sel.brand === null ? null : brandLabel(sel.brand)
  const modelNode = catalog.machines.find((m) => m.id === sel.model)
  const modelName =
    modelNode?.display ?? (sel.model === activeIdentity.machineId ? activeIdentity.machineName : null)
  const variantName =
    modelNode?.versions.find((v) => v.id === sel.variant)?.name ??
    (sel.variant === activeIdentity.versionId ? activeIdentity.versionName : null)
  /* 大图：图位分层 品牌 → 机型 → 版本（版本缺则回落机型），URL 全部来自台账 path */
  const art = useMemo(
    () => pickArt(sel, modelNode, catalog.assets, catalog.brands),
    [sel, modelNode, catalog.assets, catalog.brands],
  )
  const { layers, settle, drop } = useArtLayers(art)

  /*
   * ★ 首屏还要等**那张机器图解码完**（2026-10-31 作者录屏：骨架收掉、正式版面出来了，
   *   机器过一会儿才冒出来）。
   *
   * `<img>` 的下载 / 解码发生在挂上之后；不等它，用户看到的就是"先一个空档，图再出现"。
   * 这里提前用 `new Image()` 把同一个 src 解码一次，算进 `booted` —— 骨架多留几十毫秒，
   * 换来"露出来就是完整一屏"。1.5s 兜底：读不出来也放行，不能为一张图卡住整屏。
   */
  const heroSrc = art?.src ?? null
  const [heroReady, setHeroReady] = useState(false)
  useEffect(() => {
    if (heroSrc === null) {
      setHeroReady(true)
      return
    }
    let alive = true
    let timer = 0
    const done = () => {
      window.clearTimeout(timer)
      if (alive) setHeroReady(true)
    }
    setHeroReady(false)
    timer = window.setTimeout(done, 1500)
    const img = new Image()
    img.src = heroSrc
    if (typeof img.decode === 'function') {
      void img.decode().then(done, done)
    } else {
      img.onload = done
      img.onerror = done
    }
    return () => {
      alive = false
      window.clearTimeout(timer)
    }
  }, [heroSrc])

  /*
   * ★ 首屏的最后一块（2026-10-31）：三级选择按底账定下来之后，那一份预设的读数
   *   还要再读一次盘（`usePreset` 的 `waiting`）。**这一段也等** —— 不等的话正式版面
   *   会先把文件行摆出来、四行 X/Y/Z 全是「—」，半拍之后才填上（作者第二张截图
   *   圈的就是这一块）。`failed` 放行：那一屏自己会把原因说出来，不该永远停在启动画面。
   */
  const booted =
    hydrated &&
    preset.status !== 'waiting' &&
    preset.status !== 'downloading' &&
    (heroSrc === null || heroReady)

  /*
   * ★★ 闸门**只放行一次**（2026-11-04 作者真机：「在选机型页点一下机型就跳回首页」）。
   *
   * `heroReady` 与 `preset.status` 在**换机型 / 换版本**时会重新回到"没就绪"
   * （新机器图要解码、新一份预设要读盘）—— 那不是启动，是页面里的一次普通操作。
   * 还拿它们当闸门，下面那句 `return null` 就会把整棵首页卸掉再挂回来；
   * `SlideDeck` 的页码是它自己的 `index` state，一卸就归零 —— 用户看到的就是
   * "点一下机型，跳回第一页（首页那张卡）"。
   *
   * 所以闸门只回答"**这一次启动**落地了没有"：一旦放行过就永远放行。后续等待
   * 交给各自那一层（图有 `HeroFade` 的交叉淡入，预设读数有 `PresetStack` 的态）。
   *
   * 用 ref 落闸而不是 state：它必须在 `booted` 变 true 的**同一帧**生效；
   * 晚一帧（effect 之后）就是骨架已经收掉、页面还是空的。
   */
  const landed = useRef(false)
  if (booted) landed.current = true

  /*
   * ★★ 收骨架（2026-10-31）：**就绪或明确失败**那一刻才收，而且放在 layout effect 里 ——
   *   它在浏览器绘制之前跑，所以"骨架消失"与"终态版面出现"是**同一帧**，
   *   中间不会空一下（作者：「就直接用骨架」，别再出现第二个加载画面）。
   *
   * 失败也收：那时这一层会渲染 `BootFailure`（一句话 + 重试），继续用骨架盖着
   * 就成了"假装还在读"。重试那颗按钮会先把骨架放回来再重读。
   */
  useLayoutEffect(() => {
    if (booted || catalog.failed) hideBootSkeleton()
  }, [booted, catalog.failed])

  /*
   * 重试：骨架放回来（否则重读期间是一扇空窗），再让目录重跑一趟。
   * `catalog.reload` 自己的依赖是空数组（永远是同一个函数），单独取出来当依赖。
   */
  const reloadCatalog = catalog.reload
  const retryBoot = useCallback(() => {
    showBootSkeleton()
    reloadCatalog()
  }, [reloadCatalog])

  // 三级齐全才有 toml / 偏移 / 脚本这些"某机型某版本"的产物
  const ready = Boolean(sel.brand && sel.model && sel.variant)

  /*
   * 「使用 / 下载并使用 / 更新并使用 / 正在使用」那颗按钮（作者 2026-10-06：第二页要一颗
   * **明确的**动作按钮，放在「下一步」旁边，宽度固定不随文字变）。
   *
   * ★ 它消费的是**整个套餐**（`useBundleFiles` = `getVersionFiles`：MKP + 配套 BBS），
   *   **不是**"一个 TOML 能不能用" —— 单文件布尔值表达不了这个页面的状态。
   *   四态严格按顺序判、互斥（`docs/HOME-BUNDLE-DOWNLOAD.md` §2）：
   *
   *     底账正指着这个 combo        → 正在使用（定格，点不了）
   *     套餐里缺任一份              → 下载并使用   ← 缺 + 漂同时存在时也是这一态
   *     无缺、但有漂的              → 更新并使用
   *     全齐且全新                  → 使用（一个字节都不重下）
   *
   *   判不了（套餐没拿到 / 清单还没回来）= `unknown`：卡住，**不许**滑进「使用」。
   *   盘的现状与预设页同一套账（下载清单 + 漂移清单）；失败说人话，不编成功。
   */
  const [applyStage, setApplyStage] = useState<'download' | 'use' | null>(null)
  const applying = applyStage !== null
  const [applyError, setApplyError] = useState<string | null>(null)
  /*
   * 这一趟「下载并使用」里取回失败的文件名。后端不记下载失败（事件账只收成功落盘，
   * 批量下载的每份结局是一次性返回值），所以它是页面内存里的事实：换 combo、重新
   * 取回成功、或别处把这份下到盘上之后就撤掉，不冒充盘上的长期状态。
   */
  const [failedFiles, setFailedFiles] = useState<Set<string>>(new Set())
  /*
   * 投递面代次（`deliveryState`）：**任何页面**把交付文件写下 / 移出本机之后 +1，
   * 这里重拉那两份单子 —— 页签常驻，本页不重挂载，不订阅就永远拿着首读那一份
   * （2026-10-07 真机：预设页下了 BBS，回首页按钮还停在旧状态）。
   * 本页自己的下载走 `applyCurrent` 里的 `deliveryMutated()`（同一条路，不再另设 tick）。
   */
  const deliveryRevision = useDeliveryRevision()
  /* 盘上那两份单子（下载区 / 漂移），按文件名查 */
  const [onDisk, setOnDisk] = useState<{ downloaded: Set<string>; stale: Set<string> } | null>(null)

  const comboKey =
    ready && sel.model !== null && sel.variant !== null ? `${sel.model}/${sel.variant}` : null
  const comboApplied =
    activeEntry !== null &&
    sel.model !== null &&
    sel.variant !== null &&
    activeEntry.machineId === sel.model &&
    activeEntry.versionId === sel.variant

  /*
   * **这一版下我自己的那些副本**（2026-10-17 晚，作者：「要都显示出来，套餐的始终和
   * 其他的分开」「这下面还有显示那些可以选的」）。
   *
   * 与抽屉同一份数据（`pickerRows` 已经按机型 → 版本摊好），这里只挑当前这一版的那几行；
   * 每条带**后处理次数**（学习账 `getPresetUsage`），那一格按次数降序摆 —— 只排这一格，
   * 预设页列表与抽屉**一个都不动**（作者明确要求）。
   */
  /*
   * 选中的副本**带钥匙**（属于哪一版）：换一版之后它自然不作数。
   * 原来靠一条 effect 事后 `setPickedCopy(null)` —— effect 在下一帧才跑，中间那一帧
   * 还牵着上一版的选中；带钥匙就没有那一帧。
   */
  const [picked, setPicked] = useState<{ key: string; fileName: string; path: string } | null>(null)
  const pickedCopy = picked !== null && picked.key === comboKey ? picked : null
  /*
   * 学习账（次数）：整本一次取回，按路径查。共用 `usePresetUsage`（预设页详情卡读的
   * 是同一本）—— 模块缓存让换一版时行尾那个 `N 次` 当帧就在，不必等一趟 IPC。
   * `comboKey` 只是刷新信号：这一页也是常驻的，挂载读一次之后就再也不会读了。
   */
  const usage = usePresetUsage(comboKey)

  const copyList = useMemo(() => {
    if (sel.model === null || sel.variant === null) return []
    return pickerRows
      .filter((r) => r.machineId === sel.model && r.versionId === sel.variant)
      .map((r) => ({
        fileName: r.fileName,
        path: r.ref,
        count: usage.get(`local:${r.ref}`) ?? 0,
      }))
  }, [pickerRows, sel.model, sel.variant, usage])



  const bundle = useBundleFiles(sel.model, sel.variant)
  /** 「使用」的目标：套餐里那一份 MKP（只有它能被应用；BBS 这一轮只落盘） */
  const presetFile = bundle.presetFileName

  /*
   * **这一版套餐里那份预设的文件名 —— 同步就有**（目录里 `machineId/versionId` 的倒查，
   * 与 `getVersionFiles` 是同一件事实的两种读法）。
   *
   * 两个用处，都是"换一版那一帧不许拿旧事实":
   *   · `PresetStack.fallbackName` —— 名字决定「我的副本」筛几行（见那边的 prop 注释）；
   *   · 「默认」那一行的「正在使用」标签 —— `presetFile` 要等一趟 IPC，
   *     等它回来标签会先掉一下再加回来。
   */
  const defaultName =
    sel.model !== null && sel.variant !== null ? fileOf(sel.model, sel.variant) : null
  /*
   * 本地那份孪生文件：按**文件名**认，不按 bucket 路径。用户自己改名 / 手动放进来的一份
   * 与套餐同名时，就是"已经下载过了" —— 不能因为交付区没登记就说未下载。
   */
  const localTwin =
    defaultName === null ? null : (copyList.find((c) => c.fileName === defaultName) ?? null)

  /*
   * 「默认」那一行是不是在用：底账指着**云端原件**，或指着 `presets-local/` 里**同名**
   * 那份（使用之后实际生效的是后者）。按**文件**判，不按 combo —— 同版本另一份在用着时
   * 这一行仍该能点（作者截图：「默认那个也要可以应用呀」）。
   */
  const defaultActive =
    comboApplied &&
    activeEntry !== null &&
    (activeEntry.origin === 'preset' ||
      (defaultName !== null && activeEntry.fileName === defaultName) ||
      activeEntry.fileName === presetFile)

  /* 盘上那两份单子：combo 换台时读一次；**投递面代次一变就重读**（谁写的都算） */
  useEffect(() => {
    if (comboKey === null) return
    let alive = true
    void Promise.all([
      api.getDownloadedFiles().catch(() => []),
      api.getStaleFiles().catch(() => []),
    ]).then(([downloaded, stale]) => {
      if (!alive) return
      const downloadedNames = downloaded.map((f) => f.fileName)
      const staleNames = stale.map((f) => f.fileName)
      setOnDisk({
        downloaded: new Set(downloadedNames),
        stale: new Set(staleNames),
      })
      /* 盘上真有了（本页重下或别页下过）⇒ 失败那口气撤掉，标签回到「已下载」 */
      const landed = new Set([...downloadedNames, ...staleNames])
      setFailedFiles((prev) => {
        const next = new Set([...prev].filter((name) => !landed.has(name)))
        return next.size === prev.size ? prev : next
      })
    })
    return () => {
      alive = false
    }
  }, [comboKey, deliveryRevision])

  /*
   * 首页状态**只在这一处派生**：套餐每份的状态、待下清单、主按钮的文案 / 禁用 / 动作，
   * 全由 `homeState` 纯函数从真值 + 本次失败内存算出。页面不再各自判一套
   * （之前散在 bundleState / bundleGap / gapLabelKey / actionTextKey / runAction 五处，
   * 改一处漏一处，才有了那串「按钮写了下载并使用、点了却不下载」的返工）。
   */
  const view = useMemo(
    () =>
      deriveHomeView({
        files: bundle.files,
        problems: bundle.problems,
        presetFileName: bundle.presetFileName,
        downloaded: onDisk?.downloaded ?? null,
        stale: onDisk?.stale ?? null,
        localTwin: localTwin !== null,
        comboApplied,
        selectedCustom,
        hasPicked: pickedCopy !== null,
        inUseStatus:
          selectedCustom &&
          activeEntry !== null &&
          activeEntry.origin === 'local' &&
          (pickedCopy === null || activeEntry.path === pickedCopy.path),
        applying,
        applyingStage: applyStage ?? undefined,
        failedNames: failedFiles,
      }),
    [
      bundle.files,
      bundle.problems,
      bundle.presetFileName,
      onDisk,
      localTwin,
      comboApplied,
      selectedCustom,
      pickedCopy,
      activeEntry,
      applying,
      applyStage,
      failedFiles,
    ],
  )
  const todo = view.todo
  /*
   * 批量下载只处理套餐里**别的**文件（切片器配置那一类）；
   * MKP 预设永远由下面 `fetchCloudPreset` 单独负责（它会先复用交付区有效缓存，
   * 没有缓存才联网），避免本地预设被删后批量这步又去网上下载一遍。
   */
  const batchTodo = todo.filter((name) => name !== presetFile)

  /*
   * **「云端」那一行到底在不在手上** —— 按用户看得见的那份本机文件判：
   * `presets-local/` 里有同名的那一份就算已下载（改名 / 手动放进来的也算）。
   * 交付区那一格只用来区分「有更新」：同名本地文件在、交付区那版漂了 ⇒ stale。
   *
   * 2026-12-08 作者改判：两行同名却一个「已下载」一个「未下载」是两套口径打架，
   * 用户看到的本地文件就是"已经下载了"的证据，不再要求交付区也登记同名条目。
   */
  /* 下面几行全部从同一份状态机派生，不再各自判：
     「云端」那行的状态、配套文件那几行的状态。 */
  const defaultFileState: BundleCompanionState = view.presetFileState
  const companionRows: BundleCompanion[] = view.companions

  const applyCurrent = useCallback(async () => {
    if (applying || view.action.mode === 'none' || presetFile === null) return
    setApplyStage(todo.length > 0 ? 'download' : 'use')
    setApplyError(null)
    /* 待下清单来自状态机（缺 ∪ 漂去重，失败仍算缺）—— 不再在这里另算 */
    /* 本趟 BBS 那份有没有没下成 —— MKP 仍可用时通知要照实说 */
    let bbsFailed = false
    /*
     * 批量下载是**整批事务**：compat gate 一失败，整个 `downloadCatalogFiles` 抛错，
     * 不是按份返回 outcome（日志：downloadCatalogFiles NOT_SUPPORTED）。mark 阶段
     * 两档要分开：批量抛错 ⇒ 失败的是 todo 里那几份（本场景 = BBS 配置），
     * fetch / apply 抛错 ⇒ 失败的是 MKP 本体。混了就会把 BBS 失败错记成 MKP，
     * 首页那行徽章还是「未下载」。
     */
    let stage: 'batch' | 'preset' = 'preset'
    /*
     * ★ 2026-10-28（作者：「怎么我点了下载就出现……这个透明度通知感觉很劣质很廉价，
     *   通知都用右上角的吧，再也不需要下面的通知了」）：
     *   底部那颗透明气泡整个退役 —— 结果统一走右上角 `notify`（实心通知卡）。
     *   也**不再预告**"这一趟要做什么"：按钮自己就写着「下载并使用 / 更新并使用 / 使用」，
     *   再浮一句就是重复；只报结果。
     */
    try {
      /* 每趟先清上一趟的失败：这一趟成功下来的就不再是"下载失败" */
      setFailedFiles(new Set())
      if (batchTodo.length > 0) {
        /*
         * 逐份看结局，但**按份分流**（作者裁决）：MKP 那份没取回来 ⇒ 连正文都没有，
         * 整趟停下、报错、不许使用；BBS 那份没取回来 ⇒ 记下来给那一行标「下载失败」，
         * 但 MKP 照常取回并使用。不再用一句「套餐没下全」把两种失败抹平。
         */
        stage = 'batch'
        const outcomes = await api.downloadCatalogFiles(batchTodo)
        stage = 'preset'
        const failed = outcomes.filter((o) => !o.ok)
        if (failed.length > 0) {
          setFailedFiles(new Set(failed.map((o) => o.fileName)))
          bbsFailed = failed.some((o) => o.fileName !== presetFile)
          const mkpFailure = presetFile !== null && failed.some((o) => o.fileName === presetFile)
          if (mkpFailure) {
            throw new Error(
              tr('home.note.partial', {
                detail: failed.map((o) => `${o.fileName} (${o.message})`).join('; '),
              }),
            )
          }
        }
      }
      /*
       * **两步，各是各的**（2026-10-09 改判）：
       *
       *   ① `fetchCloudPreset` 把云端这一版取到本机（本机已有当前版就一个字节不下载），
       *      并落一份**本地工作副本**（`presets-local/<原名>.toml`，已经有了就一个字节不动）；
       *   ② `applyActivePreset` 把**本地那份**设成当前使用。
       *
       * 为什么不合成一步：「取到本机」与「把哪一份设为生效」是两件事 —— 云端表那两颗
       * （下载 / 更新）只做前一件，使用只发生在本地表那几行上。首页这一颗按钮的语义是
       * 「让这一台机器用上这一版」，所以两步都走，顺序也是这个顺序。
       *
       * 于是"点一下使用就凭空多出一份"那回事仍然不会发生：副本要么本来就在（原样不动），
       * 要么这一趟就该有（本机一份都没有）。
       *
       * 也**不必**再给"预判过期"留兜底：字节在不在这一层由后端自己解决，
       * 不存在"预判说齐了、其实没齐"那种错 —— 上面那次批量下载只负责套餐里**别的**文件
       * （切片器配置那一类）。
       */
      const fetched = await api.fetchCloudPreset(presetFile)
      /* 文件已在盘上，接下来只是把它设成使用中 */
      setApplyStage('use')
      /* 本仓术语就是 `preset / local`（来源只有这两条线，见契约 ActiveOrigin） */
      await api.applyActivePreset(fetched.fileName, 'local', fetched.path)
      appStateMutated()
      /* 做完了报一句结果（这一趟是"下载并应用"还是"只应用"） */
      notify({
        kind: 'ok',
        title: bbsFailed
          ? msg('home.note.usedBbsFailed')
          : view.action.key === 'home.action.use'
            ? msg('home.note.used')
            : view.action.key === 'home.action.updateUse'
              ? msg('home.note.updated')
              : msg('home.note.downloaded'),
      })
    } catch (e) {
      const msg = errorText(e)
      /*
       * 批量那一趟整批抛错 ⇒ 失败的是 todo 里的文件：BBS 那份标「下载失败」，
       * MKP 那份标失败锁按钮；本场景 todo 只有 BBS，所以徽章才会变红。
       * fetch / apply 那一趟抛错 ⇒ 失败的是 MKP 本体，标它并锁按钮。
       * 通知与红字照旧，带 traceId，不编成功。
       */
      if (stage === 'batch') {
        const batchFailed = batchTodo
        setFailedFiles(new Set(batchFailed))
        bbsFailed = batchFailed.length > 0
      } else if (presetFile !== null) {
        setFailedFiles(new Set([presetFile]))
      }
      setApplyError(msg)
      /* 通知卡只摆人话：长码留在下面那行红字里（够宽、能复制、能对日志） */
      notify({ kind: 'bad', title: errorBrief(e), ttl: 6000 })
    } finally {
      setApplyStage(null)
      /* 投递面广播：本页重读那两份单子（订阅在上面），**别的页**（预设页本地表 /
         BBS 交付面）也收得到 —— 成了一半也是变了，所以放在 finally 里 */
      deliveryMutated()
    }
  }, [applying, view.action.key, view.action.mode, todo, batchTodo, presetFile, tr])

  /*
   * **用我选中的那份副本**（2026-10-17 晚）。
   *
   * 与上面那颗按钮的区别只有一句：不下载、不落副本 —— 它本来就在 `presets-local/`
   * 里，直接设成正在使用的那一份（与抽屉里那颗「使用」同一个后端动作）。
   */
  const applyCopy = useCallback(
    async (copy: { fileName: string; path: string } | null) => {
      if (copy === null || applying) return
      setApplyStage('use')
      setApplyError(null)
      try {
        await api.applyActivePreset(copy.fileName, 'local', copy.path)
        appStateMutated()
        notify({ kind: 'ok', title: msg('home.note.used') })
      } catch (e) {
        const msg = errorText(e)
        setApplyError(msg)
        notify({ kind: 'bad', title: msg, ttl: 6000 })
      } finally {
        setApplyStage(null)
      }
    },
    [applying],
  )
  const applyPickedCopy = useCallback(() => applyCopy(pickedCopy), [applyCopy, pickedCopy])

  /*
   * 自己那条本地文件已经在使用中 ⇒ 底部只报状态，不再摆一颗点了没变化的「使用」。
   * 只有选了另一份本地文件时才回到「使用」，让它成为真正的切换动作。
   * （这也是状态机的 `inUseStatus` 事实，同一份口径。）
   */
  const customInUse =
    selectedCustom &&
    activeEntry !== null &&
    activeEntry.origin === 'local' &&
    (pickedCopy === null || activeEntry.path === pickedCopy.path)
  /* 主按钮的文案 / 禁用 / 点击动作三项，全部由状态机一处给出 */
  const actionTextKey: StringKey = view.action.key
  const actionText = tr(actionTextKey)
  const actionOff = view.action.disabled
  const runAction = useCallback(() => {
    switch (view.action.mode) {
      case 'copy':
        if (localTwin !== null) void applyCopy(localTwin)
        break
      case 'picked':
        void applyPickedCopy()
        break
      case 'current':
        void applyCurrent()
        break
      case 'none':
        break
    }
  }, [view.action.mode, localTwin, applyCopy, applyCurrent, applyPickedCopy])

  /** 已经拿到的那一份预设；还在等 / 失败时为 null —— 不回退到 mock 里的默认那份 */
  const presetInfo = preset.status === 'ready' ? preset.preset : null
  /** 文件名在等待之外的几态都是已知的（知道要取哪一份），单独取出来 */
  const presetName =
    preset.status === 'ready'
      ? preset.preset.name
      : preset.status === 'idle'
        ? null
        : preset.name

  /*
   * A3：正在使用的那份（底账）命中当前 combo 时，名字 / 路径**用底账的** ——
   * 应用了「本地文件」，这里就说本地文件（与预设页横幅同源）；没命中维持目录那份。
   * 覆盖只在目录那份就绪后发生：waiting / failed 的三态动画不动。
   */
  const presetReady = preset.status === 'ready'

  const displayName = activeForSel !== null && presetReady ? activeForSel.fileName : presetName
  const displayPath =
    activeForSel !== null && presetReady
      ? (activeForSel.path ?? presetInfo?.path ?? null)
      : (presetInfo?.path ?? null)
  /*
   * 文件名**长按** → 打开这一份的「修改参数」。版本胶囊仍只做点击定位（两者不混）；
   * 只在取到预设且外壳给了出口时接手势（不给就不挂进度线、也不拦按压）。
   */
  const longPressEnabled =
    onOpenPresetParams !== undefined &&
    presetReady &&
    displayName !== null &&
    displayName !== ''
  const longPressHandlers = useLongPress<HTMLParagraphElement>({
    enabled: longPressEnabled,
    onComplete: () => {
      if (displayName === null || displayName === '') return
      onOpenPresetParams?.({ path: displayPath, fileName: displayName })
    },
  })
  /*
   * 「复制后处理脚本」那一整条命令 —— **由后端现拼**（`getPostProcessCommand`）：
   * 可执行物 = 本程序自己（壳那一侧的 `current_exe()`），预设 = 那台机器上真实的绝对
   * 落点（本地那份优先，其次是云端那份——**必须真在盘上**）。前端**不拼任何一段路径**：
   * 早先硬编码的是另一个仓库的 Windows exe，Mac 上复制出去的命令必然跑不通。
   *
   * ★ 按钮**常驻**（2026-10-10 作者裁定）：能不能给命令**不决定**摆不摆按钮 ——
   *   不能给时点它就是"抄不了"，原因照样说给人听。
   *
   * ★ 2026-10-13：进页面**不再预读一次命令**（原来那份 `copyCommand` 现况只喂给
   *   `CopyAction`，用来决定按钮下面那行小字说什么）。现在原因不再常驻在按钮下面 ——
   *   点了之后由右上角通知说（2026-10-28 起；此前是页面底部那颗透明气泡），
   *   于是这份"缓存现况"整个退役：**点的时候现要一次**就够，前端不留旧路径。
   */

  /*
   * 点按钮那一刻**现要一次**：后端按当前平台与真实落点现拼，前端不缓存命令。
   *
   * ★ 2026-10-16：取命令走**全站那一个出口**（`postProcessCommand`）——
   *   与标题栏 `MKP` 字标、与预设页右键那一项同一个函数，只是**反馈方式不同**：
   *   ★ 2026-10-28 起首页这颗也**走通知系统**（右上角实心卡）—— 作者把底部那颗
   *     透明气泡判掉了（「感觉劣质很廉价」「再也不需要下面的通知了」）。
   */
  const loadCommand = useCallback(async (): Promise<PostProcessCommand> => {
    if (sel.model === null || sel.variant === null) {
      return { ready: false, reason: tr('home.reason.pickFirst') }
    }
    return postProcessCommand(sel.model, sel.variant)
  }, [sel.model, sel.variant, tr])

  /*
   * ★ 2026-10-13（作者：「可以加一下那个复制的……他要复制的是那个后处理脚本呀，就跟首页的
   * 是一样的呀……你改成复制脚本吧，反正位置足够」）：四个步骤的底部各摆一颗「复制脚本」——
   * 与第一页那颗（内容里的 `CopyAction`）是同一个东西：点一下向后端**现要**一条命令，
   * 拿到就进剪贴板（就地变「已复制」1.5s）；抄不了就把原因交给右上角通知
   * （`noteCopyProblem`，2026-10-28 起统一走通知系统）。
   *
   * 门槛（作者给的两句话）：「选定了、有预设的时候才可以复制」+「没有应用的时候就不能复制」——
   * 显形要"选齐三级 + 这一份预设取得到"，未应用就灰着（title 说差哪一步）。
   */
  const [scriptCopied, setScriptCopied] = useState(false)
  const scriptTimer = useRef<number | null>(null)

  useEffect(
    () => () => {
      if (scriptTimer.current !== null) window.clearTimeout(scriptTimer.current)
    },
    [],
  )

  /*
   * 「这条命令现在给不了」的**唯一出口**：右上角通知（实心卡）。
   * 2026-10-28 起底部那颗透明气泡退役（作者：「感觉劣质很廉价」），
   * 页脚那颗与卡片里的 `CopyAction` 都走这里。
   */
  const noteCopyProblem = useCallback((note: Text) => {
    notify({ kind: 'warn', title: note, ttl: 6000 })
  }, [])

  const copyScript = useCallback(() => {
    void loadCommand().then(
      (cmd) => {
        if (!cmd.ready || cmd.command === undefined) {
          setScriptCopied(false)
          noteCopyProblem(cmd.reason ?? msg('home.script.notReady'))
          return
        }
        void api.copyText(cmd.command).then(
          () => {
            setScriptCopied(true)
            if (scriptTimer.current !== null) window.clearTimeout(scriptTimer.current)
            scriptTimer.current = window.setTimeout(() => setScriptCopied(false), 1500)
          },
          () => {
            setScriptCopied(false)
            notify({
              kind: 'bad',
              title: msg('copyScript.failed.title'),
              text: msg('copyScript.failed.text'),
              ttl: 6000,
            })
          },
        )
      },
      (e: unknown) => {
        setScriptCopied(false)
        notify({ kind: 'bad', title: errorText(e), ttl: 6000 })
      },
    )
  }, [loadCommand, noteCopyProblem])

  /**
   * 四步共用那颗「复制脚本」（住 navs 左侧那一组 —— 作者：「它应该放到左侧吧」）。
   *
   * ★ 显形条件：**选齐三级 + 有预设 + 这一份已应用**。
   * 2026-10-13 作者：「这个灰色都没有灰色的感觉……用户根本不知道是禁用，他只觉得点不了。
   * 那没有的话，就干脆直接隐藏起来了，可用的时候才出现」——
   * 所以这里**不再有灰态**：差一步就整颗不出现，出现就是能点的。
   *
   * 点了之后后端说"这条命令现在给不了"（没落盘 / 预览里没有可执行物）不再靠灰按钮 + 小字，
   * 而是**右上角通知**说原因（见 `noteCopyProblem`）。
   */
  const scriptAction = useMemo(
    () => ({
      label: scriptCopied ? tr('home.script.copied') : tr('home.script.copy'),
      on: ready && presetReady && comboApplied,
      title: tr('home.script.copyTitle'),
      onClick: copyScript,
    }),
    [comboApplied, copyScript, presetReady, ready, scriptCopied, tr],
  )

  /*
   * 2026-10-13：「正在使用 · 我的文件」那个来源后缀去掉 —— 作者：「我的一份、官方一份」（现称交付预设）
   * 这些相关的都去掉，那是以前的旧版才那么设计的」。命中底账就说「正在使用」，
   * 不再分来源（云端底稿 / 自己那份），这句只回答"是不是正在用的那一份"。
   */
  const inUseNote =
    activeForSel === null || !presetReady ? undefined : tr('home.action.inUse')
  /* picker sheet 那块卡：名字 / 路径换成底账那份，其余（三轴数值等）保持原样。
     useMemo 包一层：sheets 那张 useMemo 拿它当依赖，引用得稳 */
  const presetView = useMemo(
    () =>
      activeForSel !== null && presetReady
        ? {
            ...preset,
            preset: {
              ...preset.preset,
              name: activeForSel.fileName,
              path: activeForSel.path ?? preset.preset.path,
            },
          }
        : preset,
    [activeForSel, presetReady, preset],
  )
  const entryLabel = modelName ? tr('home.entry.pickVersion') : tr('home.entry.pickMachine')
  const artAlt =
    [brandName, modelName].filter(Boolean).join(' ') || tr('home.entry.noMachine')

  /* 教程那颗胶囊进底部按钮栏（复制脚本右边）：Z / XY / 测试模型三页才有 */
  const { capsule: guideCapsule, modal: guideModal } = useGuideEntry(
    sheetIndex >= CALIB_Z_INDEX,
  )

  const sheets: Sheet[] = useMemo(
    () => [
      {
        id: 'machine',
        node: sel.model ? (
          /* 不给眉标题：机型代号（A1_MINI）与下面那行大标题（A1 mini）说的是同一件事，
             写两遍是复读。去掉之后 data-bare-top 生效，整块内容还往上抬了一截 */
          <CardFrame
            navs={[
              {
                label: tr('home.entry.change'),
                arrow: true,
                onClick: () => deckRef.current?.jumpTo(1),
              },
            ]}
          >
            <div className={p.info} data-scroll>
              <div className={p.ident}>
                {/* 机型名与版本胶囊同一行：版本徽章紧跟在机型后面 */}
                <div className={p.titleRow}>
                  {modelName && <h1 className={p.name}>{modelName}</h1>}
                  <button
                    type="button"
                    className={p.variant}
                    onClick={() => {
                      if (
                        displayName !== null &&
                        displayName !== '' &&
                        onOpenPreset !== undefined
                      ) {
                        onOpenPreset({ fileName: displayName, path: displayPath })
                      } else {
                        deckRef.current?.jumpTo(1)
                      }
                    }}
                    data-tip={
                      displayName !== null && displayName !== '' && onOpenPreset !== undefined
                        ? tr('home.entry.locatePreset')
                        : tr('home.entry.changeTitle')
                    }
                  >
                    {variantName ?? entryLabel}
                    <span aria-hidden="true">›</span>
                  </button>
                </div>

                {ready && (
                  <>
                    <p
                      className={p.path}
                      data-lpable={longPressEnabled ? 'true' : undefined}
                      data-tip={
                        longPressEnabled
                          ? displayPath !== null
                            ? `${displayPath} · ${tr('home.entry.longPressParams')}`
                            : tr('home.entry.longPressParams')
                          : (displayPath ?? undefined)
                      }
                      {...longPressHandlers}
                    >
                      {displayName ?? '—'}
                    </p>
                    {/* 按钮**常驻**（2026-10-10）：这条命令能不能给由后端的两条真事实
                        说（本程序自己 + 预设真在盘上），点它才向后端现要命令。
                        抄不了时的原因走**右上角通知**（2026-10-28 起底部气泡退役）；
                        `CopyAction` 自己仍不渲染任何提示，不给 `onNote` 就没人说这句话 */}
                    <CopyAction
                      label={tr('home.copy.action')}
                      load={loadCommand}
                      onNote={noteCopyProblem}
                    />
                  </>
                )}
              </div>

              {ready && (
                <Rows
                  items={[
                    [tr('calib.axis.x'), axisText(saved, 'x')],
                    [tr('calib.axis.y'), axisText(saved, 'y')],
                    [tr('calib.axis.z'), axisText(saved, 'z')],
                    /* 与三轴同一个判据：没有基准（没「使用」过 / 本机没有那份）就不报速度，
                       否则这里也会拿注册表的云端默认值冒充"你这份"的值 */
                    [
                      tr('home.rows.glueSpeed'),
                      calibActive !== null && presetInfo ? `${presetInfo.speed} mm/s` : '—',
                    ],
                  ]}
                />
              )}
            </div>

            <div className={p.slot}>
              {/* density 不再传给它：A31 那个入参只喂调试面板的「按档覆盖」开关（默认关着），
                  面板删了它也就没有意义 —— 尺寸照旧由窗口与曲线算 */}
              <HeroFade layers={layers} onSettle={settle} onDrop={drop} alt={artAlt} />
            </div>
          </CardFrame>
        ) : (
          /* 还没选机型：欢迎版面。主 CTA 就在内容区，所以这一态左下角不放胶囊。
             也不放眉标题 —— 标题自己就带 MKP，眉标题再写一遍是复读 */
          <CardFrame navs={[]} peekSafe>
            <div className={p.welcome} data-scroll>
              <div className={p.welcomeTop}>
                <div className={p.welcomeCopy}>
                  <h1 className={p.heroTitle}>{tr('home.hero.title')}</h1>
                  <p className={p.heroLead}>{tr('home.hero.lead')}</p>
                  <button
                    type="button"
                    className={p.cta}
                    onMouseDown={noFocus}
                    onClick={() => deckRef.current?.jumpTo(1)}
                  >
                    {tr('home.hero.start')}
                    <span aria-hidden="true">→</span>
                  </button>
                </div>

                <div className={p.welcomeArt}>
                  <HomeCardStack />
                </div>
              </div>

              <StepRail />
            </div>
          </CardFrame>
        ),
      },
      {
        id: 'picker',
        node: (
          /* 同样不给眉标题：卡里三组标题（品牌 / 机型 / 打印件版本）已经说明这是在选机型。
             去掉后 data-bare-top 生效，「品牌」正好抬到原来眉标题那行字的高度 */
          <CardFrame
            style={{ '--fade-ms': `${fadeMs}ms` } as CSSProperties}
            peekSafe
            navs={[
              { label: tr('home.nav.home'), onClick: () => deckRef.current?.jumpTo(0) },
              /* 复制脚本住左侧那一组（作者：「它应该放到左侧吧」） */
              scriptAction,
            ]}
            actions={[
              /* 「应用 / 下载并应用 / 已应用」：宽度固定（文字换态不变）。
                 浏览三级选择不算应用 —— 应用只发生在这颗按钮与各处抽屉的明确动作上。
                 ★ 2026-10-13（作者：「换了打印件版本、还没应用的情况下，我就不希望出现
                 『下一步』这个图标，否则它就容易没点下载应用就下一步了，导致没有参数」）：
                 没应用时右组**只剩这一颗** —— 它是唯一的主行动（绿底），「下一步」不出现在
                 用户眼前；应用完成之后「下一步」才亮起来。 */
              ...(ready || selectedCustom
                ? [
                    {
                      /* 选中了副本 ⇒ 目标就是那份副本（不下载、不落副本）；否则还是原口径 */
                      label: actionText,
                      primary: !actionOff,
                      fixed: true,
                      disabled: actionOff,
                      on: true,
                      onClick: () => {
                        void runAction()
                      },
                    },
                  ]
                : []),
              {
                /* `on` 里带 `comboApplied`：这一份真的应用了才亮。
                   用 on: false 而不是把这一项从数组里删掉 —— 胶囊照旧占位、只隐去，
                   于是它出现时一个像素都不推动前面那颗应用按钮（CardFrame 的老规矩）。 */
                label: tr('home.next'),
                arrow: true,
                primary: true,
                on: ready && comboApplied,
                onClick: () => deckRef.current?.jumpTo(CALIB_Z_INDEX),
              },
            ]}
          >
            <div className={`${p.info} ${p.picker}`} data-scroll>
              <MachinePicker
                sel={sel}
                onPick={pick}
                brands={brandOptions}
                models={modelOptions}
                variants={variantOptions}
              />

              {/* 预设文件那一块只在真的有一份预设可谈时才出现（选齐三级）。
                  原来是常驻的横杠占位，宽窗里就成了"左上角选了一行、中间凭空一块空占位"，
                  视觉锚点全落在没内容的地方。宁可出现时把列往下长一截。
                  （2026-10-13：小窗档那块三轴竖排退役 —— 作者「现在我觉得没必要了，
                  它不要出现这个偏移值」，见 PresetStack 文件头。） */}
              {preset.status !== 'idle' && (
                <div className={p.pickerPreset}>
                  <PresetStack
                    state={presetView}
                    /* 自定义归属 = 本机文件展示，不走目录套餐那一套选择 */
                    readOnly={selectedCustom}
                    /* 这一版套餐里那份预设的名字 —— 目录里同步就有，换一版当帧就在（见 prop 注释） */
                    fallbackName={defaultName}
                    inUse={inUseNote}
                    /* 这一版下我自己的副本（按后处理次数排）+ 选中态（见 PresetStack 头注释） */
                    copies={copyList}
                    /* 云端行与本地行同名 = 同一份文件：共用选中态、互标「同一份」 */
                    pairedPath={localTwin?.path ?? null}
                    /* 「正在使用」只挂在**这一版**的那份上：底账指着别版时不许在别版列表里乱标 */
                    activePath={
                      !selectedCustom &&
                      comboApplied &&
                      activeEntry !== null &&
                      activeEntry.origin === 'local'
                        ? (activeEntry.path ?? null)
                        : null
                    }
                    /* 第一行（默认那份）在用：底账指着云端原件，或指着本地同名那份 */
                    defaultActive={defaultActive}
                    /* 自定义那份已在使用中：即使还没点过，也把那一行亮成选中 */
                    pickedPath={
                      selectedCustom && customInUse
                        ? (activeEntry?.path ?? null)
                        : (pickedCopy?.path ?? null)
                    }
                    /* 「默认」那份的现状（交付面 + 本机那份工作副本）：与主按钮同一份判据 */
                    defaultState={defaultName === null ? null : defaultFileState}
                    /* 套餐里的配套文件（切片器配置）：主按钮的「下载并使用」缺的就是它 */
                    companions={companionRows}
                    onPick={(c) =>
                      setPicked(
                        c === null || comboKey === null
                          ? null
                          : { key: comboKey, fileName: c.fileName, path: c.path },
                      )
                    }
                  />
                </div>
              )}

              {/* 应用失败要说话（不编成功）：errorText 带人话与 traceId */}
              {applyError !== null && <p className={p.applyError}>{applyError}</p>}

              {/* 套餐本身取不全（后端没这个组合 / 配置没配齐）—— 照实说，不假装"套餐没文件" */}
              {!selectedCustom && bundle.problems.length > 0 && (
                <p className={p.applyError}>{bundle.problems.join('；')}</p>
              )}
            </div>
          </CardFrame>
        ),
      },
      {
        id: 'calib-z',
        node: (
          <CardFrame
            eyebrow={tr('home.calib.zEyebrow')}
            peekSafe
            tag={dirty ? tr('home.calib.unsaved') : savedNote ? tr('home.calib.saved') : undefined}
            tagTone={dirty ? 'accent' : 'muted'}
            /* 打开模型是这一步的主入口（作者 10-03：绿底给打开模型，预设 pill 退暗） */
            topAction={{
              label: tr('home.calib.openModel'),
              accent: true,
              /* 操作引导第一站（`onboard/tours.ts`）：Z / XY 两张卡同一把钥匙 ——
                 同一时刻只有一张在台上（SlideDeck 只渲当前页），所以不会两处同时冒提示 */
              tour: 'calib-open-model',
              onClick: () =>
                setOpenModel({
                  id: DEFAULT_VERSION_ID,
                  name: msg(modelVersionTitle(DEFAULT_VERSION_ID)),
                }),
            }}
            corner={
              /* 预设 pill 挂右上角（作者 10-03：内容列里那一行别占地方）——点开左抽屉；
                 没取到文件名时退成「选择预设」的灰态 */
              <button
                type="button"
                className={calibFileName ? p.presetPill : `${p.presetPill} ${p.presetPillOff}`}
                onClick={() => setPickerOpen(true)}
                data-tip={tr('home.calib.pickPresetTitle')}
              >
                <span
                  className={p.presetFileName}
                  data-tip={calibFileName ?? tr('home.calib.pickPreset')}
                >
                  {calibFileName ?? tr('home.calib.pickPreset')}
                </span>
                <span className={p.presetSwitch}>{tr('home.calib.switch')}</span>
              </button>
            }
            navs={[
              { label: tr('home.calib.back'), back: true, onClick: () => deckRef.current?.jumpTo(1) },
              scriptAction,
              ...(guideCapsule ? [guideCapsule] : []),
            ]}
            actions={[
              { label: tr('home.calib.discard'), on: dirty, onClick: clearAll },
              {
                label: tr('home.calib.save'),
                on: dirty,
                primary: true,
                /* 存不动时就灰着 —— 不再挂「本地这份 / 另存为本地预设」那套旧版提示
                   （2026-10-13 作者：这些字都去掉） */
                disabled: !canSave,
                onClick: commitAll,
              },
              {
                label: tr('home.next'),
                arrow: true,
                onClick: () => deckRef.current?.jumpTo(CALIB_XY_INDEX),
              },
            ]}
          >
            {/*
             * 2026-10-13（作者：「你把这一行字去掉，没必要提示给用户……就算没有预设
             * 空的时候，你也要把它位置调整好了，不要让它上下移动」）：
             * 板下那行「先回『选择机型』…」提示与它带来的 `data-hint` 让位一起退役 ——
             * 有预设 / 没预设从此同一副版面，板子不再因为提示出现与消失而变大小、挪位置。
             */}
            <div className={`${p.info} ${p.calib}`} data-scroll>
              {/* 预设入口已挪到卡片右上角（corner），内容列只留三轴读数 */}
              <CalibHead
                saved={saved}
                draft={draft}
                view={axisView}
                limits={limits}
                activeAxis="z"
                canEdit={canPick}
                onType={typeAxis}
                onRevert={revertAxis}
                onReset={resetAxis}
              />

              <section className={p.step}>
                {/* 板名撤了（作者 10-03：容器感去掉，与「校准」tab 同一语言）——
                    眉标题那行已写着「Z 偏移校准」，再挂一块板名是复读。
                    手柄留在原位（title="" 渲染零高 h3），只跟着收编的皮换直角实白 */}
                <PlateZoom resetKey="z" title="">
                  <CalibPlate
                    model="zoffset"
                    theme={plateTheme}
                    label={tr('home.calib.zPlate')}
                    onPick={pickZ}
                    picked={zSelected}
                    hitLabel={zHitLabel}
                  />
                </PlateZoom>
                {/* G06-8 攒下的两行文案，与「校准」tab 同一句原话（作者 10-03：首页也缺这个） */}
                <p className={p.legend}>{tr(Z_LEGEND_KEY)}</p>
                <p className={p.tip}>{tr(Z_TIP_KEY)}</p>
              </section>
            </div>
          </CardFrame>
        ),
      },
      {
        id: 'calib-xy',
        node: (
          <CardFrame
            eyebrow={tr('home.calib.xyEyebrow')}
            peekSafe
            tag={dirty ? tr('home.calib.unsaved') : savedNote ? tr('home.calib.saved') : undefined}
            tagTone={dirty ? 'accent' : 'muted'}
            topAction={{
              label: tr('home.calib.openModel'),
              accent: true,
              tour: 'calib-open-model',
              onClick: () =>
                setOpenModel({
                  id: DEFAULT_VERSION_ID,
                  name: msg(modelVersionTitle(DEFAULT_VERSION_ID)),
                }),
            }}
            corner={
              /* 同 Z 步：预设 pill 挂右上角，点开左抽屉 */
              <button
                type="button"
                className={calibFileName ? p.presetPill : `${p.presetPill} ${p.presetPillOff}`}
                onClick={() => setPickerOpen(true)}
                data-tip={tr('home.calib.pickPresetTitle')}
              >
                <span
                  className={p.presetFileName}
                  data-tip={calibFileName ?? tr('home.calib.pickPreset')}
                >
                  {calibFileName ?? tr('home.calib.pickPreset')}
                </span>
                <span className={p.presetSwitch}>{tr('home.calib.switch')}</span>
              </button>
            }
            navs={[
              {
                label: tr('home.calib.back'),
                back: true,
                onClick: () => deckRef.current?.jumpTo(CALIB_Z_INDEX),
              },
              scriptAction,
              ...(guideCapsule ? [guideCapsule] : []),
            ]}
            actions={[
              { label: tr('home.calib.discard'), on: dirty, onClick: clearAll },
              {
                label: tr('home.calib.save'),
                on: dirty,
                primary: true,
                /* 存不动时就灰着 —— 不再挂「本地这份 / 另存为本地预设」那套旧版提示
                   （2026-10-13 作者：这些字都去掉） */
                disabled: !canSave,
                onClick: commitAll,
              },
              {
                label: tr('home.next'),
                arrow: true,
                onClick: () => deckRef.current?.jumpTo(CALIB_MODEL_INDEX),
              },
            ]}
          >
            <div className={`${p.info} ${p.calib}`} data-plate="xy" data-scroll>
              <CalibHead
                saved={saved}
                draft={draft}
                view={axisView}
                limits={limits}
                activeAxis="xy"
                canEdit={canPick}
                onType={typeAxis}
                onRevert={revertAxis}
                onReset={resetAxis}
              />

              <section className={p.step}>
                {/* 同 Z 步：去容器、去板名，手柄直角实白；XY 板内自带整段说明，不给字 */}
                <PlateZoom resetKey="xy" title="">
                  <CalibPlate
                    model="precise"
                    theme={plateTheme}
                    label={tr('home.calib.xyPlate')}
                    onPick={pickXY}
                    picked={xySelected}
                    hitLabel={xyHitLabel}
                  />
                </PlateZoom>
              </section>
            </div>
          </CardFrame>
        ),
      },
      {
        id: 'models',
        node: (
          <CardFrame
            eyebrow={tr('home.calib.modelEyebrow')}
            peekSafe
            /* 打开测试模型挂**右上角**（与 Z / XY 那两张卡的「打开模型」同一个位）——
               作者 2026-11-12：它原来在底缘那排按钮里，三张卡的打开按钮不在一条线上。 */
            topAction={{
              label: tr('home.calib.openTest'),
              accent: true,
              onClick: () =>
                setOpenModel({
                  id: TEST_MODEL_ID,
                  name: msg(modelVersionTitle(TEST_MODEL_ID)),
                }),
            }}
            navs={[
              {
                label: tr('home.calib.back'),
                back: true,
                onClick: () => deckRef.current?.jumpTo(CALIB_XY_INDEX),
              },
              scriptAction,
              ...(guideCapsule ? [guideCapsule] : []),
            ]}
            actions={[
              { label: tr('home.nav.home'), onClick: () => deckRef.current?.jumpTo(0) },
            ]}
          >
            <div className={`${p.info} ${p.models}`} data-scroll>
              {/* 不给页级大标题：眉标题那行已经写着「第五步 · 测试模型」，
                  再写一遍是复读（首页与选机型页去掉眉标题是同一个道理）。
                  这一行只说"接下来做什么"，不重复页名 */}
              <p className={p.modelsLead}>{tr('home.calib.modelsLead')}</p>
              <div className={p.modelsHero}>
                {/* 深浅各一张（白件在深底上要暗一档）：取图见 heroPileSource */}
                <img
                  className={p.modelsHeroImg}
                  src={pile.src}
                  srcSet={pile.srcSet}
                  alt={tr('home.calib.testModel')}
                  draggable={false}
                />
              </div>
              <p className={p.modelsCaption}>{tr('home.calib.modelsFeature')}</p>
            </div>
          </CardFrame>
        ),
      },
    ],
    [
      activeEntry,
      artAlt,
      axisView,
      brandOptions,
      selectedCustom,
      customInUse,
      calibActive,
      calibFileName,
      canPick,
      canSave,
      clearAll,
      comboApplied,
      companionRows,
      commitAll,
      dirty,
      displayName,
      displayPath,
      longPressEnabled,
      longPressHandlers,
      onOpenPreset,
      draft,
      drop,
      entryLabel,
      fadeMs,
      inUseNote,
      layers,
      limits,
      loadCommand,
      modelName,
      modelOptions,
      noteCopyProblem,
      pick,
      pickXY,
      pickZ,
      pile,
      plateTheme,
      preset,
      presetInfo,
      presetView,
      ready,
      resetAxis,
      revertAxis,
      saved,
      savedNote,
      scriptAction,
      sel,
      actionText,
      actionOff,
      runAction,
      copyList,
      comboKey,
      pickedCopy,
      defaultActive,
      defaultFileState,
      defaultName,
      localTwin?.path,
      applyError,
      bundle,
      settle,
      typeAxis,
      variantName,
      variantOptions,
      xySelected,
      zSelected,
      /* 语言换了这张表要重算（里面全是 `tr(...)` 的结果） */
      tr,
      guideCapsule,
    ],
  )

  /*
   * ★★ 首屏闸门（2026-10-31）：数据没落地之前**一个业务画面都不给**。
   *
   * 放在所有 hook 之后（这一行的下面没有 hook 了）—— 提前 return 不会打乱 hook 顺序。
   * 这一层只挡首页自己的内容：外壳（顶栏 / 通知 / 提示层）照常挂着，开发台的
   * `dev-preview` 认领路径也不受影响（它由各持有者在自己的组件里认领）。
   *
   * 失败留在启动画面（带一句说明 + 「重试」），**绝不**放行到欢迎页 ——
   * 「没读到」和「没选过」是两件事，这次修的就是把它们混成一件。
   */
  /*
   * 未就绪：**什么都不画** —— 屏幕上这会儿是 `index.html` 那具骨架（`#boot`），
   * 它压在应用上面（见 `bootSkeleton.ts`）。就绪时这里返回真版面、同时把骨架收掉，
   * 两者是同一帧。失败时换成 `BootFailure`（骨架同一帧收掉，换成一句说明 + 重试）。
   *
   * 判据是 `landed` 而不是 `booted`：启动之后换机型 / 换版本会让 `booted` 再变回
   * false，那时**不许**再卸页面（见上面 `landed` 那段注释）。
   */
  if (!landed.current) {
    return catalog.failed ? <BootFailure onRetry={retryBoot} /> : null
  }

  return (
    <div className={p.page} data-density={density}>
      <SlideDeck
        ref={deckRef}
        sheets={sheets}
        density={density}
        canLeave={canLeave}
        onIndex={setSheetIndex}
      />

      {/* 教程弹窗常驻挂载：换页时胶囊收起，已经开着的框不跟着关 */}
      {guideModal}

      {/* 预设抽屉：从左缘出（右边常驻露出卡，没地方）。有草稿时先问一句（`presetAsk` 那个确认框），
          确认后才换；抽屉挂在 .page（container 的布局包含块）上 */}
      <PresetPickerDrawer
        side="left"
        open={pickerOpen}
        /* ★ 2026-10-14：只列**本机真有**的（原来列目录那 12 个组合，点哪个都换不过去） */
        rows={pickerRows}
        /*
         * 在用那一份的**行键**（含文件名）。
         *
         * ★★ 2026-10-14 修：这里原来写 `presetInfo.name` —— 而 `presetInfo` 来自
         *   `usePreset`（读**目录那份 + 本机副本**），**不是底账**；同一屏上另外两处
         *   用的却是底账（`activeForSel` 显示名、1010 行那颗绿点）⇒ 两个源打架时
         *   抽屉勾的那一行跟顶上的名字对不上。**统一取底账**（与 `displayName` 同源）。
         */
        currentKey={
          sel.model !== null && sel.variant !== null && activeForSel !== null
            ? `${sel.model}/${sel.variant}/${activeForSel.fileName}`
            : null
        }
        onUse={(row) => {
          setPickerOpen(false)
          /*
           * ★★ 2026-10-14：走**按文件**那条路（`activateFile`），不是按 combo。
           * 原来把 `机型/版本` 交给 `pickPreset` —— 它开头"uid 与当前相同就退货"，
           * 而同一 combo 下的另一份 uid 完全相同 ⇒ 点了没反应。见 `activateFile` 的注释。
           * 有未保存改动时仍先问一句（原有那条分支）；确认后走同一个 `applyRow`。
           */
          if (dirty) {
            setPresetAsk(row)
            return
          }
          applyRow(row)
        }}
        onClose={() => setPickerOpen(false)}
        drag={pickerDrag}
      />

      {openModel && (
        <Modal
          open
          size="md"
          title={tr('home.calib.openModel')}
          subtitle={say(openModel.name)}
          onClose={() => setOpenModel(null)}
          footer={
            <>
              <Btn disabled={modelBusy || !modelInfo?.ready} onClick={openCachedModel}>
                {tr('home.openModel.cached')}
              </Btn>
              {/* 操作引导第二站：`Btn` 不收任意 data-*，所以外面包一层当锚点
                  （框一关它就不在 DOM 里 ⇒ 提示自己收起来，步骤不退）。
                  `data-tour-variant` 让提示跟着"本机有没有缓存"换一句 ——
                  已经有缓存时还说"还没下载"就是撒谎（见 `tours.ts` 的 `variants`）。 */}
              <span
                /* 本机有没有缓存还没查回来（按钮也还是灰的）就先不当锚点 ——
                   这时候说什么都可能是错的，等查回来再指 */
                data-tour={modelInfo === null ? undefined : 'open-model-cloud'}
                data-tour-variant={modelInfo?.ready === true ? 'cached' : 'missing'}
              >
                <Btn variant="primary" disabled={modelBusy || modelInfo === null} onClick={fetchAndOpenModel}>
                  {tr('home.openModel.cloud')}
                </Btn>
              </span>
            </>
          }
        >
          {/* 模型版本：换要打开的那份 3mf（与校准页同一个共用件，两页清单同源） */}
          <ModelVersionRow
            versions={MODEL_VERSIONS}
            value={openModel.id}
            onChange={(next) =>
              setOpenModel({ ...openModel, id: next, name: msg(modelVersionTitle(next)) })
            }
          />
          {/* 用哪个打开：与设置页同一份下拉，这里选了立即生效（也能当场从磁盘挑一个） */}
          <SlicerPickView tourAnchor="open-model-slicer" />
          {/* 错误进标题右边那一格（`HeadNote`，与校准页那颗同一套 —— 见那边那段长注释：
              一句话的错误不该住进框身，它会把框撑高、还和正常状态一个颜色） */}
          {modelErr !== null && <HeadNote text={modelErr.text} tone="error" />}
          {/* 本机有没有这份 + 清理 / 去文件夹里看一眼（那颗按钮的说法跟着缓存走） */}
          <ModelCacheRow
            text={cacheText}
            known={modelInfo !== null}
            ready={modelInfo?.ready === true}
            busy={modelBusy}
            model={modelInfo}
            onReveal={revealModel}
            onDownloadReveal={downloadAndRevealModel}
            onClear={clearModelCache}
          />
          {/* 标题格只说"出了什么事"，内容区这一块说明实际成因。
              按码出现，不按文案猜（见 staleCatalog.ts） */}
          {isStaleCatalogError(modelErr) && <StaleCatalogHelp />}
        </Modal>
      )}

      {pending !== null && (
        <Modal
          open
          size="sm"
          title={tr('home.modal.unsavedTitle')}
          onClose={() => setPending(null)}
          footer={
            <>
              <Btn onClick={() => setPending(null)}>{tr('home.modal.cancel')}</Btn>
              <Btn
                onClick={() => {
                  clearAll()
                  leaveTo(pending.to)
                }}
              >
                {tr('home.modal.discardLeave')}
              </Btn>
              {canSave && (
                <Btn
                  variant="primary"
                  onClick={() => {
                    commitAll()
                    leaveTo(pending.to)
                  }}
                >
                  {tr('home.modal.saveLeave')}
                </Btn>
              )}
            </>
          }
        >
          <p className={p.note}>
            {tr('home.modal.pendingNote')}
            {/* 三轴在哪一页都能改，所以这里列的是**全部**脏轴，不再按页筛。
                走到这个弹窗一定有草稿，也就一定有基准值；saved / draft 的判空只是给类型看 */}
            {saved && draft
              ? AXIS_ROWS.filter(([, k]) => dirtyAxes.includes(k))
                  .map(
                    ([labelKey, k]) =>
                      `${tr(labelKey)} ${saved[k].toFixed(2)} → ${draft[k].toFixed(2)}`,
                  )
                  .join(tr('home.modal.axisSeparator'))
              : ''}
            {canSave ? tr('home.modal.pendingAsk') : tr('home.modal.pendingLose')}
          </p>
        </Modal>
      )}

      {presetAsk !== null && (
        <Modal
          open
          size="sm"
          title={tr('home.modal.unsavedTitle')}
          onClose={() => setPresetAsk(null)}
          footer={
            <>
              <Btn onClick={() => setPresetAsk(null)}>{tr('home.modal.cancel')}</Btn>
              <Btn
                variant="primary"
                onClick={() => {
                  clearAll()
                  /* ★ 与抽屉那颗「使用」走**同一条**路（按文件，不是按 combo） */
                  applyRow(presetAsk)
                  setPresetAsk(null)
                }}
              >
                {tr('home.modal.discardSwitch')}
              </Btn>
            </>
          }
        >
          <p className={p.note}>
            {tr('home.modal.presetAskNote', { name: presetAsk.fileName })}
          </p>
        </Modal>
      )}

    </div>
  )
}
