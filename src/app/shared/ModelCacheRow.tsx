/*
 * 「打开模型」框底部那一行：本机缓存的现状 + 两件事。
 *
 * 两页各一扇框（首页 / 校准页），这一行必须一模一样 —— 抽出来与 `ModelVersionRow`
 * 同一个理由。状态那句话由调用方给（两页措辞键不同），这一件只管摆法与按钮。
 *
 * # 右边那颗的说法跟着缓存走（2026-12-02 作者）
 *
 *   · 已有缓存 ⇒ 「在访达中显示」：打开文件夹并**选中**这一份；
 *   · 没有缓存 ⇒ 「下载并在访达中显示」：先取回再显示 —— 那时盘上还没有文件，
 *     打开文件夹只会点开一个空目录，等于骗人。
 *
 * # 清理缓存
 *
 * 只在有缓存时摆，删的是这份模型在本机的那一份（下载区 / 旧缓存），删了回到
 * 「没有缓存」，随时能重新取回 —— 与「从缓存打开」同一个判据，所以三件事永远一致。
 *
 * # 缓存 ↔ 云端对照（2026-12-23 作者；2026-12-24 改紧凑左右栏 + 占位防闪）
 *
 * `model` 带回来后端算好的两侧字节数与 sha256 —— **主判据是 sha256**（逐字节一致才算
 * 同一版；大小相同不代表内容相同）；目录没登记 sha 时后端已退回按大小比并把结论放进
 * `cacheState`。左右两列并排（大小一行 + 短摘要一行，完整 64 位挂 title），下面一条状态条。
 *
 * ★ 对照区**常驻占位**（2026-12-24）：`model === null`（刚打开 / 切换模型正在查）也照样
 *   画出同样两列三行，只在状态条里说「正在检查缓存…」—— 内容在等待位 ↔ 数据之间切换时
 *   高度一分不变，打开/换模型不会再闪一下。
 */

import Icon from '../../components/Icon'
import { useT } from '../../i18n'
import { DOWNLOAD_REVEAL_LABEL_KEY, REVEAL_LABEL_KEY } from '../../hooks/usePlatform'
import type { CalibModel } from '../../api'
import s from './modelOpen.module.css'

/** 字节数 → 界面上的大小（与 Rust `size_text` 同一口径） */
function bytesText(bytes: number | null): string {
  if (bytes === null) return '—'
  const KB = 1024
  const MB = KB * 1024
  if (bytes >= MB) return `${(bytes / MB).toFixed(1)} MB`
  if (bytes >= KB) return `${Math.round(bytes / KB)} KB`
  return `${bytes} B`
}

/** 摘要短写（前 8 + 后 6）：完整 64 位挂在 title 上，别用两整行把框撑高 */
function shortSha(sha: string): string {
  return sha.length <= 16 ? sha : `${sha.slice(0, 8)}…${sha.slice(-6)}`
}

export default function ModelCacheRow({
  text,
  known,
  ready,
  busy = false,
  model = null,
  onReveal,
  onDownloadReveal,
  onClear,
}: {
  /** 本机缓存的现状（正在查 / 已有缓存 · 大小 / 没有缓存） */
  text: string
  /** 查回来了没有（查的途中不摆按钮：那时说"下载"或"在访达中显示"都可能是错的） */
  known: boolean
  /** 本机有没有这份（盘的判据，`CalibModel.ready`） */
  ready: boolean
  /** 正在下载 / 正在清理：两颗按钮都先按住 */
  busy?: boolean
  /** 后端带回的缓存 ↔ 云端对照（`null` = 还没查回来；对照区仍占位） */
  model?: CalibModel | null
  /** 有缓存时：打开它所在的文件夹并选中 */
  onReveal: () => void
  /** 没缓存时：先取回，再在文件夹里显示 */
  onDownloadReveal: () => void
  /** 清掉本机这一份 */
  onClear: () => void
}) {
  const tr = useT()
  const stateText =
    model === null
      ? tr('openModel.cache.checking')
      : model.cacheState === 'stale'
        ? tr('openModel.compare.stale')
        : model.cacheState === 'same'
          ? tr('openModel.compare.same')
          : model.cacheState === 'missing'
            ? tr('openModel.compare.missing')
            : tr('openModel.compare.unknown')
  const hasCloud =
    model !== null && (model.cloudSize !== null || model.cloudSha256 !== null)
  const bySizeOnly =
    model !== null &&
    model.cacheState !== 'missing' &&
    model.cloudSha256 === null &&
    (model.cloudSize !== null || model.cachedSize !== null)
  /* 说明并进同一条状态条（不再另起一行）—— 有没有这行字，高度都不变 */
  const statusText =
    model !== null && bySizeOnly ? `${stateText} · ${tr('openModel.compare.bySize')}` : stateText
  const hasCachedSha = model !== null && model.ready && model.cachedSha256 !== null
  const hasCloudSha = model !== null && hasCloud && model.cloudSha256 !== null
  return (
    <>
      <div className={s.cacheRow}>
        <span className={s.cacheText}>{text}</span>
        {known && (
          <>
            {ready && (
              <button type="button" className={s.clear} disabled={busy} onClick={onClear}>
                {tr('openModel.clearCache')}
              </button>
            )}
            <button
              type="button"
              className={s.reveal}
              disabled={busy}
              onClick={ready ? onReveal : onDownloadReveal}
            >
              {tr(ready ? REVEAL_LABEL_KEY : DOWNLOAD_REVEAL_LABEL_KEY)}
              <Icon name="external" size={11} />
            </button>
          </>
        )}
      </div>
      {/* 对照区常驻占位：model 为 null 时也画同样两列三行，高度不随加载状态跳变 */}
      <div className={s.compare}>
        <div className={s.cmpPair}>
          <div className={s.cmpCol}>
            <div className={s.cmpHead}>
              <span className={s.cmpLabel}>{tr('openModel.compare.cached')}</span>
              <span className={s.cmpSize}>
                {model === null
                  ? '—'
                  : ready
                    ? bytesText(model.cachedSize)
                    : tr('openModel.compare.none')}
              </span>
            </div>
            <span
              className={s.cmpSha}
              title={hasCachedSha ? `sha256 ${model.cachedSha256}` : undefined}
            >
              sha256 {hasCachedSha ? shortSha(model.cachedSha256 as string) : '—'}
            </span>
          </div>
          <div className={s.cmpCol}>
            <div className={s.cmpHead}>
              <span className={s.cmpLabel}>{tr('openModel.compare.cloud')}</span>
              <span className={s.cmpSize}>
                {model === null
                  ? '—'
                  : hasCloud
                    ? bytesText(model.cloudSize)
                    : tr('openModel.compare.cloudNone')}
              </span>
            </div>
            <span
              className={s.cmpSha}
              title={hasCloudSha ? `sha256 ${model.cloudSha256}` : undefined}
            >
              sha256 {hasCloudSha ? shortSha(model.cloudSha256 as string) : '—'}
            </span>
          </div>
        </div>
        <div className={s.cmpStatus} data-state={model?.cacheState ?? 'loading'}>
          {statusText}
        </div>
      </div>
    </>
  )
}
