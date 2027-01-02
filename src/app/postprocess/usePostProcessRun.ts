/*
 * 后处理那一趟的**事件订阅壳**。
 *
 * 快照**不许盖掉**事件已经写进去的东西（读是异步的，事件可能更快）：用 `prev ?? snap`。
 *
 * # 窗口是常驻的
 *
 * 钩子跑完就退，但**这一屏不自动关**、窗口也留着（下次切片复用同一个窗口）——
 * 所以"用户关掉这一屏"得记一笔，否则下一次读快照又把它顶回来。
 * 只有 `postprocess-started`（新一趟的开场）才把那一笔清掉。
 *
 * # 显示状态不在这里散着管
 *
 * `dismiss / park / quietUntil / forcedOpen` 原来各写一半，收起动画又把业务状态
 * 拖到 540ms 后，结果事件一来就容易把胶囊判丢。现在全部交给 `displayState.ts`
 * 的唯一 reducer：这个 hook 只把事件翻成 action。
 *
 * 事件名住 `./events`（与 Rust 侧 `hook_ui` 那几个常量同名的那一份）——
 * **报告页也认 `finished` 那一条**（跑完自己重读一遍），所以字面量只许有那一处。
 */

import { useCallback, useEffect, useReducer, useRef, useState } from 'react'

import { api, listen } from '../../api'
import type {
  PostProcessFacts,
  PostProcessFinished,
  PostProcessPrintTime,
  PostProcessProgress,
  PostProcessQuestion,
  PostProcessRun,
  PostProcessStarted,
} from '../../api/contract'

import {
  POSTPROCESS_FACTS as FACTS_EVENT,
  POSTPROCESS_FINISHED as FINISHED_EVENT,
  POSTPROCESS_PRINT_TIME as PRINT_TIME_EVENT,
  POSTPROCESS_PROGRESS as PROGRESS_EVENT,
  POSTPROCESS_QUESTION as QUESTION_EVENT,
  POSTPROCESS_STARTED as STARTED_EVENT,
} from './events'
import {
  RESULT_KEEP_MS,
  chipVisible,
  displayReducer,
  initialDisplayState,
  isParked,
  screenHidden,
  type CollapseTarget,
} from './displayState'

/** 静默档下，结论那枚胶囊在标题栏留多久（毫秒）。 */
export const SILENT_KEEP_MS = RESULT_KEEP_MS

export interface PostProcessRunView {
  /** 现在这一趟（**不看用户关没关** —— 后台那条窄条要它）；`null` = 这一趟还没来过 */
  run: PostProcessRun | null
  /** 模态框现在该不该收着（collapsing 仍在屏上播 morph） */
  dismissed: boolean
  /** 标题栏胶囊现在该不该在（collapsing 起手就有，进度不用等 morph 结束） */
  chipVisible?: boolean
  /** 当前问句已经被用户点过选项（钩子还没来得及把 question 清掉） */
  questionAnswered?: boolean
  /** 用户提交了当前问句的答复：先记下“已作答”，允许在钩子清理前收起后台 */
  markQuestionAnswered?: () => void
  sinceMs: number | null
  /** 立即收起（不播 morph；回放 / 预览那份手写 view 也用这一支） */
  dismiss: () => void
  /** 收起起手：业务状态立刻进 collapsing，动画结束再 settle（回放 view 可不实现） */
  beginCollapse?: (target: CollapseTarget) => void
  /** morph 结束落位（回放 view 可不实现） */
  settleCollapse?: () => void
  /** 点胶囊把那一屏叫回来 */
  reopen: () => void
  /** 立即停驻 */
  park: () => void
  /** 真收场 */
  close: () => void
  silent: boolean
  quietUntil: number | null
  /** 停驻意图（reopen 不清，下一次收起仍回 parked） */
  parked?: boolean
}

/** 同一问在事件重放里用「种类 + 截止时刻 + 正文」认身份（与弹窗内部的 questionKeyOf 同构）。 */
export function postProcessQuestionKey(q: PostProcessQuestion): string {
  return `${q.questionKind}|${q.deadlineUnixMs ?? 0}|${q.text}`
}

/** 当前问句是否还需要界面露面（已作答、等钩子清理的那段不算“待答”）。 */
export function questionOpenFor(
  run: PostProcessRun | null,
  answeredQuestionKey: string | null,
): boolean {
  return run?.question != null && postProcessQuestionKey(run.question) !== answeredQuestionKey
}

/** 当前问句是否刚被用户答过、钩子还没把 question 清掉。 */
export function questionAnsweredFor(
  run: PostProcessRun | null,
  answeredQuestionKey: string | null,
): boolean {
  return run?.question != null && postProcessQuestionKey(run.question) === answeredQuestionKey
}

export function usePostProcessRun(silent = false): PostProcessRunView {
  const [run, setRun] = useState<PostProcessRun | null>(null)
  /*
   * 静默档可能首帧就是 true（缓存命中）：没有 STARTED 事件时不能停在 foreground，
   * 否则只有快照的一趟会在静默档里自己弹出来。
   */
  const [display, dispatch] = useReducer(displayReducer, {
    ...initialDisplayState,
    phase: silent ? 'background' : 'foreground',
  })
  const [sinceMs, setSinceMs] = useState<number | null>(null)
  /**
   * 用户已经提交过当前问句的答复。钩子在收到答复后还会把 question 挂在 run 上直到下一问 /
   * 结算才清；没有这一格时，后台运行会被 canCollapsePostProcess 里的“有问句”挡住。
   */
  const [answeredQuestionKey, setAnsweredQuestionKey] = useState<string | null>(null)

  /* 事件回调只装一次，不能闭包旧值 */
  const silentRef = useRef(silent)
  silentRef.current = silent
  const runRef = useRef(run)
  runRef.current = run
  const questionOpen = questionOpenFor(run, answeredQuestionKey)
  const questionAnswered = questionAnsweredFor(run, answeredQuestionKey)

  const prevSilent = useRef(silent)
  useEffect(() => {
    if (prevSilent.current === silent) return
    prevSilent.current = silent
    dispatch({
      type: 'silentChanged',
      silent,
      finished: runRef.current?.finished != null,
      now: Date.now(),
    })
  }, [silent])

  const sawRun = useRef(false)

  useEffect(() => {
    let alive = true
    const offs: (() => void)[] = []
    /** 所有事件订阅的就绪凭据 —— 全挂上之后才补推，杜绝「补推先于订阅」的缝 */
    const ready: Promise<unknown>[] = []
    const track = <T,>(p: Promise<T>): Promise<T> => {
      ready.push(p)
      return p
    }

    const snapshotDone = api
      .getPostProcessRun()
      .then((snap) => {
        if (!alive) return
        const first = !sawRun.current
        if (snap !== null) sawRun.current = true
        setRun((prev) => prev ?? snap)
        /*
         * 窗口被钩子拉起时事件可能掉进「前端还没订阅」的缝：快照里已经是一场失败
         * 时也要把它拉回前台（`finish` 的失败分支），不能只留一枚胶囊。
         */
        if (
          first &&
          snap !== null &&
          snap.finished !== null &&
          !snap.finished.ok &&
          !snap.finished.cancelled
        ) {
          dispatch({ type: 'finish', now: Date.now(), silent: silentRef.current, failure: true })
        }
        if (snap !== null && snap.question !== null && !snap.questionEmitted) {
          void api.replayPostProcessQuestion().catch(() => {
            /* 补推失败不致命：钩子那侧超时照样会把结论送来 */
          })
        }
      })
      .catch((err: unknown) => {
        console.error('[postprocess] 读那一趟的快照失败', err)
      })

    const bind = <T,>(event: string, apply: (prev: PostProcessRun, payload: T) => PostProcessRun) => {
      track(listen<T>(event, (payload) => {
        if (!alive) return
        setRun((prev) => (prev === null ? prev : apply(prev, payload)))
      })).then((off) => {
        if (alive) offs.push(off)
        else off()
      })
    }

    track(listen<PostProcessStarted>(STARTED_EVENT, (started: PostProcessStarted) => {
      if (!alive) return
      sawRun.current = true
      setRun({
        presetName: started.presetName,
        gcodeName: started.gcodeName,
        facts: null,
        question: null,
        progress: null,
        finished: null,
        preview: started.preview,
        questionEmitted: false,
      })
      setSinceMs(Date.now())
      setAnsweredQuestionKey(null)
      dispatch({ type: 'start', silent: silentRef.current })
    })).then((off) => {
      if (alive) offs.push(off)
      else off()
    })

    bind<PostProcessFacts>(FACTS_EVENT, (prev, facts) => ({ ...prev, facts }))
    bind<PostProcessProgress>(PROGRESS_EVENT, (prev, progress) => ({ ...prev, progress }))

    track(listen<PostProcessQuestion>(QUESTION_EVENT, (question) => {
      if (!alive) return
      setRun((prev) => (prev === null ? prev : { ...prev, question }))
      setAnsweredQuestionKey((prev) => (prev === postProcessQuestionKey(question) ? prev : null))
      dispatch({ type: 'question' })
    })).then((off) => {
      if (alive) offs.push(off)
      else off()
    })

    bind<PostProcessFinished>(FINISHED_EVENT, (prev, finished) => ({
      ...prev,
      finished,
      question: null,
    }))
    track(listen<PostProcessFinished>(FINISHED_EVENT, (finished) => {
      if (!alive) return
      setAnsweredQuestionKey(null)
      dispatch({
        type: 'finish',
        now: Date.now(),
        silent: silentRef.current,
        failure: !finished.ok && !finished.cancelled,
      })
    })).then((off) => {
      if (alive) offs.push(off)
      else off()
    })

    bind<PostProcessPrintTime>(PRINT_TIME_EVENT, (prev, payload) => {
      if (prev.finished === null) return prev
      return {
        ...prev,
        finished: {
          ...prev.finished,
          result: { ...(prev.finished.result ?? {}), printTimeSeconds: payload.totalSeconds },
        },
      }
    })

    void Promise.all([snapshotDone, ...ready]).then(() => {
      if (!alive) return
      /*
       * 订阅全部就绪后补推一次整趟（开场 → 进度 → 问句 → 结论）：
       * 既补「开场掉进订阅缝」，也补「快照已读到一趟、但 Finished 落在订阅缝里」
       * —— 后者会让界面永远停在 95%「写回文件」。状态一个都不动，只是重放事件。
       */
      void api.replayPostProcessRun().catch(() => {
        /* 补推失败不致命：后面每一条进度仍是正常事件，Rust 侧断连也有终态收敛 */
      })
    })

    return () => {
      alive = false
      for (const off of offs) off()
    }
  }, [])

  const beginCollapse = useCallback((target: CollapseTarget) => {
    dispatch({ type: 'collapse', target })
  }, [])

  const settleCollapse = useCallback(() => {
    dispatch({ type: 'settle' })
  }, [])

  const dismiss = useCallback(() => {
    dispatch({ type: 'collapse', target: 'background' })
    dispatch({ type: 'settle' })
  }, [])

  const park = useCallback(() => {
    dispatch({ type: 'collapse', target: 'parked' })
    dispatch({ type: 'settle' })
  }, [])

  const close = useCallback(() => {
    dispatch({ type: 'close' })
  }, [])

  const reopen = useCallback(() => {
    dispatch({ type: 'reopen' })
  }, [])

  const markQuestionAnswered = useCallback(() => {
    const q = runRef.current?.question
    if (q != null) setAnsweredQuestionKey(postProcessQuestionKey(q))
  }, [])

  return {
    run,
    dismissed: screenHidden(display, questionOpen),
    chipVisible: chipVisible(display, questionOpen),
    questionAnswered,
    markQuestionAnswered,
    sinceMs,
    dismiss,
    beginCollapse,
    settleCollapse,
    reopen,
    silent,
    quietUntil: display.quietUntil,
    parked: isParked(display),
    park,
    close,
  }
}
