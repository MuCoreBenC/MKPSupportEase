/*
 * 报告详情最后一个分组 —— **切片文件**：原始文件与处理后文件两份。
 *
 * 与「导出执行报告」框里的那一套同一张皮（同一枚文件图标 / 中间省略的文件名 /
 * 种类小字 / 归档路径 / 复制路径 / 定位），但这里多了**把文件直接拖出去**：
 * 按住文件行移动超过阈值，交给系统发起原生文件拖拽（拖进 BBS）。
 *
 * # 数据从哪来
 *
 * 直接吃页面已经为选中记录预取好的 `ReportExportPlan`（只取 `original` /
 * `processed` 两份）；本组件不另开读命令。
 *
 * # 零高度抖动
 *
 * 两行从加载中到加载完、悬停、已复制、缺文件、拖拽中，**行高与组高一个像素都不变**：
 * 行高与副行行高写死在 CSS 里（与导出框同一套公式），路径只占单行省略，
 * 复制反馈只换图标与 `data-tip`，不新增任何一行。
 *
 * # 看起来能拖
 *
 * 每行左边挂六点把手、整行 hover 亮底色、光标 `grab` / 按住 `grabbing`；
 * 清单上方常驻一行小字写明「按住文件行拖入切片软件」—— 不用悬停去猜能不能拖。
 *
 * # 拖拽判定
 *
 * `pointerdown`（只主键、忽略行内按钮）记起点，window 级 `pointermove` 位移到 6px 才
 * 发起一次原生拖拽；**不使用 DOM pointer capture**（capture 的释放时序会拖到 OLE 拖拽
 * 循环里，见 P0 实验），同一手势只触发一次，`pointerup/cancel` 清掉。拖拽失败走页面
 * 顶部提示条（`onError`），不弹窗、不动布局。
 */
import { useCallback, useEffect, useRef, useState } from 'react'

import { api, errorText } from '../../api'
import type { ReportExportKind, ReportExportPlan } from '../../api'
import Icon from '../../components/Icon'
import { msg, useT, type StringKey, type Text } from '../../i18n'
import { beginOwnReportDrag, endOwnReportDrag } from '../shared/ownFileDrag'
import s from './DetailFilesSection.module.css'

/** 只有这两份 gcode 列在这里（也是唯一允许拖出去的）；后处理文件排第一。 */
const KINDS: ReportExportKind[] = ['processed', 'original']

const KIND_LABEL: Partial<Record<ReportExportKind, StringKey>> = {
  original: 'report.export.kindOriginal',
  processed: 'report.export.kindProcessed',
}

/** 按下之后位移超过这么多像素才算「开始拖」，避免单击被当成拖拽。 */
const DRAG_THRESHOLD = 6

/** 复制成功的反馈亮多久（与导出框那颗「已复制」同一档）。 */
const COPIED_MS = 1400

/** 折角的那张纸（与导出框 / 报告详情同一网格：24×24、currentColor） */
const PAPER_SHAPE = (
  <>
    <path d="M7 3h7l4.5 4.5V20a1.5 1.5 0 0 1-1.5 1.5H7A1.5 1.5 0 0 1 5.5 20V4.5A1.5 1.5 0 0 1 7 3z" />
    <path d="M13.5 3v5h5" />
  </>
)

/** 文件名拆成头 + 尾两段做中间省略（尾段保住时间戳与扩展名）。 */
function middleName(name: string): { head: string; tail: string } {
  const KEEP = 22
  return name.length <= KEEP
    ? { head: name, tail: '' }
    : { head: name.slice(0, -KEEP), tail: name.slice(-KEEP) }
}

export interface DetailFilesSectionProps {
  /** 当前这条执行记录的 id（`revealReportSource` / `startReportFileDrag` 只收 id + kind） */
  reportId: string
  /** 页面预取的导出计划；还没读到或不是这条记录时为 `null` */
  plan: ReportExportPlan | null
  /** 出错时的轻提示（走页面顶部那条提示条，不占本组布局） */
  onError: (text: Text) => void
}

export default function DetailFilesSection({
  reportId,
  plan,
  onError,
}: DetailFilesSectionProps) {
  const tr = useT()
  const [copied, setCopied] = useState<ReportExportKind | null>(null)
  /** 正在被拖出去的那一行（原生拖拽结束前一直亮着） */
  const [dragging, setDragging] = useState<ReportExportKind | null>(null)
  const copiedTimer = useRef<number | null>(null)
  /** 一次原生拖拽还没结束 —— 这期间不接受第二次 */
  const busy = useRef(false)
  /** 当前按下的那一个手势（pointerdown 记起点，位移够了触发一次；不用指针捕获） */
  const gesture = useRef<{
    pointerId: number
    x: number
    y: number
    kind: ReportExportKind
    path: string
  } | null>(null)
  /*
   * 按下到原生拖拽结束期间给 body 挂 data-file-drag，由 PageReport.module.css
   * 把详情正文 `.main` 的 user-select 临时压回 none（它是显式 text，光锁 body 没用）。
   * 用标记位而不是计数：一次手势只会锁一次，重复 lock 不动它。
   */
  const lockSelection = () => {
    document.body.dataset.fileDrag = 'true'
  }
  const unlockSelection = useCallback(() => {
    delete document.body.dataset.fileDrag
  }, [])

  useEffect(
    () => () => {
      if (copiedTimer.current !== null) window.clearTimeout(copiedTimer.current)
      unlockSelection()
    },
    [unlockSelection],
  )

  /* 记录一换，复制反馈与拖拽态归零（行是按记录 id 换键的，但状态住在这一层） */
  useEffect(() => {
    setCopied(null)
    setDragging(null)
    gesture.current = null
    unlockSelection()
  }, [reportId, unlockSelection])

  const copyPath = (kind: ReportExportKind, text: string) => {
    void api.copyText(text).then(
      () => {
        setCopied(kind)
        if (copiedTimer.current !== null) window.clearTimeout(copiedTimer.current)
        copiedTimer.current = window.setTimeout(() => {
          copiedTimer.current = null
          setCopied(null)
        }, COPIED_MS)
      },
      () => {
        /* 复制不了就算了 —— 路径就在那一行里，拖选照样能抄 */
      },
    )
  }

  const revealSource = (kind: ReportExportKind) => {
    void api.revealReportSource(reportId, kind).catch((e: unknown) => {
      onError(msg('report.reveal.failed', { detail: errorText(e) }))
    })
  }

  const startDrag = (kind: ReportExportKind, path: string) => {
    if (busy.current) return
    busy.current = true
    setDragging(kind)
    /* 告诉导入接收器：这一趟是自己往外拖，别把落回自家窗口的那一下当成导入 */
    beginOwnReportDrag(path)
    /* 系统拖拽预览卡片要跟着当前深浅色走：浅色 / 深色各一套配色 */
    const dark = document.documentElement.dataset.theme === 'dark'
    void api
      .startReportFileDrag(reportId, kind, dark)
      .catch((e: unknown) => {
        onError(msg('report.files.dragFailed', { detail: errorText(e) }))
      })
      .finally(() => {
        busy.current = false
        setDragging(null)
        endOwnReportDrag(path)
        unlockSelection()
      })
  }

  /* window 级节流：没有 DOM 指针捕获，拖动在 window 上跟，到阈值就发起原生拖拽 */
  const startDragRef = useRef<(kind: ReportExportKind, path: string) => void>(() => {})
  startDragRef.current = startDrag
  useEffect(() => {
    const onMove = (e: PointerEvent) => {
      const g = gesture.current
      if (g === null || g.pointerId !== e.pointerId) return
      if (Math.hypot(e.clientX - g.x, e.clientY - g.y) < DRAG_THRESHOLD) return
      gesture.current = null
      /* 按下瞬间可能已经蹭出一点选区，发起拖拽前清掉 */
      window.getSelection()?.removeAllRanges()
      startDragRef.current(g.kind, g.path)
    }
    const onEnd = (e: PointerEvent) => {
      const g = gesture.current
      if (g !== null && g.pointerId === e.pointerId) {
        gesture.current = null
        /* 没到阈值就松手：这趟手势结束，解锁（真拖出去了则由 startDrag 的 finally 解） */
        unlockSelection()
      }
    }
    window.addEventListener('pointermove', onMove)
    window.addEventListener('pointerup', onEnd)
    window.addEventListener('pointercancel', onEnd)
    return () => {
      window.removeEventListener('pointermove', onMove)
      window.removeEventListener('pointerup', onEnd)
      window.removeEventListener('pointercancel', onEnd)
    }
  }, [unlockSelection])

  const files = KINDS.map((kind) => ({
    kind,
    file: plan?.files.find((f) => f.kind === kind) ?? null,
  }))

  return (
    <>
      <p className={s.hint}>
        <span className={s.hintIcon} aria-hidden="true">
          <Icon name="grip" size={13} strokeWidth={2.2} />
        </span>
        <span>{tr('report.files.hint')}</span>
      </p>
      <ul className={s.list}>
        {files.map(({ kind, file }) => {
          const loading = file === null
          const live = file !== null && file.exists
          const missing = !loading && !live
          const name = file?.name ?? '—'
          const cut = middleName(name)
          const where = file?.path ?? ''
          const label = KIND_LABEL[kind]
          return (
            <li
              key={kind}
              className={s.row}
              data-live={live || undefined}
              data-missing={missing || undefined}
              data-loading={loading || undefined}
              data-dragging={dragging === kind || undefined}
              data-tip={live ? tr('report.files.hint') : undefined}
              onDragStart={(e) => e.preventDefault()}
              onPointerDown={(e) => {
                if (!live || e.button !== 0) return
                if ((e.target as Element).closest('button') !== null) return
                /*
                 * 报告正文整块 user-select:text，本行按下会顺着祖先起选 → 挂标记临时禁选正文。
                 * 这里**不能** e.preventDefault()：macOS 的 dragFile 靠合成 LeftMouseDown
                 * 挂到真实鼠标按下链路，拦掉默认事件会让 AppKit 偶尔起不了拖拽（要再点一次）。
                 */
                lockSelection()
                gesture.current = {
                  pointerId: e.pointerId,
                  x: e.clientX,
                  y: e.clientY,
                  kind,
                  path: file?.path ?? '',
                }
              }}
            >
              <span className={s.grip} aria-hidden="true">
                <Icon name="grip" size={14} strokeWidth={2.2} />
              </span>
              <span className={s.icon} aria-hidden="true">
                <svg
                  width={15}
                  height={15}
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth={1.7}
                  strokeLinecap="round"
                  strokeLinejoin="round"
                >
                  {PAPER_SHAPE}
                </svg>
              </span>
              <span className={s.meta}>
                <span className={s.name} data-tip={name}>
                  <span className={s.nameHead}>{cut.head}</span>
                  <span className={s.nameTail}>{cut.tail}</span>
                </span>
                <span className={s.sub}>
                  <span className={s.kind}>{label !== undefined ? tr(label) : kind}</span>
                  <span className={s.where} data-tip={where}>
                    {where}
                  </span>
                </span>
              </span>
              <button
                type="button"
                className={s.act}
                data-done={copied === kind}
                disabled={!live}
                aria-label={tr('report.export.copyPath')}
                data-tip={
                  copied === kind ? tr('report.export.copied') : tr('report.export.copyPath')
                }
                onClick={() => {
                  if (file !== null) copyPath(kind, file.path)
                }}
              >
                <Icon name={copied === kind ? 'check' : 'copy'} size={14} />
              </button>
              <button
                type="button"
                className={s.act}
                disabled={!live}
                aria-label={tr('report.export.reveal')}
                data-tip={tr('report.export.reveal')}
                onClick={() => revealSource(kind)}
              >
                <Icon name="external" size={14} />
              </button>
            </li>
          )
        })}
      </ul>
    </>
  )
}
