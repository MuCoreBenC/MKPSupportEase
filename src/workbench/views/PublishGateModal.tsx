/**
 * 发布闸 + 发布回执 —— 点【发布】之前先过闸，点完**就地**把结果留在原地。
 *
 * # 它是什么
 *
 * 两段视图，同一屏：
 *
 * ```text
 * ① 发布闸（点【发布】先到这里）
 *    十五项检查逐项打勾，**全绿才允许往下走**（作者定的硬规矩：任何一项 Blocker 红了，
 *    绝对不进 commit / push / PR）。
 *
 * ② 发布回执（人点了「确认发布」之后就地切过来）
 *    阶段链：发布检查 → 生成 → 提交 <sha> → 推送 → PR #27 → CI → 合并
 *    + PR 地址（可点，交给系统浏览器）+【合并】（squash，二次确认）
 * ```
 *
 * ★ 界面在这里**只负责画，不负责判**：闸的整份结果来自 `wb_publish_audit`，
 * 回执的每个阶段来自 `wb_publish` 返回的 `PublishTxReport`（Rust 的
 * `audit::publish_audit` / `publish_tx::run` —— 与 `cargo test` 判据调的是同一批函数）。
 * 前端**不许**自己再实现一套检查：那正是这把刀要治的老病根 —— 两边各算一遍，
 * 各自看着都对，然后发布了不该发布的东西。
 *
 * # 合并的口径（作者 2026-10-04 拍）
 *
 * 一律 **squash**；**不强制等 CI** —— CI 没跑完 / 已经红了都在这里**说清楚再二次确认**，
 * 决定权在人（后端只照做，不重复设闸）。合完回读一份真状态，`Merged` 就是 `Merged`。
 *
 * # 左边那列状态
 *
 * `Skipped` 画成**虚线的灰**，不画成绿勾 —— 它说的是「这一项今天还没跑」。
 * 把"没实现"画成通过，比画成红叉更危险（作者定的分档口径）。
 */

import { useCallback, useEffect, useState } from 'react'

import { isAppError, wb } from '../api'
import type {
  AuditItem,
  AuditStatus,
  ChangeSummary,
  FileChange,
  MirrorSync,
  PublishAudit,
  PublishStage,
  PublishTxReport,
  RemoteReview,
} from '../api'
import ModalC14 from '../c14/ModalC14'
import c from '../c14.module.css'
import s from './PublishGateModal.module.css'

/** 四态各画成一个词。`pass` 是"跑过了、没问题"，`skipped` 是"今天没跑"—— 两件事 */
const STATUS_TEXT: Record<AuditStatus, string> = {
  pass: '通过',
  fail: '未通过',
  warn: '待留意',
  skipped: '未实现',
}

const STATUS_CLASS: Record<AuditStatus, string> = {
  pass: s.stPass,
  fail: s.stFail,
  warn: s.stWarn,
  skipped: s.stSkipped,
}

/** 一行底色：红的压过黄的，虚线留给"没跑" */
function rowClass(i: AuditItem): string {
  if (i.status === 'fail') return `${s.row} ${s.rowFail}`
  if (i.status === 'warn') return `${s.row} ${s.rowWarn}`
  if (i.status === 'skipped') return `${s.row} ${s.rowSkipped}`
  return s.row
}

/** 排序：红的、黄的在前（要人先看），其余照后端给的编号顺序 */
function rankOf(i: AuditItem): number {
  if (i.status === 'fail') return 0
  if (i.status === 'warn') return 1
  return 2
}

/** 一行里的文件清单：最多摊这么多个，多的折成一句 */
const FILE_CAP = 6

/* ---------- 回执：阶段链 ---------- */

/** 阶段名次 —— 回执按它把每一格画成"过了 / 停在这 / 还没到" */
const STAGE_RANK: Record<PublishStage, number> = {
  blockedAudit: 0,
  /*
   * **没东西可发**（2026-10-29）：审计与生成都过了，但这一代与已发布的那一号逐字节
   * 相同 ⇒ 事务在分配序号之前就收场。它是"走到这里为止"，不是"红在检查" ——
   * 所以过程块单独说一句，不套那两条失败分支。
   */
  noChange: 0,
  generated: 1,
  committed: 2,
  pushed: 3,
  reviewOpened: 4,
  statusRead: 5,
}

type StepState = 'done' | 'stop' | 'now' | 'todo'

interface Step {
  key: string
  label: string
  note: string
  state: StepState
}

const STEP_MARK: Record<StepState, string> = { done: '✓', stop: '!', now: '…', todo: '·' }

/** CI 汇总 → 一个词（不在界面里现场发明第二套档位） */
const CHECKS_TEXT: Record<RemoteReview['checks'], string> = {
  pending: '运行中',
  passed: '通过',
  failed: '失败',
  none: '没有可读的检查',
  unknown: '认不出',
}

/** PR/MR 状态 → 一个词 */
const REVIEW_TEXT: Record<RemoteReview['state'], string> = {
  open: '等待合并',
  merged: '已合并',
  closed: '已关闭',
  unknown: '认不出',
}

/**
 * 镜像同步结论 → 一个词。
 *
 * ★ 五档**不能压成一个布尔**：「推上去了」与「那边本来就是这一版」是两件事，
 * 「正常合并不推（由自动流程负责）」「没做这一步」「做失败了」更是三件不同的事。
 *
 * 2026-11-05：`notSynced` 是**尚未同步**，绝不是「已一致」—— 不许画成绿的。
 */
const MIRROR_TEXT: Record<MirrorSync['status'], string> = {
  pushed: '已跟上',
  upToDate: '本来就是这一版',
  skipped: '没做这一步',
  notSynced: '未同步（由自动流程负责）',
  failed: '同步失败',
}

/** 指纹截短给眼睛看（完整值在 title 里） */
function shortSha(sha: string | null): string {
  return sha === null ? '—' : sha.slice(0, 8)
}

/**
 * 把一次事务报告摊成阶段链。**只读报告，不猜**：报告停在哪一步，
 * 后面那几步就是「还没到」；`commit` 为空且产物没变化 ⇒ 如实说"没有可提交的内容"。
 */
function receiptSteps(
  report: PublishTxReport,
  review: RemoteReview | null,
  mirror: MirrorSync | null,
): Step[] {
  /* 没东西可发：没有过程可讲（过程块自己说一句结论，不摆七步链） */
  if (report.stage === 'noChange') return []
  const rank = STAGE_RANK[report.stage] ?? 0
  const mk = (key: string, label: string, reached: boolean, note: string): Step => ({
    key,
    label,
    note,
    state: reached ? 'done' : 'todo',
  })

  const steps: Step[] = [
    rank >= 1
      ? {
          key: 'audit',
          label: '发布检查',
          note: `${report.auditPassed} 项全过`,
          state: 'done',
        }
      : {
          key: 'audit',
          label: '发布检查',
          note: `${report.auditFailed} 项没通过 —— 一个字节都没写`,
          state: 'stop',
        },
    mk(
      'generate',
      '生成',
      rank >= 1,
      report.generated > 0 ? `新生成 ${report.generated} 份产物` : '没有待生成的项（产物已是最新）',
    ),
    mk(
      'commit',
      '提交',
      rank >= 2,
      report.committedPaths.length === 0
        ? '产物逐字节没变 —— 没有可提交的内容'
        : (report.commit ?? '已提交'),
    ),
    mk('push', '推送', rank >= 3, report.branch ? `→ ${report.branch}` : '没推（没走到这一步）'),
    mk(
      'review',
      review ? `PR #${review.number}` : 'PR / MR',
      review !== null,
      review ? review.title : '没建（没配发布账户 / 只走到提交）',
    ),
  ]

  if (review !== null) {
    const checks = review.checks
    steps.push({
      key: 'checks',
      label: 'CI',
      note: CHECKS_TEXT[checks],
      state: checks === 'failed' ? 'stop' : checks === 'pending' ? 'now' : 'done',
    })
    steps.push({
      key: 'merge',
      label: '合并',
      note: review.state === 'merged' ? '已合并（squash）' : REVIEW_TEXT[review.state],
      state: review.state === 'merged' ? 'done' : 'todo',
    })
    /* ★ 「把主线同步到第二个云端源」是**合并之后**的一步，只有真合上才可能发生
     * （2026-10-06 加）。它答的是"**客户端读的那个源**跟上了没有" —— 与平台上的
     * PR 状态是两件事，所以它是**独立一格**，不并进「合并」那一格里。 */
    if (mirror !== null) {
      steps.push({
        key: 'mirror',
        label: `同步到 ${mirror.platform}`,
        note: `${MIRROR_TEXT[mirror.status]}${mirror.detail === '' ? '' : ` · ${mirror.detail}`}`,
        state:
          mirror.status === 'failed'
            ? 'stop'
            : mirror.status === 'pushed' || mirror.status === 'upToDate'
              ? 'done'
              : 'todo', // notSynced / skipped 都不算「已同步」
      })
    }
  }
  return steps
}

/**
 * 回执「客户端」块的那一句结论 —— **"客户端现在为什么还看不到 / 什么时候能看到"**。
 *
 * ★ 它是这一刀存在的主要理由：2026-10-06 那次事故里，七步（检查→生成→提交→推送→PR→CI→合并）
 * 全绿，而客户端什么也没变 —— 因为**客户端读的那个源**没跟上。所以这里必须把
 * "合进代码主线"与"数据面铺到那个源上"分开说，并给出一句能当行动指引的话。
 */
function clientVerdict(
  review: RemoteReview | null,
  mirror: MirrorSync | null,
): { tone: 'ok' | 'warn' | 'stop' | 'todo'; text: string } {
  if (review === null) {
    return { tone: 'todo', text: '还没建 PR/MR —— 这一版还没落到任何云端源上' }
  }
  const base = review.base || 'main'
  if (review.state !== 'merged') {
    return {
      tone: 'todo',
      text: `PR/MR 还没合并（${REVIEW_TEXT[review.state]}）—— 合上之后才谈得上"客户端能看到"`,
    }
  }
  if (mirror === null) {
    return {
      tone: 'warn',
      text: `已合进 ${base}；第二个云端源这一步没有结论（这次没有跑）—— 读那个源的客户端看不到这一版`,
    }
  }
  if (mirror.status === 'failed') {
    return {
      tone: 'stop',
      text: `已合进 ${base}，但 ${mirror.platform} 没跟上 —— 读 ${mirror.platform} 的客户端看不到这一版（${mirror.detail}）`,
    }
  }
  if (mirror.status === 'skipped') {
    return {
      tone: 'warn',
      text: `已合进 ${base}；${mirror.platform} 这一步没做 —— 读 ${mirror.platform} 的客户端看不到这一版（${mirror.detail}）`,
    }
  }
  if (mirror.status === 'notSynced') {
    /* ★ 2026-11-05：正常同步归 GitHub Actions，这里**不许**说"两边已一致"。
     * 明确告诉人「尚未同步」+ 补救入口（手动补同步按钮在页脚）。 */
    return {
      tone: 'warn',
      text: `已合进 ${base}，${mirror.platform} 尚未同步 —— 正常由 GitHub Actions 在 main 更新后自动镜像；如需立即补上请点「手动补同步」`,
    }
  }
  return {
    tone: 'ok',
    text: `已合进 ${base}，${mirror.platform} 的 ${mirror.branch} 也是这一版 —— 客户端下一次检查更新时会看到它（重启客户端触发检查）`,
  }
}

interface Props {
  onClose: () => void
  /** 闸全绿、人点了「确认发布」之后才走这里。**报错请抛出来**，这一屏会把它显示在原地 */
  onPublish: (opts?: { republish?: boolean }) => Promise<PublishTxReport>
  /** 带一份"上一次的发布结果"打开 ⇒ 直接进回执视图（② 卡的「查看发布结果」） */
  initialReport?: PublishTxReport | null
  /**
   * 带上一次算出来的**镜像同步结论**（那个源跟上了没有）。
   *
   * ★ 它不在 `PublishTxReport` 里：发布事务本身不推镜像（那一步发生在**合并之后**），
   * 所以它由外面那一格传进来 —— 不传就是"没有结论"，如实说，不猜。
   */
  initialMirror?: MirrorSync | null
  /** 合并成功后把新状态回传给外面（让 ② 卡那份 lastPublish 跟着更新） */
  onMerged?: (review: RemoteReview, mirror: MirrorSync | null) => void
}

export default function PublishGateModal({
  onClose,
  onPublish,
  initialReport = null,
  initialMirror = null,
  onMerged,
}: Props) {
  /** 闸的结果；null = 还没算回来 */
  const [audit, setAudit] = useState<PublishAudit | null>(null)
  /** 算挂了 / 发布挂了 —— 都在这一行说，不另开一个提示框 */
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  /** 回执：非 null = 这一屏在收尾视图里（不再画十五项清单） */
  const [report, setReport] = useState<PublishTxReport | null>(initialReport)
  /** 回执里的 PR/MR —— 「刷新」与「合并」都在这一份上更新（历史是快照，这里看当下） */
  const [review, setReview] = useState<RemoteReview | null>(initialReport?.review ?? null)
  /**
   * 「把主线同步到第二个云端源」那一步的结论。
   *
   * ★ 它**只由合并那次返回**（`wb_merge_review` → `MergeOutcome.mirror`）：刷新拿到的是
   * 平台上的 PR 状态，推不出"镜像跟没跟上" —— 所以刷一次不会把它改掉，只会留着。
   */
  const [mirror, setMirror] = useState<MirrorSync | null>(initialMirror)
  const [refreshBusy, setRefreshBusy] = useState(false)
  const [mergeBusy, setMergeBusy] = useState(false)
  /** 「手动补同步」正在跑（按钮防连点：这一趟会真的写远端） */
  const [syncBusy, setSyncBusy] = useState(false)
  const [confirming, setConfirming] = useState(false)
  /** 回执上的一句状态话（合并完成 / 回读结果） */
  const [notice, setNotice] = useState<string | null>(null)
  /** 回执「结果」块里那份文件清单要不要摊开（默认收起 —— 一次发布可能几十份） */
  const [showChanges, setShowChanges] = useState(false)

  /**
   * 跑一遍闸。**只读** —— 后端那条命令一个字节都不写，所以点几次都不会有副作用
   * （「重新检查」那颗按钮就靠这条）。
   */
  const run = useCallback(async () => {
    setError(null)
    try {
      setAudit(await wb.publishAudit())
    } catch (e) {
      setAudit(null)
      setError(isAppError(e) ? e.message : String(e))
    }
  }, [])

  useEffect(() => {
    // 回执视图（带 initialReport 打开）不重跑闸 —— 它已经是过去那次发布的结果
    if (initialReport === null) void run()
  }, [run, initialReport])

  /** 残留清理中（闸里那颗「清理残留」按钮就挂这一态） */
  const [cleanBusy, setCleanBusy] = useState(false)

  /**
   * 清理交付残留 —— **闸里就地给的那颗按钮**（去修提示让人点它，按钮就该在原地）。
   * 走 `workbench/.trash/delivery/<时间戳>/` 回收（可还原），清完自动重新跑闸。
   */
  const cleanStrays = async () => {
    setCleanBusy(true)
    setError(null)
    try {
      await wb.cleanDistStrays()
      await run()
    } catch (e) {
      setError(isAppError(e) ? e.message : String(e))
    } finally {
      setCleanBusy(false)
    }
  }

  const publish = async (opts?: { republish?: boolean }) => {
    setBusy(true)
    setError(null)
    try {
      const rep = await onPublish(opts)
      // ★ 不再直接关掉：就地把这一屏切成回执 —— "关掉再打开又是新的"正是这一刀要治的
      setReport(rep)
      setReview(rep.review)
      setNotice(null)
    } catch (e) {
      /* 发布挂了就把闸留在原地 —— 回执是给"走到了"用的，别拿它兜错误 */
      setError(isAppError(e) ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  /** 手动回读一份 PR/MR 的当下状态（作者定死：**不做轮询**，点一次读一次） */
  const refresh = async () => {
    if (review === null) return
    setRefreshBusy(true)
    setError(null)
    try {
      const now = await wb.publishStatus(review.number)
      setReview(now)
      setNotice(`已回读：${REVIEW_TEXT[now.state]} · CI ${CHECKS_TEXT[now.checks]}`)
    } catch (e) {
      setError(isAppError(e) ? e.message : String(e))
    } finally {
      setRefreshBusy(false)
    }
  }

  /** 在系统浏览器里打开 PR 地址（后端只放行 http(s)） */
  const openReview = async () => {
    if (review === null || review.url === '') return
    try {
      await wb.openExternal(review.url)
    } catch (e) {
      setError(isAppError(e) ? e.message : String(e))
    }
  }

  /** 真合并：squash；后端不设闸 —— CI 的提醒由这里的二次确认说清 */
  const doMerge = async () => {
    if (review === null) return
    setMergeBusy(true)
    setError(null)
    try {
      /* ★ 合完后端**不再推镜像**（2026-11-05）：只返回一条 `notSynced` 回执，
       *   正常同步由 GitHub Actions 在 main 更新后完成。 */
      const out = await wb.mergeReview(review.number)
      const merged = out.review
      setReview(merged)
      setMirror(out.mirror)
      setConfirming(false)
      setNotice(
        merged.state !== 'merged'
          ? `合并请求已发出，平台回读仍是「${REVIEW_TEXT[merged.state]}」`
          : out.mirror === null
            ? `已以 squash 合并 #${merged.number}`
            : `已以 squash 合并 #${merged.number} · ${out.mirror.platform} ${MIRROR_TEXT[out.mirror.status]}`,
      )
      onMerged?.(merged, out.mirror)
    } catch (e) {
      setError(isAppError(e) ? e.message : String(e))
    } finally {
      setMergeBusy(false)
    }
  }

  /**
   * **手动补同步**（2026-11-05）：只有人主动点这颗按钮才写 Gitee main。
   * 正常路径是 GitHub Actions 自动镜像；这里是 Actions 挂了 / 想立刻补一次时的补救工具。
   * 结果照单收下并立刻刷新阶段条与结论 —— 不许把"未配置 / 失败"说成成功。
   */
  const doSyncMirror = async () => {
    setSyncBusy(true)
    setError(null)
    try {
      const out = await wb.syncMirror()
      setMirror(out)
      const tone =
        out.status === 'pushed' || out.status === 'upToDate'
          ? `已同步到 ${out.platform}`
          : out.status === 'failed'
            ? `同步失败：${out.detail}`
            : `未同步：${out.detail}`
      setNotice(`手动补同步 · ${tone}`)
      if (review !== null) onMerged?.(review, out)
    } catch (e) {
      setError(isAppError(e) ? e.message : String(e))
    } finally {
      setSyncBusy(false)
    }
  }

  /* ---------- 回执视图 ---------- */

  if (report !== null) {
    const steps = receiptSteps(report, review, mirror)
    const changes: ChangeSummary | null = report.changes ?? null
    const changedFiles: FileChange[] = report.changedFiles ?? []
    const verdict =
      report.stage === 'noChange'
        ? /* 本来就没有新版：别套"还没建 PR/MR"那句 —— 那会让人以为漏了一步 */
          { tone: 'warn' as const, text: '这一次没有内容变化 —— 云端和客户端看到的仍是已经发过的那一号' }
        : clientVerdict(review, mirror)
    const canMerge = review !== null && review.state === 'open'
    const confirmText =
      review === null
        ? ''
        : review.checks === 'pending'
          ? `CI 还没跑完，仍要合并 #${review.number}？`
          : review.checks === 'failed'
            ? `CI 已经失败 —— 确定继续合并 #${review.number} 吗？`
            : `确定以 squash 合并 #${review.number} 吗？`

    return (
      <ModalC14
        open
        size="lg"
        title="发布回执"
        subtitle={
          report.stage === 'blockedAudit'
            ? '停在发布检查，没有写入。'
            : report.stage === 'noChange'
              ? '没有要发的东西，发布 Tag 没推进。'
              : `本轮走到「${steps.filter((x) => x.state === 'done').length}/${steps.length}」步`
        }
        closeOnScrim={false}
        onClose={onClose}
        footer={
          <>
            <span className={s.footNote}>{report.summary}</span>
            <span className={c.grow} />
            {review !== null && (
              <button
                type="button"
                className={c.btn}
                disabled={refreshBusy || mergeBusy || syncBusy}
                title="手动回读一次这个 PR/MR 的当下状态（不做轮询）"
                onClick={() => void refresh()}
              >
                {refreshBusy ? '正在回读…' : '刷新状态'}
              </button>
            )}
            {/* 只有「已合并且还没同步」才摆这颗按钮：它点了会真的写 Gitee main */}
            {review !== null &&
              review.state === 'merged' &&
              mirror !== null &&
              (mirror.status === 'notSynced' ||
                mirror.status === 'skipped' ||
                mirror.status === 'failed') && (
                <button
                  type="button"
                  className={c.btn}
                  disabled={syncBusy || mergeBusy || refreshBusy}
                  title="立刻补推一次 Gitee。"
                  onClick={() => void doSyncMirror()}
                >
                  {syncBusy ? '补同步中…' : '手动补同步'}
                </button>
              )}
            {/*
              **内容没变也可以显式再发一版**（发到分支自测要一个 Tag）。
              `republish` 是内核的用户显式逃生口：只推进发布 Tag、字节不动；默认那条路照旧不推进。
            */}
            {report.stage === 'noChange' && (
              <button
                type="button"
                className={c.btn}
                disabled={busy || mergeBusy || refreshBusy || syncBusy}
                title="内容不变，只把发布 Tag +1。"
                onClick={() => void publish({ republish: true })}
              >
                {busy ? '发布中…' : '仍然发一版（发布 Tag +1）'}
              </button>
            )}
            <button type="button" className={c.btn} onClick={onClose} disabled={mergeBusy}>
              关闭
            </button>
            {review !== null && review.url !== '' && (
              <button
                type="button"
                className={c.btn}
                disabled={mergeBusy}
                title="在系统浏览器里打开这一页"
                onClick={() => void openReview()}
              >
                查看 PR
              </button>
            )}
            {canMerge && (
              <button
                type="button"
                className={`${c.btn} ${c.btnPrimary}`}
                disabled={mergeBusy || refreshBusy}
                title="squash 合并进目标分支（合并不可撤销）"
                onClick={() => setConfirming(true)}
              >
                合并 #{review?.number}
              </button>
            )}
          </>
        }
      >
        {notice !== null && <p className={s.notice}>{notice}</p>}
        {error !== null && (
          <p className={s.error} role="alert">
            {error}
          </p>
        )}

        {/* ---------- 块一 · 结果：这次改了什么 ---------- */}
        <section className={s.block}>
          <h3 className={s.blockTitle}>结果</h3>
          {changes === null ? (
            <p className={s.blockLine}>
              {report.stage === 'blockedAudit'
                ? '停在发布检查，没有写入，也就没有变化清单。'
                : report.stage === 'noChange'
                  ? '没有变化清单 —— 这一代与已发布的发布 Tag 逐字节相同'
                  : '这一轮没走到生成，拿不到变化清单'}
            </p>
          ) : (
            <>
              <p className={s.blockLine}>
                新增 <b>{changes.added}</b> · 修改 <b>{changes.changed}</b> · 删除{' '}
                <b>{changes.removed}</b> · 未变化 <b>{changes.unchanged}</b>
                <span className={s.sep}>|</span>
                发布时间{' '}
                <span className={c.mono}>{report.publishedAt ?? '未知'}</span>
                <span className={s.sep}>|</span>
                目录指纹{' '}
                <span className={c.mono} data-tip={report.revision ?? ''}>
                  {report.revision === null || report.revision === undefined
                    ? '未知'
                    : report.revision.slice(0, 8)}
                </span>
              </p>
              {changedFiles.length > 0 ? (
                <>
                  <button
                    type="button"
                    className={s.linkBtn}
                    onClick={() => setShowChanges((v) => !v)}
                  >
                    {showChanges ? '收起文件变化' : `查看文件变化（${changedFiles.length} 份）`}
                  </button>
                  {showChanges && (
                    <div className={s.filesBox}>
                      {changedFiles.map((f) => (
                        <div key={f.path} className={s.fileRow}>
                          <code className={`${c.mono} ${s.filePath}`}>{f.path}</code>
                          <span className={`${c.mono} ${s.fileSha}`} data-tip={f.before ?? '（新增）'}>
                            {shortSha(f.before)}
                          </span>
                          <span className={s.arrow}>→</span>
                          <span className={`${c.mono} ${s.fileSha}`} data-tip={f.after ?? '（删除）'}>
                            {shortSha(f.after)}
                          </span>
                        </div>
                      ))}
                    </div>
                  )}
                </>
              ) : (
                <p className={s.blockLine}>逐份没变 —— 这一版与上一版逐字节相同</p>
              )}
            </>
          )}
        </section>

        {/* ---------- 块二 · 过程：发布前 → 发布后 ---------- */}
        <section className={s.block}>
          <h3 className={s.blockTitle}>过程</h3>
          {report.stage === 'noChange' ? (
            <>
              <p className={s.blockLine}>
                审计过了、也生成过了，但盘上这一代与已发布的 {report.catalogId ?? '这条线'} {report.publishTag ?? '—'} 逐字节相同 —— 没有提交、没有推送，发布 Tag 也没动。
              </p>
              <p className={s.blockLine}>
                要发一版只推进发布 Tag 的用页脚那颗按钮：只涨 Tag、不改字节，待处理项不会复活。
              </p>
            </>
          ) : (
            <div className={s.chain} role="list">
              {steps.map((st) => (
                <div key={st.key} className={s.step} data-state={st.state} role="listitem">
                  <span className={s.stepMark}>{STEP_MARK[st.state]}</span>
                  <b className={s.stepLabel}>{st.label}</b>
                  <span className={`${s.stepNote} ${st.key === 'commit' ? c.mono : ''}`}>
                    {st.note}
                  </span>
                </div>
              ))}
            </div>
          )}
          {review !== null && review.url !== '' && (
            <p className={s.prLine}>
              <span className={c.mono}>{review.url}</span>
            </p>
          )}
        </section>

        {/* ---------- 块三 · 客户端：现在为什么还看不到 ---------- */}
        <section className={s.block}>
          <h3 className={s.blockTitle}>客户端</h3>
          <p className={`${s.verdict} ${s[`verdict_${verdict.tone}`]}`}>{verdict.text}</p>
          <p className={s.blockLine}>
            {/*
             * **这一版是第几号**（2026-10-29）：客户端判"要不要更新"唯一能比的数。
             * 以前回执里只有 `revision` 前 8 位，翻遍界面都看不到"第几号"。
             */}
            这一版是{' '}
            {report.releaseKind === 'resources' ? (
              <>
                <b>资源修订</b> —— 不占用预设批次号（预设批次仍{' '}
                <b>
                  {report.catalogId ?? '未知'} {report.presetTag ?? '—'}
                </b>
                ）
              </>
            ) : !report.publishTag ? (
              <>发布 Tag 未知（这次没走到分配）</>
            ) : (
              <b>
                {report.catalogId ?? '未知'} {report.publishTag}
              </b>
            )}
            <span className={s.sep}>|</span>
            {report.stage === 'noChange' ? (
              <>本次没有重算目录 —— 沿用已发布的那一份</>
            ) : (
              <>
                本次目录指纹{' '}
                <span className={c.mono} data-tip={report.revision ?? ''}>
                  {report.revision === null || report.revision === undefined
                    ? '未知'
                    : report.revision.slice(0, 8)}
                </span>
              </>
            )}
            {mirror !== null && (
              <>
                <span className={s.sep}>|</span>
                {mirror.platform} 的 <span className={c.mono}>{mirror.branch}</span>{' '}
                {MIRROR_TEXT[mirror.status]}
              </>
            )}
          </p>
        </section>

        {confirming && review !== null && (
          <div className={s.confirm}>
            <div className={s.confirmTitle}>{confirmText}</div>
            <div className={s.confirmNote}>
              squash 合并进 <span className={c.mono}>{review.base || 'main'}</span>
              ，合并不可撤销。CI 状态不是前置条件 —— 但你要知道它现在是什么。
            </div>
            <div className={s.bar}>
              <span className={c.grow} />
              <button
                type="button"
                className={c.btn}
                disabled={mergeBusy}
                onClick={() => setConfirming(false)}
              >
                取消
              </button>
              <button
                type="button"
                className={`${c.btn} ${c.btnPrimary}`}
                disabled={mergeBusy}
                onClick={() => void doMerge()}
              >
                {mergeBusy ? '正在合并…' : '确定合并'}
              </button>
            </div>
          </div>
        )}
      </ModalC14>
    )
  }

  /* ---------- 闸视图 ---------- */

  const items = audit === null ? [] : [...audit.items].sort((a, b) => rankOf(a) - rankOf(b))
  const blockers = audit?.items.filter((i) => i.severity === 'blocker' && i.status === 'fail').length ?? 0
  const warnings = audit?.items.filter((i) => i.status === 'warn').length ?? 0

  const subtitle =
    audit === null
      ? error === null
        ? '正在跑十五项检查……'
        : '没跑起来'
      : audit.canPublish
        ? `十五项全过${warnings > 0 ? ` · ${warnings} 项待留意` : ''}`
        : `${blockers} 项拦住发布`

  return (
    <ModalC14
      open
      size="lg"
      title="发布闸"
      subtitle={subtitle}
      closeOnScrim={false}
      onClose={onClose}
      footer={
        <>
          <span className={s.footNote}>
            {audit === null
              ? '闸还在跑。'
              : audit.canPublish
                ? '有 Blocker 未过就不能发。'
                : '有 Blocker 未通过：修完点「重新检查」'}
          </span>
          <span className={c.grow} />
          <button type="button" className={c.btn} onClick={onClose} disabled={busy}>
            取消
          </button>
          <button type="button" className={c.btn} onClick={() => void run()} disabled={busy}>
            重新检查
          </button>
          <button
            type="button"
            className={`${c.btn} ${c.btnPrimary}`}
            disabled={!audit?.canPublish || busy}
            data-tip={audit?.canPublish ? undefined : '闸没全绿。'}
            onClick={() => void publish()}
          >
            {busy ? '发布中…' : '确认发布'}
          </button>
        </>
      }
    >
      {error !== null && (
        <p className={s.error} role="alert">
          {error}
        </p>
      )}

      {audit !== null && (
        <>
          {/*
           * ★★ **先说这次真的要发出去什么**（2026-10-29 作者：「0 改动就代表没东西可发，
           *   这是完全不对的」）。
           *
           *   下面那三个数（新增/改动/删除）数的是**工作区脏文件**，工作区干净时恒为 0 ——
           *   可目录身份、账本、manifest 定稿照样要变。把两者分开说，才不会让人以为
           *   "什么都不会发"。
           */}
          <p className={s.counts}>
            {/*
             * ★ 守卫用 `!x || !(x > 0)`，**不要用 `=== ''`**（2026-10-29 实测踩过）：
             *   工作台后端还没重新编译时，这些新字段根本不出现 ⇒ `undefined`，
             *   `undefined === ''` 是 false，于是渲染出「写成 第 号」这种半句话。
             *   拿不到就明说拿不到，别让界面在那儿漏字。
             */}
            {audit.releaseKind === 'resources' ? (
              <>
                本次是<b>资源修订</b> —— 不占用预设批次号（预设批次仍{' '}
                <b>
                  {audit.catalogId} {audit.tagNow ?? '—'}
                </b>
                ），只刷新目录内容与发布戳。
              </>
            ) : !audit.catalogId || !audit.publishTag ? (
              <>读不到发布 Tag。</>
            ) : audit.nothingToPublish === true ? (
              /*
               * ★ **没有要发的东西**（2026-10-29 作者：「我一点击它就要变成 2 了，那不是
               *   没什么意义吗」）。`publishTag` 是"下一号"，不是"这次会写成几号" ——
               *   这一代与已发布的那一号逐字节相同时，事务会在分配序号**之前**判 `noChange`
               *   （零写入、不提交）。所以这里必须换成那句实话，不能让人以为点一下就涨号。
               */
              <>
                这一代与已发布的{' '}
                <b>
                  {audit.catalogId} {audit.tagNow ?? '—'}
                </b>{' '}
                逐字节相同，<b>没有要发的东西</b>，发布 Tag 不会推进。
              </>
            ) : (
              <>
                这次会把目录写成{' '}
                <b>
                  {audit.catalogId} {audit.publishTag}
                </b>
                {/* 目录现在有没有身份：老目录是"无 → 有"，读的人要能看出这是一次换代 */}
                {!audit.identityNow || !audit.tagNow ? (
                  <>第一次发布，会给目录盖上发布 Tag。</>
                ) : (
                  <>
                    （目录现在是 {audit.identityNow} {audit.tagNow}）
                  </>
                )}
                {/* 账本是新建还是沿用：首次发布会多出一个文件，值得让人知道 */}
                {!audit.ledgerExists && <>，并新建发布账本</>}
              </>
            )}
            {/*
             * **最低客户端版本不是"当前版本"**（作者 2026-10-29 问"这判断对不对"）：
             * 它是**兼容下限** —— 由结构签名去 `presets/structure-signatures.toml` 查出来的
             * "读得懂这一代结构的最老正式版"。内容/功能变了它不动；只有结构变了才该换一条。
             */}
            {audit.minVersion !== null && (
              <> · 最低客户端版本 {audit.minVersion}（兼容下限，不是当前版本）</>
            )}
          </p>

          {/*
           * 工作区那一组数：**如实标注它数的是什么**（不是"这次要发什么"）。
           * 三个都是 0 时只写一句"工作区干净"，不摆一串 0 让人误读。
           */}
          <p className={s.counts}>
            {audit.filesAdded + audit.filesChanged + audit.filesRemoved === 0 ? (
              <>
                <span className={c.mono}>presets/</span> 里没有未提交的零散改动（工作区干净）
              </>
            ) : (
              <>
                工作区里 <span className={c.mono}>presets/</span> 还有未提交的改动：新增{' '}
                <b>{audit.filesAdded}</b> · 改动 <b>{audit.filesChanged}</b> · 删除{' '}
                <b>{audit.filesRemoved}</b>（与"这次要发什么"是两件事）
              </>
            )}
          </p>

          <div className={s.list} role="list">
            {items.map((i) => (
              <div key={i.id} className={rowClass(i)} role="listitem">
                <span className={`${s.st} ${STATUS_CLASS[i.status]}`}>
                  {STATUS_TEXT[i.status]}
                  {i.severity === 'blocker' && i.status === 'fail' && (
                    <span className={s.sev} title="Blocker 不过就不许发。">
                      拦发布
                    </span>
                  )}
                </span>
                <div className={s.body}>
                  <span className={s.head}>
                    <b className={s.name}>{i.name}</b>
                    <span className={`${c.mono} ${s.id}`}>{i.id}</span>
                  </span>
                  <span className={s.details}>{i.details}</span>
                  {i.compatDetail && i.compatDetail.length > 0 && (
                    <span className={s.files}>
                      {i.compatDetail.map((line) => (
                        <code key={line} className={c.mono}>
                          {line}
                        </code>
                      ))}
                    </span>
                  )}
                  {i.affectedFiles.length > 0 && (
                    <span className={s.files}>
                      {i.affectedFiles.slice(0, FILE_CAP).map((f) => (
                        <code key={f} className={`${c.mono} ${s.file}`}>
                          {f}
                        </code>
                      ))}
                      {i.affectedFiles.length > FILE_CAP && (
                        <span className={s.more}>…等 {i.affectedFiles.length} 处</span>
                      )}
                    </span>
                  )}
                  {i.status !== 'pass' && <span className={s.fix}>去修：{i.fixHint}</span>}
                  {i.id === 'delivery/no-strays' && i.status === 'fail' && (
                    <div className={s.fixAction}>
                      <button
                        type="button"
                        className={c.btn}
                        disabled={cleanBusy}
                        onClick={() => void cleanStrays()}
                      >
                        {cleanBusy ? '清理中…' : '清理残留'}
                      </button>
                      <span className={s.fixNote}>
                        走{' '}
                        <span className={c.mono}>workbench/.trash/delivery/&lt;时间戳&gt;/</span>{' '}
                        回收，可还原；清完自动重新检查
                      </span>
                    </div>
                  )}
                </div>
              </div>
            ))}
          </div>
        </>
      )}

      {audit === null && error === null && <p className={s.pending}>正在跑十五项检查……</p>}
    </ModalC14>
  )
}
