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
 */

import Icon from '../../components/Icon'
import { useT } from '../../i18n'
import { DOWNLOAD_REVEAL_LABEL_KEY, REVEAL_LABEL_KEY } from '../../hooks/usePlatform'
import s from './modelOpen.module.css'

export default function ModelCacheRow({
  text,
  known,
  ready,
  busy = false,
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
  /** 有缓存时：打开它所在的文件夹并选中 */
  onReveal: () => void
  /** 没缓存时：先取回，再在文件夹里显示 */
  onDownloadReveal: () => void
  /** 清掉本机这一份 */
  onClear: () => void
}) {
  const tr = useT()
  return (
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
  )
}
