/*
 * 后处理那一屏的几处判据（纯函数，便于回归）。
 *
 * 五件事：
 *   · 结果态「取什么值」：失败 / 取消时「预估打印时间」右侧给「—」，不拿切片器自报的顶上；
 *   · 「去设置」后收成右上角胶囊，**直到用户点「关闭」才消失**（不套 60 秒过期）；
 *   · 这一屏演到哪一幕（开场 / 问 / 完成）—— 在设置页上「完成」什么时候折成胶囊；
 *   · 这一屏是不是**正在等回答**（等回答时窗口自动置顶那一条认它）；
 *   · 这一屏现在收着没有（有问句就一律露面，静默档也收不住）。
 *
 * ★ 为什么单独成件：这些原本都住在组件文件里（`PostProcessModal.tsx` /
 *   `PostProcessChip.tsx` / `App.tsx`），判据塞进去就只能靠肉眼复核；抽成纯函数才写得了
 *   自动化回归，而"失败时给横杠""停驻不过期""什么时候折成胶囊"正好是最容易在后续改版里
 *   被顺手改回来的。
 */

import type { PostProcessFinished, PostProcessRun } from '../../api/contract'

export interface EstimatedPrintTimeInput {
  finished: PostProcessFinished
  /**
   * 内核**重算**出来的秒数（`result.printTimeSeconds`）—— 成功那趟才有，
   * 而且常常是后到的（`postprocess-print-time` 事件），先摆切片器自报的那格顶着。
   */
  resultSeconds?: number
  /**
   * 开场事实里「切片器自报」的秒数（`facts.slicerPrintTimeSeconds`）——
   * **输入头里的老话**。失败 / 取消那一趟没有重算值，也**不许**拿它顶上
   * （作者截图里失败屏那句「1 小时 58 分」就是这么来的），只能给「—」。
   */
  slicerSeconds?: number
}

/**
 * 「预估打印时间」这一格的秒数；`undefined` = 右侧摆「—」。
 *
 * 判据只看结论：失败 / 取消 ⇒ `undefined`（**行还在**，只是右侧不给数）；
 * 成功 ⇒ 内核重算的优先，还没算出来就先摆切片器自报的。
 *
 * 跑着 / 问句那两扇不归这条管：那里摆的本来就是切片器自报的那一格，且没有结论。
 */
export function estimatedPrintTimeSeconds(input: EstimatedPrintTimeInput): number | undefined {
  const { finished } = input
  if (!finished.ok || finished.cancelled) return undefined
  return input.resultSeconds ?? input.slicerSeconds
}

export interface ChipState {
  run: PostProcessRun | null
  /** `PostProcessRunView.dismissed`（已含静默档派生） */
  dismissed: boolean
  quietUntil: number | null
  /** 60 秒那一档到点了没有（`PostProcessChip.useRunExpiry` 算出来的） */
  expired: boolean
  /** 「去设置」停驻标志；回放 / 预览那份手写 view 没有它 */
  parked?: boolean
}

/**
 * 右上角那枚胶囊摆不摆。
 *
 * 三档：
 *   · 跑着 + 收起         ⇒ 三颗点 + 百分比（老口径，没动）
 *   · 跑完 + 60 秒计时内   ⇒ 结论胶囊，到点自己消失（静默档 / 普通「后台运行」）
 *   · 跑完 + **停驻**      ⇒ 结论胶囊常驻，既不看 `quietUntil` 也不看 `expired`
 *
 * ★ 停驻还要 `dismissed`：用户点胶囊把模态框翻回来时，胶囊自己收起，
 *   不该两处同框。真正撤掉停驻只有 `close`（用户点「关闭」）或下一趟开场。
 */
export function showsPostProcessChip(s: ChipState): boolean {
  if (s.run === null) return false
  if (s.run.finished === null) return s.dismissed
  const parkedAway = s.parked === true && s.dismissed
  return parkedAway || (s.quietUntil !== null && !s.expired)
}

/**
 * **这一屏现在收着没有** —— 模态框渲不渲染的唯一判据。
 *
 * 三条来路都要算进来：
 *   · `dismissed` —— 用户自己点过「后台运行」/「关闭」；
 *   · `silent` —— 设置页选了静默（它让这一屏**根本不弹**，除非用户点过胶囊）；
 *   · `questionOpen` —— **有问句挂着**（`run.question !== null`；钩子收掉它时归零）。
 *
 * ★ 有问句就一律露面（2026-11-18 作者：「就算我开静默，只要有提问它就需要拉起来……
 *   不然用户都不知道」）。它压过静默，也压过"用户点过后台运行"—— 那一问没人答，
 *   钩子两分钟后就按"不跑"收场，人却从头到尾不知道有人问过他。
 * ★ `forcedOpen` 只认**用户点胶囊**那一下：静默档下他要看。
 */
export interface ScreenAwayInput {
  /** 用户自己把这一屏收起来了（「后台运行」/「关闭」） */
  dismissed: boolean
  /** 静默档（设置页「后处理模式」） */
  silent: boolean
  /** 静默档下用户点过右上角那枚胶囊 */
  forcedOpen: boolean
  /** 有问句挂着 —— 钩子正在等人答 */
  questionOpen: boolean
}

export function screenDismissed(i: ScreenAwayInput): boolean {
  if (i.questionOpen) return false
  return i.dismissed || (i.silent && !i.forcedOpen)
}

/* ---- 这一屏演的是哪一幕 / 在设置页上怎么折成胶囊 ---- */

/**
 * 后处理这一屏的幕。只分三档：
 *
 *   · `opening`  —— 开场 / 跑着（hero 进度、自动终止倒计时）
 *   · `question` —— 等答复（机型不匹配、点位测试、校准件选择、挪塔）
 *   · `finished` —— 完成（结果四格、警告页、失败页）
 */
export type PostProcessScene = 'opening' | 'question' | 'finished'

/** 这一趟现在演到哪一幕；`null` = 没有这一趟（用户收起来那一笔另算，见 `dismissed`） */
export function postProcessScene(run: PostProcessRun | null): PostProcessScene | null {
  if (run === null) return null
  if (run.finished !== null) return 'finished'
  return run.question === null ? 'opening' : 'question'
}

/**
 * 这一屏能不能被"点空白 / Esc / 顶栏页签"收成胶囊。
 *
 * 跑着与结果态都能收；**问句 / 需要选择的警告态不收** —— 那类屏还在等人拍板，
 * 顺手收走就等于把选择藏起来（作者 2026-12-07 口径）。
 */
export function canCollapsePostProcess(run: PostProcessRun | null): boolean {
  return run !== null && postProcessScene(run) !== 'question'
}

/**
 * **这一屏正在等用户回答吗** —— 「等回答时置顶窗口」那一条的判据（2026-11-17）。
 *
 * 那一屏是切片器拉起来问一句的：用户切回切片器看图 / 摆模型时它会被盖住，
 * 两分钟没人答就按"不跑"收场 —— 人根本没看见。所以只要还有待答的问句、
 * 而这一屏又真在屏上（没被收进右上角胶囊），窗口就该浮起来。
 *
 * ★ 判据只有「幕是 `question` + 没收起」：`run.question` 由钩子收掉（答完 / 终止 /
 *   超时）那一刻归零，wire 上没有第二条"正在等"的字段。
 * ★ 开发台「预览」那一趟不置顶：它不是真钩子在等，浮上来只会挡着切片器。
 */
export function asksForAnswer(run: PostProcessRun | null, dismissed: boolean): boolean {
  if (dismissed) return false
  if (run?.preview === true) return false
  return postProcessScene(run) === 'question'
}
