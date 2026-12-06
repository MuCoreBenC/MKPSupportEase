/*
 * 后处理 12 步的**显示口径**：中文名 + 全局百分比权重。
 *
 * 为什么住界面：内核只给稳定 id（`input` / `pass1`…）与**步内**比例 ——
 * "怎么把它读成给人看的进度"是界面的事（边界写在 `crates/postprocess/src/pipeline/progress.rs`
 * 的模块头：显示名与全局百分比**只允许存在于 UI 一处**）。
 *
 * 权重是**体感**不是测量：两次 pass 是绝对大头（一条 G-code 逐行过两遍），
 * 其余是解析与收尾。进度事件（`ProgressEvent`）这条通道不带耗时 —— 逐阶段耗时是
 * 另一条账（`ProcessResult.step_timings` → 执行记录的 `pipeline[]`），报告页才显示它。
 *
 * 2026-10-26：步名改走字典（`postproc.steps.*`），`stepName` 收 `tr` 首参。
 * 与报告页那套 `report.step.*` **不合并** —— 报告页要的是"这一步花了多久、成没成"，
 * 那是另一套词（见 `PageReport` 里那份表），只是恰好同名。
 */

import type { StringKey, Tr } from '../../i18n'

export interface StepView {
  id: string
  name: StringKey
  /** 全局权重（百分比）—— 十二项加起来恰好 100 */
  weight: number
}

export const STEPS: StepView[] = [
  { id: 'input', name: 'postproc.steps.input', weight: 1 },
  { id: 'config', name: 'postproc.steps.config', weight: 1 },
  { id: 'machine-detect', name: 'postproc.steps.machineDetect', weight: 1 },
  { id: 'parse', name: 'postproc.steps.parse', weight: 2 },
  { id: 'support', name: 'postproc.steps.support', weight: 5 },
  { id: 'collision', name: 'postproc.steps.collision', weight: 5 },
  { id: 'calib-check', name: 'postproc.steps.calibCheck', weight: 1 },
  { id: 'pass1', name: 'postproc.steps.pass1', weight: 38 },
  { id: 'pass2', name: 'postproc.steps.pass2', weight: 38 },
  { id: 'calibration', name: 'postproc.steps.calibration', weight: 3 },
  { id: 'write', name: 'postproc.steps.write', weight: 4 },
  { id: 'printtime', name: 'postproc.steps.printtime', weight: 1 },
]

/** 报告页与工作台共用；真值仍是 `STEPS`，不再各写一张 id→文案表。 */
export const STEP_NAME_KEYS: Record<string, StringKey> = Object.fromEntries(
  STEPS.map((step) => [step.id, step.name]),
)

/**
 * 阶段 id → 这一步的名字。**认不出的 id 照原样显示** —— 内核加了新步骤时，
 * 界面宁可显示一个英文 id，也不装作认识它（那会显示成错的阶段名）。
 */
export function stepName(tr: Tr, id: string): string {
  const step = STEPS.find((s) => s.id === id)
  return step === undefined ? id : tr(step.name)
}

/**
 * 全局百分比（`0..100`）。
 *
 * `fractionInStep = null`（这一步此刻给不出比例）⇒ 算这一步的**起点** ——
 * 宁可少走一点也不虚报：进度条冲到 95% 再卡住那种错觉，就是虚报出来的。
 */
export function percentOf(id: string, fractionInStep: number | null): number {
  const at = STEPS.findIndex((s) => s.id === id)
  if (at < 0) return 0
  let done = 0
  for (let i = 0; i < at; i += 1) done += STEPS[i].weight
  return Math.min(100, done + STEPS[at].weight * (fractionInStep ?? 0))
}
