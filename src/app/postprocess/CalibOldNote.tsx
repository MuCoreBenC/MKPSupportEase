/*
 * 校准件较旧那一屏的「说明」页。
 * 这次后处理本身是成功的，只是命中的是本机历史 / 出厂旧档表，不是云端最新那份 3MF。
 * 排版：加粗首句 + 正文 + 分隔线一行的档表（左）与「去校准页」（右）。
 */
import { useT } from '../../i18n'
import type { CalibTableNotice } from '../../api/contract'
import s from './CalibOldNote.module.css'

export default function CalibOldNote({
  notice,
  onGoCalib,
}: {
  notice: CalibTableNotice
  onGoCalib?: () => void
}) {
  const tr = useT()
  return (
    <div className={s.note}>
      <p className={s.head}>{tr('postproc.calibOld.title')}</p>
      <p className={s.body}>{tr('postproc.calibOld.body')}</p>
      <div className={s.metaRow}>
        {notice.matchedDateLabel != null && (
          <span className={s.meta}>{tr('postproc.calibOld.matched', { date: notice.matchedDateLabel })}</span>
        )}
        {onGoCalib !== undefined && (
          <button type="button" className={s.goCalib} onClick={onGoCalib}>
            {tr('postproc.calibOld.goCalib')}
          </button>
        )}
      </div>
    </div>
  )
}
