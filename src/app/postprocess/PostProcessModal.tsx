/*
 * 钩子那一趟的那一屏 —— 切片器导出 G-code 时，**常驻的那扇窗**上弹出来的就是它。
 *
 * 形状沿用进度窗的口径（窗口常驻、结果留到下一次顶掉它），所以：
 *
 *   1. **跑着的时候关不掉**：没有 ×、点遮罩也不关 —— 那一趟还在跑，藏起来只会让人以为
 *      出事了。要收起来只有一条路：按「后台运行」（那是明确说过的意思，而且收起来之后
 *      由标题栏那枚小胶囊兜着，见 `PostProcessChip.tsx`）。
 *   2. **窗口留着、下次复用**：钩子进程跑完就退（切片器一秒都不多等），但这一屏不自动关
 *      —— 用户关掉它之前，结论一直在（下一次切片由新一趟的开场顶掉）。
 *   3. **机型不匹配那一问等用户**：两颗按钮就是「继续跑 / 停下」，**没有默认** ——
 *      替用户决定"不匹配也照跑"是这一层最不该做的事（没答 / 超时 = 不跑，见 Rust 侧）。
 *   4. **跑完说清哪一档**：成功 / 已取消 / 失败长得不一样 —— 取消不是失败，
 *      把用户自己按的停止说成"处理失败"是一种冤枉。
 *
 * # 2026-10-12：这一屏换新版（`lab/mkp-postprocess` 58 轮定稿搬进来）
 *
 * 作者在试验场里把六扇窗逐像素定了稿（见 `lab/mkp-postprocess/HANDOVER.md`），
 * 这一段就是那份定稿的落地：**结构、配色、几何全照搬，一个像素不改**。
 *
 *   ① 跑着：绿 hero（大数左 / 步骤 + 倒计时右 / 凹槽进度条嵌底）+ 两组带题 facts，
 *      页脚「停止 / 后台运行」；
 *   ② 机型不匹配：红警告 hero（空心圈 + 标题 + 后端那一句问话）+ 两组带题 facts，
 *      页脚「强制继续 / 终止」—— 强调位给「终止」（第 9~11 轮定的）；
 *   ③ 成功：四格指标条（笔偏移 X/Y/Z + 涂胶速度）+ 两组带题 facts，
 *      页脚「关闭 / → 查看详情」；
 *   ④ 已停止：柔和内影那一版（`.smBase .smSunk`，浅色深色同一张卡），圈里画圆角方块；
 *   ⑤ 失败：照「机型不匹配」那一张红卡（`.failWarn`）—— 图标在板外、文案直接落在红卡上；
 *   ⑥ 结果那几扇也**没有 ×**（收窗走页脚「关闭」，与抽卡页签一致）。
 *
 * 数据口径：**真机给什么就摆什么，没给的不摆**（不编）——
 * 读数由内核在成功那一条里报上来（`PostProcessResult`，Rust 侧 `hook::result_facts`）；
 * 「预估打印时间」是**后补的**（有界面时那一步延后算，`postprocess-print-time` 到了才亮），
 * 所以成功那一刻它常常先空着；跑着 / 问句那两扇只有开场事实里有的那几格。
 */

import { useEffect, useRef, useState, useSyncExternalStore } from 'react'
import type { PointerEvent as ReactPointerEvent, ReactNode } from 'react'


import { api, errorText } from '../../api'
import { t, useT, type StringKey, type Tr } from '../../i18n'
import type {
  CompactTowerCollisionFacts,
  DebugPlan,
  MaterialFacts,
  PostProcessFacts,
  SupportSettingsFacts,
  PostProcessFinished,
  PostProcessQuestion,
  PostProcessResult,
  RelocationRecord,
  ReportBoundary,
} from '../../api/contract'
import CalibOldNote from './CalibOldNote'
import CalibAdjustNote from './CalibAdjustNote'
import XPrecisionChooser from './XPrecisionChooser'
import BoundaryPlate from '../report/BoundaryPlate'
import { boundaryNumbering, moveDistanceMm } from '../report/boundaryNumbering'
import { Btn } from '../ui/Controls'
import UiIcon from '../../components/Icon'
import TitlebarChip from '../components/TitlebarChip'
import { HeadNote, Modal, NoticeHero, PageToggle } from '../../components/modal'
import { captureMark, runMorph } from '../../components/modal/morph'
import {
  getModalSessionVersion,
  hasPageModalOpen,
  MODAL_PRIORITY_POSTPROCESS,
  subscribeModalSession,
} from '../../components/modal/modalSession'
import { questionUiState } from './questionUi'
import { canCollapsePostProcess, estimatedPrintTimeSeconds } from './facts'
import type { CollapseTarget } from './displayState'
import { FAIL_FIX_TARGETS, SETTINGS_TARGET_TOWER } from '../settings/targets'
import type { SettingsTargetId } from '../settings/targets'
import { percentOf, stepName } from './steps'
import { forgetChip, getChipRect, hasChipRect } from './morph'
import { Dots, OutcomeGlyph } from './PostProcessChip'
import { SETTLE_MS, useSmoothPercent } from './useSmoothPercent'
import {
  PROGRESS_IDLE_MS,
  PROGRESS_STALL_MS,
  estimateProgress,
  formatSecondsParts,
  recordProgressPoint,
} from './progressEstimate'
import type { ProgressEstimate, ProgressPoint } from './progressEstimate'
import type { PostProcessRunView } from './usePostProcessRun'
import { CompactRelocateMaps, RelocateMaps, RelocateNote } from './RelocatePanel'
import CompactTowerBoards from '../report/CompactTowerBoards'
import { compactRelocatePairOf, towerTxnViewOf } from '../report/towerTxn'
import CompactTowerNote, { CompactClearance, CompactTowerZ } from './CompactTowerPanel'
import MaterialMismatchNote from './MaterialMismatchNote'
import TowerStyleNoticeNote from './TowerStyleNoticeNote'
import { saveTowerParamsInPreset } from './presetTowerStyle'
import { answerLabelOf, questionMatrixEntry, toneOf } from './questionMatrix'
import type { QuestionMatrixContext } from './questionMatrix'
import ResultPageToggle from './ResultPageToggle'
import { buildPageFanItems } from './pageFanLayout'
import NoteGuideButton from './NoteGuideButton'
import SupportSettingsNote from './SupportSettingsNote'
import s from './PostProcessModal.module.css'

/**
 * 这一屏"整段演示"的最短时长（ms）—— **从窗口打开算**（`view.sinceMs`）。
 * 作者 2026-10-14 先要「起码 3 秒」，随即收回：「不用限制 3 秒，限制 2 秒或者 1.5，
 * 反正是要动画自然均匀」——**均匀比总时长重要**，这一条只是个下限兜底，
 * 不必为了凑时长把快跑拖成慢跑。1.5 秒 ≈ 观感上"看清了它走过去"。
 */
const MIN_SHOW_MS = 1500
/** 等条子走完的兜底（ms）：条子万一没报上来（`onSettled` 丢了），到点也得切，不许卡住 */
const SETTLE_MAX_MS = 8000

/**
 * 收尾那一下的"渐隐"时长（ms）—— 主件那个 WAAPI effect 用它（`el.animate(..., { duration: LEAD_FADE_MS })`）。
 *
 * 作者 2026-10-14：「感觉 100% 的时候消失得太突然了，没有渐隐渐现」——
 * 收尾窗口到点不再"啪"地换：hero 先淡出（这么久），淡完才真换结果态；
 * 结果块自己的淡入由 `.leadIn`（220ms）负责。
 */
const LEAD_FADE_MS = 160

/** 统一收起入口 */
export type PostProcessCollapse = () => void

export interface PostProcessModalProps {
  /** 那一趟的现况（`usePostProcessRun` 给的那一份；App 拿着它，后台那条窄条也要） */
  view: PostProcessRunView
  /** 「查看详情」：跨页跳转的出口由外壳给（页面 / 浮层不该伸手改页签） */
  onOpenReport: () => void
  /** 外壳注册统一收起入口：页签 / 设置折叠都走这一条 morph */
  onRegisterCollapse?: (collapse: PostProcessCollapse | null) => void
  /** 任何一条收起路径起手时通知外壳，取消页签错峰定时器 */
  onCollapseStart?: () => void
  /**
   * 「去设置里打开智能塔位置」的出口（2026-11-04）：碰撞失败那一页给用户一条明路。
   * 同样由外壳给 —— 这一屏不伸手改页签；不给就不摆那颗钮（只剩句子）。
   *
   * ★ **必须带落点**（`SETTINGS_TARGET_TOWER`，唯一出处 `settings/targets.ts`）：
   *   2026-11-04 截图里那一版是 `onOpenSettings()` 空参数，只切了页签、没滚到开关。
   *   除了跳过去，这一下还要把本屏**停驻**成右上角胶囊（见 `view.park`）。
   */
  onOpenSettings?: (target: SettingsTargetId) => void
  /**
   * 「去校准页」的出口（2026-12-24）：命中历史/出厂旧档表时，后处理模态框 hero 下面
   * 提示「校准件较旧，建议关切片器从云端重新获取新 3MF」，并给一颗跳转校准页的按钮。
   * 同样由外壳给 —— 这一屏不伸手改页签；不给就不摆那颗钮（只剩句子）。
   */
  onOpenCalib?: () => void
  /**
   * **长按结果四格 hero 满格**（2026-12-26）：把这一屏停驻成胶囊、跳到预设页并打开
   * **这一趟所用预设**的「修改参数」模态框。`path` 是 `facts.presetPath`（钩子报的
   * 那一份 `--Toml` 落点，通常相对用户根 `presets-local/…`），`fileName` 兜底认。
   * 外壳不给 ⇒ 不长按（也不播那条动效）；预览 / 回放 / 老钩子没带落点时同样不接。
   */
  onOpenPresetParams?: (req: { path: string | null; fileName: string }) => void
}

/* ---- 小工具 ---- */

/**
 * 双击的判定门槛。**不用系统的 `dblclick` 事件** —— 那个跟系统设置的"双击速度"走，
 * 有人调得慢一点，连击就被吞掉（作者 2026-10-15：「有时候连击感觉切换不了，会吞掉双击的」）。
 * 这里自己判：两次 `pointerup` 间隔 < `DOUBLE_TAP_MS`、且落点相距 < `DOUBLE_TAP_SLOP` 就算一次双击。
 */
const DOUBLE_TAP_MS = 600
const DOUBLE_TAP_SLOP = 24

/**
 * **长按结果四格 hero**（2026-12-26，原型 04「压深 + 底边进度线」）：
 *   · `LONG_PRESS_MS`  按住满这么久才算长按 —— 之前只有原本的按压回弹（`--lp` 恒为 0）；
 *   · `LONG_PRESS_FILL_MS` 到阈值后内窗压深 + 底边绿线从左填到右，填满才算成；
 *   · `LONG_PRESS_SLOP` 按住期间位移超过这个距离算拖开，取消（不打开）；
 *   · 填满后定格 `LONG_PRESS_CONFIRM_MS`（让满格看得见）再打开预设的「修改参数」。
 * 提前松手 = 普通单击/双击，一点长按动效都不出现。
 */
const LONG_PRESS_MS = 420
const LONG_PRESS_FILL_MS = 580
const LONG_PRESS_CONFIRM_MS = 140
const LONG_PRESS_SLOP = 10
/** 长按没满格就松手 / 拖开时，进度退回 0 的时长（ms） */
const LONG_PRESS_RELEASE_MS = 220

/**
 * "弹上来"那套关键帧（先陷下去 → 弹过头一点 → 落位）—— 作者 2026-10-15：
 * 「我双击切换的时候，那个新的应该也弹上来的感觉」→「没有被按压下去跳动上来的」。
 * 与 `usePressFlash` 一个路子：**JS 驱动**（`element.animate()`），不走 CSS 级联。
 */
const POP_KEYS: Keyframe[] = [
  { transform: 'translateY(16px) scale(0.94)' },
  { transform: 'translateY(-3px) scale(1.018)', offset: 0.55 },
  { transform: 'translateY(0) scale(1)' },
]
/** 收尾切换的淡入（作者要的"渐隐渐现"） */
const FADE_KEYS: Keyframe[] = [{ opacity: 0 }, { opacity: 1 }]

/**
 * 可选的长按配置（`usePressFlash` 的第二参；只有结果四格 hero 挂）：
 * 按住满 `thresholdMs` 才算长按、才开始播「压深 + 底边进度线」（进度直写元素上的
 * `--lp` 0→1），再按 `fillMs` 从 0 填到 1；填满后定格 `confirmMs` 再回调 `onComplete`。
 * 提前松手 / 位移超过 `slopPx` 都取消这次长按 —— 一点长按动效都不会出现。
 */
interface PressLongPress {
  thresholdMs: number
  fillMs: number
  confirmMs?: number
  slopPx?: number
  onComplete: () => void
}

/**
 * 按一下的交互（作者三轮说到位：「点击或者连击也有按压效果」+「按下不松手不抬起的都需要」
 * +「连击……会吞掉双击的」）。
 *
 * ★★ **全部用 JS 驱动（Web Animations API），不走 CSS `animation`/`transition`。**
 *
 * 为什么（2026-10-15 血的教训）：这一套先用 CSS 实现，作者真机（Tauri 的 WKWebView）上
 * **一个都看不见** —— 拆视频帧用像素差量过，切换是"一帧内跳变"（无任何渐变）；
 * 而同日排查确认：dev server 上的代码是新的、生产构建的 CSS 里 `@keyframes` 与
 * `animation:...!important` 都在、`tauri dev` 也重启过。诊断指向"这台机器上
 * CSS 动画这条管线就是不播"（`global.css` 里那条 `prefers-reduced-motion` 全站降级是头号嫌疑，
 * 哪怕系统开关看着是关的，WKWebView 自己读到的未必一样）。
 * 换 `element.animate()`：它是 JS 调用，**不过 CSS 级联**，那条降级规则管不到它。
 *
 * 三件事：
 *   ① **按住 → 松手回弹**：`pointerdown` 起一个 130ms 的 WAAPI 动画压到 scale 0.972
 *      + 暗 0.97（`fill: 'forwards'` 保持住）；松手（`pointerup` / `cancel` / 离开）
 *      从当前这一档起一段 110ms 回弹。**一次点击只播这一条** —— 不再在 `click` 上
 *      另加一段，否则单击看着像连点两三次。
 *   ② **双击**：自己数（`DOUBLE_TAP_MS` / `DOUBLE_TAP_SLOP`），`pointerup` 里判。
 *   ③ **长按**（可选，2026-12-26）：按下不立刻动手 —— 记候选、进度恒 0；满阈值才进
 *      长按（`--lp` 从 0 填到 1，由 CSS 画压深 + 底边进度线；WAAPI 不碰这一层，所以和
 *      ① 的 transform 不打架）；填满才回调。长按触发过的这一下松手不计入双击
 *      （长按 + 紧接一下点击 ≠ 双击），并清掉双击落点。
 *
 * 纯观感：不碰业务状态、不拦点击。
 */
function usePressFlash<T extends HTMLElement>(onDoubleTap?: () => void, longPress?: PressLongPress) {
  const ref = useRef<T>(null)
  /* 回调用 ref 承接：事件处理器本身随渲染更新，但"上一次落点"要跨渲染留着 */
  const doubleTapRef = useRef(onDoubleTap)
  doubleTapRef.current = onDoubleTap
  const longPressRef = useRef(longPress)
  longPressRef.current = longPress
  const lastUpRef = useRef({ at: 0, x: 0, y: 0 })
  /** 进行中的"按住"动画（松手时要把它 cancel 掉，否则 forwards 会一直压着） */
  const holdRef = useRef<Animation | null>(null)
  /**
   * 长按这一层：进度只直写元素上的 `--lp`（CSS 变量驱动描述在 `PostProcessModal.module.css`
   * 的 `.stripShade` / `.stripLine`）；不建 WAAPI 动画，免得和按压那条抢 transform。
   */
  const lpRef = useRef({
    pointerId: -1,
    phase: 'idle' as 'idle' | 'pressed' | 'hold' | 'release' | 'done',
    progress: 0,
    from: 0,
    at: 0,
    downAt: 0,
    downX: 0,
    downY: 0,
    raf: 0,
    confirm: 0,
    /** 这一次手势已进入长按（或拖开）—— 松手不再计入双击 */
    fired: false,
  })

  const writeLp = (v: number) => {
    const el = ref.current
    if (el !== null) el.style.setProperty('--lp', v.toFixed(4))
  }

  const clearLpTimers = () => {
    const st = lpRef.current
    if (st.raf !== 0) {
      cancelAnimationFrame(st.raf)
      st.raf = 0
    }
    if (st.confirm !== 0) {
      window.clearTimeout(st.confirm)
      st.confirm = 0
    }
  }

  const lpLoop = (ts: number) => {
    const st = lpRef.current
    st.raf = 0
    const opt = longPressRef.current
    if (
      opt === undefined ||
      (st.phase !== 'pressed' && st.phase !== 'hold' && st.phase !== 'release')
    ) {
      return
    }
    if (st.phase === 'pressed') {
      if (ts - st.downAt < opt.thresholdMs) {
        st.raf = requestAnimationFrame(lpLoop)
        return
      }
      /* 到阈值：此前 `--lp` 一直是 0（画面上只有原有按压），此刻才进入长按动效 */
      st.phase = 'hold'
      st.from = 0
      st.at = ts
      st.fired = true
      /* 已进入长按 → 这一次松手不再参与双击配对（长按 + 紧接着点击 ≠ 双击） */
      lastUpRef.current = { at: 0, x: 0, y: 0 }
    }
    if (st.phase !== 'hold' && st.phase !== 'release') return
    const dur = st.phase === 'hold' ? opt.fillMs : LONG_PRESS_RELEASE_MS
    const t = Math.min(1, Math.max(0, (ts - st.at) / dur))
    const ease = 1 - (1 - t) * (1 - t)
    st.progress = st.phase === 'hold' ? st.from + (1 - st.from) * ease : st.from * (1 - ease)
    writeLp(st.progress)
    if (t < 1) {
      st.raf = requestAnimationFrame(lpLoop)
      return
    }
    if (st.phase === 'hold') {
      st.progress = 1
      writeLp(1)
      st.phase = 'done'
      /* 满格：先让满格底边/压深定格一下（看得见），再回调（停驻本屏 + 打开预设修改参数） */
      st.confirm = window.setTimeout(() => {
        st.confirm = 0
        if (st.phase !== 'done') return
        st.phase = 'idle'
        st.progress = 0
        st.pointerId = -1
        writeLp(0)
        /* 指针可能还按着：把按压也收掉，免得返回这一屏时还停在按下的缩放上 */
        endPress()
        opt.onComplete()
      }, opt.confirmMs ?? LONG_PRESS_CONFIRM_MS)
      return
    }
    st.progress = 0
    writeLp(0)
    st.phase = 'idle'
  }

  const kickLp = () => {
    const st = lpRef.current
    if (st.raf === 0) st.raf = requestAnimationFrame(lpLoop)
  }

  /** 进度退回 0（pressed 直接清、hold 用一段衰减；done 不在这里撤，交给 confirm 回调） */
  const decayLp = () => {
    const st = lpRef.current
    if (st.phase === 'pressed') {
      clearLpTimers()
      st.phase = 'idle'
      st.progress = 0
      writeLp(0)
      return
    }
    if (st.phase !== 'hold') return
    clearLpTimers()
    st.phase = 'release'
    st.from = st.progress
    st.at = performance.now()
    kickLp()
  }

  const animate = (keyframes: Keyframe[], options: KeyframeAnimationOptions): Animation | null => {
    const el = ref.current
    /* 老引擎没有 WAAPI 就什么都不做（宁可没动效，也不能抛错挡了点击） */
    if (el === null || typeof el.animate !== 'function') return null
    /* 同一元素上只留一条按压 / 回弹：连击时先把上一轮撤掉，别让几条动画叠着播 */
    el.getAnimations().forEach((a) => a.cancel())
    return el.animate(keyframes, options)
  }

  const onPointerDown = (e: ReactPointerEvent<HTMLElement>) => {
    holdRef.current?.cancel()
    holdRef.current = animate(
      [
        { transform: 'scale(1)', filter: 'none' },
        { transform: 'scale(0.972)', filter: 'brightness(0.97)' },
      ],
      { duration: 130, easing: 'ease-out', fill: 'forwards' },
    )
    if (longPressRef.current === undefined) return
    const st = lpRef.current
    clearLpTimers()
    st.pointerId = e.pointerId
    st.phase = 'pressed'
    st.progress = 0
    st.from = 0
    st.downAt = performance.now()
    st.at = st.downAt
    st.downX = e.clientX
    st.downY = e.clientY
    st.fired = false
    writeLp(0)
    kickLp()
  }
  /** 按住期间拖开超过 slop：取消这次长按候选 / 让已冒头的进度退回（不打开） */
  const onPointerMove = (e: ReactPointerEvent<HTMLElement>) => {
    const opt = longPressRef.current
    const st = lpRef.current
    if (opt === undefined || st.pointerId !== e.pointerId) return
    if (st.phase !== 'pressed' && st.phase !== 'hold') return
    if (Math.hypot(e.clientX - st.downX, e.clientY - st.downY) <= (opt.slopPx ?? LONG_PRESS_SLOP)) {
      return
    }
    if (st.phase === 'hold') st.fired = true
    decayLp()
  }
  /** 结束"按住中"（松手 / 取消 / 指针跑出去）—— 三个事件共用 */
  const endPress = () => {
    if (holdRef.current === null) return
    holdRef.current.cancel()
    holdRef.current = null
    animate(
      [
        { transform: 'scale(0.972)', filter: 'brightness(0.97)' },
        { transform: 'scale(1)', filter: 'none' },
      ],
      { duration: 110, easing: 'ease-out' },
    )
  }
  const onPointerUp = (e: ReactPointerEvent<HTMLElement>) => {
    endPress()
    const opt = longPressRef.current
    const st = lpRef.current
    if (opt !== undefined) {
      const fired = st.fired
      st.fired = false
      if (st.pointerId === e.pointerId) {
        st.pointerId = -1
        /* pressed（没到阈值）/ hold（没填满）松手 ⇒ 退回；done 已满格 ⇒ 等 confirm 回调 */
        decayLp()
      }
      if (fired) {
        /* 长按已触发过（或拖开）→ 这一下松手不计入双击 */
        lastUpRef.current = { at: 0, x: 0, y: 0 }
        return
      }
    }
    if (doubleTapRef.current === undefined) return
    const now = performance.now()
    const last = lastUpRef.current
    const near = Math.hypot(e.clientX - last.x, e.clientY - last.y) < DOUBLE_TAP_SLOP
    if (now - last.at < DOUBLE_TAP_MS && near) {
      /* 用掉这一次：三击不会再触发第二次双击 */
      lastUpRef.current = { at: 0, x: 0, y: 0 }
      doubleTapRef.current()
      return
    }
    lastUpRef.current = { at: now, x: e.clientX, y: e.clientY }
  }
  /** 取消 / 离开：长按未满格就退回；done 只在 cancel 里撤（touch 松手后的 leave 不能撤掉要打开的那一下） */
  const abortLp = (alsoDone: boolean) => {
    const st = lpRef.current
    if (st.phase === 'idle' && st.pointerId === -1) return
    if (st.phase === 'hold' || st.phase === 'done') st.fired = true
    st.pointerId = -1
    if (st.phase === 'done') {
      if (!alsoDone) return
      clearLpTimers()
      st.phase = 'idle'
      st.progress = 0
      writeLp(0)
      return
    }
    decayLp()
  }
  const onPointerCancel = () => {
    endPress()
    abortLp(true)
  }
  const onPointerLeave = () => {
    endPress()
    abortLp(false)
  }
  /**
   * 收尾只走「按住 → 松手回弹」这一条路（见 `endPress`）。
   *
   * `click` 不再另起一段动画 —— 原来 pointerdown / pointerup / click 各播一段，
   * 一次点击看着像连点两三次。这里只补一种漏网：pointerup 没送达（焦点被别的层拿走）。
   */
  const onClick = () => {
    if (holdRef.current !== null) endPress()
  }
  /* 组件卸载（翻面 / 关掉这一屏）时收掉长按的 rAF 与定格计时，别让回调落在已经没了的那一屏上 */
  useEffect(
    () => () => {
      const st = lpRef.current
      if (st.raf !== 0) cancelAnimationFrame(st.raf)
      if (st.confirm !== 0) window.clearTimeout(st.confirm)
      st.raf = 0
      st.confirm = 0
    },
    [],
  )
  return {
    ref,
    onPointerDown,
    onPointerUp,
    onPointerCancel,
    onPointerLeave,
    onPointerMove,
    onClick,
  }
}

/** 文件大小：MB 两位小数（与报告页那份口径一致） */
function sizeText(bytes: number): string {
  return `${(bytes / 1024 / 1024).toFixed(2)} MB`
}

/**
 * 把结论行尾部那个 `［码］` / `[码]` 去掉（见 `failLines` 那段）。
 *
 * **只认同一个码**：不是"最后一个方括号"那种猜法 —— 句子里的方括号还有别的用法。
 */
function stripTrailingCode(message: string, code: string): string {
  const trimmed = message.trimEnd()
  for (const [open, close] of [
    ['［', '］'],
    ['[', ']'],
  ]) {
    const tail = `${open}${code}${close}`
    if (trimmed.endsWith(tail)) return trimmed.slice(0, -tail.length).trimEnd()
  }
  return message
}

/** 毫米这两位：内核里 0 = 预设没写这一格 ⇒ 摆 `—`，不摆 `0.00` */
function mmText(v: number): string {
  return v > 0 ? v.toFixed(2) : '—'
}

/** 毫米（两位小数）：笔偏移 / 涂胶总长那几格 */
function mm2(v: number): string {
  return `${v.toFixed(2)} mm`
}

/**
 * 涂胶速度：整数原样，真有小数才留（与报告页 `fmtNum` 同一口径）。
 *
 * 参数表里 `toolhead.speed_limit` 的 step=5、`wiping.bed_glue_speed` 的 step=1，
 * 都没有小数位；参数页对 mm/s 也不补零（`70 mm/s`）—— 这里不另造精度。
 */
function speedText(v: number): string {
  return `${Number.isInteger(v) ? v : Number(v.toFixed(2))} mm/s`
}

/**
 * 预估打印时间 —— **与报告页同一个讲法**（`PageReport` 的 `printTimeText`）：
 * 同一个数在这两处不许出现两种说法（那边读归档里的秒数，这边读事件里的秒数）。
 */
function printTimeText(sec: number): string {
  if (!Number.isFinite(sec)) return '—'
  const h = Math.floor(sec / 3600)
  const m = Math.round((sec % 3600) / 60)
  return h > 0 ? t('report.dur.hMin', { h, m }) : t('report.dur.m', { n: m })
}

/**
 * 进度右侧那句话（2026-12-20 改版）：
 * - 正常用**近期真实速率**估算「还需」；
 * - 连续 15 秒没有新进度 → 改说「当前步骤已用时」，不再让剩余时间越等越长；
 * - 连续 2 分钟没有新进度 → 说「仍在处理当前步骤，已等待 …」（不打断，看门狗 10 分钟才兜底取消）。
 */
function progressStatusText(percent: number, est: ProgressEstimate): string | null {
  const parts = formatSecondsParts
  if (est.stalledMs >= PROGRESS_STALL_MS) {
    const { m, s, sec } = parts(est.stalledMs)
    return m > 0
      ? t('postproc.progress.stalledMin', { m, s })
      : t('postproc.progress.stalledSec', { n: sec })
  }
  if (est.stalledMs >= PROGRESS_IDLE_MS) {
    const { m, s, sec } = parts(est.stepElapsedMs)
    return m > 0
      ? t('postproc.progress.stepElapsedMin', { m, s })
      : t('postproc.progress.stepElapsedSec', { n: sec })
  }
  if (est.etaMs === null || percent < 5) return null
  const { m, s, sec } = parts(est.etaMs)
  if (sec < 60) return t('postproc.eta.sec', { n: sec })
  return t('postproc.eta.minSec', { m, s: m > 0 ? s : 0 })
}

/* ---- 两组带题 facts（定稿的读数区：题名行 = 色点 + 题 + 发丝线） ---- */

interface FactRow {
  label: string
  value: string
  /** 灰字行（切片软件这类「看一眼就行」的读数） */
  grey?: boolean
  /**
   * 值被省略号截掉时用来悬停看全（`data-tip`）。
   *
   * 只给**长度不可控的那两格**（耗材 / 切片软件）：多色件的耗材名能长到
   * `PLA;PETG;ABS;TPU;PA6-CF`，格子只有一栏宽，截了得能看回来。
   */
  tip?: string
}

interface FactGroup {
  title: string
  rows: FactRow[]
}

/** 层高范围（mm）—— 内核 pass1 量出来的最小 / 最大层厚（可变层高时两头不一样） */
interface LayerHeightRange {
  min: number
  max: number
}

/**
 * 「层高」那一格：**固定层高给一个数，可变层高给一段**（作者 2026-11-08：「如果用户开了
 * 可变层高怎么办？……就比如说层高是多少多少到多少多少，就那种感觉」）。
 *
 * ★ 用的是**内核量出来的范围**，不是切片器头里那个标称值：自适应层高时头里写的仍是
 *   `; layer_height = 0.2`，照它显示等于把可变层高说成固定。
 * ★ 两头差不到 0.005mm 就当固定（舍入噪声不许摆成 `0.20 – 0.20 mm`）；量不出来
 *   （层数太少的件）也退回标称值 —— 不瞎猜范围。
 */
function layerHeightText(facts: PostProcessFacts | null, range: LayerHeightRange | null): string {
  if (range !== null && range.max - range.min >= 0.005) {
    return `${mmText(range.min)} – ${mmText(range.max)} mm`
  }
  return facts !== null && facts.layerHeight > 0 ? `${mmText(facts.layerHeight)} mm` : '—'
}

/** 左栏「机型与切片基础」—— 六态共用（这一栏几格真机全有） */
function baseGroup(
  tr: Tr,
  facts: PostProcessFacts | null,
  range: LayerHeightRange | null,
): FactGroup {
  /* 耗材那一格：多色件的耗材名能长到 `PLA;PETG;ABS;TPU;PA6-CF`，格子只有一栏宽 ⇒
     截了要给得回来（`tip` 走悬停气泡，见 `FactRow.tip`） */
  const filament =
    facts === null
      ? '—'
      : `${facts.filamentType} · ${
          facts.nozzleDiameter > 0 ? `${mmText(facts.nozzleDiameter)} mm` : '—'
        }`
  return {
    title: tr('postproc.facts.baseTitle'),
    rows: [
      /* 机型名同样是"长度不可控"那一类（`Bambu Lab X1 Carbon` 之类）：截了要能看回来 */
      {
        label: tr('postproc.facts.gcodeMachine'),
        value: facts?.gcodeMachine ?? '—',
        tip: facts?.gcodeMachine,
      },
      {
        label: tr('postproc.facts.presetMachine'),
        value: facts?.presetMachine ?? '—',
        tip: facts?.presetMachine,
      },
      {
        /* 喷嘴那一格：`0` 是"没有值"的哨兵（内核缺值一律 0）—— 别把它当 0.00 mm 摆出去
           （作者 2026-10-14：「它怎么就不显示那一个喷嘴层高」）。真值现在由内核
           从输入头 `; nozzle_diameter = ` 认（`pass1::adopt_nozzle_and_layer_height`）。 */
        label: tr('postproc.facts.filamentNozzle'),
        value: filament,
        tip: filament,
      },
      {
        label: tr('postproc.facts.layerHeight'),
        value: layerHeightText(facts, range),
      },
    ],
  }
}

/**
 * 跑着 / 问句：右栏是「切片与预估」。
 *
 * 「预估打印时间」这一刻给的是**切片器自报的**（输入头 `; total estimated time` 那一行）——
 * 内核重算的那个要跑完才有（而且有界面时还延后）；涂胶速度 / 切片软件开跑就确定。
 * 缺哪格不摆哪格。
 *
 * ★ 点位测试（`facts.debug` 有值）**不打印模型**：打印时间与文件大小都是从原模型算的，
 *   摆在"这一趟"旁边会被读成"这次要打印多久" ⇒ 两格一律 `—`
 *   （作者 2026-11-18：点位测试这两行要变成横杠）。
 */
function runGroup(tr: Tr, facts: PostProcessFacts | null): FactGroup {
  const debug = facts?.debug != null
  const rows: FactRow[] = [
    {
      label: tr('postproc.facts.printTime'),
      value:
        debug || facts?.slicerPrintTimeSeconds === undefined
          ? '—'
          : printTimeText(facts.slicerPrintTimeSeconds),
    },
    {
      label: tr('postproc.facts.fileSize'),
      value: debug || facts === null ? '—' : sizeText(facts.fileSizeBytes),
    },
    { label: tr('report.glue.speed'), value: facts?.glueSpeed === undefined ? '—' : speedText(facts.glueSpeed) },
    /* 切片软件也是"长度不可控"那类（`BambuStudio 02.08.02.60` + 别的切片器更长的串）
       —— 点位测试也照摆：这一趟确实是它导出的 */
    { label: tr('report.slicer.software'), value: facts?.slicer ?? '—', grey: true, tip: facts?.slicer },
  ]
  return { title: tr('postproc.facts.runTitle'), rows }
}

/** 跑完：右栏是「擦料与胶水消耗」——结果读数有哪几格就摆哪几格 */
function doneGroup(tr: Tr, finished: PostProcessFinished, facts: PostProcessFacts | null): FactGroup {
  const res = finished.result
  const rows: FactRow[] = []
  /*
   * 调试那一趟的动作明细住在**说明页**（`DebugNote`）：那四项一行一项才读得全，
   * 挤在这一格只会被省略号吃掉。这一页只留"这一趟真的发生过"的读数 ——
   * 「预估打印时间」「涂胶总长」是从原文件算的，这一趟既没有胶也没有模型 ⇒ 「—」。
   * 校准精度/调整说明同样住在**说明页**（`CalibAdjustNote`），不在这里加行（保持左右各 4 行）。
   */
  const dbg = res?.debug ?? null
  if (dbg !== null) {
    rows.push({ label: tr('postproc.facts.printTimeWeight'), value: '—' })
    rows.push({ label: tr('report.glue.total'), value: '—' })
  } else {
    /*
     * 「预估打印时间」**行永远在**，右侧的值看结论（2026-11-04 作者两句话定的口径）：
     * 先说「失败不显示」，后补「是那个预估打印时间字段还在，只是右侧的参数是用那个横杠-」。
     *
     * 所以失败 / 取消那一趟右侧是「—」，**不拿**开场事实里切片器自报的时长顶上
     * （原来那一退就是失败屏「1 小时 58 分」的来源）；成功那趟内核重算的优先，
     * 还没算出来先摆切片器自报的。取值抽到 `./facts`（有回归测试），这里不再自己定。
     */
    const printSec = estimatedPrintTimeSeconds({
      finished,
      resultSeconds: res?.printTimeSeconds,
      slicerSeconds: facts?.slicerPrintTimeSeconds,
    })
    /* 时间后面斜杠接总耗材克数（同一行给出「多久 / 耗多少料」）：
       耗材是归档那份 `filament.totalGrams`，老记录 / 调试 / 校准没有就不接斜杠。 */
    const filamentG = res?.filamentTotalGrams
    rows.push({
      label: tr('postproc.facts.printTimeWeight'),
      value:
        printSec === undefined
          ? '—'
          : filamentG !== undefined && Number.isFinite(filamentG)
            ? tr('postproc.facts.printTimeFilament', {
                time: printTimeText(printSec),
                g: Number(filamentG.toFixed(2)),
              })
            : printTimeText(printSec),
    })
    rows.push({
      label: tr('report.glue.total'),
      value: res?.glueLengthMm === undefined ? '—' : mm2(res.glueLengthMm),
    })
  }
  /* 这一格真机现在就有：处理耗时 = finished.elapsedMs，大小 = 开场那几个事实里的字节数 */
  rows.push({
    label: tr('postproc.facts.elapsed'),
    value: tr('postproc.facts.elapsedValue', {
      sec: (finished.elapsedMs / 1000).toFixed(2),
      size: facts === null ? '—' : sizeText(facts.fileSizeBytes),
    }),
  })
  /* 切片软件：跑完给带版本的完整串；失败 / 取消时退回开场那个名字（总比空着强） */
  const slicer = res?.slicer ?? facts?.slicer
  rows.push({ label: tr('report.slicer.software'), value: slicer ?? '—', grey: true })
  return { title: tr('postproc.facts.doneTitle'), rows }
}

/*
 * 这一屏的提示分两处，**按"要不要读全"分**，不在框身里另起一行：
 *
 *   ① **一句话**（「这一步没成」「校准件这一趟是这么跑的」）⇒ 共用件 `HeadNote`，
 *      落在**标题右边那一格**。那一格永远一行、超出省略号，字数不影响框的尺寸。
 *   ② **一整段、要看全的**（内核留下的警告）⇒ 共用件 `NoticeHero`，占**上面那张 hero 卡**，
 *      左下角那颗钮翻回「信息」还看得见两栏事实（见下面的 `pages`）。
 *      ★ 作者 2026-11-08：「这种出错的就显示在 HERO 里面……这样就不用说上面也显示错误、
 *        下面也显示错误」——原来同一段警告在标题右边截一遍、框身里再列一遍，还多撑高一块。
 *
 * ★ `HeadNote` 必须**在 `Modal` 里面渲染**：槽是 `Modal` 自己给的（`modalHeadSlot.ts`），
 * 在外面拿到的永远是 `null`。
 */

function FactsGroups({ groups, single }: { groups: FactGroup[]; single?: boolean }) {
  return (
    <div className={single === true ? `${s.groups} ${s.groupsOne}` : s.groups}>
      {groups.map((g) => (
        <div className={s.group} key={g.title}>
          <div className={s.groupHead}>
            <span className={s.groupDot} aria-hidden="true" />
            <span className={s.groupTitle}>{g.title}</span>
          </div>
          <div className={s.facts}>
            {g.rows.map((r) => (
              <div className={r.grey === true ? `${s.factRow} ${s.factGrey}` : s.factRow} key={r.label}>
                <span className={s.factLabel}>{r.label}</span>
                <span className={s.factValue} data-tip={r.tip}>
                  {r.value}
                </span>
              </div>
            ))}
          </div>
        </div>
      ))}
    </div>
  )
}

/* ---- ① 跑着：绿 hero（大数左 / 步骤 + 倒计时右 / 凹槽条嵌底） ---- */

function ProgressHero({
  percent,
  step,
  stepId,
  sizeBytes,
  eta,
  done,
  onSettled,
  onDoubleClick,
}: {
  /** 事件给的**真实**百分比（不是显示值） */
  percent: number
  /** 给人看的中文步骤名 */
  step: string
  /** 稳定步骤 id（跨步衔接用：上一步的整步节奏是下一步的先验，见 hook 头注释） */
  stepId: string | null
  /** G-code 字节数 —— 跨运行学习按 MB 归一要用（见 hook 头注释） */
  sizeBytes: number | null
  eta: string | null
  /** 跑完没有 —— 置位后条子把最后几个点走完再交给结果态（见 `SETTLE_MS`） */
  done: boolean
  /** 条子真的走到 100 了（收尾窗口据此切结果态，不再用固定时长去猜） */
  onSettled: () => void
  /** 双击这一块（只有"翻过来看 100%"那一态才接 —— 用来翻回结果态） */
  onDoubleClick?: () => void
}) {
  /*
   * ★ 显示值由 rAF **命令式**直写 DOM（不经过 React）：
   *   - 每帧 setState 会被 React 调度器合并/延后 ⇒ 真机上数字与条子一跳一跳（作者录屏）；
   *   - 这里只在 rAF 里改 textContent 与 style.width 两个属性，零 diff、零重渲。
   * JSX 里**故意**留空内容与 0 宽：React 重渲（倒计时每秒 tick）后由 hook 的
   * 无依赖 effect 把当前值补写回去。
   */
  const { numRef, fillRef } = useSmoothPercent(percent, done, stepId, sizeBytes, onSettled)
  /*
   * 按一下弹一下（等待时解压用）+ 双击翻回结果 —— 见 `usePressFlash`。
   * **双击是自己判的**（不用系统 `dblclick`：那个跟系统"双击速度"走，连击会被吞）。
   */
  const press = usePressFlash<HTMLDivElement>(onDoubleClick)
  return (
    /*
     * 不给 role="status"：这一块每秒都在动（百分比 / 倒计时），朗读器会被念个不停。
     * 交互（2026-10-14 作者）：**单击 / 连击回弹**（解压用，纯观感）；
     * **双击**只在"翻过来看 100%"那一态接（用来翻回结果态），跑着时不接。
     */
    <div
      ref={press.ref}
      className={`${s.hero} ${s.heroSide}`}
      onPointerDown={press.onPointerDown}
      onPointerUp={press.onPointerUp}
      onPointerCancel={press.onPointerCancel}
      onPointerLeave={press.onPointerLeave}
      onClick={press.onClick}
      data-tip={onDoubleClick === undefined ? undefined : t('postproc.dbl.toResult')}
    >
      <span className={s.heroNum} ref={numRef} />
      <div className={s.heroMeta}>
        <span className={s.heroStep}>{step}</span>
        <span className={s.heroEta}>{done ? t('postproc.settling') : (eta ?? t('report.pt.computing'))}</span>
      </div>
      {/* 进度条是定稿皮（pb1「凹槽条」：绿底上凿出来的一道槽），不是普通白条 */}
      <div className={`${s.heroBar} ${s.heroBarGroove}`}>
        <span className={s.heroBarFill} ref={fillRef} style={{ width: '0%' }} />
      </div>
    </div>
  )
}

/* ---- ② 那一问：提示卡（橙色 = 拦一下 / 绿色 = 挑个跑法），走共用件 `NoticeHero` ---- */

/**
 * 「1 分 52 秒后自动终止」——没人答就自动按"不跑"收场。
 *
 * 作者 2026-10-17：「文案里面出现自动停止的倒计时」。后端给的是**绝对时刻**
 * （`question.deadlineUnixMs`），所以补推一次也不会从头数。
 * 每秒重算一次靠上面那条 `running` 的 interval（`setTick`）——这一屏跑着的时候本来就每秒重渲。
 */
function countdownText(deadlineUnixMs: number | undefined): string | null {
  /* 老一侧（没这个字段）/ 预览那一档（0）= 不摆倒计时，不许摆出个 `NaN 秒` */
  if (deadlineUnixMs === undefined || !Number.isFinite(deadlineUnixMs) || deadlineUnixMs <= 0) {
    return null
  }
  const left = deadlineUnixMs - Date.now()
  if (!Number.isFinite(left)) return null
  if (left <= 0) return t('postproc.autoStop.now')
  const sec = Math.ceil(left / 1000)
  if (sec < 60) return t('postproc.autoStop.sec', { n: sec })
  const m = Math.floor(sec / 60)
  return t('postproc.autoStop.minSec', { m, s: sec - m * 60 })
}

/**
 * 校准那趟的**那一句结论**（`print` / `direct` 两种跑法各一句）。
 *
 * ★ 与 Rust 侧 `hook::calib_done_line` 读的是**同一组键**（`messages.toml` 的
 * `hook.calib_done_print` / `hook.calib_done_direct`）—— 报告页那一侧也读它，
 * 于是界面与报告不会各说各的。这里这份是它的前端镜像：那一行住在标题右边
 * （`HeadNote`），要的是"立刻能画"的短句，不再回一趟后端。
 *
 * ★★ 两边**必须逐字一致**；改文案时 `messages.toml` 与这里一起改。
 */
function calibDoneLine(choice: 'print' | 'direct'): string {
  return t(choice === 'direct' ? 'postproc.calibDone.direct' : 'postproc.calibDone.print')
}

/* ---- ③ 成功：四格指标条（笔偏移 X/Y/Z + 涂胶速度） ---- */

/**
 * 四格齐（三轴偏移 + 涂胶速度）才摆 —— 缺格的时候这条空着比缺一角好。
 *
 * ★★ 第一道闸是 `res == null`，**不是** `res !== undefined`（2026-10-17 实测踩到）：
 *   类型上这一格写的是 `PostProcessResult | undefined`，但**线上真的会出现 `null`**
 *   （后端 `Option` 序列化出来就是 `null`，不存在的格一律 `null` 而不是省略键）。
 *   `null !== undefined` 为真 ⇒ 往下读 `res.penX` 当场抛
 *   `TypeError: Cannot read properties of null (reading 'penX')`，
 *   那一屏整块白掉（React 没有边界兜它）。
 *
 *   `== null` 同时盖住 `null` 与 `undefined`，正好是这里要的两种"没有读数"。
 */
function metricsReady(
  res: PostProcessResult | null | undefined,
): res is Required<Pick<PostProcessResult, 'penX' | 'penY' | 'penZ' | 'glueSpeed'>> {
  return (
    res != null &&
    typeof res.penX === 'number' &&
    typeof res.penY === 'number' &&
    typeof res.penZ === 'number' &&
    typeof res.glueSpeed === 'number'
  )
}

function MetricsStrip({
  res,
  debug,
  onDoubleTap,
  onLongPress,
}: {
  res: Required<Pick<PostProcessResult, 'penX' | 'penY' | 'penZ' | 'glueSpeed'>>
  /** 调试那一趟**不涂胶**：涂胶速度那格是预设值，摆出来等于编 ⇒ 「—」 */
  debug?: boolean
  /** 双击这一条：翻回 100% 那个 hero（"看一眼刚才走过去的那根条"） */
  onDoubleTap: () => void
  /**
   * 长按满格（2026-12-26）：按住满阈值后播「压深 + 底边进度线」，填满并定格一下再回调。
   * 不给就不接长按（也不挂那层动效）—— 预览 / 回放 / 老钩子没有预设落点时不接。
   */
  onLongPress?: () => void
}) {
  const cells: Array<[string, string, boolean?]> = [
    [t('report.glue.offsetX'), mm2(res.penX)],
    [t('report.glue.offsetY'), mm2(res.penY)],
    [t('report.glue.offsetZ'), mm2(res.penZ)],
    [t('report.glue.speed'), debug === true ? '—' : speedText(res.glueSpeed), true],
  ]
  /* 按一下弹一下（等结果时也能解压）+ 双击翻回 hero + 长按打开预设参数 —— 见 `usePressFlash` */
  const press = usePressFlash<HTMLDivElement>(
    onDoubleTap,
    onLongPress === undefined
      ? undefined
      : {
          thresholdMs: LONG_PRESS_MS,
          fillMs: LONG_PRESS_FILL_MS,
          confirmMs: LONG_PRESS_CONFIRM_MS,
          slopPx: LONG_PRESS_SLOP,
          onComplete: onLongPress,
        },
  )
  const tip =
    onLongPress === undefined
      ? t('postproc.dbl.toProgress')
      : `${t('postproc.dbl.toProgress')} · ${t('postproc.longpress.edit')}`
  return (
    /*
     * ⚠️ 这里**只有按压这一个 animation**：淡入（`.leadIn`）/弹上来（`.popIn`）由调用处外面包的那一层负责 ——
     * 同一个元素上挂两个 `animation` 会互相覆盖（`animation` 是同一个属性），
     * 四格当初就是这么"点了没效果"的（见 CSS 里 `.press` 那条说明）。
     *
     * 长按那层（`.stripShade` / `.stripLine`）不是 CSS animation —— 它读元素上的 `--lp`
     * 变量（JS 逐帧直写），所以跟按压的 WAAPI 不抢同一个属性。
     */
    <div
      ref={press.ref}
      className={`${s.strip} ${s.stripFinal}`}
      role="status"
      onPointerDown={press.onPointerDown}
      onPointerUp={press.onPointerUp}
      onPointerCancel={press.onPointerCancel}
      onPointerLeave={press.onPointerLeave}
      onPointerMove={press.onPointerMove}
      onClick={press.onClick}
      data-tip={tip}
    >
      <span className={s.stripShade} aria-hidden="true" />
      <span className={s.stripLine} aria-hidden="true" />
      {cells.map(([label, value, hot]) => (
        <span className={s.stripCell} key={label}>
          <span className={s.stripLabel}>{label}</span>
          <span className={hot === true ? `${s.stripValue} ${s.stripHot}` : s.stripValue}>{value}</span>
        </span>
      ))}
    </div>
  )
}

/* ---- ④⑤ 结果 hero（已停止 / 失败 —— 与 ①② 同一套骨架：图标 + 文案） ---- */

/** 圈里那个记号：已停止 = 圆角方块（**画成 SVG** —— 文字符号在圈里对不齐） */
function SquareMark() {
  return (
    <svg viewBox="0 0 20 20" aria-hidden="true">
      <rect x="5.6" y="5.6" width="8.8" height="8.8" rx="1.8" fill="currentcolor" />
    </svg>
  )
}

/**
 * 四角星（「这是校准件 · 选怎么跑」那一枚记号）。
 *
 * 为什么不写 `✦` 文本：字体里的星号自带基线偏移，`align-items: center` 居中的是
 * **行盒**而不是字形，作者看到的那颗星"略微偏低"。SVG 用几何坐标画，正中心就是正中心。
 *
 * 形状 = 四条内凹的边（每边一个控制点拉向圆心），比正菱形更像"闪光"，与 `✦` 同一种感觉。
 */
/**
 * 这一屏**能翻到哪几页**。每一页说的是"上面那张 hero 是什么 + 下面那一格摆什么"：
 *
 * - `facts`：上面是这一趟的结果 hero（四格读数 / 红卡），下面是两栏事实
 *   （机型与切片基础 / 擦料与胶水消耗）—— 跑着、普通成功都只有这一页
 * - `note` ：说明页。挪塔那一问是"要不要挪"的问句；**碰撞失败是陈述句**（见 `CollisionNote`）
 * - `fail` ：红卡 + 两栏事实（碰撞失败那一屏的默认页）
 * - `warn` ：警告页。**上面换成警告卡**（`NoticeHero`，热床预涂胶 / 内核警告），
 *   下面仍是那两栏事实 —— 作者 2026-11-08：「出错的就显示在 HERO 里面……
 *   下面的那些内容不用变，变的是上面的 hero 那一个卡片」
 */
type FixedPageTab =
  | 'note'
  | 'materialNote'
  | 'supportNote'
  | 'towerStyleNote'
  | 'calibOld'
  | 'fail'
  | 'facts'
  | 'warn'
type PageTab = FixedPageTab | `question-${number}`

/** 结果页里回看某一次提问：`question-0` / `question-1` … 对应本次运行第几问 */
function questionIndexFromTab(tab: PageTab): number | null {
  const m = /^question-(\d+)$/.exec(tab)
  return m === null ? null : Number(m[1])
}

/** 同一问在事件重放 / 快照补推里可能来两次 —— 用「种类 + 截止时刻 + 正文」认同一问 */
function questionKeyOf(q: PostProcessQuestion): string {
  return `${q.questionKind}|${q.deadlineUnixMs ?? 0}|${q.text}`
}

interface AskedQuestionRecord {
  question: PostProcessQuestion
  answerId?: string
  answerLabel?: string
}

/**
 * 每一页在**左下角那颗钮**上怎么写（钮上写的是**点它会去哪一页**）。
 *
 * ★ `aria` / `data-tip` 说全"切到哪儿"—— 钮面只有一个词，光念那个词听不出会发生什么。
 *   四档共用一张表，才不会一屏一个说法。
 */
const DEFAULT_TOWER_VALUES: Record<string, string> = {
  'wiping.tower_style': 'cross',
  'wiping.tower_cross_random_start': 'false',
  'wiping.tower_wipe_enabled': 'true',
  'wiping.tower_speed_ramp': 'true',
}

const TAB_META: Record<
  FixedPageTab,
  { label: StringKey; toAria: StringKey; toTip: StringKey }
> = {
  /* 挪塔那一屏叫「信息」（那两栏是"数据"）；失败那一屏叫「返回」（那一页是"结论"） */
  facts: {
    label: 'postproc.relocate.facts',
    toAria: 'postproc.relocate.toFacts',
    toTip: 'postproc.relocate.toFactsTitle',
  },
  note: {
    label: 'postproc.relocate.note',
    toAria: 'postproc.relocate.toNote',
    toTip: 'postproc.relocate.toNoteTitle',
  },
  materialNote: {
    label: 'postproc.material.tab1',
    toAria: 'postproc.material.tab1Aria',
    toTip: 'postproc.material.tab1Aria',
  },
  supportNote: {
    label: 'postproc.support.tab1',
    toAria: 'postproc.support.tab1Aria',
    toTip: 'postproc.support.tab1Aria',
  },
  towerStyleNote: {
    label: 'postproc.tower.tabLabel',
    toAria: 'postproc.tower.tabAria',
    toTip: 'postproc.tower.tabAria',
  },
  /* 校准件较旧那一屏：默认信息，点这颗钮翻到「说明」看纯文字 */
  calibOld: {
    label: 'postproc.relocate.note',
    toAria: 'postproc.calibOld.toNote',
    toTip: 'postproc.calibOld.toNote',
  },
  /* 失败那屏的默认页 = 那两栏事实（红卡不参与翻页）⇒ 词与 `facts` 同一套 */
  fail: {
    label: 'postproc.relocate.facts',
    toAria: 'postproc.relocate.toFacts',
    toTip: 'postproc.relocate.toFactsTitle',
  },
  /* 警告页：钮上写「警告」（点它去看这一趟的警告） */
  warn: {
    label: 'postproc.warn.tab',
    toAria: 'postproc.warn.toTab',
    toTip: 'postproc.warn.toTabTitle',
  },
}

function SparkMark() {
  return (
    <svg viewBox="0 0 20 20" aria-hidden="true">
      <path
        d="M10 2.2 C10.7 6.4 13.6 9.3 17.8 10 C13.6 10.7 10.7 13.6 10 17.8 C9.3 13.6 6.4 10.7 2.2 10 C6.4 9.3 9.3 6.4 10 2.2 Z"
        fill="currentcolor"
      />
    </svg>
  )
}

/**
 * 已停止（§4 定稿 = sm4「柔和内影」）：**同一张气泡卡**，只换面 / 线 / 影，
 * 图标**进板**（板是 [圈 + 文案列] 的一行）。
 *
 * 失败（§5 定稿 = `.failWarn`）：照「机型不匹配」那一张红卡 —— 图标在板外、
 * 文案直接落在红卡上；那枚叹号是 24px 粗体**文字**（与机型不匹配那一枚逐字一样）。
 */
/**
 * **碰撞失败那一页的说明**（2026-11-04）—— 陈述句，不是问句。
 *
 * 作者原话：「它不是这种疑问句了，不是这种问句，而是说这次发生碰撞，然后要去设置里面
 * 开自动塔位置，可以帮你去改位置啊」。
 *
 * ★ 与「每次提问」那一屏的 `RelocateNote`（问"要不要挪"）**语气上分开**：
 *   那屏是**还没决定**，这屏是**已经失败了**。所以这里是三句陈述：
 *   撞了什么 → 现在怎么办 → 不想每次自己挪就这么设。
 *
 * `relocated`：这一趟其实挪过塔（`Auto` 档挪了但复检仍撞）—— 那时"回切片器把模型挪开"
 * 这一句要换成"塔已经挪到 X/Y 了，但还是撞"，别让人以为它没动。
 */
function CollisionNote({
  relocated,
  conflictCount,
  towerAt,
  onGoSettings,
}: {
  relocated: boolean
  /** 这一趟撞出来的冲突点数；`null` = 没带几何（不摆那一行） */
  conflictCount: number | null
  /** 塔的位置（mm）；`null` = 没带几何（不摆那一行） */
  towerAt: [number, number] | null
  /**
   * 「去设置」这一下：跳设置页 + 滚到开关 + **把本屏收进右上角胶囊**
   * （三件由外壳那一层合成，见主件里的 `goTowerSettings`）。不给就不摆那颗钮。
   */
  onGoSettings?: () => void
}) {
  const tr = useT()
  /*
   * 与「已自动挪塔」那一页**同一套版式**：题目 + 一张表 + 两句话。
   * 纯文字那版只有三行，框里空一大块（作者：「这一个不好看」）。
   */
  const rows: FactRow[] = []
  if (conflictCount !== null) {
    rows.push({
      label: tr('postproc.collision.conflictLabel'),
      value: tr('postproc.collision.conflictValue', { n: String(conflictCount) }),
    })
  }
  if (towerAt !== null) {
    rows.push({
      label: tr('postproc.collision.towerLabel'),
      value: `(${towerAt[0].toFixed(1)}, ${towerAt[1].toFixed(1)})`,
    })
  }
  return (
    <div className={s.collisionNote}>
      {rows.length > 0 ? (
        <FactsGroups
          groups={[
            {
              title: tr(relocated ? 'postproc.collision.triedTitle' : 'postproc.collision.title'),
              rows,
            },
          ]}
          single
        />
      ) : (
        <p className={s.collisionNoteLead}>
          {tr(relocated ? 'postproc.collision.triedTitle' : 'postproc.collision.title')}
        </p>
      )}
      <p className={s.collisionNoteBody}>
        {tr(relocated ? 'postproc.collision.triedBody' : 'postproc.collision.body')}
      </p>
      <p className={s.collisionNoteBody}>
        {tr('postproc.collision.tip')}
        {onGoSettings !== undefined && (
          /* 说明页里的动作是**句尾一颗小链接**，不是页脚那种大胶囊（见 `.noteLink`） */
          <button type="button" className={s.noteLink} onClick={() => onGoSettings()}>
            {tr('postproc.collision.go')}
          </button>
        )}
      </p>
    </div>
  )
}

/**
 * **越界那一屏的「说明」页**（2026-11-19）。
 *
 * 上面那张俯视图与**报告页同源**（共用 `BoundaryPlate` → `CollisionMap`）：
 * 每块模型一条轮廓，凸出允许范围的那块标红，越界的块各一支箭头（中心 → 挪到位）。
 * 下面只留一句"怎么办" —— 方向已经由箭头表达，不再写 `Y-` 那种字。
 *
 * 判据（`isBoundaryFail`）已经保证 `pieces` 非空，所以这里不摆"没有几何"的空态。
 */
function BoundaryNote({
  boundary,
  machineType,
}: {
  boundary: ReportBoundary
  machineType: string | null
}) {
  const tr = useT()
  /* 与图上徽标**同一份排序**（`boundaryNumbering`）：1 号对 1 号，不会错位。
     没有位移的块不列 —— 内核只标真正越界那一笔，其余块不该有"移动 0 mm"那行。 */
  const items = boundaryNumbering(boundary.pieces ?? []).filter(
    ({ piece }) => moveDistanceMm(piece) > 0,
  )
  return (
    <div className={s.boundaryNote}>
      <BoundaryPlate
        boundary={boundary}
        machineType={machineType}
        height={156}
        /* 图在左，说明与图例在右（作者 2026-11-19：「可以放在右侧，左右分布」） */
        layout="row"
        numbered
        caption={
          <>
            <p className={s.collisionNoteBody}>{tr('postproc.boundary.body')}</p>
            {items.length > 0 && (
              <ul className={s.boundaryList}>
                {items.map(({ n, piece }) => (
                  <li key={n}>
                    {tr('postproc.boundary.item', {
                      n: String(n),
                      mm: moveDistanceMm(piece).toFixed(1),
                    })}
                  </li>
                ))}
              </ul>
            )}
          </>
        }
      />
    </div>
  )
}

/**
 * **成功且挪过塔**那一屏的说明页（2026-11-04）。
 *
 * 与 `CollisionNote` 的分工：
 *   · `CollisionNote` 说的是"**撞了**，这次没成"—— 只有失败那屏用；
 *   · 这里说的是"**挪了**，成这一次"—— 成功那屏用。
 *
 * ★ 上一版成功那屏也复用了 `CollisionNote`，于是成功的记录里写出"塔已经挪过，
 *   但挪完还是撞"（作者截图）。判据要按**这一屏是不是失败**分，不能只看"有没有挪过塔"。
 */
function RelocateDoneNote({
  record,
  ok,
  facts,
  compactedTopZ,
  onGoSettings,
}: {
  record: RelocationRecord | null
  /** 压缩塔事实（已自动挪塔那一趟）：给说明页补上塔顶高度与净空四格，与问句/失败屏一致 */
  facts?: CompactTowerCollisionFacts | null
  compactedTopZ?: number | null
  /**
   * 这一趟最后成没成。
   *
   * ★ 挪了塔**不等于**这一趟成了：自动挪塔之后复检仍有冲突时，钩子照样判失败
   *   （`W_COLLISION_RELOCATE_001`）。那时这一页若还写"无冲突，已继续处理"，
   *   就是在失败屏上撒谎 —— 标题与那句话都要换成失败那一版。
   */
  ok: boolean
  /** 「去设置」这一下：与碰撞说明页同一颗（句尾小链接），不给就不摆 */
  onGoSettings?: () => void
}) {
  const tr = useT()
  const to = record?.to ?? null
  /** 句尾那颗「去设置」：跳到「智能塔位置」那一行，与碰撞说明页同一个动作 */
  const goSettings =
    onGoSettings === undefined ? null : (
      <button type="button" className={s.noteLink} onClick={() => onGoSettings()}>
        {tr('postproc.collision.go')}
      </button>
    )
  if (record == null || to === null) {
    return (
      <div className={s.collisionNote}>
        <p className={s.collisionNoteLead}>{tr('postproc.relocate.doneTitle')}</p>
        <p className={s.collisionNoteBody}>{tr('postproc.relocate.doneBodyNoMove')}</p>
        <p className={s.collisionNoteBody}>
          {tr('postproc.relocate.doneTip')}
          {goSettings}
        </p>
      </div>
    )
  }
  /*
   * 挪塔这一页：**位置一行「旧 → 新」**（与上面那两幅俯视图上的箭头同一句话），
   * 再加上移动距离，共两行。单组跨两栏（`single`）—— 只占左半会让框里空一块。
   *
   * ★ 摊成"原位置 / 新位置 / 移动距离"三行会把槽撑过信息页（这一页不参与定高，
   *   见 `.relocatePage:nth-child(2)`）—— 那两句说明就会被挤进滚动区里看不见。
   */
  return (
    <div className={s.relocateDoneNote}>
      <div className={s.groupHead}>
        <span className={s.groupDot} aria-hidden="true" />
        <span className={s.groupTitle}>
          {tr(ok ? 'postproc.relocate.doneTitle' : 'postproc.collision.triedTitle')}
        </span>
        {facts != null && (
          <CompactTowerZ
            topZ={compactedTopZ ?? facts.compactedTopZ}
            originalZ={facts.modelMaxZ}
          />
        )}
      </div>
      <div className={s.relocateDoneRows}>
        <p className={`${s.relocateDoneRow} ${s.relocateDonePosRow}`} data-fail={!ok ? 'true' : undefined}>
          <span className={s.relocateDoneLabel}>{tr('postproc.relocate.posLabel')}</span>
          <b className={s.relocateDonePos}>
            ({record.from[0].toFixed(1)}, {record.from[1].toFixed(1)}) → ({to[0].toFixed(1)},{' '}
            {to[1].toFixed(1)})
          </b>
        </p>
        {/* 移动距离 / 塔高只在普通挪塔那一屏摆；无稀疏层压缩塔屏组头已有「压缩塔顶」，
            下方又有净空四格，内容够多，不再重复这一行 */}
        {facts === null && (
          <p className={s.relocateDoneRow}>
            <span className={s.relocateDoneLabel}>{tr('postproc.relocate.movedLabel')}</span>
            <b className={s.relocateDoneMoved}>{(record.movedMm ?? 0).toFixed(1)} mm</b>
            {record.towerHeightMm > 0 && (
              <>
                <span className={s.relocateDoneSep} aria-hidden="true" />
                <span className={s.relocateDoneLabel}>{tr('postproc.relocate.towerHeightLabel')}</span>
                <b className={s.relocateDoneMoved}>{record.towerHeightMm.toFixed(1)} mm</b>
              </>
            )}
          </p>
        )}
      </div>
      {record.afterConflictCount !== undefined && record.afterConflictCount !== null && (
        <p className={ok ? s.relocateDoneRecheck : `${s.relocateDoneRecheck} ${s.noteFail}`}>
          <UiIcon name={ok ? 'check' : 'close'} size={13} />
          <span>
            {tr(ok ? 'postproc.relocate.recheckPass' : 'postproc.relocate.recheckFail', {
              before: String(record.beforeConflictCount),
              after: String(record.afterConflictCount),
            })}
          </span>
        </p>
      )}
      {facts != null && <CompactClearance facts={facts} />}
      <p className={s.relocateDoneTip}>
        {tr('postproc.relocate.doneTip')}
        {goSettings}
      </p>
    </div>
  )
}

/**
 * **调试那一趟的「说明」页**（跑完读 `result.debug`，开跑前读 `facts.debug`）。
 *
 * 与信息页**同构的两组表**：左栏这一趟走过哪几个位置，右栏这一趟测的范围。
 * 每栏恒四行 ⇒ 翻到信息页时框高不变（信息页也是两组四行）。
 *
 * 高级模式（动作块由用户自己写）只报行数：那段代码住设置窗，不往这一页塞。
 */
function debugGroups(tr: Tr, plan: DebugPlan): FactGroup[] {
  const custom = plan.custom_gcode ?? ''
  if (custom.trim() !== '') {
    const n = custom.split('\n').filter((l) => l.trim() !== '').length
    return [
      {
        title: tr('postproc.facts.debugPlan'),
        rows: [
          {
            label: tr('report.debug.actions'),
            value: tr('postproc.facts.debugPlanCustom', { n: String(n) }),
          },
        ],
      },
    ]
  }
  /* 等待位没填就跟随驻点 —— 与内核 `action_block` 同一条规矩（`?? wait_x`） */
  const mountFrom = plan.mount_wait_x ?? plan.wait_x
  const unmountFrom = plan.unmount_wait_x ?? plan.wait_x
  const no = tr('postproc.debug.no')
  const yesNo = (on: boolean) => (on ? tr('postproc.debug.yes') : no)
  return [
    {
      title: tr('postproc.facts.debugPlan'),
      rows: [
        {
          label: tr('report.debug.wait'),
          value: plan.move_y ? `X${plan.wait_x} Y${plan.wait_y}` : `X${plan.wait_x}`,
        },
        /* 只测一段的那一趟也留着另外那一行：写「否」，高度不跟着这一趟少一行 */
        { label: tr('report.debug.mount'), value: plan.test_mount ? `${mountFrom} → ${plan.mount_x}` : no },
        {
          label: tr('report.debug.unmount'),
          value: plan.test_unmount ? `${unmountFrom} → ${plan.unmount_x}` : no,
        },
        { label: tr('report.debug.speed'), value: `${plan.speed} mm/min` },
      ],
    },
    {
      title: tr('postproc.debug.scopeTitle'),
      rows: [
        { label: tr('postproc.debug.testMount'), value: yesNo(plan.test_mount) },
        { label: tr('postproc.debug.testUnmount'), value: yesNo(plan.test_unmount) },
        { label: tr('postproc.debug.moveY'), value: yesNo(plan.move_y) },
        {
          label: tr('postproc.debug.repeat'),
          value: tr('postproc.debug.repeatValue', { n: String(Math.max(plan.repeat, 1)) }),
        },
      ],
    },
  ]
}

function ResultHero({
  cancelled,
  title,
  lines,
  onLongPress,
}: {
  cancelled: boolean
  title: string
  lines: string[]
  /** 长按满格 → 打开这一趟所用预设的「修改参数」（与成功四格 hero 同一套） */
  onLongPress?: () => void
}) {
  const press = usePressFlash<HTMLDivElement>(
    undefined,
    onLongPress === undefined
      ? undefined
      : {
          thresholdMs: LONG_PRESS_MS,
          fillMs: LONG_PRESS_FILL_MS,
          confirmMs: LONG_PRESS_CONFIRM_MS,
          slopPx: LONG_PRESS_SLOP,
          onComplete: onLongPress,
        },
  )
  const pressProps = {
    onPointerDown: press.onPointerDown,
    onPointerUp: press.onPointerUp,
    onPointerCancel: press.onPointerCancel,
    onPointerLeave: press.onPointerLeave,
    onPointerMove: press.onPointerMove,
    onClick: press.onClick,
  }
  const tip = onLongPress === undefined ? undefined : t('postproc.longpress.edit')
  const lpLayer =
    onLongPress === undefined ? null : (
      <>
        <span className={s.stripShade} aria-hidden="true" />
        <span className={s.stripLine} aria-hidden="true" />
      </>
    )
  const text = (
    <div className={s.resText}>
      <span className={s.resTitle}>{title}</span>
      {lines.map((l) => (
        <span className={s.resLine} key={l}>
          {l}
        </span>
      ))}
    </div>
  )
  const badge = cancelled ? (
    <span className={s.resBadge} aria-hidden="true">
      <SquareMark />
    </span>
  ) : (
    <span className={s.resBadge} aria-hidden="true">
      !
    </span>
  )

  if (cancelled) {
    /* 图标进板：板里是 [圈 + 文案列] 一行 */
    return (
      <div
        ref={press.ref}
        className={`${s.resHero} ${s.resStop} ${s.smBase} ${s.smSunk} ${s.resPress}`}
        role="status"
        data-tip={tip}
        {...pressProps}
      >
        {lpLayer}
        <div className={s.resCopy}>
          <span className={s.resGlyph}>{badge}</span>
          {text}
        </div>
      </div>
    )
  }
  return (
    <div
      ref={press.ref}
      className={`${s.resHero} ${s.resBad} ${s.failWarn} ${s.resPress}`}
      role="alert"
      data-tip={tip}
      {...pressProps}
    >
      {lpLayer}
      <span className={s.resGlyph}>{badge}</span>
      <div className={s.resCopy}>{text}</div>
    </div>
  )
}

/* ---- 主件 ---- */

export default function PostProcessModal({
  view,
  onOpenReport,
  onOpenSettings,
  onOpenCalib,
  onOpenPresetParams,
  onRegisterCollapse,
  onCollapseStart,
}: PostProcessModalProps) {
  const tr = useT()
  const { run, dismiss } = view
  const collapsingRef = useRef(false)
  /* 当前这一实例的层：scrim 在这里面；morph 外壳在 body portal 里 */
  const layerRef = useRef<HTMLDivElement>(null)
  /* 收起起手就交出遮罩，让底下还开着的页面框立刻拿回自己的幕 */
  const [scrimActive, setScrimActive] = useState(true)
  /*
   * **收起过程中要给"马上才挂上来"的页面框让幕**（2026-12-26，长按结果四格 → 预设的修改参数）：
   * 那种页面框是切页之后才挂载的，`hasPageModalOpen()` 在收起起手那一刻还量不到它。
   * 如果起手就让出遮罩：这 540ms 里后处理这屏没人画幕（它的 morph 幕又几帧就淡没了），
   * 底下先亮/发白半秒，等 morph 落位页面框才拿到幕「啪」地变深（作者录屏）。
   * 现在改成：起手先留住后处理的幕（满档 `--scrim`，不让 morph 淡掉），并订阅
   * modalSession —— 页面框一注册进来（下一两帧的事）立刻 `setScrimActive(false)` 交幕。
   * 两边幕同色同档，交接不闪；页面框迟迟不出现（这份预设找不到）就保持原收起渐出。
   */
  const handOverForPageModalRef = useRef(false)
  const modalSessionVersion = useSyncExternalStore(
    subscribeModalSession,
    getModalSessionVersion,
    getModalSessionVersion,
  )
  const pageModalOpen = hasPageModalOpen()
  useEffect(() => {
    if (!handOverForPageModalRef.current || !pageModalOpen) return
    handOverForPageModalRef.current = false
    setScrimActive(false)
  }, [pageModalOpen, modalSessionVersion])
  useEffect(() => {
    /* 收起交出去之后，下一次真展开要把幕拿回来；settle 后这一屏已卸载，state 自然归真 */
    if (!collapsingRef.current && run !== null && !view.dismissed) {
      handOverForPageModalRef.current = false
      setScrimActive(true)
    }
  }, [run, view.dismissed])
  /*
   * 「关闭」= 真的收场（2026-11-04）：模态框与右上角那枚停驻胶囊一起撤。
   * 回放 / 预览是手写的 view 字面量（没有这套状态机），那时退回原来的 `dismiss`。
   */
  /**
   * 收起过场：把已经挂在 body 的那套 frame/box 交给通用控制器。
   * 量不到胶囊 / 节点不在了就直落 —— 动画永远不许挡住关闭。
   *
   * `forPageModal`（2026-12-26）：这一收完马上要开一扇**页面框**（长按结果四格 → 预设的
   * 修改参数）。它此刻还没挂载 ⇒ `hasPageModalOpen()` 量不到它，所以起手先不让幕，
   * 等订阅看到它注册进 modalSession 再交（见上面 `handOverForPageModalRef`）。
   */
  const closeWithMorph = (target: CollapseTarget, fallback: () => void, forPageModal = false) => {
    /* 页签切换会和设置页折叠同一帧打到这儿；同一趟只允许起手一次 */
    if (collapsingRef.current) return
    collapsingRef.current = true
    /* 底下有页面框才让幕；单独收起仍由 morph 渐出，保持原来的自然感 */
    const pageBehind = hasPageModalOpen()
    /* 起手先留住幕、等页面框挂上来再交（页面框已在后面时直接交） */
    const holdForPageModal = forPageModal && !pageBehind
    handOverForPageModalRef.current = holdForPageModal
    if (pageBehind) setScrimActive(false)
    onCollapseStart?.()
    /*
     * ★ 起手就把业务状态推进 collapsing：胶囊立刻出现，morph 只负责画面。
     * 等 onDone 才写 dismiss/park 是旧口径 —— 结果事件若落在这 540ms 里，
     * 旧 ref 还以为屏在前台，胶囊就会被丢掉。
     */
    view.beginCollapse?.(target)
    /* 采集起点落在用户动作这一刻，不是等 runMorph 起手 */
    captureMark('collapse.click')
    const chip = getChipRect()
    /*
     * frame/box/cap 在 body portal 的 morph 外壳里；scrim 留在当前实例的 layer 里。
     * 两边不能混着找：frame 不在 layer 内，scrim 又不能全局 querySelector
     * （隐藏的页面框也会留下同名 testid，先前就是抓错幕导致收起没动画）。
     */
    const frame = document.querySelector<HTMLElement>('[data-testid="postprocess-morph-frame"]')
    const box = frame?.querySelector<HTMLElement>('[data-testid="postprocess-dialog"]') ?? null
    if (chip === null || frame === null || box === null) {
      collapsingRef.current = false
      handOverForPageModalRef.current = false
      forgetChip()
      if (view.settleCollapse !== undefined) view.settleCollapse()
      else fallback()
      return
    }
    const from = frame.getBoundingClientRect()
    const settleNow = () => {
      if (!collapsingRef.current) return
      collapsingRef.current = false
      handOverForPageModalRef.current = false
      forgetChip()
      if (view.settleCollapse !== undefined) view.settleCollapse()
      else fallback()
    }
    /* 底下已有页面框 / 马上要挂页面框：morph 期间幕保持 --scrim 满档，避免 0.42→0.6 的浓度跳变
       （也避免收起的 morph 把幕淡掉、底下先亮） */
    const keepScrim = pageBehind || holdForPageModal
    runMorph({
      frame,
      box,
      cardBg: frame.querySelector<HTMLElement>('[data-testid="postprocess-morph-bg"]'),
      /* 只在这里按实例取，避免抓到隐藏页面框的同名节点 */
      scrimBg: layerRef.current?.querySelector<HTMLElement>('[data-testid="postprocess-scrim-bg"]') ?? null,
      cap: frame.querySelector<HTMLElement>('[data-testid="postprocess-morph-cap"]'),
      from: { x: from.left, y: from.top, w: from.width, h: from.height },
      to: chip,
      dir: 'close',
      /* 底下有页面框时，让位前这一屏的幕也保持 --scrim 满档，避免 0.42→0.6 的浓度跳变 */
      scrimFloor: keepScrim ? 1 : 0,
      scrimColor: keepScrim ? 'var(--scrim)' : undefined,
      onDone: () => {
        collapsingRef.current = false
        handOverForPageModalRef.current = false
        forgetChip()
        if (view.settleCollapse !== undefined) view.settleCollapse()
        else fallback()
      },
    })
    /* 收起兜底：过场回调被节流 / 丢掉时也要落位成标题栏胶囊，不许卡在半路 */
    window.setTimeout(settleNow, 900)
  }

  /** 页脚「关闭」= 真收场：播完过场再撤胶囊 */
  const closeRaw = view.close ?? dismiss
  const finishForGood = () => closeWithMorph('closed', closeRaw)
  /**
   * 点空白 / Esc 收成标题栏胶囊。
   *
   * ★ 结果态不能用 `dismiss`：它不设 `quietUntil`，跑完那一趟再 dismiss 胶囊就不会出现
   * （框直接没了）。`park` 才是「停驻成一枚能再点开的胶囊、不过期」—— 正是这里要的。
   * 跑着那一趟没有 `park` 语义，退回 `dismiss`。
   */
  const backgroundRun: PostProcessCollapse = () => {
    /* 用户已点过选项、钩子还没来得及清 question 的这段进度屏也能收起后台；
       否则 canCollapsePostProcess 会把“有问句”判成还在等待，点击毫无反应 */
    if (!canCollapsePostProcess(run) && view.questionAnswered !== true) return
    const target: CollapseTarget = run !== null && run.finished !== null ? 'parked' : 'background'
    const fallback = run !== null && run.finished !== null ? (view.park ?? dismiss) : dismiss
    closeWithMorph(target, fallback)
  }
  /**
   * 收起并把这一屏让给**马上才挂上来的页面框**（2026-12-26：长按结果四格 → 预设的修改参数）。
   * 与 `backgroundRun` 的唯一差别：`forPageModal` —— 起手先留住满档的幕，等页面框注册进
   * modalSession 再交（避免 morph 把幕淡掉、底下先发白半秒，参数框的幕才突然变深）。
   * 返回是否真的起手了收起（收起起手被挡 / 不能收时，调用方别再去开页面框）。
   */
  const collapseForPageModal = (): boolean => {
    if (!canCollapsePostProcess(run)) return false
    const target: CollapseTarget = run !== null && run.finished !== null ? 'parked' : 'background'
    const fallback = run !== null && run.finished !== null ? (view.park ?? dismiss) : dismiss
    closeWithMorph(target, fallback, true)
    return true
  }
  /*
   * 统一收起入口：点空白 / Esc / 顶栏页签 / 设置页自动折叠都叫这一支。
   * ref 包一层是为了让 App 只注册一次，不会因每次渲染换函数。
   */
  const collapseRef = useRef(backgroundRun)
  collapseRef.current = backgroundRun
  useEffect(() => {
    onRegisterCollapse?.(() => collapseRef.current())
    return () => onRegisterCollapse?.(null)
  }, [onRegisterCollapse])
  /*
   * 「去设置」= 跳到「智能塔位置」那一行 **+ 把本屏停驻成后台胶囊**。
   *
   * 作者：「它就跳转过去，然后它就变成那种后台运行的效果……用户点了还可以继续
   * 展开恢复这个模态框」「等用户点了这个关闭的时候它才消失」。
   * ★ 顺序无关（两笔都是 React state），但两件必须一起发生：只跳不收，弹窗就会
   *   压在设置页上（2026-11-04 第二张截图）；只收不跳，落点就丢了。
   */
  const goTowerSettings = () => {
    if (onOpenSettings === undefined) return
    backgroundRun()
    onOpenSettings(SETTINGS_TARGET_TOWER)
  }
  /* 「去校准页」= 跳到校准页重新从云端取最新 3MF + 把本屏停驻成后台胶囊 */
  const goCalib = () => {
    if (onOpenCalib === undefined) return
    backgroundRun()
    onOpenCalib()
  }
  const [busy, setBusy] = useState(false)
  /*
   * **已经点过答复、钩子还没把问句收掉**（2026-10-18 作者：「点击把塔挪到不撞的位置之后
   * 出来问题了……这个时候应该显示原本的 hero 进度条那些，但是现在是按钮在一闪一闪的，
   * 还能一直点击，这不对」）。
   *
   * 病根：`answer_post_process` 是**投递即返回**（把答复写进那条回写线就 Ok 了），而钩子
   * 那边要等它自己接着跑完剩下的步骤、到 `Finished` 才把 `question` 清掉 —— 中间这十几秒
   * 问句一直挂着，于是问句那一屏（含按钮）也一直挂着；而 `busy` 在 IPC 回来的那一下就被
   * 清成 false ⇒ 按钮复活 ⇒ 再点一下又闪一下。
   *
   * 所以这里记的不只是 id，还有**这一问的身份**（kind + 截止毫秒）：问句换了人（钩子又问了
   * 第二问）、或者问句被收掉，effect 才松手；这期间问句那一屏整个让位给 hero。
   */
  const [answering, setAnswering] = useState<{
    kind: string
    /** 这一问的自动终止时刻（与问句上那一格同一个值；老钩子没有 ⇒ `undefined`） */
    deadline: number | undefined
    /** 点下去那一刻进度条停在的百分比（见下面 `shownPercent`） */
    from: number
  } | null>(null)
  const [err, setErr] = useState<string | null>(null)
  /* 「预计还需」每秒重算一次（这个表只在跑着的时候挂着） */
  const [, setTick] = useState(0)

  /*
   * ★★ 2026-10-19：**撤掉两处开发台钩子**（作者：「把预览全部取消吧」）。
   *
   * 以前这里有 `/dev/preview.tsx` 的 `useDevPreviewNonce(...)` 两个分支：
   *
   * | 撤掉的戳 | 以前演的是什么 | 现在怎么看到 |
   * | --- | --- | --- |
   * | `postprocess-answer-stale` | 那一问还挂着、钩子已经没了时点一下，红字落在标题右边 | **真跑就能遇到**：矩阵 `collision` 档不答、等它超时后再点，红字会真出现 —— 而且现在报错那一屏有「停止并关闭」（见 `questionUi.ts`） |
   * | `postprocess-backgrounded` | 跑着的时候点「后台运行」 | 真跑起来点那颗按钮 —— 真的会收走，标题栏那枚胶囊是真的 |
   *
   * 两处都是"界面本地动作"，`dismiss` 与 `setErr` 本身都是产品行为，**没动**；
   * 撤的只是"由开发台替你点"这两条入口。`devTrigger` 收到这两个 slug 时
   * 客户端还会把 slug 推给前端（`hook_ui` 那条 `tell_ui` 分支），但没有组件再接它 ——
   * 无害，且留着能说明"这一格曾经存在过"。
   */

  const finished = run?.finished ?? null
  const txnView = towerTxnViewOf({
    geo: run?.question?.geo ?? finished?.geo ?? null,
    towerTxn: finished?.towerTxn ?? null,
    noSparseTower: finished?.noSparseTower ?? null,
    relocation: finished?.relocation ?? null,
    collision: null,
  })
  const txnRecord = txnView?.record ?? null
  const txnCompactFacts =
    txnView?.compactFacts ?? run?.question?.compact?.collision ?? null
  const txnCompactRecord = txnView?.compactRecord ?? null
  const txnCandidate =
    txnView?.candidate ??
    run?.question?.compact?.candidate ??
    run?.question?.geo?.candidate ??
    null
  const txnCompactMoved =
    txnRecord?.compression === true &&
    txnRecord.relocation?.to != null &&
    txnCompactFacts != null
  const compactRelocatePair =
    txnCompactMoved && txnView !== null ? compactRelocatePairOf(txnView) : null
  const running = run !== null && finished === null
  const progressPercent =
    run?.progress == null ? 0 : percentOf(run.progress.step, run.progress.fractionInStep)

  /* 进度时间线：只在真实百分比/步骤变化时记点；每秒 tick 用最新时间算 ETA 与停滞时长。 */
  const paceRef = useRef<{
    runKey: number | null
    step: string | null
    stepStartedAt: number
    lastProgressAt: number | null
    points: ProgressPoint[]
  }>({ runKey: null, step: null, stepStartedAt: 0, lastProgressAt: null, points: [] })
  useEffect(() => {
    if (!running) return
    const now = Date.now()
    const step = run?.progress?.step ?? null
    const p = paceRef.current
    if (p.runKey !== view.sinceMs) {
      p.runKey = view.sinceMs
      p.step = step
      p.stepStartedAt = now
      p.lastProgressAt = now
      p.points = recordProgressPoint([], now, progressPercent)
      return
    }
    if (p.step !== step) {
      p.step = step
      p.stepStartedAt = now
      /* 换步本身就是一次真实进展（哪怕边界处百分比相同，例如 54→54） */
      p.lastProgressAt = now
    }
    const last = p.points[p.points.length - 1]
    if (last === undefined || Math.abs(last.percent - progressPercent) > 1e-9) {
      p.points = recordProgressPoint(p.points, now, progressPercent)
      p.lastProgressAt = now
    }
  }, [running, progressPercent, run?.progress?.step, view.sinceMs])
  /**
   * 内核留下的警告（这一趟跑完才有）。
   *
   * ★ 它们住在**上面那张 hero 卡**（共用件 `NoticeHero`）里，不在框身里另起一块 ——
   *   作者 2026-11-08：「出错的就显示在 HERO 里面……这样就不用说上面也显示错误、
   *   下面也显示错误」，框也不会被那一块撑高。
   * ★ 可能有好几条（一条一个段落），也可能一条都没有；`?? []` 兜老一侧不带这个字段。
   */
  const warnings = finished?.warnings ?? []
  /**
   * **这一趟开着热床预涂胶**：产物里插了涂胶块，打印时那支笔真的会在板面上走一圈。
   *
   * 它和内核警告走**同一张 hero 卡**（`NoticeHero` 警告页）：都是"开打之前要你看一眼"
   * 的事 —— 这一屏一换 hero、下面那两栏事实不动，框也不会被撑高。
   * 只认**成功**那一趟：失败 / 已停止时没有要开始的打印，提它等于喊狼来了。
   */
  const glueCaution = finished?.ok === true && finished.result?.bedGlue === true
  /*
   * ★★ 正在等用户作答（2026-10-17）。**要不要问，看的是"问句还在不在"**：
   * 钩子那边推完问句就在原地等，直到有人答 / 按停止 / 超时 —— 这一整段时间界面上
   * 都必须是"等你回答"那一屏，不能还挂着"准备中 6%"（作者真机看到的就是那个，
   * 然后两分钟后被静默终止）。
   */
  const asking = running && run.question !== null
  /*
   * 问句那一屏只在"还没答"的时候摆。答完到钩子收掉问句之间，这一屏让位给 hero
   * （不然按钮会一直立在那儿给人点 —— 见上面 `answering` 那段）。
   */
  /**
   * 摆不摆问句屏 / 要不要给逃生按钮 —— 判据住在 `questionUi.ts`（纯函数）。
   *
   * ★ 2026-10-19：**报错时问句屏要回来**。以前 `err` 一出就把按钮收走，
   * 于是"答晚了一步"变成死局（既没按钮也关不掉框）—— 作者真机踩到的就是这个。
   */
  const { showAsk, offerStopAndClose } = questionUiState({
    running,
    asking,
    answering: answering !== null,
    err,
  })

  useEffect(() => {
    if (answering === null) return
    const q = run?.question ?? null
    const same =
      q !== null &&
      q.questionKind === answering.kind &&
      q.deadlineUnixMs === answering.deadline
    /* 问句换了人 / 已经收掉 ⇒ 松手。
       ★ 报错**不再**松手（2026-10-19）：一松手按钮就闪回来、而那一答其实没成功，
       人接着点接着错。留着 `answering` 让「停止并关闭」这条逃生通道明确
       —— 见 `questionUi.ts` 那段。 */
    if (!same) {
      setAnswering(null)
      return
    }
    /* 兜底：那一问的自动终止是 120 秒，走完必然换屏；这里只是防"永远" */
    const t = window.setTimeout(() => setAnswering(null), 130_000)
    return () => window.clearTimeout(t)
  }, [answering, run?.question])
  /*
   * 收尾窗口：跑完那一刻**先让条子把最后几个点走完**（95% → 100%），再切结果态。
   * 作者 2026-10-14：「最后 95% 的时候就直接结束消失了，出现了结果页面」—— 太突兀。
   * 同日晚又定了一条：「我希望他处理快，但是动画慢，起码要 3 秒」——
   * **处理（内核）多快就多快，这一屏的演示不许一闪而过**。落地成四条：
   *   ① 条子由 `useSmoothPercent` 自己报告"我走到 100 了"（`onSettled`）——
   *      不再用固定 420ms 去猜（小文件里条子可能还差半条街，猜出来就是"突然完成"）；
   *   ② 从**窗口打开**算起，整段至少 `MIN_SHOW_MS`；
   *   ③ 到 100 之后再停留 `SETTLE_MS` —— 让人看清那个 100%；
   *   ④ 失败 / 停止**不适用**（那种时候该尽快把结果给人看，别拿动画拖人）；
   *   ⑤ 兜底 `SETTLE_MAX_MS`：条子万一没报上来，到点也得切（不许卡在这一屏）。
   */
  const [barDone, setBarDone] = useState(false)
  /** 收尾窗口到点（条子走完 + 展示下限满足）⇒ **开始淡出**（见下面那条 effect） */
  const [settled, setSettled] = useState(false)
  /** 淡出完 ⇒ **真换**结果态（作者「没有渐隐渐现」那一条：不再"啪"地一下换） */
  const [swapped, setSwapped] = useState(false)
  /** 结果态里双击四格 ⇒ 翻回 100% 的 hero（"看一眼刚才那根条"）；hero 上双击再翻回来 */
  const [peek, setPeek] = useState(false)
  /**
   * 刚从"翻过来看 100%"翻回结果 —— 那一下的结果块要**弹上来**（作者：
   * 「我双击切换的时候，那个新的应该也弹上来的感觉」）。收尾那一路仍是纯淡入（`.leadIn`）。
   */
  const [flipBack, setFlipBack] = useState(false)
  /*
   * 这两格标量是下面那条 effect 的依赖 —— **不许直接把 `finished` 对象写进依赖**：
   * 「预估打印时间」是后补的，补进来时 `usePostProcessRun` 会把同一个结论换成新对象，
   * 拿对象当键就会把它当成"结果变了"（2026-10-18 作者：「最后这个还会闪一下」）。
   */
  const finishedNull = finished === null
  const finishedOk = finished !== null && finished.ok
  /*
   * 终态一到就把过期答复的报错与「正在答」清掉：
   * 答晚了半步时 `act` 会把「这一趟已经结束了」落到标题右边，而钩子其实已经跑完 ——
   * 那句红字不该留在结果屏上（也不该挡着收尾）。
   */
  useEffect(() => {
    if (finishedNull) return
    setErr(null)
    setAnswering(null)
  }, [finishedNull])
  useEffect(() => {
    if (finishedNull) {
      setBarDone(false)
      setSettled(false)
      setSwapped(false)
      setPeek(false)
      setFlipBack(false)
      return
    }
    if (!finishedOk) {
      const id = window.setTimeout(() => setSettled(true), SETTLE_MS)
      return () => window.clearTimeout(id)
    }
    if (!barDone) {
      const id = window.setTimeout(() => setSettled(true), SETTLE_MAX_MS)
      return () => window.clearTimeout(id)
    }
    /* `sinceMs` 缺省（老记录）时按"刚打开"算 —— 最坏也只是把下限走满，不会一闪而过 */
    const elapsed = Date.now() - (view.sinceMs ?? Date.now())
    const wait = Math.max(MIN_SHOW_MS - elapsed, 0) + SETTLE_MS
    const id = window.setTimeout(() => setSettled(true), wait)
    return () => window.clearTimeout(id)
  }, [finishedNull, finishedOk, barDone, view.sinceMs])

  /*
   * 渐隐渐现（作者：「感觉 100% 的时候消失得太突然了，没有渐隐渐现」）：
   * hero 先淡出 `LEAD_FADE_MS`（WAAPI，见下面那个 effect），走完才真换（结果块自己淡入）。
   * **失败 / 取消不走这套** —— 那种时候该尽快把结果给人看（作者："失败那些停止那些不用做"）。
   */
  useEffect(() => {
    if (!settled) {
      setSwapped(false)
      return
    }
    if (finished?.ok !== true) {
      setSwapped(true)
      return
    }
    const id = window.setTimeout(() => setSwapped(true), LEAD_FADE_MS)
    return () => window.clearTimeout(id)
  }, [settled, finished?.ok])
  /**
   * 顶上那一块现在该按"跑着"画：跑着 / 收尾窗口（含淡出中）/ "翻回来看 100%" 都要它，
   * 换完（`swapped`）且没翻过来才交给结果态。
   */
  const showProgress = running || peek || !swapped

  /*
   * 出场动画 —— **JS 驱动**（`element.animate()`），与 `usePressFlash` 同一个理由：
   * 作者真机上这套 CSS `animation` 一个都不播（拆帧量过：切换是"一帧内跳变"），
   * 而 `element.animate()` 是 JS 调用、不过 CSS 级联，那条全站降级规则管不到它。
   *   · hero：从"翻过来看 100%"翻上来时**弹上来**；收尾时**淡出**（然后 `swapped` 换成结果）。
   *   · 结果块：收尾切过来**淡入**；从"翻过来看"翻回来时**弹上来**。
   */
  const heroBoxRef = useRef<HTMLDivElement>(null)
  const leadBoxRef = useRef<HTMLDivElement>(null)
  /** 收尾成功那一瞬：hero 正在渐隐（失败 / 取消不渐隐 —— 那种时候该尽快把结果给人看） */
  const fadingOut = settled && !swapped && finished?.ok === true
  useEffect(() => {
    const el = heroBoxRef.current
    if (el === null || typeof el.animate !== 'function') return
    /*
     * ★ 先把上一轮留下的动画清掉 —— 尤其"收尾淡出"那个 `fill: 'forwards'`：
     * 它把这一层按在 opacity 0 上，翻面回来复用时就成了"这一块是空的"
     * （作者 2026-10-15 的截图）。清掉 = 回到元素自身样式，再按本轮状态重新起。
     */
    el.getAnimations().forEach((a) => a.cancel())
    if (!showProgress) return
    if (fadingOut) {
      el.animate([{ opacity: 1 }, { opacity: 0 }], {
        duration: LEAD_FADE_MS,
        easing: 'ease',
        fill: 'forwards',
      })
      return
    }
    if (peek) el.animate(POP_KEYS, { duration: 240, easing: 'ease-out' })
  }, [showProgress, fadingOut, peek])
  useEffect(() => {
    const el = leadBoxRef.current
    if (el === null || typeof el.animate !== 'function') return
    el.getAnimations().forEach((a) => a.cancel())
    if (flipBack) {
      el.animate(POP_KEYS, { duration: 240, easing: 'ease-out' })
      return
    }
    const fade = el.animate(FADE_KEYS, { duration: 220, easing: 'ease' })
    /* 安全阀：万一这动画没跑完（真机上见过"停在起始帧"那类），到点强制回到自身样式（= 可见） */
    window.setTimeout(() => {
      if (fade.playState !== 'finished') fade.cancel()
    }, 400)
    /*
     * ★★ **不许把 `finished` 整个对象写进依赖**（2026-10-18 作者：「最后这个还会闪一下，
     * 不是这个碰撞的问题，没碰撞他也会闪一下」）。
     *
     * 「预估打印时间」是**后补的**：钩子跑完先给一份结论（那一格空着），常驻进程算完再推
     * `postprocess-print-time`，`usePostProcessRun` 那里会 `{...prev.finished, result:{...}}`
     * —— **同一个结论换了个新对象**。依赖写 `finished` 就会当成"结果变了"重跑这条 effect：
     * 先把正在跑的淡入 `cancel()` 掉，再从 0 重新淡入一遍 ⇒ 屏上就是那一下闪。
     * 真正该重播的时机只有两个：`showProgress` 翻过来（`swapped`）与翻面回来（`flipBack`）。
     */
  }, [showProgress, flipBack])

  /**
   * 翻面（**轮播感**）——作者 2026-10-15：「切换的时候上一个往上消失，下一个从下弹出来；
   * 现在感觉消失的没有只有出现的」。所以旧的**先往上滑出去**（WAAPI 200ms），滑完才真翻；
   * 新块由上面那两个 effect 从下弹进来。**不许"先切再弹"**——那样旧的就是瞬间消失。
   * 快速连击：`cancel()` 会打断上一轮滑出，直接翻（干净利落，不排队）。
   */
  /**
   * 翻面（**轮播感**，作者 2026-10-15：「上一个往上消失，下一个从下弹出来」+
   * 同日第二轮：「速度有点慢，我点击快的时候他也要快，要很流畅的翻页的感觉」）：
   *   · **旧块先往上滑出去**（WAAPI 130ms），滑完才真翻；新块由上面那两个 effect 从下弹进来。
   *   · **快速连击**：上一轮还在滑出就直接翻（不等那 130ms）—— 点得快它也要快，不许排队。
   *   · `gen`（轮次号）：被打断的旧轮次回来后一律忽略，免得"旧轮次的收尾"把新一轮顶掉。
   */
  const flipGenRef = useRef(0)
  const flipBusyRef = useRef(false)
  const startFlip = (to: 'hero' | 'result') => {
    const gen = flipGenRef.current + 1
    flipGenRef.current = gen
    const apply = () => {
      if (flipGenRef.current !== gen) return /* 过期轮次：忽略 */
      flipBusyRef.current = false
      if (to === 'hero') {
        setPeek(true)
      } else {
        setPeek(false)
        setFlipBack(true)
      }
    }
    /* 旧块：翻到 hero 时它是结果块；翻回结果时它是 hero 那一层 */
    const el = to === 'hero' ? leadBoxRef.current : heroBoxRef.current
    /* 快连击（上一轮还在滑出）或没有可动的元素 ⇒ **立刻翻**，不等 */
    if (flipBusyRef.current || el === null || typeof el.animate !== 'function') {
      if (el !== null && typeof el.animate === 'function') {
        el.getAnimations().forEach((a) => a.cancel())
      }
      apply()
      return
    }
    flipBusyRef.current = true
    el.getAnimations().forEach((a) => a.cancel())
    const out = el.animate(
      [
        { transform: 'translateY(0)', opacity: 1 },
        { transform: 'translateY(-20px)', opacity: 0 },
      ],
      /* fill: forwards —— 滑完**停在**"透明+上移"上，等 `apply` 把这一整块卸掉；
         不加的话动画一结束元素会瞬间回闪到原样（那一下就是"乱"的一半） */
      { duration: 130, easing: 'ease-in', fill: 'forwards' },
    )
    const done = () => {
      flipBusyRef.current = false
      apply()
    }
    out.finished.then(done).catch(done)
    /* 安全阀：动画万一没跑完也照翻，不许卡在旧块上 */
    window.setTimeout(done, 260)
  }

  /**
   * 这一屏是**开发台演出来的**（不是真钩子跑出来的）。
   *
   * 浏览器预览里那几颗真业务按钮照常摆：`mock.ts` 有一条内存事件总线，答复 / 停止
   * 会把这一趟真的往下推（进度 → 结论）。标题旁边与左下角标「预览」只说明这是演出来的
   * 那一趟，不代表按钮是死的。
   */
  const preview = run?.preview === true
  /* 回放（2026-10-27）：界面拿报告页那份归档造出来的"当时那一趟"。
     与预览同一套禁真业务的口径，只是文案说"回放"，不说"预览" */
  const replay = run?.replay === true

  useEffect(() => {
    if (!running) return
    const id = window.setInterval(() => setTick((n) => n + 1), 1000)
    return () => window.clearInterval(id)
  }, [running])

  /*
   * **这一块能翻到哪几页** —— 一页 = 上面那张 hero + 下面这一格的内容。
   *
   *   `facts` = 这一趟的结果 hero（四格读数 / 红卡）+ 两栏事实
   *   `note`  = 挪塔说明 / 碰撞说明（说什么、为什么、下一步怎么办）
   *   `fail`  = 「处理失败」那张红卡 + 两栏事实（碰撞失败那一屏的默认页）
   *   `warn`  = **警告卡** + 两栏事实（在有内核警告或开了热床预涂胶的结果屏有）
   *
   * 页表按顺序轮转，**只挂当前页**（`.relocateSlot`），页数可增，不叠页、不叠字。
   * 左下角那颗小钮切（共用件 `PageToggle`，挂在页脚那块 `footLead` 上）。
   *
   * ★ 2026-11-04 作者：「我点击这个信息，又切换回原本的那一个，然后点击了说明就切换成
   *   这一个碰撞的」—— **碰撞失败那几屏也归这套翻页管**，不再只在"有问句"时才有那颗钮。
   * ★ 2026-11-08 作者：「出错的就显示在 HERO 里面……下面的那些内容不用变，
   *   变的是上面的 hero 那一个卡片」—— 警告页就是这么一页：**下面还是那两栏事实**。
   *
   * **默认落在"信息"那一页**（2026-11-04 作者：「默认显示信息呀，不要默认显示说明」）：
   * 初值曾是 `'note'`（挪塔那一问的合理默认），但它同时让失败 / 成功那两屏一进来就停在
   * 说明页 ⇒ 现在统一以"信息"开场，`warn` 由下面那条 effect 在有话要说时顶上来。
   */
  const [pageTab, setPageTab] = useState<PageTab>('facts')
  /*
   * 点位测试那两屏（开跑前确认 / 跑完结果）下方摆哪一页：`true` = 信息，`false` = 说明
   * （调试动作 / 测试范围）。
   *
   * ★ **默认信息**（作者 2026-11-18：「默认是显示这个信息的，也没必要折起来；点击下面的
   *   说明，它才变成这个说明」）—— 机型与切片那两栏一进来就在，说明页由左下角那颗钮翻。
   */
  const [debugFactsOpen, setDebugFactsOpen] = useState(true)
  const questionKind = run?.question?.questionKind
  const precisionQuestionKey =
    run?.question?.questionKind === 'v6-z-calibration'
      ? `${run.question.questionKind}|${run.question.deadlineUnixMs}`
      : ''
  const [precisionChoiceId, setPrecisionChoiceId] = useState<string | null>(null)
  useEffect(() => {
    if (precisionQuestionKey === '') {
      setPrecisionChoiceId(null)
      return
    }
    const list = run?.question?.choices ?? []
    setPrecisionChoiceId((cur) =>
      cur !== null && list.some((c) => c.id === cur)
        ? cur
        : (list.find((c) => c.accent)?.id ?? list[0]?.id ?? null),
    )
    // 只随问题本身重置；choices 在同一问内不变
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [precisionQuestionKey])
  useEffect(() => {
    /* 换一问（或这一问结束）就翻回"说明"那页（问句正文住那儿），
       点位测试那两屏同时回到"信息"页 —— 别把上一轮的翻页状态带过来 */
    setPageTab(questionKind === undefined ? 'note' : questionMatrixEntry(questionKind).livePage)
    setDebugFactsOpen(true)
  }, [questionKind])
  /*
   * **成功但有事要说 ⇒ 翻到警告页**：热床预涂胶、内核警告都是这一趟要紧的话，
   * 藏在钮后面等于没说。
   *
   * ★ 只认**成功**那一趟：失败 / 已停止的头等事是"没成"（红卡），这些话只挂在那几屏的
   *   第二页（见下面 `pages`）—— 默认页不许被它们顶掉。
   * ★ 依赖是**这几句本身**（拼成一个串），不是 `finished` 对象：「预估打印时间」是后补的，
   *   补进来时 `usePostProcessRun` 会换一个新对象（同一个结论）—— 拿对象当键就会平白
   *   重翻一次页，人刚点去看信息就被弹回警告页。
   * ★ 新一趟开跑（`finished` 变 null）⇒ 串变空 ⇒ 回到"信息"。
   */
  const noticeKey =
    finished?.ok === true
      ? [...(glueCaution ? ['glue'] : []), ...warnings].join('\u0000')
      : ''
  /* 校准件较旧：成功、命中历史/出厂旧档表、又没别的警告时，默认直接落在「说明」页 ——
   * 作者 2026-12-24：「默认显示这个说明」。依赖取 sha 字符串本身，理由同 noticeKey。 */
  const calibOldKey =
    finished?.ok === true &&
    finished.calibTableNotice != null &&
    !finished.calibTableNotice.isLatest
      ? finished.calibTableNotice.matchedSha256
      : ''
  /* X 校准结果的精度/布局说明住在「说明」页：成功且带 calibAdjust 时默认落到说明页，
   * 一眼能看到所选精度与左右偏移；信息页保持左右各 4 行不变。 */
  const calibAdjustNote =
    finished?.ok === true && finished.result?.calibAdjust?.kind === 'rectGlue'
      ? finished.result.calibAdjust
      : null
  const calibAdjustKey =
    calibAdjustNote !== null
      ? `${calibAdjustNote.precision}|${calibAdjustNote.slots}|${calibAdjustNote.reservedRight}`
      : ''
  useEffect(() => {
    setPageTab(
      noticeKey !== ''
        ? 'warn'
        : calibOldKey !== '' || calibAdjustKey !== ''
          ? 'calibOld'
          : 'facts',
    )
  }, [noticeKey, calibOldKey, calibAdjustKey])

  /* 耗材 / 支撑设置那一问已答完、却因别的原因失败 ⇒ 默认回到失败说明（说明 2） */
  const tabFinished = run?.finished ?? null
  const tabMaterialNotice = run?.facts?.materialFacts?.notice ?? 'None'
  const tabSupportNotice = run?.facts?.supportSettings?.notice ?? 'None'
  useEffect(() => {
    const boundary =
      tabFinished !== null &&
      !tabFinished.ok &&
      !tabFinished.cancelled &&
      tabFinished.boundary != null &&
      (tabFinished.boundary.pieces?.length ?? 0) > 0
    if ((tabMaterialNotice !== 'None' || tabSupportNotice !== 'None') && boundary) {
      setPageTab('note')
    }
  }, [tabFinished, tabMaterialNotice, tabSupportNotice])

  const earlyFacts = run?.facts
  const earlyMaterialFacts = earlyFacts?.materialFacts ?? null
  const materialTypes = earlyMaterialFacts === null
    ? []
    : Array.from(
        new Set(
          earlyMaterialFacts.slots
            .map((slot) => slot.materialType.trim().toUpperCase())
            .filter((type) => type !== ''),
        ),
      )
  const multiMaterialTypes = materialTypes.length > 1
  const earlyQuestionKind = run?.question?.questionKind
  const towerStyleQuestionActive = earlyQuestionKind === 'tower-style-notice'
  const earlyTowerStyleStopped = run?.finished?.code === 'W_TOWER_STYLE_STOPPED_001'
  const needsTowerStyleState = multiMaterialTypes || towerStyleQuestionActive || earlyTowerStyleStopped
  const presetPath = (earlyFacts?.presetPath ?? '').trim()
  const canEditPresetTower = presetPath.startsWith('presets-local/')
  const [towerValues, setTowerValues] = useState<Record<string, string> | null>(null)
  const [towerOriginal, setTowerOriginal] = useState<Record<string, string> | null>(null)
  const [towerLabels, setTowerLabels] = useState<Record<string, string>>({})
  const [towerSavingKey, setTowerSavingKey] = useState<string | null>(null)
  /**
   * 塔样式那一问里用户已经点过选项 / 强制继续，钩子还没清 question：控件必须立即
   * 变虚线禁用，不许继续改（作者：「点了强制继续，选择切换器还可以点击，需要立马
   * 变成那种虚线不让点击」）。
   */
  const answeringTowerStyle =
    answering !== null &&
    run?.question != null &&
    run.question.questionKind === 'tower-style-notice' &&
    answering.kind === run.question.questionKind &&
    answering.deadline === run.question.deadlineUnixMs
  const towerNoteLocked = answeringTowerStyle || towerSavingKey !== null
  const [towerError, setTowerError] = useState<
    { kind: 'unavailable' } | { kind: 'failed'; err: string } | null
  >(null)
  useEffect(() => {
    setTowerValues(null)
    setTowerOriginal(null)
    setTowerLabels({})
    setTowerError(null)
    if (!needsTowerStyleState || !canEditPresetTower) return
    let cancelled = false
    const boolValue = (raw: string | undefined, fallback: string): string => {
      const v = (raw ?? '').trim().toLowerCase()
      if (v === 'true' || v === 'on') return 'true'
      if (v === 'false' || v === 'off') return 'false'
      return fallback
    }
    void api
      .readPresetParams(presetPath)
      .then((res) => {
        if (cancelled) return
        const v = res.values ?? {}
        const style = (v['wiping.tower_style'] ?? '').trim().toLowerCase()
        const loaded: Record<string, string> = {
          'wiping.tower_style': style === 'slicer' ? 'slicer' : 'cross',
          'wiping.tower_cross_random_start': boolValue(
            v['wiping.tower_cross_random_start'],
            'false',
          ),
          'wiping.tower_wipe_enabled': boolValue(v['wiping.tower_wipe_enabled'], 'true'),
          'wiping.tower_speed_ramp': boolValue(v['wiping.tower_speed_ramp'], 'true'),
        }
        setTowerOriginal({ ...loaded })
        setTowerValues({ ...loaded })
      })
      .catch(() => {
        if (!cancelled) {
          setTowerOriginal({ ...DEFAULT_TOWER_VALUES })
          setTowerValues({ ...DEFAULT_TOWER_VALUES })
        }
      })
    return () => {
      cancelled = true
    }
  }, [needsTowerStyleState, canEditPresetTower, presetPath, run?.question?.questionKind, run?.question?.text])

  /*
   * 这一趟出现过的**所有中间提问**（成功 / 失败 / 停止结果页左下角「提问 1 / 2 / 3」翻看）。
   * 钩子每次只保留当前一问（答完即清），结果页要回看就必须在界面侧按出现顺序留档；
   * `view.sinceMs` 在新一趟开场时变化，顺手清空上一趟的提问账。
   */
  const [askedQuestions, setAskedQuestions] = useState<AskedQuestionRecord[]>([])
  const lastSeenQuestionRef = useRef<PostProcessQuestion | null>(null)
  useEffect(() => {
    setAskedQuestions([])
    lastSeenQuestionRef.current = null
  }, [view.sinceMs])
  const currentQuestion = run?.question ?? null
  useEffect(() => {
    if (currentQuestion === null) {
      lastSeenQuestionRef.current = null
      return
    }
    if (lastSeenQuestionRef.current === currentQuestion) return
    lastSeenQuestionRef.current = currentQuestion
    setAskedQuestions((prev) => {
      const key = questionKeyOf(currentQuestion)
      if (prev.some((r) => questionKeyOf(r.question) === key)) return prev
      return [...prev, { question: currentQuestion }]
    })
  }, [currentQuestion])

  if (run === null || view.dismissed) return null

  const percent = progressPercent
  /*
   * **条子不往回跳**（2026-10-18 作者：「我点击之后它又从 0% 开始了，没有从中断的
   * 百分比继续」）。
   *
   * 那一问是**管线开跑之前**的预检（钩子在 `process_with_ir` 之前先算一遍擦料塔会不会撞，
   * 见 `hook.rs` 那段"闸门必须与管线同一套判据"），所以答复之后主线是从 0% 起跑的 ——
   * 数值本身没错，可**看上去就是"又重来了一遍"**。这里把答复那一刻的百分比记成下限：
   * 新一段真实进度追上来之前，条子停在那儿不倒车；追上之后就跟着真实值走（下限只是
   * `max`，不是伪造）。
   */
  const shownPercent = answering === null ? percent : Math.max(percent, answering.from)
  const nowForPace = Date.now()
  const paceEstimate = estimateProgress(
    paceRef.current.points,
    nowForPace,
    percent,
    paceRef.current.lastProgressAt,
    paceRef.current.stepStartedAt === 0 ? nowForPace : paceRef.current.stepStartedAt,
  )
  const eta = running ? progressStatusText(percent, paceEstimate) : null
  const facts = run.facts
  /** 耗材情形那一问 / 那份归档（显示层只消费内核事实） */
  const materialFacts: MaterialFacts | null = facts?.materialFacts ?? null
  const isMaterialAsking = run.question?.questionKind === 'material-notice'
  const isTowerStyleAsking = run.question?.questionKind === 'tower-style-notice'
  const stoppedByTowerStyle = finished?.code === 'W_TOWER_STYLE_STOPPED_001'
  const hasTowerStyleNote = isTowerStyleAsking || stoppedByTowerStyle
  const hasMaterialNotice =
    isMaterialAsking || (materialFacts !== null && materialFacts.notice !== 'None')
  const effectiveTowerStyle: 'cross' | 'slicer' =
    towerValues?.['wiping.tower_style'] === 'slicer' ? 'slicer' : 'cross'
  const towerDirty = Object.keys(DEFAULT_TOWER_VALUES).some((key) => {
    const cur = (towerValues ?? DEFAULT_TOWER_VALUES)[key] ?? ''
    const orig = (towerOriginal ?? DEFAULT_TOWER_VALUES)[key] ?? ''
    return cur !== orig
  })
  const towerErrorText =
    towerError === null
      ? null
      : towerError.kind === 'unavailable'
        ? tr('postproc.tower.toggleUnavailable')
        : tr('postproc.tower.toggleFailed', { err: towerError.err })
  const towerValueName = (key: string, value: string): string => {
    if (key === 'wiping.tower_style') {
      return value === 'slicer'
        ? tr('postproc.tower.styleSlicer')
        : tr('postproc.tower.styleCross')
    }
    return value === 'true' ? tr('field.switch.on') : tr('field.switch.off')
  }
  const towerLabelOf = (key: string): string => {
    if (towerLabels[key] !== undefined) return towerLabels[key]
    if (key === 'wiping.tower_style') return tr('postproc.tower.styleParamLabel')
    return key
  }
  const handleTowerParamChange = (key: string, next: string, label: string) => {
    if (towerNoteLocked) return
    const prevValues = towerValues ?? DEFAULT_TOWER_VALUES
    const from = prevValues[key] ?? ''
    if (next === from) return
    if (!canEditPresetTower) {
      setTowerError({ kind: 'unavailable' })
      return
    }
    setTowerError(null)
    setTowerLabels((prev) => ({ ...prev, [key]: label }))
    setTowerValues({ ...prevValues, [key]: next })
  }
  /** 支撑设置预检那一问 / 那份归档（显示层只消费内核事实） */
  const supportSettings: SupportSettingsFacts | null = facts?.supportSettings ?? null
  const isSupportAsking = run.question?.questionKind === 'support-notice'
  const hasSupportNotice =
    isSupportAsking || (supportSettings !== null && supportSettings.notice !== 'None')

  /** 提问矩阵的运行时上下文：标题/色调/文案/回看正文都从表中读，不在这里按种类分支 */
  const questionMatrixContext: QuestionMatrixContext = {
    tr,
    materialFacts,
    supportSettings,
    towerStyle: effectiveTowerStyle,
    towerValues: towerValues ?? DEFAULT_TOWER_VALUES,
    towerDirty: isTowerStyleAsking && towerDirty,
    towerLocked: towerNoteLocked,
    towerSavingKey,
    towerErrorText,
    towerEditable: stoppedByTowerStyle && !replay,
    onTowerChange: handleTowerParamChange,
    txnRecord,
    txnCompactRecord,
  }

  /**
   * **调试那一屏**（`debug-plan`）：这一趟只走路、不打印模型。
   *
   * 版式与正常后处理**故意不同**：hero 走警告琥珀、页脚写「开始测试」、下方默认摆信息页
   * （左下角那颗钮翻到「说明」看调试动作）。不这么分，用户会把它当成一次普通后处理、
   * 直接点绿按钮往下跑。
   */
  const isDebugPlan =
    showAsk && run.question !== null && run.question.questionKind === 'debug-plan'

  /** 调试那一趟的结果屏：`result.debug` 有值 = 这一趟只跑笔的动作，没打印模型 */
  const isDebugResult = finished?.ok === true && finished.result?.debug != null

  /**
   * 调试相关的那两屏（开跑前确认 / 跑完结果）共用一套版式：
   * 下方默认信息页，左下角那颗钮在「信息 ↔ 说明（调试动作）」之间翻。
   */
  const isDebug = isDebugPlan || isDebugResult

  /** 挪塔那一问、且几何真带出来了 —— 这一屏的版式与别处不同（见上面的翻页状态） */
  const isAskingRelocate =
    showAsk &&
    run.question !== null &&
    run.question.questionKind === 'tower-relocation' &&
    (run.question.geo?.collision != null ||
      txnView?.record.collision?.legacy != null ||
      txnView?.record.collision?.compact != null)

  /** **无稀疏层 / 统一事务碰撞那一问**：压缩档图示与问句共用同一份记录 */
  const isAskingCompact = showAsk && run.question !== null && txnCompactFacts != null

  /** V6 粗略校准是否顺便测 Z 的二选一问句：中间摆选择页（不是两栏事实），页脚给「终止 / 确认」 */
  const isAskingPrecision =
    showAsk && run.question !== null && run.question.questionKind === 'v6-z-calibration'

  /** **无稀疏层碰撞失败**：记录里带着碰撞事实（与旧 `E_GCODE_COLLISION_001` 分开） */
  const isCompactFail =
    finished !== null && !finished.ok && !finished.cancelled && txnCompactFacts != null

  /**
   * **这一趟挪塔的账**（2026-11-04）：问句带着的那份，或者结算消息带回来的那份。
   *
   * ★ 只有真挪过（`to != null`）才算"要摆两幅图" —— 用户选了自己挪模型 / 没答 /
   *   板上摆不下时，塔没动，摆一幅"现在 / 挪后"只会让人以为它挪了。
   */
  const movedRelocation: RelocationRecord | null =
    run.question?.geo?.txn?.compression === true
      ? null
      : txnView?.relocationRecord?.to != null && txnRecord?.compression !== true
        ? txnView.relocationRecord
        : run.question?.geo?.relocation?.to != null
          ? run.question.geo.relocation
          : finished?.relocation?.to != null
            ? finished.relocation
            : null

  /**
   * **要摆"现在 / 挪后"两幅图**：问句那一档，或者**已经挪过塔**（`auto` 档走这条）。
   *
   * ★ 上一版判据是 `isRelocate`（必须"有问句"）—— 于是「自动挪塔」档永远走不到这条
   *   版式，作者看到的只有一句"已挪到 …"，看不到塔到底挪到哪（2026-11-04）。
   */
  const showsRelocateMaps = isAskingRelocate || movedRelocation !== null || txnCompactMoved

  /**
   * **碰撞失败**这一屏（2026-11-04）：`E_GCODE_COLLISION_001` 那一条。
   *
   * 给它的多一页「碰撞说明」—— 陈述句（"这次撞了 / 想避免就这么做"），不是问句。
   * 判据用**码**而不是文案：码是契约，句子随语言变。
   */
  const isCollisionFail =
    finished !== null &&
    !finished.ok &&
    !finished.cancelled &&
    finished.code === 'E_GCODE_COLLISION_001'

  /**
   * **越界失败**这一屏（2026-11-19）：`E_GCODE_BOUNDARY_001/002` 且几何带出来了。
   *
   * 多一页「说明」：一张俯视图（每块模型一条轮廓，凸出允许范围那块标红，越界的块
   * 各一支箭头）。**判据用几何而不是光看码** —— 旧钩子只给码没几何，那一页摆不出来，
   * 不如不摆（不画编出来的图）。
   */
  const isBoundaryFail =
    finished !== null &&
    !finished.ok &&
    !finished.cancelled &&
    finished.boundary != null &&
    (finished.boundary.pieces?.length ?? 0) > 0

  /**
   * 这一趟失败得**去设置里改一项**吗 —— 按码查表（`FAIL_FIX_TARGETS`）。
   *
   * 有落点 ⇒ 页脚多一颗「去设置」：收掉这一屏、跳到设置页那一行并亮它。
   * 表里没有的码不摆那颗钮（没有可去的地方就不给假出口）。
   */
  const failFixTarget: SettingsTargetId | null =
    finished !== null && !finished.ok && !finished.cancelled && finished.code !== null
      ? FAIL_FIX_TARGETS[finished.code] ?? null
      : null
  const canFixSetting = failFixTarget !== null && onOpenSettings !== undefined

  /** 这一颗的收场是**真收**（不驻留胶囊）：跳过去是为了看/改那一行，改完会再跑一趟 */
  const goFixSettings = () => {
    const target = failFixTarget
    if (target === null || onOpenSettings === undefined) return
    finishForGood()
    onOpenSettings(target)
  }

  /** 这一趟有内核警告 ⇒ 结果屏多一页「警告」（见下面那张表） */
  const hasWarnings = warnings.length > 0
  /** 这一趟有事要说（内核警告 / 热床预涂胶）⇒ 警告页在 */
  const hasNotice = hasWarnings || glueCaution

  /**
   * 这一屏**有哪几页**（按翻页顺序；第一页 = 默认页）。
   *
   * | 这一屏 | 页 |
   * |---|---|
   * | 挪过塔（问句中 / 结完账） | 信息 ↔ 说明（有警告再挂一页警告） |
   * | **碰撞失败** | **红卡 + 信息（同一页） ↔ 碰撞说明**（有警告再挂一页警告） |
   * | 别的失败 | 不翻（红卡 + 信息，一颗钮都不摆）；有警告再挂一页警告 |
   * | 跑着 / 普通成功 | 只有信息 |
   * | **成功但有警告或开了热床预涂胶** | **警告 ↔ 信息**（默认警告：那句话先给人看） |
   *
   * ★ 失败那屏的"失败"不是一个单独的页（2026-11-04 作者：「我不要 3 种切换」）：
   *   红卡与两栏事实本来就在**同一屏**上下摆着，是这块的"原样"——它就是**默认那一页**。
   * ★ 默认页永远是 `pages[0]`：`warn` 只在**成功但有话要说**那一屏排到最前（上面那条
   *   effect 把它翻上来）；失败 / 挪塔那几屏它排最后，红卡与图仍是第一眼看到的东西。
   */
  /*
   * ★ **越界那一屏把图排在最前**（2026-11-19 作者：「优先去显示这一个板子，不要显示信息」）：
   *   红卡仍钉在上面那张 hero，默认落到说明页 = 板子 + 箭头；信息退到第二页由钮翻。
   *   碰撞失败那一屏的顺序不动（作者 2026-11-04 定过：默认就是信息）。
   */
  /*
   * 这一趟中间问过的每一问都在结果页留一页（提问 1 / 提问 2 …），
   * 由左下角那颗共用 PageToggle 轮转；正在问的那一屏仍走原来的即时说明页。
   */
  const historyQuestionPages: PageTab[] =
    finished !== null ? askedQuestions.map((_, i) => `question-${i}` as PageTab) : []
  const historyHasKind = (kind: string): boolean =>
    historyQuestionPages.length > 0 &&
    askedQuestions.some((record) => record.question.questionKind === kind)
  /* 耗材说明插在原有说明**前面**：说明 1 = 耗材，说明 2 = 这一趟原本的失败说明 */
  const materialPages: PageTab[] =
    hasMaterialNotice && !historyHasKind('material-notice') ? ['materialNote'] : []
  const supportPages: PageTab[] =
    hasSupportNotice && !historyHasKind('support-notice') ? ['supportNote'] : []
  const noticePages: PageTab[] = [...materialPages, ...supportPages]
  const warnPages: PageTab[] = hasNotice ? ['warn'] : []
  /* 成功但命中历史 / 出厂旧档表：默认信息页，多挂一页「说明」放纯文字提示，
  * 由左下角那颗钮切换（不再用琥珀色卡片，免得误以为这一趟失败了）。 */
  const hasCalibOldNotice =
    finished !== null &&
    finished.ok &&
    finished.calibTableNotice != null &&
    !finished.calibTableNotice.isLatest
  const hasCalibAdjustNote = calibAdjustNote !== null
  const calibOldPages: PageTab[] = hasCalibOldNotice || hasCalibAdjustNote ? ['calibOld'] : []
  const pages: PageTab[] = isTowerStyleAsking
    ? ['facts', 'towerStyleNote']
    : stoppedByTowerStyle
      ? historyQuestionPages.length > 0
        ? [...historyQuestionPages, 'facts', ...warnPages]
        : ['facts', 'towerStyleNote', ...warnPages]
      : isAskingPrecision
    ? ['note']
    : isBoundaryFail
    ? [...noticePages, 'note', 'fail', ...warnPages, ...historyQuestionPages]
    : isCompactFail
      ? [...noticePages, 'note', 'fail', ...warnPages, ...historyQuestionPages]
      : isCollisionFail
        ? [...noticePages, 'fail', 'note', ...warnPages, ...historyQuestionPages]
        : isDebugResult
          ? [...noticePages, 'note', 'facts', ...warnPages, ...historyQuestionPages]
          : showsRelocateMaps || isAskingCompact
            ? [...noticePages, 'facts', 'note', ...warnPages, ...historyQuestionPages]
            : hasMaterialNotice || hasSupportNotice
              ? ['facts', ...noticePages, ...warnPages, ...historyQuestionPages]
              : finished !== null && !finished.ok
                ? warnPages.length > 0 || historyQuestionPages.length > 0
                  ? ['facts', ...warnPages, ...historyQuestionPages]
                  : []
                : warnPages.length > 0
                  ? ['warn', 'facts', ...calibOldPages, ...historyQuestionPages]
                  : ['facts', ...calibOldPages, ...historyQuestionPages]

  /** 当前这一页不在这一屏的页表里（换了屏）⇒ 落回第一页，别停在空白页上 */
  /*
   * ★ 问句那一屏**强制停在说明页**：问句正文就住在 `note` 页，翻到"信息"去看两栏数字
   *   反而看不到"它在问什么"（作者 2026-10-18 定过：那一屏就是"说明 + 选项"）。
   *   那一屏因此**不摆翻页钮**（摆了也翻不动，见页脚那段）。
   *   别的屏一律按 `pageTab`（默认 `facts` = 信息）。
   */
  const wantTab: PageTab =
    isAskingPrecision || isAskingRelocate || isAskingCompact
      ? 'note'
      : isDebug
        ? debugFactsOpen ? 'facts' : 'note'
        : pageTab
  const activeTab: PageTab = pages.includes(wantTab) ? wantTab : (pages[0] ?? 'facts')

  /** 调试那两屏的左下角钮：钮面写**当前这一页**，点击才翻到另一页 */
  const debugToggle: { label: StringKey } = debugFactsOpen
    ? { label: 'postproc.relocate.facts' }
    : { label: 'postproc.relocate.note' }

  /**
   * 钮上的词：写**当前这一页**的名字，点击翻到下一页。
   * 说明页只有一个时不带序号（"说明"）；同时有多页说明可切换时才编号"说明 1 / 说明 2"。
   */
  const noteTabs = pages.filter(
    (p) => p === 'note' || p === 'materialNote' || p === 'supportNote' || p === 'towerStyleNote',
  )
  const pageLabel = (tab: PageTab): string => {
    const qIdx = questionIndexFromTab(tab)
    if (qIdx !== null) return tr('postproc.page.questionN', { n: String(qIdx + 1) })
    if (tab === 'note' || tab === 'materialNote' || tab === 'supportNote' || tab === 'towerStyleNote') {
      if (noteTabs.length <= 1) return tr('postproc.relocate.note')
      return tr('postproc.page.noteN', { n: String(noteTabs.indexOf(tab) + 1) })
    }
    return tr(TAB_META[tab as FixedPageTab].label)
  }

  /**
   * 红卡那两行（原因 + 码/退出码）—— 失败那几页共用一份。
   *
   * 第 46 轮定的口径：失败**不说"停在哪一步"**（只说"失败了"等于让人从头猜，
   * 但那一行用户点名不要）；错误码与退出码并成一行，跟切片器那个框对得上号。
   */
  const failLines: string[] = []
  if (finished !== null && !finished.ok) {
    const message = finished.message.replace(/^(已停止 —— |Stopped — )/, '')
    const codes: string[] = []
    if (finished.code !== null) codes.push(tr('postproc.err.code', { code: finished.code }))
    if (finished.exitCode !== 0) codes.push(tr('postproc.err.exit', { code: finished.exitCode }))
    /* 结论行本身就把码写在方括号里（`…［E_GCODE_BOUNDARY_001］`）—— 下面那一行又写一遍
       等于同一个码说两次（2026-11-19 作者）。有码那一行在时，只把结论行尾部那一截剥掉；
       剥的是**同一个码**（不是模糊匹配），语言不同也只是全角/半角括号之差。 */
    failLines.push(
      finished.code === null || codes.length === 0
        ? message
        : stripTrailingCode(message, finished.code),
    )
    if (codes.length > 0) failLines.push(codes.join(' · '))
  }

  /**
   * 「信息」那一页摆什么 —— 跑着 / 问着走前两组，结完账走"基础 + 结果"。
   *
   * ★ 挪过塔的成功趟（`auto` 档）信息页仍由四格 HERO 占上面那张 hero 位
   *   （可长按改参数）；两幅俯视图归「说明」页，按页切换同一块 `lead` 槽。
   */
  /**
   * 层高范围：**只有跑完才有**（pass1 数完 `; Z_HEIGHT:` 才知道），跑着 / 问句那两屏
   * 只能摆切片器标称值。`result` 线上真的会是 `null`（与 `metricsReady` 那条同因），
   * 所以先收成一格再判。
   */
  const resultFacts = finished?.result ?? null
  const layerHeights: LayerHeightRange | null =
    resultFacts !== null &&
    typeof resultFacts.layerHeightMin === 'number' &&
    typeof resultFacts.layerHeightMax === 'number'
      ? { min: resultFacts.layerHeightMin, max: resultFacts.layerHeightMax }
      : null

  const factsPageGroups =
    asking || running
      ? [baseGroup(tr, facts, layerHeights), runGroup(tr, facts)]
      : [baseGroup(tr, facts, layerHeights), doneGroup(tr, finished as PostProcessFinished, facts)]

  /**
   * 「说明」那一页的两组（调试动作 / 测试范围）—— 两个来源：跑完读 `result.debug`，
   * 开跑前读开场事实里的 `facts.debug`（同一份动作参数，钩子一开场就送）。
   */
  const debugPlan: DebugPlan | null =
    isDebugResult
      ? (finished?.result?.debug ?? null)
      : isDebugPlan
        ? (facts?.debug ?? null)
        : null
  const debugPageGroups = debugPlan === null ? [] : debugGroups(tr, debugPlan)

  /** 两条命令（停止 / 答复）都要等后端，失败要说出来 —— 界面不许"点了没反应" */
  const act = (fn: () => Promise<void>) => {
    setBusy(true)
    setErr(null)
    /* 返回 promise：调用方要接一句"这颗按钮正在办"（`answering`），见下面的选项按钮 */
    return fn()
      .catch((e: unknown) => setErr(errorText(e)))
      .finally(() => setBusy(false))
  }

  /**
   * **答这一问**：先记下"这一问正在办"，再把答复递出去（所有选项按钮的唯一出口）。
   *
   * `answer_post_process` 是投递即返回 —— 钩子那边要等它把剩下的步骤跑完（十几秒到几分钟）
   * 才把问句收掉，这期间 `run.question` 一直挂着。不记这一笔，问句屏就一直是问句屏，
   * 进度 hero 那一条永远出不来（作者：「点了之后没回到进度条的 hero」）。
   *
   * `from` 记下点下去那一刻的百分比：答复之后主线是从 0% 起跑的，条子不许倒车
   * （见下面 `shownPercent`）。
   */
  const answerLabelFor = (q: PostProcessQuestion, choiceId: string): string =>
    answerLabelOf(
      questionMatrixEntry(q.questionKind),
      questionMatrixContext,
      q,
      choiceId,
    )

  /** 唯一发答句出口：先把用户这次选择记进提问账，再投递给钩子 */
  const submitAnswer = (q: PostProcessQuestion, choiceId: string) => {
    const label = answerLabelFor(q, choiceId)
    setAskedQuestions((prev) => {
      const key = questionKeyOf(q)
      if (prev.some((r) => questionKeyOf(r.question) === key)) {
        return prev.map((r) =>
          questionKeyOf(r.question) === key
            ? { ...r, answerId: choiceId, answerLabel: label }
            : r,
        )
      }
      return [...prev, { question: q, answerId: choiceId, answerLabel: label }]
    })
    setAnswering({ kind: q.questionKind, deadline: q.deadlineUnixMs, from: percent })
    view.markQuestionAnswered?.()
    void act(() => api.answerPostProcess(q.questionKind, choiceId))
  }

  const answer = (choiceId: string) => {
    const q = run?.question ?? null
    if (q === null) return
    if (q.questionKind === 'tower-style-notice') {
      if (towerSavingKey !== null) return
      if (choiceId === 'force-print') {
        const current = towerValues ?? DEFAULT_TOWER_VALUES
        const original = towerOriginal ?? DEFAULT_TOWER_VALUES
        const edits = Object.keys(DEFAULT_TOWER_VALUES)
          .filter((key) => (current[key] ?? '') !== (original[key] ?? ''))
          .map((key) => ({
            key,
            from: original[key] ?? '',
            to: current[key] ?? '',
            label: towerLabelOf(key),
          }))
        if (edits.length > 0) {
          if (!canEditPresetTower) {
            setTowerError({ kind: 'unavailable' })
            return
          }
          setTowerSavingKey('*')
          setTowerError(null)
          const action =
            edits.length === 1
              ? tr('postproc.tower.setAction', {
                  label: edits[0].label,
                  value: towerValueName(edits[0].key, edits[0].to),
                })
              : tr('postproc.tower.batchAction', { count: String(edits.length) })
          void saveTowerParamsInPreset({
            presetPath,
            edits,
            action,
            tab: tr('postproc.tower.styleTab'),
            section: tr('postproc.tower.styleSection'),
          })
            .then(() => {
              setTowerSavingKey(null)
              submitAnswer(q, choiceId)
            })
            .catch((err: unknown) => {
              setTowerSavingKey(null)
              setTowerError({ kind: 'failed', err: errorText(err) })
            })
          return
        }
      } else {
        /* 停止 / 其它不继续的答复：丢弃本次暂存改动，预设保持原样 */
        const original = towerOriginal ?? DEFAULT_TOWER_VALUES
        setTowerValues({ ...original })
        setTowerLabels({})
        setTowerError(null)
      }
    }
    submitAnswer(q, choiceId)
  }

  /**
   * **逃生：先请求停止、再收窗**（2026-10-19，作者：「出错的时候加一个停止并关闭的按钮，
   * 这样就不用管多的操作了」）。
   *
   * `cancelPostProcess` 在这一刻**可能失败**（钩子已经退了 ⇒ 后端如实回
   * 「这一趟已经结束了，没有正在跑的处理」）。那句错在这里**故意吞掉**：
   * 这颗按钮的语义是"把这一屏收场"，不是"保证停成功"——
   * 吞掉之后 `dismiss()`，人回到主界面，不用再跟红字纠缠。
   */
  const stopAndClose = () => {
    void api
      .cancelPostProcess()
      .catch(() => {
        /* 钩子已经不在了 —— 正是这一颗按钮要处理的那种局面，不往界面上抛 */
      })
      .finally(() => finishForGood())
  }


  /**
   * 长按结果 hero 满格 → 停驻本屏成胶囊 + 打开**这一趟所用预设**的「修改参数」（外壳出口）。
   * 成功四格 hero 与失败 / 停止红卡共用同一条；预览 / 回放 / 老钩子（没有 `presetPath`）不接：
   * 猜一份预设去改比不给更糟。
   */
  const longPressEditPreset =
    onOpenPresetParams === undefined ||
    preview ||
    replay ||
    facts?.presetPath === undefined ||
    facts.presetPath === ''
      ? undefined
      : () => {
          /* 停驻成胶囊 + 打开参数框；收起起手先留住幕、等参数框挂上来再交（不和它抢幕） */
          if (!collapseForPageModal()) return
          onOpenPresetParams({
            path: facts.presetPath ?? null,
            fileName: run.presetName,
          })
        }

  /*
   * 顶部那一块（跑着 hero / 问句提示卡 / 结果 hero / 警告卡）——几种长相收成一个变量，
   * 下面那一格（两栏事实 / 说明页）是它们**共用**的尾巴。
   */
  const activeQuestionIndex = questionIndexFromTab(activeTab)
  const activeHistoryQuestion =
    activeQuestionIndex !== null ? askedQuestions[activeQuestionIndex] ?? null : null
  const liveQuestionEntry =
    run.question !== null ? questionMatrixEntry(run.question.questionKind) : null
  let lead: ReactNode = null
  if (activeHistoryQuestion !== null) {
    const q = activeHistoryQuestion.question
    const entry = questionMatrixEntry(q.questionKind)
    const tone = toneOf(entry, questionMatrixContext)
    lead = (
      <div
        ref={leadBoxRef}
        className={s.leadSlot}
        key={`leadQuestion-${String(activeQuestionIndex)}`}
      >
        <NoticeHero
          tone={tone}
          role={tone === 'danger' ? 'alert' : 'status'}
          title={tr(entry.titleKey)}
          lines={q.text.split('\n')}
          glyph={entry.glyph === 'spark' ? <SparkMark /> : undefined}
        />
      </div>
    )
  } else if (showAsk && run.question !== null && liveQuestionEntry !== null) {
    /*
     * **挪塔那一问**（2026-10-18）：撞了要看图才敢决定 ⇒ 上摆放两幅俯视图（不套外圈
     * 容器、高度跟 hero 那一带对齐），文案挪到下面"原本两栏事实"的位置（可翻页，
     * 见下面的 `pageTab`）。几何没带出来（旧钩子 / 解析丢格）就退回三行字。
     */
    lead = isAskingCompact ? (
      <div className={s.compactMapsLead} key="compactAskMaps">
        <CompactTowerBoards
          facts={txnCompactFacts!}
          machineType={run.facts?.presetMachine ?? null}
          candidate={txnCandidate}
          record={txnCompactRecord}
          compact
        />
      </div>
    ) : isAskingRelocate ? (
      <RelocateMaps
        question={run.question}
        record={movedRelocation}
        machineType={run.facts?.presetMachine ?? null}
      />
    ) : (
      /*
       * 那一问的提示卡（共用件 `NoticeHero`，卡高恒 104、内容多了在卡里滚）：
       *
       * - `machine-mismatch` / `debug-plan` = 警告橙：前者是"结果可能出错"，
       *   后者是"接下来笔会真动、不是打印" —— 两种都要先拦住看一眼；
       * - `calibration-mode` = 中性绿：**不是出错**，是"这一盘怎么跑"的流程选择，
       *   拿警告色去说它会让用户以为出了问题；
       * - `calibration-not-a-model` = 警告橙：3MF 带校准身份，但这一盘不是任何一块校准板。
       *
       * ★ 种类串必须与后端常量**逐字一致**（`hook_ipc::QKIND_*`）：对不上就落到兜底
       *   那条橙框（校准那一问曾经被套上"预设与机型不匹配 · 等你决定"，2026-10-17）。
       * ★ 正文就是后端那一句问话（`question.text`），不另编文案；末行是倒计时。
       */
      <NoticeHero
        /* 标题/色调/图标全部由提问矩阵给，新增提问不用在这里加分支 */
        tone={toneOf(liveQuestionEntry, questionMatrixContext)}
        role={
          toneOf(liveQuestionEntry, questionMatrixContext) === 'danger' ? 'alert' : 'status'
        }
        title={tr(liveQuestionEntry.titleKey)}
        lines={run.question.text.split('\n')}
        hint={countdownText(run.question.deadlineUnixMs) ?? undefined}
        glyph={liveQuestionEntry.glyph === 'spark' ? <SparkMark /> : undefined}
      />
    )
  } else if (showProgress) {
    lead = (
      /*
       * ⚠️ `key` 是必须的（2026-10-15 作者："上一个还没消失，下一个就进来了 / 乱了"）：
       * 这一层与结果块那一层在 JSX 里是**同一个位置的条件渲染**，不给 key 时 React 会
       * **复用同一个 div** —— 于是"旧块滑出"与"新块弹入"作用在**同一个元素**上互相打断
       * （滑一半突然换内容）。key 不同 ⇒ React 强制"卸载旧的、新建新的"，各演各的。
       */
      <div ref={heroBoxRef} key="heroBox" className={s.leadSlot}>
        <ProgressHero
          /* 收尾窗口里目标直接给 100：让条子走完那最后几个点，而不是停在 95% 被切走 */
          percent={running ? shownPercent : 100}
          step={
            run.progress === null
              ? tr('postproc.step.preparing')
              : stepName(tr, run.progress.step)
          }
          stepId={run.progress?.step ?? null}
          sizeBytes={run.facts?.fileSizeBytes ?? null}
          eta={eta}
          done={!running}
          /* 条子真的走到 100 了 —— 收尾窗口据此决定何时切结果态（见 above 那段注释） */
          onSettled={() => setBarDone(true)}
          /* 双击：只在"翻过来看 100%"那一态接（翻回结果态）；跑着的时候不接 */
          onDoubleClick={peek ? () => startFlip('result') : undefined}
        />
      </div>
    )
  } else if (finished !== null) {
    /*
     * **警告页**：上面这一块换成警告卡 —— 下面那两栏事实一点不动
     * （作者：「下面的那些内容不用变，变的是上面的 hero 那一个卡片」）。
     *
     * 卡里说两件事，都一条一段、多了在卡里滚（卡高恒 104，模态框不跟着长）：
     *   · **热床预涂胶**：这一趟的产物里插了涂胶块，笔会真的贴板面走一圈 ——
     *     题目就是这句话本身，正文是"盯住开头涂胶那一段"（划不划板只能靠人当场叫停）；
     *   · **内核警告**：原话照抄，排在预涂胶后面。
     * 这一页只在 `hasNotice` 时才在页表里（见上面的 `pages`），所以不会空着。
     */
    if (activeTab === 'warn') {
      lead = (
        <div ref={leadBoxRef} className={s.leadSlot} key="leadWarn">
          <NoticeHero
            tone="warn"
            /* 内核警告**不顶题目**：那几句原话本身就是全部（「警告 · 1」只是重复一遍） */
            title={glueCaution ? tr('postproc.glue.title') : undefined}
            lines={glueCaution ? [tr('postproc.glue.watch'), ...warnings] : warnings}
          />
        </div>
      )
    } else if (finished.ok) {
      /*
       * **挪过塔的成功趟**（2026-11-04 作者：「如果我开了自动的话，它也得把那个塔的移动的
       * 显示出来呀」）—— 两幅俯视图住「说明」页；「信息」页仍摆四格 HERO，
       * 这样默认结果页和普通成功完全一样，长按 HERO 打开预设参数也一直可用。
       *
       * ★ 与「每次提问」那一屏**同一套高地、同一套画法**：那一屏答完也走这里
       *   （它的 `relocation` 同样由结算消息带回），所以两种档位看到的图一模一样。
       * ★ 老回执没有四格读数时，信息页退回显示地图，别让上面那张 hero 空着。
       */
      const showRelocateMapsInHero =
        showsRelocateMaps && (activeTab === 'note' || !metricsReady(finished.result))
      lead = showRelocateMapsInHero ? (
        txnCompactMoved ? (
          compactRelocatePair !== null ? (
            <div ref={leadBoxRef} className={s.leadSlot} key="compactLead">
              <div className={s.compactMapsLead}>
                <CompactRelocateMaps
                  before={compactRelocatePair.before}
                  after={compactRelocatePair.after}
                  machineType={run.facts?.presetMachine ?? null}
                />
              </div>
            </div>
          ) : null
        ) : (
          <div ref={leadBoxRef} className={s.leadSlot} key="relocateLead">
            <RelocateMaps
              record={movedRelocation}
              question={run.question}
              machineType={run.facts?.presetMachine ?? null}
            />
          </div>
        )
      ) : metricsReady(finished.result) ? (
        /* 双击四格 ⇒ 翻回 100% 的 hero（作者：「双击之后显示 100% 那个 hero」）。
           出场（淡入 / 弹上来）由主件那个 effect 用 WAAPI 驱动 —— 同上；
           `key` 与 hero 那一层必须不同（见那边注释） */
        <div ref={leadBoxRef} className={s.leadSlot} key="leadBox">
          <MetricsStrip
            res={finished.result}
            debug={isDebugResult}
            onDoubleTap={() => startFlip('hero')}
            onLongPress={longPressEditPreset}
          />
          {/*
            校准件那一趟：**两种跑法都是成功**，同一屏，只有这一句按选择分开说
            （作者 2026-10-17：「两边一样的成功，但是文案可以区别一下」）。

            ★ 这一句**摆在标题右边那一格**（`HeadNote`），不是框身里 —— 作者：
            「这一个文字提示不应该加在这个地方，应该加在标题后面。因为你加在这的话，
            会导致我的模态框高度宽度变化」。文案住 `messages.toml`（`hook.calib_done_*`），
            报告读同一组键 —— 这里只挑键。
          */}
          {finished.calibChoice !== undefined && (
            <HeadNote text={calibDoneLine(finished.calibChoice)} tone="note" />
          )}
        </div>
      ) : null
    } else {
      /*
       * 失败那屏**上面那块**（2026-11-04）：
       *
       * | 现在翻到哪一页 | 上面那一格 |
       * |---|---|
       * | 默认页（两栏事实） | **红卡 —— 老样子，一动不动** |
       * | 说明页 | **两幅俯视图**（现在 / 挪后），跟着说明一起换掉 |
       *
       * ★ 作者原话：「原本那个失败页完全不用动，它这个说明页上面的那个处理失败的 hero
       *   就要变」。所以红卡只在**默认页**摆，翻到说明就换成图 —— 那里读者要看的是
       *   "撞在哪、本来该挪到哪"，不是再说一遍"失败了"。
       * ★ 没有几何（不是撞塔 / 老回执）⇒ 说明页仍是红卡，不许摆两张空板。
       */
      lead =
        activeTab === 'note' && txnCompactFacts != null ? (
          <div ref={leadBoxRef} className={s.leadSlot} key="leadCompactMaps">
            <div className={s.compactMapsLead}>
              <CompactTowerBoards
                facts={txnCompactFacts}
                machineType={run.facts?.presetMachine ?? null}
                record={txnCompactRecord}
                compact
              />
            </div>
          </div>
        ) : activeTab === 'note' && (finished.geo != null || txnView?.geo != null) ? (
          <div ref={leadBoxRef} className={s.leadSlot} key="leadFailMaps">
            <RelocateMaps
              question={null}
              record={movedRelocation}
              geo={finished.geo}
              machineType={run.facts?.presetMachine ?? null}
            />
          </div>
        ) : (
          <div ref={leadBoxRef} className={s.leadSlot} key="leadFail">
            <ResultHero
              cancelled={finished.cancelled}
              title={
                finished.cancelled ? tr('postproc.result.stopped') : tr('postproc.result.failed')
              }
              lines={failLines}
              onLongPress={longPressEditPreset}
            />
          </div>
        )
    }
  }

  /* 替身和真胶囊同款：跑着是三颗点 + 百分比，跑完是结论。
     跑着没有替身时，卡片内容淡出后只剩空壳在缩，看着像没有收起动画。 */
  const morphCapNode =
    run.finished === null ? (
      <TitlebarChip
        icon={<Dots />}
        label={`${Math.round(
          run.progress === null ? 0 : percentOf(run.progress.step, run.progress.fractionInStep),
        )}%`}
        title=""
        ariaLabel=""
        tabIndex={-1}
      />
    ) : (
      <TitlebarChip
        icon={<OutcomeGlyph ok={run.finished.ok} />}
        label={tr(run.finished.ok ? 'postproc.chip.done' : 'postproc.chip.notDone')}
        tone={run.finished.ok ? 'accent' : 'danger'}
        title=""
        ariaLabel=""
        tabIndex={-1}
      />
    )

  /* 一页一个正文，页表决定翻页顺序；新增页只在 pageBodies 里加一条 */
  const failureNote: ReactNode = isAskingPrecision && run.question !== null ? (
    <XPrecisionChooser
      question={run.question}
      selectedId={precisionChoiceId}
      disabled={busy}
      onSelect={setPrecisionChoiceId}
      onConfirm={(id) => {
        if (!busy) answer(id)
      }}
    />
  ) : isAskingCompact && run.question !== null ? (
    <CompactTowerNote
      question={run.question}
      txn={txnRecord}
      record={txnCompactRecord}
      countdown={countdownText(run.question.deadlineUnixMs)}
    />
  ) : isCompactFail && finished != null ? (
    <CompactTowerNote
      record={txnCompactRecord}
      txn={txnRecord}
      failureMessage={
        finished.code === null
          ? finished.message
          : stripTrailingCode(finished.message, finished.code)
      }
    />
  ) : isAskingRelocate && run.question !== null ? (
    <RelocateNote
      question={run.question}
      countdown={countdownText(run.question.deadlineUnixMs)}
    />
  ) : isBoundaryFail && finished != null && finished.boundary != null ? (
    <BoundaryNote boundary={finished.boundary} machineType={facts?.presetMachine ?? null} />
  ) : isCollisionFail ? (
    <CollisionNote
      relocated={finished?.relocation?.to != null}
      conflictCount={finished?.geo?.collision?.conflictCount ?? null}
      towerAt={finished?.geo?.current ?? null}
      onGoSettings={onOpenSettings !== undefined ? goTowerSettings : undefined}
    />
  ) : (
    <RelocateDoneNote
      record={
        txnCompactMoved && txnView?.relocationRecord != null
          ? txnView.relocationRecord
          : (finished?.relocation ?? null)
      }
      ok={finished?.ok === true}
      facts={txnCompactMoved ? (compactRelocatePair?.before ?? txnCompactFacts) : null}
      compactedTopZ={txnCompactRecord?.compactedTopZ ?? null}
      onGoSettings={onOpenSettings !== undefined ? goTowerSettings : undefined}
    />
  )
  const factsBody = <FactsGroups groups={factsPageGroups} />
  const pageBodies: Partial<Record<PageTab, ReactNode>> = {
    facts: factsBody,
    fail: factsBody,
    warn: factsBody,
    note: failureNote,
    materialNote: materialFacts !== null ? <MaterialMismatchNote facts={materialFacts} /> : null,
    towerStyleNote: hasTowerStyleNote ? (
      <TowerStyleNoticeNote
        values={towerValues ?? DEFAULT_TOWER_VALUES}
        dirty={isTowerStyleAsking && towerDirty}
        savingKey={towerSavingKey}
        disabled={towerNoteLocked}
        error={towerErrorText}
        onChange={!replay ? handleTowerParamChange : undefined}
      />
    ) : null,
    supportNote: supportSettings !== null ? <SupportSettingsNote facts={supportSettings} /> : null,
    calibOld:
      hasCalibOldNotice || hasCalibAdjustNote ? (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 18, minHeight: 0 }}>
          {hasCalibOldNotice && finished?.calibTableNotice != null && (
            <CalibOldNote
              notice={finished.calibTableNotice}
              onGoCalib={onOpenCalib !== undefined ? goCalib : undefined}
            />
          )}
          {calibAdjustNote !== null && <CalibAdjustNote notice={calibAdjustNote} />}
        </div>
      ) : null,
  }
  /* 历史提问页（结果 / 停止页左下角「提问 1 / 2 / 3」翻看）：问题 hero 在上，正文下
     这块放「当时选了什么」+ 该问对应的说明/参数；不影响正在提问时的即时说明页。 */
  askedQuestions.forEach((record, index) => {
    const entry = questionMatrixEntry(record.question.questionKind)
    const detail = entry.historyBody?.(questionMatrixContext, record.question) ?? null
    pageBodies[`question-${index}` as PageTab] = (
      <div className={s.questionHistory}>
        <p className={s.questionAnswer}>
          {tr('postproc.question.answer', {
            answer: record.answerLabel ?? tr('postproc.question.unanswered'),
          })}
        </p>
        {detail}
      </div>
    )
  })
  const shownPage: PageTab = activeTab === 'fail' || activeTab === 'warn' ? 'facts' : activeTab

  const screen = (
    <Modal
      open
      size="md"
      title={showProgress ? tr('postproc.title.progress') : tr('postproc.title.result')}
      /* 文件名那一格原来是标题右边的 `s.files` —— 通用框有 `subtitle`，用它。
      预览里前面加「预览 ·」—— 一眼看出这不是真跑（页脚那枚小字之外的第二处） */
      subtitle={
        replay
          ? tr('postproc.replay.subtitle', { name: run.gcodeName })
          : preview
            ? tr('postproc.preview.subtitle', { name: run.gcodeName })
            : run.gcodeName
      }
      /* 文件名挪到标题那一行右侧，标题栏只占一行 */
      subtitleInline
      /* 点遮罩不关（全站口径 2026-10-15；跑着的时候更是如此）—— 收起来请按 Esc 或「后台运行」 */
      /* 跑着的时候连 × 都不摆 —— 那一刻没有"关掉"这个动作。
         结果那几扇也不摆（第 16~17 轮定的）：收窗走页脚「关闭」那一条明路 */
      hideClose
      /* 这一屏从标题栏胶囊长出来 / 缩回去；量不到胶囊时 morph 自己会退化为直落 */
      morph={hasChipRect()}
      morphScrimSeamless={hasPageModalOpen()}
      morphFrom={getChipRect()}
      /* 替身直接复用真胶囊的组件与样式，避免另写一套像素漂移 */
      morphCap={morphCapNode}
      bodyClass={s.scrollBody}
      boxClass={s.fixedBox}
      boxTestId="postprocess-dialog"
      scrimTestId="postprocess-scrim-bg"
      scrimActive={scrimActive}
      modalPriority={MODAL_PRIORITY_POSTPROCESS}
      /* 跑着 / 结果都能点空白收成胶囊；问句 / 需要选择的不收 */
      closeOnScrim={canCollapsePostProcess(run)}
      /* Esc 与空白同一条口径 */
      closeOnEsc={canCollapsePostProcess(run)}
      /* 点空白 / Esc = 收进标题栏胶囊（后台运行）；真收场走页脚「关闭」 */
      onClose={backgroundRun}
      footer={
        /*
         * 页脚 = **[靠左那一排] + [靠右的动作按钮]**（2026-11-04）。
         *
         * ★ 页脚是 `justify-content: flex-end`，所以"靠左"这件事只能由**第一颗元素**的
         *   `margin-right: auto` 来做。上一版把这个 auto 分散挂在翻页钮与小字 tag 上
         *   （还试过 `:has(~ …)` 判断后面还有没有小字）—— 模块类名一编译那条选择器就
         *   匹配不上，auto 全丢，整排贴着右边（作者截图：「这怎么靠右了呀」）。
         *
         *   现在结构写死：左排（翻页钮 / 回放小字 / 预览小字）包在一个 `footLead` 里，
         *   由**它**顶开；动作按钮一律排在它外面，自然靠右。
         */
        <>
          <div className={s.footLead}>
            {/*
              翻页那颗小钮（共用件 `PageToggle`）：**问句那一屏不摆** —— 那一屏
              强制停在说明页（见上面 `wantTab`），钮翻不动，摆一颗点了没反应的钮更糟。
              调试那一屏是例外：这颗钮在「信息 ↔ 说明（调试动作）」之间翻。
            */}
            {isDebug ? (
              <PageToggle
                label={tr(debugToggle.label)}
                ariaLabel={tr('postproc.page.current', { page: tr(debugToggle.label) })}
                tip={tr('postproc.page.current', { page: tr(debugToggle.label) })}
                onClick={() => setDebugFactsOpen((open) => !open)}
              />
            ) : pages.length > 1 && !isAskingRelocate && !isAskingCompact ? (
              <ResultPageToggle
                items={buildPageFanItems(pages, (tab) => pageLabel(tab))}
                activeId={activeTab}
                onSelect={(id) => {
                  const tab = pages.find((p) => p === id)
                  if (tab === undefined) return
                  /* 翻页 = 看这一页的 hero：先把"双击翻回 100%"那一态收掉，
                     否则进度 hero 会压着新页的 hero 不放 */
                  setPeek(false)
                  setPageTab(tab)
                }}
              />
            ) : null}
            {/*
              说明页（耗材 / 支撑设置）当前页上那颗「教程」小钮：跟翻页钮同一排、同一档高，
              不再塞在说明正文底部（那里超过一屏会被裁掉，要滚动才看得见）。
            */}
            {activeTab === 'materialNote' && <NoteGuideButton tutorialId="material" />}
            {activeTab === 'supportNote' && <NoteGuideButton tutorialId="support-guide" />}
            {isAskingPrecision && (
              <span className={s.previewTag}>
                {tr('postproc.v6ZCalib.selected', {
                  label:
                    run.question?.choices?.find((c) => c.id === precisionChoiceId)?.label ?? '—',
                })}
              </span>
            )}
            {replay && (
              <span className={s.previewTag}>{tr('postproc.replay.tag')}</span>
            )}
            {!replay && !preview && offerStopAndClose && (
              <span className={s.previewTag}>{tr('postproc.mismatch.tag')}</span>
            )}
          </div>
          {replay ? (
            /* 回放：真业务按钮一个都不摆，只留「关闭回放」 */
            <Btn variant="accent" onClick={finishForGood}>
              {tr('postproc.replay.close')}
            </Btn>
          ) : offerStopAndClose ? (
            /*
             * **逃生通道**（2026-10-19，作者：「出错的时候加一个停止并关闭的按钮，
             * 这样就不用管多的操作了」）。只摆这一颗 —— 报错之后那些正常按钮
             * （强制继续 / 终止 / 停止）都已经没意义，多摆一颗只会让人以为还能继续答。
             */
            <Btn variant="accent" onClick={stopAndClose}>
              {tr('postproc.stopClose')}
            </Btn>
          ) : showAsk && run.question !== null ? (
            /*
             * 那一问的按钮（2026-10-17 泛化）：**问句自带选项表就照它画**；没有就摆兜底两颗，
             * 顺序与强调位按问句种类分（调试继续优先 / 机型不匹配终止优先，见下面两支）。
             * 按钮皮肤是全站那一套（`.btn` 默认胶囊），这里不加任何 className。
             */
            isAskingPrecision ? (
              /*
               * X 校准精度：选项在中间「说明」页的 radiogroup 卡片里选（方向键/Tab/Enter），
               * 页脚明确给「终止 + 确认」两颗 —— 不能只有选项按钮，否则键盘用户无处确认/退出。
               */
              <>
                <Btn disabled={busy} onClick={() => answer('stop')}>
                  {tr('postproc.choice.stop')}
                </Btn>
                <Btn
                  variant="accent"
                  disabled={busy || precisionChoiceId === null}
                  onClick={() => {
                    if (precisionChoiceId !== null) answer(precisionChoiceId)
                  }}
                >
                  {tr('postproc.choice.confirm')}
                </Btn>
              </>
            ) : run.question.choices !== undefined && run.question.choices.length > 0 ? (
              /* `data-choices` = 「问句自带选项」那一档：页脚**允许折行**（见 `.footChoices`）。
                 ★ 原来的样子（作者 2026-10-17 截图）：两颗长按钮都不许收缩（全局
                 `button { white-space: nowrap }`），中号框装不下 ⇒ 第二颗被推出框外看不见。
                 `hint` 只是补充说明，**不再塞进按钮里**：按钮的字 = `label`，
                 后果交给 `title`（悬停可读），按钮本身短了才排得下。 */
              <span className={s.footChoices} data-choices>
                {/*
                 * ★★ **主按钮恒在右**（2026-10-18 作者：「一般来说有颜色的都在右侧的…
                 *   左边的按钮优先级低，右边的高，有背景颜色的」）。
                 * 后端给的是"主在前"（主 = `accent`），这里**稳定排序**把 accent 挪到最后
                 * ⇒ 绿按钮永远是最右那颗，别处（校准件那一问）同一份规则。
                 */}
                {[...run.question.choices]
                  .sort((a, b) => Number(a.accent === true) - Number(b.accent === true))
                  .map((c) => (
                    /* 外观 = 全站那颗 `Btn`（深浅两套都在 `ui.module.css` 里，
                       深色下 accent 是实心绿白字）；这里只**借**一个布局类让它能折行收缩。
                       `hint` 挂 `title`：后果说明不该挤在按钮上（按钮越长越排不下）。 */
                    <Btn
                      key={c.id}
                      variant={
                        c.id === 'force-print'
                          ? isTowerStyleAsking && effectiveTowerStyle === 'slicer'
                            ? 'accent'
                            : 'danger'
                          : c.accent ? 'accent' : 'default'
                      }
                      className={s.choiceBtn}
                      disabled={busy || towerNoteLocked}
                      title={c.hint}
                      onClick={() => answer(c.id)}
                    >
                      {c.id === 'force-print' &&
                      isTowerStyleAsking &&
                      effectiveTowerStyle === 'slicer'
                        ? tr('postproc.choice.continue')
                        : c.label}
                    </Btn>
                  ))}
              </span>
            ) : run.question.questionKind === 'debug-plan' ? (
              /*
               * 调试那一问：**继续优先**（这一趟只是去试位置，继续占强调位、放最右），
               * 但钮面写「开始测试」—— 这一屏不是"预设对不上还硬跑"，说「强制继续」
               * 会把它读成一次普通后处理。
               */
              <>
                <Btn disabled={busy} onClick={() => answer('stop')}>
                  {tr('postproc.choice.stop')}
                </Btn>
                <Btn variant="accent" disabled={busy} onClick={() => answer('keep')}>
                  {tr('postproc.choice.debugKeep')}
                </Btn>
              </>
            ) : (
              /*
               * 机型不匹配：维持老口径 —— 强制继续不强调、终止占强调位
               * （第 9~11 轮定的：不匹配还硬跑会出事，强调位留给人先看清再决定）。
               */
              <>
                <Btn variant="danger" disabled={busy} onClick={() => answer('keep')}>
                  {tr('postproc.choice.keep')}
                </Btn>
                <Btn variant="accent" disabled={busy} onClick={() => answer('stop')}>
                  {tr('postproc.choice.stop')}
                </Btn>
              </>
            )
          ) : running ? (
            <>
              <Btn disabled={busy} onClick={() => act(() => api.cancelPostProcess())}>
                {tr('postproc.stop')}
              </Btn>
              <Btn variant="accent" onClick={backgroundRun}>
                {tr('postproc.background')}
              </Btn>
            </>
          ) : (
            <>
              <Btn onClick={finishForGood}>{tr('tabs.close')}</Btn>
              <Btn
                variant={canFixSetting ? 'default' : 'accent'}
                onClick={() => {
                  /* 收成左上角那枚「已完成」再跳报告页 —— 这一趟不真关，点胶囊能翻回来 */
                  backgroundRun()
                  onOpenReport()
                }}
              >
                {tr('postproc.openReport')}
              </Btn>
              {canFixSetting && (
                <Btn variant="accent" onClick={goFixSettings}>
                  {tr('postproc.goSettings')}
                </Btn>
              )}
            </>
          )}
        </>
      }
    >
      <div
        className={s.body}
        data-fail={finished !== null && !finished.ok ? 'true' : undefined}
        data-boundary={isBoundaryFail && activeTab === 'note' ? 'true' : undefined}
      >
        {lead}
        {/*
         * 事实表**从开场就在**（2026-10-14 作者截图：「下面的内容那些字段它可以显示出来呀，
         * 只是参数你留空或者用 -」）。
         *
         * 原来是 `facts !== null && …`：开场那一瞬钩子的 `Hello` 先到、`facts` 还没到，
         * 整块两栏事实都不渲染 ⇒ 框里一条孤零零的 hero，等事实到齐才"啪"地长开 ——
         * 那一下就是作者说的闪（框身已经定高，但框内空一块更难看）。
         * 口径反过来：**框一打开就是完整的**，没到手的值一律 `—`（两组里每一格都有固定标签，
         * 所以不会"少一格"，只会有"暂时是 —"），值到了原地换掉。
         */}
        {isDebug ? (
          /*
           * 调试那两屏：下方**默认摆信息**（机型与切片 / 结果读数），左下角那颗钮翻到
           * 「说明」（调试动作 / 测试范围，一行一项才读得全）。
           */
          debugFactsOpen ? (
            <FactsGroups groups={factsPageGroups} />
          ) : debugPageGroups.length > 0 ? (
            <FactsGroups groups={debugPageGroups} />
          ) : null
        ) : pages.length > 1 ? (
          /* 只渲染当前页：几页叠着时隐藏页仍可能被子元素自己的样式翻出来，直接不挂最稳 */
          <div className={s.relocateSlot} data-page={shownPage}>
            {pageBodies[shownPage] ?? null}
          </div>
        ) : (
          pageBodies[shownPage] ?? null
        )}
        {/*
         * 内核那几条警告**不在这儿**：它们住在上面那张 hero 卡里（`NoticeHero`，警告页）——
         * 作者 2026-11-08：「这样就不用说上面也显示错误、下面也显示错误」。
         *
         * 这一格只剩**一句**的提示（答晚了 / 校准那趟的跑法），走 `HeadNote` 的标题右边。
         */}
        {err !== null && <HeadNote text={err} tone="error" />}
      </div>
    </Modal>
  )

  /*
   * 这一屏只铺**内容区**（`.stage`），标题栏不归它管 —— 标题栏是 99999，永远最上，
   * 拖窗 / 页签 / 窗控键都照旧。
   *
   * 内容区这一层两态都是 97：压过普通模态框（40）、参数弹窗（70）、页面里点开的
   * 放大层（91）、普通模态框里的放大层（95）与通知（96）；只有从后处理内部点开的
   * 放大层（99）与嵌套教程（98）压过它，但同样盖不到标题栏。
   * 窗口四边那圈命中条（93）在它之上，跑着的时候窗口大小照旧改得动。
   */
  return (
    <div ref={layerRef} className={s.layer} data-testid="postprocess-layer">
      {screen}
    </div>
  )
}
