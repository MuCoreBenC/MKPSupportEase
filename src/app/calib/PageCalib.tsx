/*
 * 「校准」tab —— **HUD 台面**（G06-10 收编，10-03 作者定稿）。
 *
 * 没有页首行：控件贴四缘 —— 上左步骤条、上右预设 pill（点开右侧抽屉）、
 * 下左可编辑读数、下右动作组；板子占满其余全部。
 *
 *   Z 步   视口锁板子比例（136.219 × 34.019），说明两行贴板下（字号 cqw 跟板等比）
 *   XY 步  方板吃满剩余高居中（板内自带整段说明，不给字）
 *   测试模型  合影 contain 永不裁剪（作者：「无论怎么拉窗口都不应该被裁剪」），
 *          无背景（模糊铺底试过被否：「还是不要背景了」）
 *
 * 读数 = CalibReadings（点文字一样编辑 / Esc 还原）；预设 = pill + 右抽屉
 * （PresetPickerDrawer，与参数页同颗）。壳最小窗 600×500（App.tsx），
 * 下缘在任何宽度一行（容器查询两档收紧）。其余（弹窗 / 状态机）沿用 v029 那套。
 */
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type CSSProperties } from 'react'
import CalibPlate from './CalibPlate'
import VisionCalibration from './VisionCalibration'
import PlateZoom from './PlateZoom'
import ResliceNotice from '../guide/ResliceNotice'
import PresetPickerDrawer from '../params/PresetPickerDrawer'
import type { PresetPickerRow } from '../params/PresetPickerDrawer'
import { useLocalPickerRows, useLocalPresetFiles } from '../presets/localPickerRows'
import { useDrawerWidth } from '../shared/useDrawerWidth'
import { StaleCatalogHelp } from '../shared/StaleCatalogHelp'
import { useDevPreview } from '../dev/useDevPreview'
import { useCatalogRevision } from '../state/deliveryState'
import { isStaleCatalogError } from '../shared/staleCatalog'
import { STORAGE } from '../../api/storageKeys'
import { Btn } from '../ui/Controls'
import ModelVersionRow from '../shared/ModelVersionRow'
import ModelCacheRow from '../shared/ModelCacheRow'
import { MODEL_VERSIONS, TEST_MODEL_ID, modelVersionTitle } from '../shared/calibVersions'
import TutorialModal from '../guide/TutorialModal'
import { localizeTutorial, tutorialById, tutorialFigures, type TutorialViewDef } from '../guide/tutorials'
/* 模态框**只有一套**（2026-10-10 作者：两套"不行……强制去统一只能用一种"）——
   稿内那套 `ui/Modal` 退场，一律用通用居中框 */
import { HeadNote, Modal } from '../../components/modal'
import { api, uiErrorOf } from '../../api'
import type { CalibModel, UiError } from '../../api'
import { useLocale, useT, type StringKey, type Tr } from '../../i18n'
import {
  activeForSelection,
  localActiveForSelection,
  useActiveSelection,
} from '../home/activeSelection'
import { activateFile, useActivePreset, useActivePresetReady } from '../state/appState'
import { useCatalog } from '../home/useCatalog'
import {
  AXIS_ROWS,
  NEED_PRESET_HOW_KEY,
  NEED_PRESET_TITLE_KEY,
  Z_LEGEND_KEY,
  Z_TIP_KEY,
} from './calibAxes'
import { presetForCalibration, useCalibration } from './useCalibration'
import {
  defaultPatternId,
  patternById,
  patternsFor,
  type CalibPattern,
  type CalibStep,
} from './calibPatterns'
import { usePreset } from './usePreset'
import CalibReadings from './CalibReadings'
/* 测试模型那一屏的合影：**界面自带素材**（不进 Catalog / Delivery）。
   与首页第五步用的是同一张，取图那一步（浅 / 深两张）收在 `heroPileSource` 里 */
import { heroPileSource } from '../assets/hero/heroPile'
import { useIsDark } from '../state/appState'
import { currentSlicerArgs } from '../shared/slicer'
import { SlicerPickView } from '../shared/SlicerPickView'
/* 手动刷新云端目录：与预设页共用同一内核与状态机（只刷目录与对照，不下载模型） */
import { refreshRemoteCatalog, useCatalogRefresh } from '../shared/catalogRefresh'
import RefreshSpin from '../shared/RefreshSpin'
/* 药丸宽度那套"弹簧 + 果冻"（2026-11-11 搬到共用，预设页刷新按钮也用同一套） */
import { islandWidth, MIN_DELTA } from '../shared/springWidth'
import s from './PageCalib.module.css'

/*
 * 板子的配色**跟着应用主题走**（2026-10-12 深色模式那一刀落地）。
 *
 * 底下那块 SVG 的配色是生成器里写死的两套（`src/calib/*.generated.ts` 的
 * `THEMES['浅色' | '深色']`），**读不到 CSS 变量** —— 所以这里要的是解析完的
 * 真值（`useIsDark()` = 用户那一档 + 系统深浅），不能只靠 `<html data-theme>`。
 */
/* ★ 这两个是**生成器里的键**（`THEMES['浅色' | '深色']`），不是界面上给人看的字 ——
  它必须原样是中文，换语言也不能动。界面上的说法另走 `calib.theme.*`。 */
// eslint-disable-next-line no-restricted-syntax -- 生成器主题键，必须与 src/calib/*.generated.ts 的键逐字一致
const PLATE_THEME_OF = { dark: '深色', light: '浅色' } as { dark: string; light: string }

type Step = 'z' | 'xy' | 'models'

/*
 * 步骤条文案（2026-10-10 作者：「改一下文案叫做 Z 校准，XY 校准」）——
 * 短一截是为了**窄窗不折行**：四字的「Z 偏移校准 / XY 偏移校准」在最小窗里
 * 会折成"Z 偏移 / 校准"两行（抽卡页 02 号的窄窗试出来的）。「测试模型」不长，不动。
 */
const STEPS: { id: Step; label: StringKey }[] = [
  { id: 'z', label: 'calib.tab.z' },
  { id: 'xy', label: 'calib.tab.xy' },
  { id: 'models', label: 'calib.tab.models' },
]

/* 板面图案（Z 步的新型 / EASE）走 calibPatterns.ts；这里只留与步骤和「打开模型」有关的口径 */
const PLATE = {
  z: {
    axis: 'z',
    title: 'calib.board.z',
    calibId: 'combined',
  },
  xy: {
    axis: 'xy',
    title: 'calib.board.xy',
    calibId: 'combined',
  },
} as const

/**
 * 「打开模型」要开的那一份：只存 id —— 模型清单统一走 `MODEL_VERSIONS`
 * （Z / XY / 测试模型三个入口共用一张表，打开后也能在框里跨组切换）。
 */
type OpeningModel = {
  id: string
}

/** 测试模型 / 后处理脚本（校准页也复用这条）/ 视觉粗校准图片教程（`presets/tutorials.toml` 的 id） */
const TEST_MODEL_TUTORIAL_ID = 'test-model'
const POSTPROC_TUTORIAL_ID = 'postproc'
const VISION_TUTORIAL_ID = 'vision-calib'

/** 旧目录 / 还没同步时后处理脚本教程退回的纯文字版（与 tutorials.toml 同内容，四语键同源） */
const postprocTutorialFallback = (tr: Tr): TutorialViewDef => ({
  title: tr('calib.guidePostproc.title'),
  lead: tr('calib.guidePostproc.lead'),
  steps: [
    { text: tr('calib.guidePostproc.step1') },
    { text: tr('calib.guidePostproc.step2') },
    { text: tr('calib.guidePostproc.step3') },
    { text: tr('calib.guidePostproc.step4') },
  ],
  profilesVisible: true,
  pages: [],
})

/** 旧目录 / 还没同步时视觉粗校准退回的纯文字版教程（与 `tutorials.toml` 同内容，四语键同源） */
const visionTutorialFallback = (tr: Tr): TutorialViewDef => ({
  title: tr('calib.guideVision.title'),
  lead: tr('calib.guideVision.lead'),
  steps: [
    { text: tr('calib.guideVision.step1') },
    { text: tr('calib.guideVision.step2') },
    { text: tr('calib.guideVision.step3') },
    { text: tr('calib.guideVision.step4') },
    { text: tr('calib.guideVision.step5') },
    { text: tr('calib.guideVision.step6') },
  ],
  note: tr('calib.guideVision.note'),
  profilesVisible: true,
  pages: [],
})

/**
 * 开发台「打开模型 · 校验码对不上」那一格的对照样例（只摆出来给看，不动真缓存）。
 * 两侧 sha 一致、大小一致 —— 与真机撞上"云端只换了文件、哈希没同步"那一屏同形。
 */
const DEV_SHA_MODEL: CalibModel = {
  id: TEST_MODEL_ID,
  name: 'Calibration_Combined.3mf',
  desc: '',
  fileName: 'Calibration_Combined.3mf',
  size: '826 KB',
  ready: true,
  cachedSize: 845824,
  cachedSha256: '1a0c6956' + '0'.repeat(50) + '428777',
  cloudSize: 845824,
  cloudSha256: '1a0c6956' + '0'.repeat(50) + '428777',
  cacheState: 'same',
}

/** 点击不让它拿焦点：拿了焦点浏览器会把它滚进可视区，整页就跟着挪。键盘 Tab 不受影响 */
const noFocus = (e: { preventDefault: () => void }) => e.preventDefault()


interface PageCalibProps {
  /**
   * ★ 实验场专用（产品里没有这个口子）：平铺画廊要"三步各摆一格" —— 给一个起始步骤
   * （见 `gallery/cells.tsx`；搬回产品时删掉）。
   */
  /*
   * ★ 活口（2026-10-14 标记）：**当前没有任何调用点传它**（`App.tsx` 那里直接
   * `<PageCalib />`），于是下面 `useState(initialStep ?? 'z')` 恒落在 `'z'`。
   * 留着它是"跳进来就直接开在某一轴"那个口（例如从别处点「去校准 XY」），
   * 要删之前先确认这个需求确实没有了。
   */
  initialStep?: Step
}

export default function PageCalib({ initialStep }: PageCalibProps) {
  /* 文案取用口（2026-10-26）：这一页的正文还在逐块迁，先接上共用那两行图例 */
  const tr = useT()
  /* 板子配色跟随应用主题（见文件头那条注释）：真值在 useIsDark() 里解析好了 */
  const isDark = useIsDark()
  const plateTheme = PLATE_THEME_OF[isDark ? 'dark' : 'light']
  /* 测试模型那张合影：白件在深底上要暗一档，所以深浅各一张位图（见 heroPile.ts） */
  const pile = heroPileSource(isDark)
  const [step, setStep] = useState<Step>(initialStep ?? 'z')
  /* 每步各记一份图案选择：默认「新型」，切 step 时互不串台 */
  const [patternByStep, setPatternByStep] = useState<Record<CalibStep, string>>({
    z: defaultPatternId('z'),
    xy: defaultPatternId('xy'),
  })
  const pattern = step === 'models'
    ? null
    : patternById(patternByStep[step], step)

  const catalog = useCatalog()
  const locale = useLocale()
  /* 预设目录换代 → 打开模型框里的缓存对照重读（不关框也实时变） */
  const catalogRevision = useCatalogRevision()
  const [visionOpen, setVisionOpen] = useState(false)
  /** 当前打开的教程：测试模型步用 test-model，Z / XY 校准步复用首页那条 postproc */
  const [tutorialWhich, setTutorialWhich] = useState<'test-model' | 'postproc' | null>(null)
  const testTutorial = tutorialById(catalog.tutorials, TEST_MODEL_TUTORIAL_ID)
  const testTutorialView = testTutorial === null ? null : localizeTutorial(testTutorial, locale)
  const postprocTutorial = tutorialById(catalog.tutorials, POSTPROC_TUTORIAL_ID)
  const postprocTutorialView =
    postprocTutorial === null ? null : localizeTutorial(postprocTutorial, locale)
  /* 旧目录 / 还没同步时也照常出按钮：退回一段同内容的文字版教程（目录里有就按目录的来） */
  const testTutorialForModal: TutorialViewDef =
    testTutorial !== null && testTutorialView !== null
      ? testTutorialView
      : {
        title: tr('calib.tutorialTitle'),
        lead: tr('calib.testCaption'),
        steps: [{ text: tr('calib.tutorialPending') }],
        profilesVisible: true,
        pages: [],
      }
  const modalTutorial: TutorialViewDef =
    tutorialWhich === 'postproc'
      ? postprocTutorial !== null && postprocTutorialView !== null
        ? postprocTutorialView
        : postprocTutorialFallback(tr)
      : testTutorialForModal
  const modalFigures =
    tutorialWhich === 'postproc'
      ? postprocTutorial !== null && postprocTutorialView !== null
        ? tutorialFigures(
          postprocTutorial,
          postprocTutorialView,
          catalog.assets,
          catalog.catalogFiles,
          catalog.assetLqip,
        )
        : []
      : testTutorial !== null && testTutorialView !== null
        ? tutorialFigures(
          testTutorial,
          testTutorialView,
          catalog.assets,
          catalog.catalogFiles,
          catalog.assetLqip,
        )
        : []
  const visionTutorial = tutorialById(catalog.tutorials, VISION_TUTORIAL_ID)
  const visionTutorialView = visionTutorial === null ? null : localizeTutorial(visionTutorial, locale)
  const visionTutorialForModal: TutorialViewDef =
    visionTutorial !== null && visionTutorialView !== null
      ? visionTutorialView
      : visionTutorialFallback(tr)
  const visionTutorialFigures =
    visionTutorial !== null && visionTutorialView !== null
      ? tutorialFigures(
        visionTutorial,
        visionTutorialView,
        catalog.assets,
        catalog.catalogFiles,
        catalog.assetLqip,
      )
      : []

  /*
   * 对准「正在使用的那一条」（AppState 的 activePreset 格）—— 与首页共用
   * `useActiveSelection`：底账有值反填、底账被撤（删除 / 撤销使用中那份）清空，
   * 不拿旧基准冒充。`synced` 之前不把"还没读到"当"没有选择"。
   */
  const activeEntry = useActivePreset()
  const activeReady = useActivePresetReady()
  const {
    selection: sel,
    setSelection: setSel,
    synced,
  } = useActiveSelection(
    catalog.machines,
    activeEntry,
    activeReady && catalog.machines.length > 0,
  )
  /* 「先回『选择机型』……」只在没有基准**成为事实**之后才许出现 ——
     挂载初期选择还在路上（目录/底账没回来），这时候那句提示是错的建议，
     而且数据一到它又得消失，页脚就这么闪一下。 */
  const noSelection = synced && sel.model === null

  /*
   * **校准的基准**只认「正在使用 + 本机那份」（与首页两张校准卡同一条判据，
   * 唯一实现在 `home/activeSelection` 与 `calib/useCalibration`）：
   * 底账没指着这一版、或它指的是云端原名时，读数位一个数都不给 ——
   * `usePreset` 那时只能拿注册表的云端默认值顶上，那是出厂值，不是"你的"校准值。
   */
  const calibActive = localActiveForSelection(activeEntry, sel.model, sel.variant)

  const preset = usePreset(sel)
  const {
    saved,
    draft,
    view,
    limits,
    dirty,
    dirtyAxes,
    savedNote,
    canPick,
    canSave,
    zSelected,
    xySelected,
    multiSelected,
    pickZ,
    pickXY,
    pickMulti,
    paintMulti,
    typeAxis,
    revertAxis,
    resetAxis,
    clearAll,
    commitAll,
    resliceAsk,
    dismissReslice,
  } = useCalibration(presetForCalibration(preset, calibActive), pattern ?? undefined)

  /* 预设抽屉（与 G06-8 同一颗） */
  const [pickerOpen, setPickerOpen] = useState(false)

  /*
   * 抽屉的行 = **本机真有**的预设（`presets-local/` 那一份扫描结果摊出来）。
   * ★ 与页面上的 `catalog`（目录）**不是同一份数据**，别互相替换。
   */
  const pickerRows = useLocalPickerRows(useLocalPresetFiles(), catalog.machines)

  /* 预设抽屉的宽度：拖内缘改宽 + 三态吸附（与参数页历史抽屉同一套，见 `shared/useDrawerWidth`） */
  const pickerDrag = useDrawerWidth({
    storageKey: STORAGE.clientPresetPickerW,
    side: 'right',
    snap: 320,
    min: 240,
    max: 560,
    label: tr('calib.presetList'),
  })

  /*
   * A3：底账正指着当前选中 combo 时，pill 说**底账那份**的名字 ——
   * 应用了「本地文件」就显示本地文件（与预设页横幅、首页同源），不再显示目录底稿。
   * ★ 2026-10-30：与读数**同一个判据**（`calibActive` = 在用 + 本机那份）。
   *   原来还回落到目录里的云端原名（`currentFileName`）—— 抽屉只列本机文件，
   *   于是出现"卡上写着 `A1-standard.toml`、列表里根本没有它"（作者截图）。
   */
  const activeForSel = activeForSelection(activeEntry, sel.model, sel.variant)
  const pillFileName = calibActive?.fileName ?? null

  const [opening, setOpening] = useState<OpeningModel | null>(null)
  const [pending, setPending] = useState<Step | null>(null)
  /** 待确认"要不要丢掉草稿再换"的那一行（null = 没在问） */
  const [presetAsk, setPresetAsk] = useState<PresetPickerRow | null>(null)

  /* 药丸宽度弹簧用的三样东西（见下面那段 `useLayoutEffect`） */
  const barRef = useRef<HTMLDivElement | null>(null)
  const barText = useRef('') // 上一次的文案，用来判断"内容变了没"
  const barWidth = useRef<number | null>(null) // 当前受控宽度（px）；null = 还没量过
  const barAnim = useRef<Animation | null>(null) // 正在播的宽度动画

  /*
   * 「打开模型」那一个模态框的**真实状态**（2026-10-09）：本机有没有缓存由**盘**说了算
   * （`getCalibModels` 查下载区与旧缓存），不再是写死的「本地无缓存，即将从云端下载」。
   */
  const [modelInfo, setModelInfo] = useState<CalibModel | null>(null)
  const [modelBusy, setModelBusy] = useState(false)
  /* 打开模型那一步的错：留**整条**（人话 + 稳定码）—— 内容区那块说明按码出现
     （见 StaleCatalogHelp 抬头：目录版本不同才给说明，文件真坏不给，只有码分得清） */
  const [modelErr, setModelErr] = useState<UiError | null>(null)

  useEffect(() => {
    if (opening === null) {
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
        if (alive) setModelInfo(list.find((m) => m.id === opening.id) ?? null)
      },
      (e: unknown) => {
        if (alive) setModelErr(uiErrorOf(e))
      },
    )
    return () => {
      alive = false
    }
  }, [opening, catalogRevision])

  /* 模态框的副标题：这一扇框开的是哪一份模型（跟着下拉里选中的那一份走） */
  const openingSubtitle = opening === null ? undefined : tr(modelVersionTitle(opening.id))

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

  /*
   * 开发台「打开模型 · 校验码对不上」那一格：只顶替**展示值**，不动真 `opening` /
   * `modelInfo` / `modelErr`，也不点真业务 —— 全是真组件、真标题、真琥珀块，
   * 那条错还是客户端进程按真值代码造的（`hook_ui::run_preview` 带过来）。
   */
  const devSha = useDevPreview('open-model-sha-mismatch')
  const shownOpening = devSha.on ? { id: DEV_SHA_MODEL.id } : opening
  const shownModel = devSha.on ? DEV_SHA_MODEL : modelInfo
  const shownErr = devSha.on
    ? (devSha.error === null ? null : uiErrorOf(devSha.error))
    : modelErr
  const shownSubtitle = devSha.on
    ? tr(modelVersionTitle(DEV_SHA_MODEL.id))
    : openingSubtitle
  const shownCacheText = devSha.on
    ? tr('openModel.cache.ready', { size: DEV_SHA_MODEL.size ?? '' })
    : cacheText
  const closeOpenModel = () => {
    setOpening(null)
    devSha.close()
  }

  /** 重查一次"本机有没有这份"（取回 / 清理之后那行状态要跟着变） */
  const reloadModelInfo = async (id: string) => {
    const list = await api.getCalibModels()
    setModelInfo(list.find((m) => m.id === id) ?? null)
  }

  /*
   * 模态框左下那颗圆钮的手动刷新——与预设页共用 `useCatalogRefresh` 内核与状态机：
   * 只向云端要一次目录（换代才换本地 catalog + 广播），并重读本机缓存对照，
   * **绝不自动下载任何模型**；失败原因进标题右边那一格（与别处同一落点）。
   * 目录换代后 `catalogRevision` 变化会触发上面的 effect 自动重读对照，同一代时靠
   * `local` 那半重读一次本机缓存（比如用户在别处清过缓存）。
   */
  const { phase: refreshPhase, run: refreshCatalog } = useCatalogRefresh({
    local: () => (opening === null ? Promise.resolve() : reloadModelInfo(opening.id)),
    cloud: () => refreshRemoteCatalog(),
    onFailure: (e) => setModelErr(uiErrorOf(e)),
  })

  /** 打开盘上那份（下载区或旧缓存）。没有缓存时按钮是灰的 —— 不给点了必报错的按钮 */
  const openCachedModel = () => {
    if (opening === null) return
    setModelBusy(true)
    api.openModel(opening.id, currentSlicerArgs()).then(
      () => {
        setModelBusy(false)
        setOpening(null)
      },
      (e: unknown) => {
        setModelBusy(false)
        setModelErr(uiErrorOf(e))
      },
    )
  }

  /**
   * 打开这份模型**所在的文件夹**并在里面选中它。
   *
   * 落点由壳自己算（与 `openModel` 同一个判据：下载区优先、退旧缓存），前端只给模型 id
   * —— 界面上是"已有缓存"，这里就一定开得出东西。开不出来照实进标题右边那格。
   */
  const revealModel = () => {
    if (opening === null) return
    api.revealModelFile(opening.id).catch((e: unknown) => setModelErr(uiErrorOf(e)))
  }

  /** 取回（走交付下载管道）再打开。两步都可能失败，失败就在弹窗里照实说，不吞 */
  const fetchAndOpenModel = () => {
    if (opening === null || modelInfo === null) return
    setModelBusy(true)
    setModelErr(null)
    const id = opening.id
    void (async () => {
      try {
        await api.downloadCatalogFile(modelInfo.fileName)
        await api.openModel(id, currentSlicerArgs())
        setModelBusy(false)
        setOpening(null)
      } catch (e) {
        setModelBusy(false)
        setModelErr(uiErrorOf(e))
      }
    })()
  }

  /**
   * 还没有缓存时的同一颗按钮：先取回，再在文件夹里显示它。
   *
   * 顺序是死的 —— 盘上没有那份文件的时候打开文件夹只会点开一个空目录
   * （所以文案也变成「下载并在访达中显示」）。
   */
  const downloadAndRevealModel = () => {
    if (opening === null || modelInfo === null) return
    setModelBusy(true)
    setModelErr(null)
    const id = opening.id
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
    if (opening === null) return
    setModelBusy(true)
    setModelErr(null)
    const id = opening.id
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

  const go = useCallback(
    (next: Step) => {
      if (next === step) return
      if (dirty) {
        setPending(next)
        return
      }
      setStep(next)
    },
    [dirty, step],
  )

  /*
   * 抽屉里点一份 = 明确要用这份：落到 sel 之外真写底账（与首页 / 参数页抽屉同一语义；
   * 首页三级浏览不算应用，那边走的是明确的「应用」按钮）。
   * 守则见 activateCombo：底账已命中不动（不顶掉「本地文件」）、应用不了保持原账。
   */
  /* 占位：applyPreset 已并入 applyRow（按文件那条路），这里不再单独留一份 */

  /**
   * **换到抽屉里的那一份**（按文件，不是按 combo）。
   *
   * ★★ 2026-10-14：原先是 `pickPreset(uid)`，开头 `uid === currentUid` 就退货 ——
   *   而同一 combo 下的另一份（复制出来的那份）uid 完全相同 ⇒ 点了没反应。
   *   现在整条按"哪一份文件"走：`row.fileName` + `row.ref`。
   *   有未保存改动仍然先问一句（草稿是相对上一份的增量，换了基准就没意义）。
   */
  const applyRow = useCallback(
    (row: PresetPickerRow) => {
      if (dirty) {
        setPresetAsk(row)
        return
      }
      /* 换了机型 / 版本要先把浏览位置挪过去（与旧路径同一个动作） */
      if (row.machineId !== sel.model || row.versionId !== sel.variant) {
        const machine = catalog.machines.find((m) => m.id === row.machineId)
        const version = machine?.versions.find((v) => v.id === row.versionId)
        if (machine !== undefined && version !== undefined) {
          setSel({ brand: machine.brand, model: machine.id, variant: version.id })
        }
      }
      activateFile(row.fileName, row.ref)
    },
    [catalog.machines, dirty, sel.model, sel.variant, setSel],
  )

  const plate = step === 'models' ? null : PLATE[step]
  /* XY 步只剩「新型」一个图案，不给多余的选择器；Z 步仍有新型 / EASE 可切 */
  const stepPatterns = plate ? patternsFor(plate.axis) : []

  /*
   * 下缘的常驻件（a05 第十四轮，作者从抽卡页 14 号挑的）：气泡里只留
   * **主入口「打开模型」** —— 改动是临时状态，交给气泡外那条 `changeBar`（见下）；
   * 原来那套「未保存 + 放弃改动 + 保存」三件套从气泡里撤走（窄窗不再折行，
   * 下缘永远只有"读数 + 打开模型"这一行）。
   */
  const actions = plate ? (
    <span className={s.actions}>
      <Btn onClick={() => setTutorialWhich('postproc')}>{tr('calib.tutorial')}</Btn>
      {/* 打开模型是这一步的主入口（作者 10-03：绿底给打开模型，预设 pill 退暗） */}
      <Btn variant="accent" onClick={() => setOpening({ id: plate.calibId })}>
        {tr('calib.openModel')}
      </Btn>
    </span>
  ) : null

  /*
   * 气泡下面那条「改动提示条」（a05 第十四轮）——
   * 有未保存的改动 / 刚保存过时出现：把**改了哪几轴**写清楚（`Z 4.00 → 4.01`，
   * 比"未保存"三个字有信息量），右端是「放弃 / 保存」；保存成功后它变成
   * 安静的一句回执，2.2 秒自己走（`savedNote` 那套照旧）。
   *
   * 2026-10-10（作者）：**没选机型时的那句提示也走这条**（原来只是气泡里一行灰字，
   * 存在感不够）。提示条不一定是黑底 —— `data-tone` 分档：
   * 不写 = 黑（改动这种"要你行动"的事）、`hint` = 中性底 + 琥珀点（"还差一步"的提示）。
   */
  const changeBar = plate ? (
    dirty || savedNote ? (
      <div ref={barRef} className={s.changeBar} data-saved={!dirty}>
        {dirty ? (
          <>
            <span>{tr('calib.unsaved')}</span>
            <span className={s.changeDot}>·</span>
            {/*
             * 各轴之间不用「，」也不挤成一行（2026-10-11 第五轮，作者：
             * 「文案改一下，不要用 / 分开或者其他的分开」）—— 这里是**一格一个**，
             * 用胶囊自己的内衬和竖线分家：胶囊变宽变窄由 `.changeBar` 的
             * `width` 过渡动画接着（见 CSS）。
             */}
            <span className={s.changeList}>
              {saved && draft
                ? AXIS_ROWS.filter(([, k]) => draft[k] !== saved[k]).map(([, k]) => (
                    <span key={k} className={s.changeAxis}>
                      <span className={s.changeAxisName}>{k.toUpperCase()}</span>
                      <span className={s.changeFrom}>{saved[k].toFixed(2)}</span>
                      <span className={s.changeArrow}>→</span>
                      <span className={s.changeTo}>{draft[k].toFixed(2)}</span>
                    </span>
                  ))
                : null}
            </span>
            <span className={s.changeSp} />
            <button type="button" className={s.changeGhost} onClick={clearAll}>
              {tr('calib.discard')}
            </button>
            <button type="button" className={s.changeSave} disabled={!canSave} onClick={commitAll}>
              {tr('calib.save')}
            </button>
          </>
        ) : (
          <>
            <span>{tr('calib.saved')}</span>
            <span className={s.changeDot}>·</span>
            {/* 2026-10-13：原来是「改动已写进『本地预设』」—— 「本地预设」那套说法
                整条退役（作者：「本地这份、云端一份这些相关的都去掉」），只说结果 */}
            <span className={s.changeList}>{tr('calib.savedWritten')}</span>
          </>
        )}
      </div>
    ) : noSelection ? (
      /*
       * 2026-10-10（作者）：这条与上面那条**同一个模子** —— 主句 + · + 补充 +
       * 右端动作，只是颜色换成中性 + 开头一颗琥珀点（见 CSS 的 `data-tone='hint'`）。
       * 「选择预设」开的还是右上角那颗 pill 的抽屉：选完这一条自己就没了。
       */
      <div ref={barRef} className={s.changeBar} data-tone="hint">
        <span className={s.hintDot} aria-hidden />
        <span>{tr(NEED_PRESET_TITLE_KEY)}</span>
        <span className={s.changeDot}>·</span>
        <span className={s.changeList}>{tr(NEED_PRESET_HOW_KEY)}</span>
        <span className={s.changeSp} />
        <button type="button" className={s.changeAction} onClick={() => setPickerOpen(true)}>
          {tr('calib.pickPreset')}
        </button>
      </div>
    ) : null
  ) : null

  /*
   * 药丸的**宽度弹簧**（2026-10-11 第八轮）—— 见文件头 `springWidth()` 那段注释。
   *
   * 做法：每次渲染后量出药丸的**自然内容宽**（px），与上次记下的宽度比较；
   * 只要文字变了、宽度就会变，于是播一段带 overshoot 的弹簧关键帧。
   *
   * ★ 量宽必须用**离屏克隆**，不能就地 `style.width='max-content'` ——
   *   上一版就是就地量，量完把宽度设成某个 px 值（比如比自然宽小 1px）的那一帧，
   *   `flex-wrap` 就把「未保存的改动」折成了两行（作者截图抓到的）。
   *   克隆三件套：**不进文档流**（absolute）、`visibility: hidden`（看不见）、
   *   `pointer-events: none`；量完立刻 remove。
   *   克隆上把几何与外观**全写成内联**（除了 width）—— 这样它不依赖任何 CSS 类，
   *   也就不会受 `.changeBar` 那些响应式规则影响，量出来的就是真自然宽。
   *
   * 用 `textContent` 当变化信号而不是依赖数组：文案的任何一处改动都算（轴数增减、
   * 数值变化、"已保存"回执），不用逐个把状态列进依赖，也不会漏。
   * 读 `textContent` 不触发强制布局，所以每次渲染跑一次很便宜。
   *
   * 首次出现不播宽度动画（没有 `from`）—— 出现时只淡入、宽度直接是终值，
   * 符合作者「不要出现才移动」那条要求。
   */
  useLayoutEffect(() => {
    const el = barRef.current
    if (el === null) {
      /* 药丸不在了：清掉记忆，下次出现当作首次 */
      barText.current = ''
      barWidth.current = null
      barAnim.current?.cancel()
      barAnim.current = null
      return
    }

    const text = el.textContent ?? ''
    /* 文案没变 → 宽度也不会变，直接收工 */
    if (text === barText.current) return
    barText.current = text

    /* 量自然宽：离屏克隆（见上面注释，绝不碰可见那个的宽度） */
    const cs = getComputedStyle(el)
    const rect = el.getBoundingClientRect()
    const clone = el.cloneNode(true) as HTMLElement
    /* 把几何 / 外观全写成内联，克隆就不再依赖任何 CSS 类与容器查询 —— 量到的是真自然宽 */
    const GEOM = [
      'display', 'alignItems', 'flexWrap', 'gap', 'font', 'letterSpacing', 'color',
      'padding', 'border', 'borderRadius', 'background', 'boxShadow',
    ] as const
    for (const prop of GEOM) {
      const v = cs[prop as keyof CSSStyleDeclaration]
      if (typeof v === 'string') clone.style[prop as 'font'] = v
    }
    clone.style.position = 'absolute'
    clone.style.left = '-99999px'
    clone.style.top = '0'
    clone.style.margin = '0'
    clone.style.width = 'max-content'
    clone.style.maxWidth = 'none'
    clone.style.visibility = 'hidden'
    clone.style.pointerEvents = 'none'
    clone.style.animation = 'none'

    document.body.appendChild(clone)
    const natural = clone.getBoundingClientRect().width
    clone.remove()

    /* 顶到台面的内衬（对应 CSS 的 `max-width: 100%`，窄窗不顶出页边） */
    const host = el.parentElement
    const hostCs = host === null ? null : getComputedStyle(host)
    const avail =
      host === null || hostCs === null
        ? natural
        : host.clientWidth -
          (parseFloat(hostCs.paddingLeft) || 0) -
          (parseFloat(hostCs.paddingRight) || 0)
    const to = Math.max(Math.min(natural, avail), 0)
    const from = barWidth.current

    if (from === null || rect.width === 0 || Math.abs(to - from) < MIN_DELTA) {
      /* 首次出现 / 宽度没变：直接落到终值，不播动画 */
      el.style.width = `${to}px`
      barWidth.current = to
      return
    }

    /* 起点用屏上**此刻**的宽度（不是记忆值）—— 中途改别的轴时不会跳回旧值 */
    el.style.width = `${rect.width}px`

    const reduce =
      typeof window.matchMedia === 'function' &&
      window.matchMedia('(prefers-reduced-motion: reduce)').matches
    if (reduce) {
      el.style.width = `${to}px`
      barWidth.current = to
      return
    }

    const anim = islandWidth(el, rect.width, to)
    barAnim.current = anim
    barWidth.current = to
    /* 动画收尾后把宽度钉成终值，再撤掉动画 —— 否则 fill:forwards 会一直压着 inline width */
    void anim.finished.then(
      () => {
        if (barAnim.current !== anim) return /* 已经被下一次动画顶掉了 */
        el.style.width = `${to}px`
        /* 挤压是 transform，收尾要清掉 —— 否则 fill:forwards 会把 scaleY 一直留着 */
        el.style.transform = ''
        anim.cancel()
        barAnim.current = null
      },
      () => {
        /* cancel 会 reject：什么都不用做 */
      },
    )
  })

  const patternDef: CalibPattern | null = plate ? pattern : null
  const plateView = plate && patternDef && (
    <PlateZoom resetKey={`${step}:${patternDef.id}`} fill mm={patternDef.mm}>
      <CalibPlate
        model={patternDef.model}
        theme={plateTheme}
        label={tr(plate.title)}
        onPick={
          patternDef.pickMode === 'multi'
            ? pickMulti
            : step === 'z' ? pickZ : pickXY
        }
        onPaint={patternDef.pickMode === 'multi' ? paintMulti : undefined}
        picked={
          patternDef.pickMode === 'multi'
            ? multiSelected
            : step === 'z' ? zSelected : xySelected
        }
        hitLabel={patternDef.hitLabel}
      />
    </PlateZoom>
  )

  return (
    <div className={s.root}>
      <div className={s.hud}>
        {/*
         * 上缘（2026-10-10 改版：预设**融进步骤条** —— 作者从抽卡页挑的 02 号）——
         * 一条胶囊轨道里，前三个是步骤、一条细竖线之后是当前预设（点它开抽屉）；
         * 「切换」两个字退役（作者：「也不需要切换两个字」）。
         * 「测试模型」那一步没有预设可挂：轨道照旧三段，右端是它的动作按钮。
         */}
        <div className={s.hudTop}>
          <div className={s.rail} role="tablist" aria-label={tr('calib.stepsAria')}>
            {STEPS.map((it) => (
              <button
                key={it.id}
                type="button"
                role="tab"
                aria-selected={it.id === step}
                className={s.tab}
                data-on={it.id === step}
                onMouseDown={noFocus}
                onClick={() => go(it.id)}
              >
                {tr(it.label)}
              </button>
            ))}
          </div>

          {/*
           * 预设从轨道里**搬出来，飘到上缘右端**（作者：「没对齐」）——
           * 原来它是轨道第四段，左边「测试模型」、右边「A1-fastv3.3.toml」，
           * 两个胶囊左右参差、谁也没跟谁对齐；现在步骤条只住三个步骤、钉在左缘，
           * 预设这颗钉在右缘，整条上缘两端各一个锚点，和它的下缘（读数左 /
           * 动作右）同一条刻度。
           */}
          {plate && (
            <button
              type="button"
              className={s.presetSeg}
              data-off={pillFileName === null}
              data-tip={pillFileName ?? tr('calib.pickPreset')}
              onMouseDown={noFocus}
              onClick={() => setPickerOpen(true)}
            >
              <span className={s.presetName} data-tip={pillFileName ?? tr('calib.pickPreset')}>
                {pillFileName ?? tr('calib.pickPreset')}
              </span>
            </button>
          )}
        </div>

        {/*
         * 台面：板子占满其余全部。
         * Z 步视口锁板子比例（136.219 × 34.019）+ 说明两行紧贴板下；
         * XY 方板吃满剩余高居中（板内自带整段说明，不给字）。
         */}
        {plate ? (
          <div
            className={s.hudBoard}
            data-step={step}
            style={{ '--plate-aspect': `${patternDef?.mm.w ?? 1} / ${patternDef?.mm.h ?? 1}` } as CSSProperties}
          >
            {/* 板面图案选择器：只有多于一档时才出（现在只有 Z 步的新型 / EASE） */}
            <div className={s.patternBar}>
              {stepPatterns.length > 1 && (
                <>
                  <span className={s.patternLabel}>{tr('calib.pattern.label')}</span>
                  <div className={s.patternSeg} role="group" aria-label={tr('calib.pattern.label')}>
                    {stepPatterns.map((it) => (
                      <button
                        key={it.id}
                        type="button"
                        className={s.patternBtn}
                        data-on={it.id === patternDef?.id}
                        onMouseDown={noFocus}
                        onClick={() =>
                          setPatternByStep((prev) => ({ ...prev, [step]: it.id }))
                        }
                      >
                        {tr(it.label)}
                      </button>
                    ))}
                  </div>
                </>
              )}
              {step === 'xy' && (
                <button
                  type="button"
                  className={s.visionButton}
                  data-debug-id="calib.vision.open"
                  onClick={() => setVisionOpen(true)}
                >
                  {tr('vision.open')}
                </button>
              )}
              {patternDef?.pickMode === 'multi' && (
                <span className={s.patternTip}>{tr('calib.pattern.tip.once')}</span>
              )}
            </div>
            {/*
             * 悬浮药丸（2026-10-11 第四轮，作者：「圈起来的要贴着下对齐……
             * svg 可以上移，缩小一点的，提前预留下面位置给悬浮药丸」）——
             *
             *   1. 台面**常驻**在底缘留一条（`.hudBoard` 的 `padding-bottom` 恒等于
             *      `--shiftbar-h`，见 `.root`）；板子算尺寸时就已减掉它，
             *      出现/消失**一个像素都不动**（旧版是"出现时才让位"，缩身与浮条
             *      各走各的动画 —— 那就是"一出现就缩放 + 移动"）；
             *   2. Z 步整块板**顶对齐**（`.hudBoard[data-step='z']` 的 `flex-start`）：
             *      板与说明上移，让出来的空当全落到台面底端，正是药丸的位置；
             *   3. 药丸是文档流里的一行 + `margin-top: auto` → **贴住台面下缘**，
             *      离下方气泡永远是那条约 14px 的常驻间隙（不跑板子上去）。
             *
             * 具体几何全在 `.root` / `.hudBoard` / `.changeBar` 三处（见 CSS）。
             */}
            {changeBar}
            {plateView}
            {step === 'z' && patternDef?.pickMode === 'single' && (
              <>
                <p className={s.legend}>{tr(Z_LEGEND_KEY)}</p>
                <p className={s.tip}>{tr(Z_TIP_KEY)}</p>
              </>
            )}
          </div>
        ) : (
          <div className={s.models}>
            {/*
             * 合影不裁剪（作者要求：怎么拉窗都完整显示），但也**不要背景**——
             * 模糊铺底的方案试过一版：清晰图自身的白底与模糊层之间总有一条看得见的
             * 边界（板内绿色晕开出画框），作者判了「还是不要背景了」—— 宁可两侧留白。
             * 不裁剪的实现：img 自己做 flex 项（flex:1 + min-height:0），
             * object-fit: contain 的盒子撑满中段，位图在盒内等比缩放，无百分比陷阱
             * （旧版 max-height:100% 在 grid 行里解不开约束，矮窗下被裁的老毛病根治）。
             *
             * ★ a05（抽卡 M3 落地，作者：「上面的打印这套模型，检查校准结果。文字就不需
             * 要了」）：那句说明**去掉**、图注搬进下缘气泡 —— 这一屏就只剩图，
             * 文字与动作全在下缘，三个 tab 的下缘从此长得一样。
             */}
            <img
              className={s.modelsImg}
              src={pile.src}
              srcSet={pile.srcSet}
              alt={tr('calib.tab.models')}
              draggable={false}
            />
          </div>
        )}

        {/*
         * 下缘：三轴读数（可编辑，复用 G06-8 那颗）贴左；动作组贴右。
         * 放不下整体折行（窄窗读数一行、按钮一行），不再各占一角硬碰。
         * 改动提示条不在这里 —— 已上移进 `.hudBoard` 的预留格（见上面那段注释）。
         */}
        {plate && (
          <div className={s.hudBottom}>
            <CalibReadings
              saved={saved}
              draft={draft}
              view={view}
              limits={limits}
              activeAxis={plate.axis}
              canType={canPick}
              onType={typeAxis}
              onRevert={revertAxis}
              onReset={resetAxis}
            />
            {actions}
          </div>
        )}
        {/*
         * 测试模型步的下缘（a05，抽卡 M3 落地）：**同一颗气泡**（`.hudBottom` 同款）——
         * 左边图注、右边「打开模型」（绿边那颗，与另两屏同款）。
         * 这一屏没有读数、没有改动，气泡就这两件；三屏的下缘从此长得一样。
         */}
        {!plate && (
          <div className={s.hudBottom}>
            <p className={s.caption}>{tr('calib.testCaption')}</p>
            <span className={s.actions}>
              <Btn onClick={() => setTutorialWhich('test-model')}>{tr('calib.tutorial')}</Btn>
              <Btn variant="accent" onClick={() => setOpening({ id: TEST_MODEL_ID })}>
                {tr('calib.openModel')}
              </Btn>
            </span>
          </div>
        )}
      </div>

      {/*
       * 预设抽屉：挂在 .root（定位父级）而不是会滚的 .hud。
       */}
      <PresetPickerDrawer
        open={pickerOpen}
        /* ★ 2026-10-14：只列**本机真有**的（原来列目录那 12 个组合，点哪个都换不过去） */
        rows={pickerRows}
        /*
         * 在用那一份的**行键**（含文件名）。
         *
         * ★★ 2026-10-14 修（作者截图：抽屉勾在 `…copy.toml`，顶部 pill 却写
         *   `A1_MINI-fastv3.3.toml`）：这里原来写 `preset.preset.name` —— 而 `preset`
         *   来自 `usePreset(sel)`，它读的是**目录那份 + 本机副本**，**不是底账**。
         *   于是同一屏上"当前是哪一份"出现了**两个不同源的判据**（pill 读底账、
         *   抽屉读 usePreset），两个源一对不上就打架 —— 正是"同一件事别用两个
         *   不同源的判据"那条铁律（2026-10-11 报告页列表点不动的同一个根）。
         *   现在两处都取**底账**（`activeForSel.fileName`，与上面 pill 同源）。
         */
        currentKey={
          sel.model !== null && sel.variant !== null && activeForSel !== null
            ? `${sel.model}/${sel.variant}/${activeForSel.fileName}`
            : null
        }
        onUse={(row) => {
          setPickerOpen(false)
          /* ★ 走 applyRow（按文件那条路）—— 见它的注释 */
          applyRow(row)
        }}
        onClose={() => setPickerOpen(false)}
        drag={pickerDrag}
      />

      {visionOpen && (
        <VisionCalibration
          onClose={() => setVisionOpen(false)}
          tutorial={visionTutorialForModal}
          tutorialFigures={visionTutorialFigures}
          presetRows={pickerRows}
          activeKey={
            sel.model !== null && sel.variant !== null && activeForSel !== null
              ? `${sel.model}/${sel.variant}/${activeForSel.fileName}`
              : null
          }
          calib={{
            saved, draft, view, limits, dirty, dirtyAxes, canPick, canSave,
            typeAxis, revertAxis, resetAxis, clearAll, commitAll,
          }}
        />
      )}
      {shownOpening !== null && (
        <Modal
          open
          size="md"
          title={tr('calib.openModel')}
          subtitle={shownSubtitle}
          onClose={closeOpenModel}
          footer={
            <>
              {/*
               * 左下角那颗固定宽度的圆钮：手动刷新目录与本机缓存对照（与预设页同一内核），
               * 不展开、只转图标；不自动下载模型。靠 `margin-right: auto` 顶到页脚左缘。
               */}
              <button
                type="button"
                className={s.openModelRefresh}
                onClick={refreshCatalog}
                aria-disabled={refreshPhase === 'busy'}
                aria-busy={refreshPhase === 'busy'}
                title={tr('openModel.refresh.tip')}
                aria-label={tr('openModel.refresh.action')}
              >
                <RefreshSpin busy={refreshPhase === 'busy'} className={s.openModelRefreshSpin} />
              </button>
              <Btn disabled={modelBusy || !modelInfo?.ready} onClick={openCachedModel}>
                {tr('calib.openCached')}
              </Btn>
              <Btn variant="primary" disabled={modelBusy || modelInfo === null} onClick={fetchAndOpenModel}>
                {tr('calib.fetchCloud')}
              </Btn>
            </>
          }
        >
          {/* 模型版本：选它 = 换要打开的那份 3mf（共用件，首页那颗也是它） */}
          <ModelVersionRow
            versions={MODEL_VERSIONS}
            value={shownOpening.id}
            onChange={(next) => setOpening({ id: next })}
          />
          {/* 用哪个打开：与设置页同一份下拉，这里选了立即生效（也能当场从磁盘挑一个） */}
          <SlicerPickView />
          {/*
           * 错误搬进**标题右边那一格**（`HeadNote`，与后处理 / 导出 / 重切提示同一个件）：
           * 回执永远一行（超出省略号、全文在 title 上），框身只留中性状态，
           * 字数不影响框的任何尺寸。
           */}
          {shownErr !== null && <HeadNote text={shownErr.text} tone="error" />}
          {/* 本机有没有这份 + 清理 / 去文件夹里看一眼（那颗按钮的说法跟着缓存走） */}
          <ModelCacheRow
            text={shownCacheText}
            known={shownModel !== null}
            ready={shownModel?.ready === true}
            busy={modelBusy}
            model={shownModel}
            onReveal={revealModel}
            onDownloadReveal={downloadAndRevealModel}
            onClear={clearModelCache}
          />
          {/* 标题格只说"出了什么事"，内容区这一块说明实际成因。
              按码出现，不按文案猜（见 staleCatalog.ts） */}
          {isStaleCatalogError(shownErr) && <StaleCatalogHelp />}
        </Modal>
      )}

      <TutorialModal
        open={tutorialWhich !== null}
        tutorial={modalTutorial}
        figures={modalFigures}
        host={typeof document === 'undefined' ? null : document.body}
        onClose={() => setTutorialWhich(null)}
      />

      {pending !== null && (
        <Modal
          open
          size="sm"
          title={tr('calib.unsavedTitle')}
          onClose={() => setPending(null)}
          footer={
            <>
              <Btn onClick={() => setPending(null)}>{tr('common.cancel')}</Btn>
              <Btn
                onClick={() => {
                  clearAll()
                  setStep(pending)
                  setPending(null)
                }}
              >
                {tr('calib.leaveDiscard')}
              </Btn>
              <Btn
                variant="primary"
                onClick={() => {
                  commitAll()
                  setStep(pending)
                  setPending(null)
                }}
              >
                {tr('calib.leaveSave')}
              </Btn>
            </>
          }
        >
          <p className={s.note}>
            {tr('calib.leaveBody', {
              changes:
                saved && draft
                  ? AXIS_ROWS.filter(([, k]) => dirtyAxes.includes(k))
                      .map(
                        ([label, k]) => `${tr(label)} ${saved[k].toFixed(2)} → ${draft[k].toFixed(2)}`,
                      )
                      .join(tr('common.clauseSep'))
                  : '',
            })}
          </p>
        </Modal>
      )}

      {presetAsk !== null && (
        <Modal
          open
          size="sm"
          title={tr('calib.unsavedTitle')}
          onClose={() => setPresetAsk(null)}
          footer={
            <>
              <Btn onClick={() => setPresetAsk(null)}>{tr('common.cancel')}</Btn>
              <Btn
                variant="primary"
                onClick={() => {
                  clearAll()
                  /* ★ 与抽屉那颗「使用」走**同一条**路（按文件，不是按 combo） */
                  applyRow(presetAsk)
                  setPresetAsk(null)
                }}
              >
                {tr('calib.switchDiscard')}
              </Btn>
            </>
          }
        >
          <p className={s.note}>
            {tr('calib.switchBody', { file: presetAsk.fileName })}
          </p>
        </Modal>
      )}

      {/* 保存成功之后那一句提问（2026-10-15）：切片器不会自己知道 XYZ 变了 ——
          要不要把"回它那边换一下板子类型"指给用户看。 */}
      {resliceAsk && <ResliceNotice open onClose={dismissReslice} />}
    </div>
  )
}
