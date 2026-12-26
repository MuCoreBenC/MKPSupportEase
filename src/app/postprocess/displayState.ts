/*
 * 后处理那一屏的**唯一显示状态机**。
 *
 * 原来 `dismissed / parked / forcedOpen / quietUntil / dismissedRef / parkedRef`
 * 各管一半，收起动画又把业务状态拖到 540ms 后才写：处理中收起时胶囊不能及时出现，
 * 若这期间结论到达，FINISHED 回调又按旧 ref 判成"没收起"，胶囊就彻底没了。
 *
 * 现在只有一个 state 和一个 reducer：
 *
 *   foreground ──collapse──> collapsing ──settle──> background / parked / closed
 *        ↑                      │                        │
 *        └──────── reopen ──────┴────────────────────────┘
 *
 * · collapsing：框还在屏上播 morph，但胶囊状态已经生效（进度要及时出现）；
 * · background：收起态，跑着显示进度胶囊，结论带 60 秒；
 * · parked：停驻态，结论胶囊不过期；
 * · closed：真收场，框和胶囊都没了。
 *
 * 问句不写进 phase：它是 `run.question` 的派生覆盖，见 `screenHidden/chipVisible`。
 */

export type PostProcessPhase = 'foreground' | 'collapsing' | 'background' | 'parked' | 'closed'
export type CollapseTarget = 'background' | 'parked' | 'closed'

export interface PostProcessDisplayState {
  phase: PostProcessPhase
  /** 这次收起最终落到哪儿；reopen 后保留，供下一次收起沿用 */
  returnTo: CollapseTarget
  /** 结论胶囊的 60 秒到期时刻；parked / closed 恒 null */
  quietUntil: number | null
}

export type PostProcessDisplayAction =
  | { type: 'start'; silent: boolean }
  | { type: 'collapse'; target: CollapseTarget }
  | { type: 'settle' }
  | { type: 'reopen' }
  | { type: 'close' }
  | { type: 'finish'; now: number; silent: boolean; failure?: boolean }
  | { type: 'question' }
  | { type: 'silentChanged'; silent: boolean; finished: boolean; now: number }

export const initialDisplayState: PostProcessDisplayState = {
  phase: 'foreground',
  returnTo: 'background',
  quietUntil: null,
}

export const RESULT_KEEP_MS = 60_000

export function displayReducer(
  state: PostProcessDisplayState,
  action: PostProcessDisplayAction,
): PostProcessDisplayState {
  switch (action.type) {
    case 'start':
      return {
        phase: action.silent ? 'background' : 'foreground',
        returnTo: 'background',
        quietUntil: null,
      }

    case 'collapse':
      return { phase: 'collapsing', returnTo: action.target, quietUntil: null }

    case 'settle':
      if (state.phase !== 'collapsing') return state
      return {
        ...state,
        phase: state.returnTo,
        quietUntil: state.returnTo === 'closed' ? null : state.quietUntil,
      }

    case 'reopen':
      return { ...state, phase: 'foreground', quietUntil: null }

    case 'close':
      return { phase: 'closed', returnTo: 'closed', quietUntil: null }

    case 'finish': {
      if (state.phase === 'closed' || state.returnTo === 'closed') return state
      /*
       * 失败（非取消）是「现场」：无论之前是后台、停驻还是收起中，结论一到就回到
       * 前台把结果框弹出来 —— 只剩右上角一枚失败胶囊等于把现场藏了。
       * 用户主动点过「关闭」（closed）才不再把框叫回来。
       */
      if (action.failure === true) {
        return { ...state, phase: 'foreground', quietUntil: null }
      }
      if (state.returnTo === 'parked') return { ...state, quietUntil: null }
      /*
       * 收起中 / 已在后台 / 静默档 ⇒ 结论只留胶囊，绝不把框顶回来。
       * 这一条不读任何 ref： collapse 起手时 phase 已经是 collapsing，
       * 所以 morph 那一秒里到达的 FINISHED 不会漏掉。
       */
      if (action.silent || state.phase !== 'foreground') {
        return {
          ...state,
          phase: action.silent && state.phase === 'foreground' ? 'background' : state.phase,
          quietUntil: action.now + RESULT_KEEP_MS,
        }
      }
      return state
    }

    case 'question':
      /* 问句期间胶囊让位给框；问句收掉后按原 phase 回来，不重新计时 */
      return state.quietUntil === null ? state : { ...state, quietUntil: null }

    case 'silentChanged': {
      if (action.silent) {
        if (state.phase === 'foreground' || state.phase === 'collapsing') {
          return {
            ...state,
            phase: state.phase === 'collapsing' ? state.phase : 'background',
            quietUntil: action.finished ? action.now + RESULT_KEEP_MS : null,
          }
        }
        return state
      }
      /* 静默 → GUI：把这一趟叫回屏上；停驻档保持停驻 */
      if (state.phase === 'background' && state.returnTo !== 'parked') {
        return { ...state, phase: 'foreground', quietUntil: null }
      }
      return state.quietUntil === null ? state : { ...state, quietUntil: null }
    }
  }
}

/** 模态框该不该收着。collapsing 仍在屏上播 morph；问句一律露面。 */
export function screenHidden(s: PostProcessDisplayState, questionOpen: boolean): boolean {
  if (questionOpen) return false
  return s.phase !== 'foreground' && s.phase !== 'collapsing'
}

/**
 * 标题栏真胶囊该不该在。
 *
 * collapsing 期间由 morph 替身画那枚飞行中的胶囊；真胶囊必须等 settle 后才出现，
 * 否则标题栏会同时出现两枚「已完成」（作者 2026-12-07 截图）。
 * 业务状态在 collapse 起手已经进后台，进度数据不会因此丢失。
 */
export function chipVisible(s: PostProcessDisplayState, questionOpen: boolean): boolean {
  if (questionOpen) return false
  return s.phase === 'background' || s.phase === 'parked'
}

/** 停驻意图：reopen 时不清，下一次收起仍回到 parked */
export function isParked(s: PostProcessDisplayState): boolean {
  return s.returnTo === 'parked' && s.phase !== 'closed'
}
